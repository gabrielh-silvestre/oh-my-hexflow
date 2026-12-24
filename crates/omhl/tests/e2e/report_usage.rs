use std::fs;
use std::path::{Path, PathBuf};

use nix::sys::stat::Mode;
use nix::unistd::mkfifo;
use serde_json::{Value, json};

use crate::support::child::{Output, omhl};
use crate::support::omhl::work_item_data;
use crate::support::project::Project;

const SESSION: &str = "0b6f3c1e-5a2d-4f7b-9c11-8d2e4a6b7c90";
const OFF: &str = "version = 1\n\n[telemetry]\nenabled = false\n";

/// The real CLI as an agent of one Claude Code session.
fn run(project: &Project, args: &[&str], stdin: &str) -> Output {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");

    omhl(args)
        .cwd(project.dir())
        .xdg(project.xdg())
        .env("CLAUDECODE", "1")
        .env("CLAUDE_CODE_SESSION_ID", SESSION)
        .env("CLAUDE_PLUGIN_ROOT", fixtures)
        .stdin(stdin)
        .run()
}

fn report(project: &Project) -> Value {
    let output = run(project, &["--format", "json", "report", "usage"], "");

    assert_eq!(output.code, Some(0), "{}", output.stderr);
    serde_json::from_str(&output.stdout).expect("the output is JSON")
}

fn telemetry_file(project: &Project) -> PathBuf {
    project.xdg().join("omhl").join("telemetry.jsonl")
}

fn append_of(data: &Value) -> String {
    json!({ "items": [{ "body": { "id": "work-items.w1", "kind": "node", "type": "work-item", "data": data } }] })
        .to_string()
}

fn runs_of(report: &Value, command: &str) -> Option<u64> {
    report["commands"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|entry| entry["command"] == command)
        .and_then(|entry| entry["runs"].as_u64())
}

#[test]
fn it_should_report_a_journey_of_commands_and_stop_counting_once_switched_off() {
    let project = Project::with_git("acme");

    let listed = run(&project, &["list"], "");
    let refused = run(&project, &["append"], &append_of(&json!({})));
    let solved = run(&project, &["append"], &append_of(&work_item_data("Login")));
    let denied = run(
        &project,
        &["hook", "agent-role"],
        &json!({
            "session_id": SESSION,
            "hook_event_name": "PreToolUse",
            "cwd": project.dir(),
            "tool_name": "Bash",
            "agent_type": "oh-my-hexflow:analyst",
            "tool_input": { "command": "unset OMHL_ROLE; omhl list" },
        })
        .to_string(),
    );
    let first = report(&project);

    assert_eq!(listed.code, Some(0), "{}", listed.stderr);
    assert_eq!(refused.code, Some(1), "{}", refused.stderr);
    assert_eq!(solved.code, Some(0), "{}", solved.stderr);
    assert!(
        denied.stdout.contains("deny"),
        "{}{}",
        denied.stdout,
        denied.stderr
    );
    assert_eq!(first["runs"], 4);
    assert_eq!(runs_of(&first, "append"), Some(2));
    assert_eq!(runs_of(&first, "hook agent-role"), Some(1));
    let followed = &first["refusals"][0];
    assert_eq!(
        first["refusals"].as_array().map(Vec::len),
        Some(1),
        "{first:#}"
    );
    assert_eq!(
        (
            &followed["command"],
            &followed["count"],
            &followed["later_success"],
            &followed["average_attempts"]
        ),
        (&json!("append"), &json!(1), &json!(1), &json!(1.0))
    );
    let counted = &first["counted_refusals"];
    assert_eq!(
        (
            &counted[0]["code"],
            &counted[0]["command"],
            &counted[0]["source"],
            &counted[0]["count"]
        ),
        (
            &json!("role-assignment"),
            &json!("hook agent-role"),
            &json!("hook"),
            &json!(1)
        ),
        "{counted:#}"
    );

    project.write_workflow(OFF);
    let unrecorded = run(&project, &["list"], "");
    let second = report(&project);

    assert_eq!(unrecorded.code, Some(0), "{}", unrecorded.stderr);
    assert_eq!(second["runs"], 5, "only the first report was added");
    assert_eq!(runs_of(&second, "report usage"), Some(1));
    assert_eq!(runs_of(&second, "list"), Some(1));
    assert_eq!(second["refusals"], first["refusals"]);
}

#[test]
fn it_should_refuse_a_folder_and_a_fifo_at_the_path_of_the_file() {
    let folder = Project::new("acme");
    let fifo = Project::new("acme");
    fs::create_dir_all(telemetry_file(&folder)).expect("a folder takes the path");
    fs::create_dir_all(
        telemetry_file(&fifo)
            .parent()
            .expect("the file has a folder"),
    )
    .expect("the folder exists");
    mkfifo(&telemetry_file(&fifo), Mode::S_IRUSR | Mode::S_IWUSR).expect("the fifo is made");

    for project in [&folder, &fifo] {
        let output = omhl(&["report", "usage"])
            .cwd(project.dir())
            .xdg(project.xdg())
            .run();

        assert_eq!(output.code, Some(1), "{}", output.stderr);
        assert!(output.stderr.contains("STORE_ERROR"), "{}", output.stderr);
    }
}
