use std::fs;
use std::path::Path;

use crate::support;
use serde_json::{Value, json};
use support::child::{Output, omhl};
use support::hook::{bash_call, decision_of, json_line};
use support::project::Project;
use tempfile::TempDir;

const CRITIC: &str = "oh-my-hexflow:critic";
const SESSION: &str = "s1";
const REQUEST: &str = r#"{"items":[{"body":{"kind":"node","id":"decisions.x","type":"decision","data":{"text":"Use WAL","evidence":[{"source":"a.rs:1","summary":"s"}]}}}]}"#;

fn critic_plugin() -> TempDir {
    let root = TempDir::new().expect("plugin root is created");
    let agents = root.path().join("agents");
    fs::create_dir_all(&agents).expect("agents dir is created");
    fs::write(
        agents.join("critic.md"),
        "---\nname: critic\nomhl-allow:\n  commands: [append, list, get]\n  append:\n    nodes: [decision]\n    relations: []\n    retire: []\n---\n",
    )
    .expect("agent file is written");

    root
}

fn heredoc_append() -> String {
    format!("omhl append <<'EOF'\n{REQUEST}\nEOF")
}

/// Roda o hook para o papel e devolve o `hookSpecificOutput`.
fn hook(project: &Project, command: &str) -> Value {
    let plugin = critic_plugin();
    let output = omhl(&["hook", "agent-role"])
        .env("CLAUDE_PLUGIN_ROOT", plugin.path())
        .xdg(project.xdg())
        .stdin(bash_call(command, Some(CRITIC)))
        .run();

    decision_of(&output)
}

fn rewritten(decision: &Value) -> String {
    decision["updatedInput"]["command"]
        .as_str()
        .expect("the hook rewrites the command")
        .to_owned()
}

/// Roda a linha num shell, como o Claude Code, com o `omhl` do cargo no `PATH`.
fn shell(project: &Project, command: &str) -> Output {
    let bin = Path::new(env!("CARGO_BIN_EXE_omhl"))
        .parent()
        .expect("the binary has a folder");

    omhl(&["-c", command])
        .program(Path::new("/bin/sh"))
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("CLAUDECODE", "1")
        .env("CLAUDE_CODE_SESSION_ID", SESSION)
        .xdg(project.xdg())
        .cwd(project.dir())
        .run()
}

fn recorded(project: &Project) -> Value {
    let output = omhl(&["--format", "json", "get", "decisions.x"])
        .xdg(project.xdg())
        .cwd(project.dir())
        .run();

    json_line(&output.stdout)["node"].clone()
}

fn assert_role_lost(project: &Project, output: &Output) {
    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert!(output.stderr.contains("role-lost"), "{}", output.stderr);
    assert_eq!(recorded(project), Value::Null);
}

#[test]
fn it_should_record_the_role_as_author_when_the_append_follows_a_cd() {
    let project = Project::new("acme");
    let command = format!("cd . && {}", heredoc_append());

    let output = shell(&project, &rewritten(&hook(&project, &command)));

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(recorded(&project)["author"]["agent"], json!("omhl:critic"));
}

#[test]
fn it_should_print_a_node_piped_to_head_from_a_role() {
    let project = Project::new("acme");

    let decision = hook(&project, "omhl get decisions.x | head -5");
    let output = shell(&project, &rewritten(&decision));

    assert_eq!(decision["permissionDecision"], json!("allow"));
    assert!(output.stdout.contains("not found"), "{}", output.stdout);
}

#[test]
fn it_should_approve_a_line_of_role_calls_and_readers() {
    let project = Project::new("acme");

    let decision = hook(
        &project,
        "cd /tmp && omhl get a | grep x | wc -l\nomhl list 2>/dev/null | tail -3 2>&1",
    );

    assert_eq!(decision["permissionDecision"], json!("allow"));
}

#[test]
fn it_should_leave_the_permission_to_claude_code_when_the_line_does_more_than_read() {
    let project = Project::new("acme");

    for command in [
        "omhl list && rm -rf x",
        "omhl list > out.txt",
        "omhl list; grep x $(rm y)",
        "PATH=. head x; omhl list",
        "bash -c 'omhl list'",
    ] {
        let decision = hook(&project, command);

        assert_eq!(decision.get("permissionDecision"), None, "{command}");
        assert_eq!(
            rewritten(&decision),
            format!("export OMHL_ROLE=omhl:critic; {command}")
        );
    }
}

#[test]
fn it_should_refuse_a_chained_call_outside_the_role_matrix() {
    let project = Project::new("acme");

    let decision = hook(&project, "cd /tmp && omhl close work-items.x");

    assert_eq!(decision["permissionDecision"], json!("deny"));
    assert!(
        decision["permissionDecisionReason"]
            .as_str()
            .is_some_and(|reason| reason.starts_with("command-outside-matrix")),
        "{decision}"
    );
}

#[test]
fn it_should_refuse_a_role_append_when_another_hook_rewrote_the_line() {
    let project = Project::new("acme");
    let command = heredoc_append();
    hook(&project, &command);

    let output = shell(&project, &format!("true && {command}"));

    assert_role_lost(&project, &output);
}

#[test]
fn it_should_refuse_a_role_append_from_a_file_when_the_role_is_lost() {
    let project = Project::new("acme");
    fs::write(project.dir().join("request.json"), REQUEST).expect("the request is written");
    let command = "cd . && omhl append < request.json";
    hook(&project, command);

    let output = shell(&project, command);

    assert_role_lost(&project, &output);
}

#[test]
fn it_should_record_a_main_session_append_while_a_role_record_is_pending() {
    let project = Project::new("acme");
    hook(
        &project,
        &heredoc_append().replace("Use WAL", "Use rollback"),
    );

    let output = shell(&project, &heredoc_append());

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(recorded(&project)["author"]["agent"], json!("claude"));
}

#[test]
fn it_should_forget_the_role_record_once_the_role_append_records() {
    let project = Project::new("acme");
    let command = heredoc_append().replace("decisions.x", "decisions.y");
    shell(&project, &rewritten(&hook(&project, &command)));

    let output = shell(&project, &command.replace("decisions.y", "decisions.x"));

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    let again = shell(&project, &command);
    assert!(!again.stderr.contains("role-lost"), "{}", again.stderr);
}

#[test]
fn it_should_keep_the_rare_ways_of_changing_the_role_unchecked() {
    let project = Project::new("acme");

    let decision = hook(&project, "read OMHL_ROLE; omhl list");

    assert_ne!(decision["permissionDecision"], json!("deny"));
}

#[test]
fn it_should_give_the_role_to_lines_that_were_refused_for_their_form() {
    let project = Project::new("acme");
    let too_long = format!("omhl list {}", "x".repeat(256 * 1024));

    for command in [
        "omhl list && echo ok",
        "\nomhl list",
        "# list\nomhl list",
        "if true; then omhl list; fi",
        "env -S 'omhl list'",
        "bash -c 'omhl list'",
        "omhl list 'unclosed",
        "omhl list <<EOF",
        too_long.as_str(),
    ] {
        let decision = hook(&project, command);

        assert_ne!(decision["permissionDecision"], json!("deny"), "{command}");
        assert_eq!(
            rewritten(&decision),
            format!("export OMHL_ROLE=omhl:critic; {command}")
        );
    }
}
