//! `App` sobre um banco temporário com uma raiz de projeto temporária, para os testes das ações
//! que leem e escrevem `.omhl/`. Cada chamada abre o `App` de novo: o banco está em disco, então o
//! estado vale entre as chamadas, e o `AppFixture` não precisa guardar um empréstimo de si mesmo.

use omhl::git_snapshot::SnapshotKind;
use std::fs;
use std::path::{Path, PathBuf};

use ::omhl::app::App;
use ::omhl::app::action::{Action, Caller};
use ::omhl::app::error::AppError;
use ::omhl::app::retry::RetryPolicy;
use ::omhl::facade::{Omhl, OmhlDeps};
use ::omhl::probe::{NativeResolver, ProbeOutcome, TreeSource};
use hexcore::{AppendItem, AppendRequest, Author, RelationQuery, Snapshot};
use serde_json::{Value, json};

use super::ext::ExtTree;
use super::git::publish_origin_main;
use super::omhl::acme;
use super::raw::RawHarness;
use super::{EmptyNative, FakeNative, FakeProbe, rty, snap};

/// Prefixo dos slugs de `guideline_retire_refusals`: um teste que o ache numa recusa viu o slug ecoado.
pub const RETIRE_SLUG_MARK: &str = "zq-";

/// A árvore do HEAD que a sonda limpa responde ao fechamento.
fn head_tree() -> Snapshot {
    SnapshotKind::GitTree
        .snapshot(&"c".repeat(40))
        .expect("valid snapshot")
}

pub struct AppFixture {
    raw: RawHarness,
    probe: FakeProbe,
    tree: ExtTree,
    with_root: bool,
    native: Option<Box<dyn NativeResolver>>,
    root: Option<PathBuf>,
}

impl AppFixture {
    /// Tenant `acme`, banco novo e raiz de projeto = diretório temporário vazio.
    pub fn new() -> AppFixture {
        AppFixture {
            raw: RawHarness::new(),
            probe: FakeProbe::clean(snap('a')).with_tree(
                TreeSource::Head,
                Ok(ProbeOutcome::Reproducible(head_tree())),
            ),
            tree: ExtTree::new(),
            with_root: true,
            native: Some(Box::new(FakeNative::all_enabled())),
            root: None,
        }
    }

    /// `App` sem raiz de projeto: `load` e `project` respondem `no-project-root`.
    pub fn without_root() -> AppFixture {
        AppFixture {
            with_root: false,
            ..AppFixture::new()
        }
    }

    pub fn with_native(self, native: impl NativeResolver + 'static) -> AppFixture {
        AppFixture {
            native: Some(Box::new(native)),
            ..self
        }
    }

    /// Sem resolvedor injetado: o `gate-delivery` e o `close` não têm de onde ler a ativação.
    pub fn without_native(self) -> AppFixture {
        AppFixture {
            native: None,
            ..self
        }
    }

    /// A raiz de projeto é a pasta dada, em vez da pasta temporária da fixture.
    pub fn with_project_root(self, root: &Path) -> AppFixture {
        AppFixture {
            root: Some(root.to_path_buf()),
            ..self
        }
    }

    pub fn with_probe(self, probe: FakeProbe) -> AppFixture {
        AppFixture { probe, ..self }
    }

    pub fn ext(&self) -> &ExtTree {
        &self.tree
    }

    /// Relatório do `load` em `Ok`; o JSON `{"error": ...}` em `Err`.
    pub fn load(&self, dry_run: bool) -> Result<Value, Value> {
        self.run(&Caller::cli(), &Action::Load { dry_run })
    }

    /// Grava no banco sem a guarda do `omhl append` (estado de arrange catalog-valid).
    pub fn forge(&self, author: Author, items: Vec<AppendItem>) {
        let deps = hexcore::Deps {
            clock: &self.raw.clock,
            ids: &self.raw.ids,
            catalog: ::omhl::graphs::catalog().expect("the embedded catalogs build"),
            native: &EmptyNative,
        };
        let mut hexcore =
            hexcore::Hexcore::open(&self.raw.config(), deps).expect("the database opens");
        hexcore.ensure_tenant(&acme()).expect("the tenant exists");
        hexcore
            .append(&AppendRequest {
                tenant: acme(),
                author,
                key: None,
                items,
            })
            .expect("the forged append is accepted");
    }

    pub fn project(&self) -> Result<Value, Value> {
        self.run(&Caller::cli(), &Action::Project)
    }

    /// `append` com o autor `cli`/`user`; `request` é o corpo do pedido (`items`, `key`, ...).
    pub fn append_as_user(&self, request: Value) -> Result<Value, Value> {
        self.run(&Caller::cli(), &Action::Append { request })
    }

    /// `append` da sessão principal sob o Claude Code (`agent: claude`, sem `OMHL_ROLE`).
    pub fn append_as_session(&self, request: Value) -> Result<Value, Value> {
        self.run(
            &Caller::cli_under_claude_code(),
            &Action::Append { request },
        )
    }

    /// Qualquer ação como a sessão principal sob o Claude Code.
    pub fn as_session(&self, action: &Action) -> Result<Value, Value> {
        self.run(&Caller::cli_under_claude_code(), action)
    }

    /// `append` com `OMHL_ROLE=<role>` sob o Claude Code, como um agente do plugin gravaria.
    pub fn append_as_role(&self, role: &str, request: Value) -> Result<Value, Value> {
        let caller = Caller::cli_with_role(true, Some(role)).expect("the role is known");
        self.run(&caller, &Action::Append { request })
    }

    /// `append` com o `--owner-override`, o único caminho fora do loader que aposenta um check.
    pub fn append_as_owner(&self, request: Value) -> Result<Value, Value> {
        let caller = Caller {
            owner_override: true,
            ..Caller::cli()
        };
        self.run(&caller, &Action::Append { request })
    }

    /// `append` com o autor do comando `guideline retire`, o único client que a guarda deixa retirar uma diretiva.
    pub fn append_as_guideline_retirer(&self, request: Value) -> Result<Value, Value> {
        self.run(
            &Caller::guideline_retirer("user"),
            &Action::Append { request },
        )
    }

    /// Escreve o arquivo `.omhl/guidelines/<slug>.toml` de uma diretiva `business`.
    pub fn write_guideline_file(&self, slug: &str) {
        let toml = format!("kind = \"business\"\ntext = \"Be brief ({slug})\"\n");
        self.tree.guideline(slug, &toml);
    }

    pub fn remove_guideline_file(&self, slug: &str) {
        let path = self
            .tree
            .root()
            .join(format!(".omhl/guidelines/{slug}.toml"));
        fs::remove_file(path).expect("the guideline file is removed");
    }

    /// Publica a árvore atual em `refs/remotes/origin/main`, o único lugar que o retire lê.
    pub fn publish_origin_main(&self) {
        publish_origin_main(self.tree.root());
    }

    /// Carrega uma diretiva por slug e apaga os arquivos, também do origin/main: os nodes seguem
    /// vigentes, órfãos.
    pub fn load_orphaned_guidelines(&self, slugs: &[&str]) {
        for slug in slugs {
            self.write_guideline_file(slug);
        }
        self.load(false).expect("the guidelines load");
        for slug in slugs {
            self.remove_guideline_file(slug);
        }
        self.publish_origin_main();
    }

    /// `append` de uma relation `supersedes` (`from` é a nova, `to` a antiga) com o autor `cli`/`user`.
    pub fn append_supersedes(&self, from: &str, to: &str) -> Result<Value, Value> {
        self.append_as_user(json!({
            "items": [{
                "body": {
                    "kind": "relation",
                    "relation_type": "supersedes",
                    "from": from,
                    "to": to,
                }
            }]
        }))
    }

    /// Provoca as seis recusas do comando `guideline retire`, nesta ordem: `guideline-not-found`,
    /// `guideline-retired`, `successor-not-current`, `successor-is-self`, `supersedes-cycle` e
    /// `retirement-reason-required`.
    /// Devolve o JSON de cada erro; os slugs levam `RETIRE_SLUG_MARK`.
    pub fn guideline_retire_refusals(&self) -> Vec<Value> {
        let [old, new, mid, live] = ["zq-old", "zq-new", "zq-mid", "zq-live"];
        for slug in [old, new, mid, live] {
            self.write_guideline_file(slug);
        }
        self.load(false).expect("the guidelines load");
        for slug in [old, new, mid] {
            self.remove_guideline_file(slug);
        }
        self.publish_origin_main();
        let id = |slug: &str| format!("guidelines.{slug}");
        let not_found = self.guideline_retire(&id("zq-ghost"), None);
        self.guideline_retire(&id(live), None)
            .expect("the first retire on the live guideline succeeds");
        let already_retired = self.guideline_retire(&id(live), None);
        let successor_missing = self.guideline_retire(&id(old), Some(&id("zq-ghost")));
        let successor_self = self.guideline_retire(&id(old), Some(&id(old)));
        self.append_supersedes(&id(old), &id(mid))
            .expect("old supersedes mid");
        self.append_supersedes(&id(mid), &id(new))
            .expect("mid supersedes new");
        let cycle = self.guideline_retire(&id(old), Some(&id(new)));
        let reason_missing = self.guideline_retire_with(&id(old), None, None);

        [
            not_found,
            already_retired,
            successor_missing,
            successor_self,
            cycle,
            reason_missing,
        ]
        .into_iter()
        .map(|result| result.expect_err("the retirement is refused"))
        .collect()
    }

    /// `omhl guideline retire <id> --reason <REASON> [--by <by>]` com o autor `cli`/`user`.
    pub fn guideline_retire(&self, id: &str, by: Option<&str>) -> Result<Value, Value> {
        self.guideline_retire_with(id, by, Some(super::guideline_retire::REASON))
    }

    /// O mesmo comando com o motivo escolhido pelo teste, ou sem ele.
    pub fn guideline_retire_with(
        &self,
        id: &str,
        by: Option<&str>,
        reason: Option<&str>,
    ) -> Result<Value, Value> {
        let action = Action::GuidelineRetire {
            id: id.to_owned(),
            by: by.map(str::to_owned),
            reason: reason.map(str::to_owned),
        };

        self.run(&Caller::cli(), &action)
    }

    /// A resposta de `render`: o texto do contexto da sessão e a contagem de omitidos.
    pub fn render(&self) -> Value {
        self.run(&Caller::cli(), &Action::Render)
            .unwrap_or_else(|error| panic!("render is accepted: {error}"))
    }

    /// O relatório do gate de PR do work item; um gate que reprova é um relatório, não um erro.
    pub fn gate_delivery(&self, work_item: &str) -> Value {
        let action = Action::GateDelivery {
            work_item: work_item.to_owned(),
            base: None,
        };

        self.run(&Caller::cli(), &action)
            .unwrap_or_else(|error| panic!("the gate is evaluated: {error}"))
    }

    /// Como `gate_delivery`, mas devolve a recusa em vez de falhar o teste.
    pub fn try_gate_delivery(&self, work_item: &str) -> Result<Value, Value> {
        let action = Action::GateDelivery {
            work_item: work_item.to_owned(),
            base: None,
        };

        self.run(&Caller::cli(), &action)
    }

    pub fn close(&self, work_item: &str) -> Result<Value, Value> {
        let action = Action::Close {
            work_item: work_item.to_owned(),
            note: None,
            base: None,
        };

        self.run(&Caller::cli(), &action)
    }

    /// O `close` com `--force --note`: a nota é o que o CLI passa ao engine.
    pub fn close_forced(&self, work_item: &str, note: &str) -> Result<Value, Value> {
        let action = Action::Close {
            work_item: work_item.to_owned(),
            note: Some(note.to_owned()),
            base: None,
        };

        self.run(&Caller::cli(), &action)
    }

    pub fn abandon(&self, work_item: &str, reason: &str, note: &str) -> Result<Value, Value> {
        let action = Action::Abandon {
            work_item: work_item.to_owned(),
            reason: reason.to_owned(),
            note: note.to_owned(),
            descendants: Vec::new(),
            by: None,
            question: None,
            answer: None,
        };

        self.run(&Caller::cli(), &action)
    }

    /// As relations do tipo, inclusive as de extremo aposentado, como pares `(from, to)`.
    pub fn relation_edges(&self, relation_type: &str) -> Vec<(String, String)> {
        let query = RelationQuery {
            relation_type: Some(rty(relation_type)),
            from: None,
            to: None,
            include_retired: true,
        };
        let relations = self
            .omhl()
            .relations(&acme(), &query)
            .unwrap_or_else(|error| panic!("relations are read: {error}"));

        relations
            .into_iter()
            .map(|relation| {
                (
                    relation.from.as_str().to_owned(),
                    relation.to.as_str().to_owned(),
                )
            })
            .collect()
    }

    /// O `Omhl` real sobre o mesmo banco, para ler o que a `App` não expõe (revisões, relations).
    pub fn omhl(&self) -> Omhl<'_> {
        Omhl::open(&self.raw.config(), self.deps())
            .unwrap_or_else(|error| panic!("omhl opens: {error}"))
    }

    pub fn verify(&self) -> Value {
        self.run(&Caller::cli(), &Action::Verify)
            .unwrap_or_else(|error| panic!("verify is accepted: {error}"))
    }

    /// Todos os nodes vigentes do tipo (todas as páginas), como um array JSON.
    pub fn list(&self, type_name: &str) -> Value {
        let mut items: Vec<Value> = Vec::new();
        let mut after_seq = None;

        loop {
            let action = Action::List {
                type_name: Some(type_name.to_owned()),
                id_prefix: None,
                limit: None,
                after_seq,
                where_eq: Vec::new(),
            };
            let page = self
                .run(&Caller::cli(), &action)
                .unwrap_or_else(|error| panic!("list is accepted: {error}"));
            let page_items = page["items"].as_array().expect("the page has items");
            items.extend(page_items.iter().cloned());
            after_seq = page["next_after_seq"].as_u64();
            if after_seq.is_none() {
                break;
            }
        }

        Value::Array(items)
    }

    /// O objeto `node` da resposta de `get`.
    pub fn get(&self, id: &str) -> Value {
        self.get_response(id)["node"].take()
    }

    /// A resposta inteira do `get`, com o que fica fora do node.
    pub fn get_response(&self, id: &str) -> Value {
        let action = Action::Get { id: id.to_owned() };

        self.run(&Caller::cli(), &action)
            .unwrap_or_else(|error| panic!("get is accepted: {error}"))
    }

    fn run(&self, caller: &Caller, action: &Action) -> Result<Value, Value> {
        self.app()
            .dispatch(caller, action)
            .map_err(|error| error.to_json())
    }

    fn deps(&self) -> OmhlDeps<'_> {
        OmhlDeps {
            clock: &self.raw.clock,
            ids: &self.raw.ids,
            probe: &self.probe,
            session: &crate::support::NO_SESSION,
        }
    }

    fn app(&self) -> App<'_> {
        let deps = self.deps();
        let opened: Result<App<'_>, AppError> =
            App::open(&self.raw.db_path(), &acme(), deps, &RetryPolicy::default());
        let app = opened.unwrap_or_else(|error| panic!("the app opens: {error}"));
        let app = match &self.native {
            Some(native) => app.with_native_resolver(native.as_ref()),
            None => app,
        };

        if self.with_root {
            app.with_project_root(
                self.root
                    .clone()
                    .unwrap_or_else(|| self.tree.root().to_path_buf()),
            )
        } else {
            app
        }
    }
}

impl Default for AppFixture {
    fn default() -> AppFixture {
        AppFixture::new()
    }
}
