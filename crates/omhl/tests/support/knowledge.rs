//! Pedidos de `fact`, `decision` e `decision-review` pela CLI real, para quem prova o que é gravado
//! e o que é recusado.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use ::omhl::project::Env;
use serde_json::{Value, json};

use super::inproc::{base_env, run_cli_with_env};
use super::omhl::{discarded_option, work_item_data};
use super::project::Project;

pub const WORK_ITEM: &str = "work-items.ledger";
pub const SOURCE_FILE: &str = "src/ledger.rs";
pub const SOURCE_TEXT: &str =
    "fn total() -> u32 {\n    let limit = 10;\n    limit + 1\n}\n// end\n";

/// Fontes que citam o arquivo de `ledger_project` com lista de linhas ou pontuação no fim.
pub const LIST_AND_PUNCTUATION_FORMS: [&str; 9] = [
    "src/ledger.rs:2,4",
    "src/ledger.rs:1-2,4-5",
    "src/ledger.rs:2,3-4",
    "src/ledger.rs:2,",
    "src/ledger.rs:1-3;",
    "src/ledger.rs,",
    "src/ledger.rs;",
    "src/ledger.rs:2,4;",
    "src/ledger.rs:2, the limit",
];

/// O desfecho de um pedido como `(código, ponteiro, texto)`, para tabelas de casos que mostram
/// todos os desvios de uma vez.
pub fn attempt(project: &Project, items: &[Value]) -> (String, String, String) {
    let (code, stdout, _) = run(
        project.dir(),
        project.xdg(),
        Who::Claude,
        &["--format", "json", "append"],
        &request(items),
    );
    if code == ExitCode::SUCCESS {
        return ("recorded".to_owned(), String::new(), stdout);
    }
    let refused = refuse(project, Who::Claude, items);

    (refused.code, refused.path, refused.text)
}

/// Quem roda o comando: a pessoa no terminal, a sessão do Claude Code ou um papel.
#[derive(Clone, Copy, Debug)]
pub enum Who {
    User,
    Claude,
    Role(&'static str),
}

/// Recusa vista nas duas saídas do mesmo pedido.
#[derive(Debug)]
pub struct Refused {
    pub code: String,
    pub path: String,
    pub message: String,
    pub text: String,
}

pub fn run(
    project_dir: &Path,
    xdg: &Path,
    who: Who,
    args: &[&str],
    stdin: &str,
) -> (ExitCode, String, String) {
    let base = base_env(xdg, !matches!(who, Who::User));
    let env = Env {
        role: match who {
            Who::Role(role) => Some(role.to_owned()),
            _ => None,
        },
        ..base
    };

    run_cli_with_env(project_dir, &env, args, stdin)
}

/// Projeto sem git, com o arquivo citado e o work item aberto.
pub fn ledger_project() -> Project {
    let project = Project::new("acme");
    write_source(project.dir(), SOURCE_FILE, SOURCE_TEXT);
    accept(
        &project,
        Who::Claude,
        &[node(WORK_ITEM, "work-item", work_item_data("Ledger"))],
    );

    project
}

pub fn write_source(dir: &Path, relative: &str, content: impl AsRef<[u8]>) {
    let path = dir.join(relative);
    fs::create_dir_all(path.parent().expect("the file has a folder"))
        .expect("the folder is created");
    fs::write(path, content).expect("the file is written");
}

pub fn node(id: &str, type_name: &str, data: Value) -> Value {
    let mut item = json!({ "body": { "kind": "node", "id": id, "type": type_name } });
    item["body"]["data"] = data;

    item
}

pub fn revision(id: &str, type_name: &str, data: Value, base: &str) -> Value {
    let mut item = node(id, type_name, data);
    item["base"] = json!(base);

    item
}

pub fn retirement(id: &str, base: &str) -> Value {
    json!({
        "body": { "kind": "retirement", "lineage": { "kind": "node", "id": id } },
        "base": base,
    })
}

pub fn fact(basis: &str, source: &str, excerpt: Option<&str>) -> Value {
    let mut data = json!({
        "text": "the limit is ten",
        "basis": basis,
        "source": source,
        "work_item": WORK_ITEM,
    });
    if let Some(excerpt) = excerpt {
        data["excerpt"] = json!(excerpt);
    }

    data
}

/// Fact de código válido sobre o arquivo de `ledger_project`.
pub fn limit_fact() -> Value {
    fact("code", &format!("{SOURCE_FILE}:2"), Some("let limit = 10;"))
}

pub fn decision(sources: &[&str]) -> Value {
    let mut data = legacy_decision(sources);
    data["discarded"] = discarded_option();

    data
}

/// Decisão como as gravadas antes de `discarded` existir.
pub fn legacy_decision(sources: &[&str]) -> Value {
    let evidence: Vec<Value> = sources
        .iter()
        .map(|source| json!({ "source": source, "summary": "it says so" }))
        .collect();

    json!({ "text": "Keep the limit at ten", "evidence": evidence, "work_item": WORK_ITEM })
}

pub fn review(decision: &str, verdict: &str, failed: &[&str]) -> Value {
    json!({
        "decision": decision,
        "verdict": verdict,
        "failed": failed,
        "reason": "read the sources again",
    })
}

fn request(items: &[Value]) -> String {
    json!({ "items": items }).to_string()
}

/// Grava o pedido e devolve a saída JSON; o teste não segue se ele for recusado.
pub fn accept_in(project_dir: &Path, xdg: &Path, who: Who, items: &[Value]) -> Value {
    let (code, stdout, stderr) = run(
        project_dir,
        xdg,
        who,
        &["--format", "json", "append"],
        &request(items),
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    serde_json::from_str(stdout.trim_end()).expect("the output is JSON")
}

pub fn accept(project: &Project, who: Who, items: &[Value]) -> Value {
    accept_in(project.dir(), project.xdg(), who, items)
}

/// O mesmo pedido em JSON e em texto, recusado nas duas e sem gravar record algum.
pub fn refuse_in(project_dir: &Path, xdg: &Path, who: Who, items: &[Value]) -> Refused {
    let before = record_count(project_dir, xdg);
    let (code, stdout, stderr) = run(
        project_dir,
        xdg,
        who,
        &["--format", "json", "append"],
        &request(items),
    );
    assert_eq!((code, stdout.as_str()), (ExitCode::FAILURE, ""), "{stderr}");
    let (code, stdout, text) = run(project_dir, xdg, who, &["append"], &request(items));
    assert_eq!((code, stdout.as_str()), (ExitCode::FAILURE, ""), "{text}");
    assert_eq!(record_count(project_dir, xdg), before, "{text}");

    let error: Value = serde_json::from_str(stderr.trim_end()).expect("the refusal is JSON");
    let detail = &error["error"]["details"][0];
    let field = |name: &str| detail[name].as_str().unwrap_or_default().to_owned();

    Refused {
        code: field("code"),
        path: field("path"),
        message: field("message"),
        text,
    }
}

pub fn refuse(project: &Project, who: Who, items: &[Value]) -> Refused {
    refuse_in(project.dir(), project.xdg(), who, items)
}

/// Recusa com o código e o ponteiro esperados, no JSON e no texto.
pub fn assert_refused(refused: &Refused, code: &str, path: &str) {
    assert_eq!(
        (refused.code.as_str(), refused.path.as_str()),
        (code, path),
        "{refused:?}"
    );
    assert!(refused.text.contains(code), "{}", refused.text);
}

fn record_count(project_dir: &Path, xdg: &Path) -> u64 {
    let (_, stdout, stderr) = run(
        project_dir,
        xdg,
        Who::User,
        &["--format", "json", "verify"],
        "",
    );
    let report: Value = serde_json::from_str(stdout.trim_end()).expect(&stderr);

    report["total_records"]
        .as_u64()
        .expect("the count is a number")
}

/// Saída do `get`; `format` vazio é a saída padrão.
pub fn get_in(project_dir: &Path, xdg: &Path, id: &str, format: &[&str]) -> String {
    let args: Vec<&str> = format.iter().copied().chain(["get", id]).collect();
    let (code, stdout, stderr) = run(project_dir, xdg, Who::User, &args, "");
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    stdout
}

pub fn stored_in(project_dir: &Path, xdg: &Path, id: &str) -> Value {
    let output = get_in(project_dir, xdg, id, &["--format", "json"]);
    let value: Value = serde_json::from_str(output.trim_end()).expect("the output is JSON");

    value["node"].clone()
}

pub fn stored(project: &Project, id: &str) -> Value {
    stored_in(project.dir(), project.xdg(), id)
}

pub fn record_id(project: &Project, id: &str) -> String {
    stored(project, id)["record_id"]
        .as_str()
        .expect("the node exists")
        .to_owned()
}

pub fn text_of(project: &Project, id: &str) -> String {
    get_in(project.dir(), project.xdg(), id, &[])
}
