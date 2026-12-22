use crate::support;

use std::path::Path;

use serde_json::{Value, json};
use support::child::{Cmd, omhl, omhl_json};
use support::git::commit_marker;
use support::omhl::typed_work_item_data;
use support::project::Project;

const W1: &str = "work-items.w1";
const RUN_TESTS: &str = "checks.run-tests";
const USE_WAL: &str = "guidelines.use-wal";
const USE_WAL_LINE: &str = "- guidelines.use-wal · architecture";

// Apoio ao aceite pelo binário

/// Um `omhl` rodando em `dir`, com o banco em `xdg`.
fn at(dir: &Path, xdg: &Path, args: &[&str]) -> Cmd {
    omhl_json(args).cwd(dir).xdg(xdg)
}

fn json_line(text: &str) -> Value {
    serde_json::from_str(text.trim_end()).expect("the line is JSON")
}

fn node_request(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "items": [{ "body": { "kind": "node", "id": id, "type": type_name, "data": data } }] })
}

/// Grava um node pela CLI, em `dir` com o banco em `xdg`.
fn append_node(dir: &Path, xdg: &Path, id: &str, type_name: &str, data: &Value) {
    let appended = at(dir, xdg, &["append"])
        .stdin(node_request(id, type_name, data).to_string())
        .run();

    assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
}

fn guideline_data() -> Value {
    json!({
        "text": "Use WAL",
        "kind": "architecture",
        "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
    })
}

fn append_guideline(dir: &Path, xdg: &Path, id: &str) {
    append_node(dir, xdg, id, "guideline", &guideline_data());
}

/// O `additionalContext` que o hook `SessionStart` injeta para o projeto em `dir`.
fn hook_context(dir: &Path, xdg: &Path) -> String {
    let stdin = json!({ "hook_event_name": "SessionStart", "session_id": "s1", "cwd": dir, "source": "startup" });
    let output = omhl(&["hook", "session-start"])
        .cwd(dir)
        .xdg(xdg)
        .stdin(stdin.to_string())
        .run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    json_line(&output.stdout)["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string")
        .to_owned()
}

// Resultado da CLI

// Sessão completa e isolamento

#[test]
fn it_should_run_a_full_session_across_hook_and_cli() {
    let project = Project::new("acme");
    project.enable_natives(&[RUN_TESTS]);
    commit_marker(project.dir());
    let (dir, xdg) = (project.dir(), project.xdg());

    let before = hook_context(dir, xdg);
    append_guideline(dir, xdg, USE_WAL);
    let after = hook_context(dir, xdg);
    append_node(dir, xdg, W1, "work-item", &typed_work_item_data("t"));
    let closed = at(
        dir,
        xdg,
        &[
            "close",
            W1,
            "--force",
            "--note",
            "owner approved the override",
        ],
    )
    .run();
    let verified = at(dir, xdg, &["verify"]).run();
    let fetched = at(dir, xdg, &["get", W1]).run();

    assert!(!before.contains(USE_WAL), "the guideline is not there yet");
    assert!(after.contains(USE_WAL_LINE), "{after}");
    assert_eq!(closed.code, Some(0), "stderr: {}", closed.stderr);
    assert_eq!(json_line(&verified.stdout)["ok"], json!(true));
    assert_eq!(
        json_line(&fetched.stdout)["node"]["data"]["status"],
        json!("closed")
    );
}

#[test]
fn it_should_isolate_two_tenants_sharing_one_database() {
    let acme_project = Project::new("acme");
    let beta_project = Project::new("beta");
    let xdg = acme_project.xdg();
    append_guideline(acme_project.dir(), xdg, USE_WAL);

    let acme_context = hook_context(acme_project.dir(), xdg);
    let beta_context = hook_context(beta_project.dir(), xdg);
    let acme_verify = at(acme_project.dir(), xdg, &["verify"]).run();
    let beta_verify = at(beta_project.dir(), xdg, &["verify"]).run();

    assert!(
        acme_context.contains(USE_WAL_LINE),
        "acme sees its guideline"
    );
    assert!(!beta_context.contains(USE_WAL), "beta does not see it");
    assert_eq!(json_line(&acme_verify.stdout)["ok"], json!(true));
    assert_eq!(json_line(&beta_verify.stdout)["ok"], json!(true));
}
