use hexcore::{AppendItem, AppendRequest, ItemBody, Lineage, NodeView, SemanticId};
use serde_json::{Value, json};

use super::action::Caller;
use super::engine::{Engine, parse_at, require_project_root};
use super::error::AppError;
use crate::error::{OmhlError, RuleCode};
use crate::extensions::collect::extension_file_exists;
use crate::extensions::model::ExtensionKind;
use crate::guideline_axes::{FORCE_RETIRED, force_of};
use crate::ports::git::GitProbe;
use crate::project::layout::OMHL_DIR;

const ORIGIN_MAIN: &str = "refs/remotes/origin/main";

impl Engine<'_> {
    /// É o `loader` quem grava, porque a guarda só deixa ele retirar um check com `run`.
    pub(super) fn check_retire(
        &mut self,
        check: &str,
        owner_override: bool,
    ) -> Result<Value, AppError> {
        let root = require_project_root(self.project_root.as_deref())?.to_path_buf();
        let id = parse_at(SemanticId::parse, check, "/check")?;
        let node = self
            .current_check(&id)?
            .ok_or_else(|| OmhlError::rule(RuleCode::CheckNotFound, "/check"))?;
        if extension_file_exists(ExtensionKind::Check, &root, id.as_str())
            || file_on_origin_main(ExtensionKind::Check, &root, &id, "/check")?
        {
            return Err(AppError::check_not_orphaned("/check"));
        }
        if !owner_override {
            return Err(AppError::check_retire_refused("/check"));
        }
        let item = AppendItem {
            body: ItemBody::Retirement {
                lineage: Lineage::Node(id.clone()),
            },
            base: Some(node.record_id),
            snapshot: None,
            external_id: None,
        };
        let request = AppendRequest {
            tenant: self.tenant.clone(),
            author: Caller::loader().author(),
            key: None,
            items: vec![item],
        };
        // Lido antes de gravar: um erro de leitura não pode sair depois da retirada feita.
        let warnings = self.uncovered_guidelines(&id)?;
        self.omhl.append(&request)?;

        let mut value = json!({ "retired": id });
        if !warnings.is_empty() {
            value["warnings"] = json!(warnings);
        }

        Ok(value)
    }

    pub(super) fn current_check(&mut self, id: &SemanticId) -> Result<Option<NodeView>, AppError> {
        Ok(self.omhl.get(&self.tenant, id)?.filter(|node| {
            node.type_name.as_str() == ExtensionKind::Check.type_name()
                && id.as_str().starts_with(ExtensionKind::Check.id_prefix())
        }))
    }

    fn uncovered_guidelines(&mut self, check: &SemanticId) -> Result<Vec<Value>, AppError> {
        let mut warnings = Vec::new();
        for relation in self.current_supersedes(Some(check), None)? {
            let retired = self
                .omhl
                .get(&self.tenant, &relation.to)?
                .is_some_and(|node| force_of(&node.data) == FORCE_RETIRED);
            if retired {
                warnings.push(json!({
                    "code": "retired-check-was-destination",
                    "guideline": relation.to,
                    "message": "the check took the place of this guideline and nothing covers the rule now",
                }));
            }
        }

        Ok(warnings)
    }
}

/// Lê o ref local sem fetch; qualquer falha de leitura recusa, nunca vira arquivo ausente.
pub(super) fn file_on_origin_main(
    kind: ExtensionKind,
    root: &std::path::Path,
    id: &SemanticId,
    pointer: &str,
) -> Result<bool, AppError> {
    let slug = id
        .as_str()
        .strip_prefix(kind.id_prefix())
        .unwrap_or(id.as_str());
    let git = GitProbe::new(root);
    let unreadable =
        |error: crate::probe::ProbeError| AppError::origin_main_unreadable(pointer, &error.message);
    // O ls-tree lê a partir do topo do repositório: sem o prefixo, um marcador em subpasta acharia ausência.
    let prefix = git.show_prefix().map_err(unreadable)?;
    let path = format!("{prefix}{OMHL_DIR}/{}/{slug}.toml", kind.dir());

    git.read_blob(ORIGIN_MAIN, &path)
        .map(|blob| blob.is_some())
        .map_err(unreadable)
}
