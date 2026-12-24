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
const REQUEST: &str = r#"{"items":[{"body":{"kind":"node","id":"decisions.x","type":"decision","data":{"text":"Use WAL","evidence":[{"source":"a.rs:1","summary":"s"}],"discarded":{"option":"Rollback journal","reason":"Readers wait"}}}}]}"#;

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

fn assert_not_approved(project: &Project, commands: &[&str]) {
    for command in commands {
        let decision = hook(project, command);

        assert_eq!(decision.get("permissionDecision"), None, "{command}");
    }
}

#[test]
fn it_should_not_approve_a_line_with_an_expansion_that_can_run_a_command() {
    let project = Project::new("acme");

    assert_not_approved(
        &project,
        &[
            "omhl get a.b; head ${x:-<(touch m)}",
            "omhl get a.b ${x:->(rm m)}",
            "omhl list; head < ${x:-<(touch m)}",
            "omhl list; head ${x:='y[$(touch m)]'} $((x))",
            "omhl list; grep a <<EOF\n${x:='y[$v]'}\nEOF",
        ],
    );
}

#[test]
fn it_should_not_approve_a_line_that_may_run_another_program_as_omhl() {
    let project = Project::new("acme");

    assert_not_approved(
        &project,
        &[
            "cd /tmp/x && ./omhl get a.b",
            "PATH=/tmp/x omhl list",
            "LD_PRELOAD=/tmp/x.so omhl list",
            "env PATH=/tmp/x omhl list",
        ],
    );
}

#[test]
fn it_should_not_approve_commands_hidden_by_a_continued_line_in_an_unquoted_heredoc() {
    let project = Project::new("acme");

    let decision = hook(
        &project,
        "omhl list; cat <<EOF\na\\\nEOF\nEOF\nomhl list; grep <<X\n",
    );
    let joined = hook(
        &project,
        "omhl list; grep a <<EOF\nEO\\\nF\ntouch m\n: <<EOF\nEOF\n",
    );

    assert_ne!(decision["permissionDecision"], json!("allow"));
    assert_eq!(joined.get("permissionDecision"), None);
}

#[test]
fn it_should_check_the_matrix_of_a_call_inside_a_process_substitution_in_an_expansion() {
    let project = Project::new("acme");

    let decision = hook(&project, "omhl list ${x:-<(omhl close work-items.x)}");

    assert_eq!(decision["permissionDecision"], json!("deny"));
}

fn main_hook(project: &Project, command: &str) {
    let plugin = critic_plugin();
    omhl(&["hook", "agent-role"])
        .env("CLAUDE_PLUGIN_ROOT", plugin.path())
        .xdg(project.xdg())
        .stdin(bash_call(command, None))
        .run();
}

#[test]
fn it_should_record_the_request_a_role_was_refused_when_the_main_session_sends_it() {
    let project = Project::new("acme");
    let refused = heredoc_append().replace(r#""type":"decision""#, r#""type":"gap""#);
    let attempt = shell(&project, &rewritten(&hook(&project, &refused)));
    assert_ne!(attempt.code, Some(0), "the role may not record a gap");

    let output = shell(&project, &refused);

    assert!(!output.stderr.contains("role-lost"), "{}", output.stderr);
}

#[test]
fn it_should_record_a_main_session_append_of_the_request_a_role_command_never_ran() {
    let project = Project::new("acme");
    hook(&project, &heredoc_append());
    main_hook(&project, &heredoc_append());

    let output = shell(&project, &heredoc_append());

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(recorded(&project)["author"]["agent"], json!("claude"));
}

#[test]
fn it_should_refuse_a_lost_role_after_the_main_session_used_its_own_call() {
    let project = Project::new("acme");
    let other = heredoc_append().replace("decisions.x", "decisions.y");
    hook(&project, &heredoc_append());
    main_hook(&project, &other);
    shell(&project, &other);

    let output = shell(&project, &heredoc_append());

    assert!(output.stderr.contains("role-lost"), "{}", output.stderr);
}
