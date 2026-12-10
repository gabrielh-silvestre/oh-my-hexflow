use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::agent_author;
use support::forge::forge;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::merge_app::{W1, chore_work_item_data, commit_workflow};
use support::omhl::{decision_data, node_item};
use support::project::Project;

#[test]
fn it_should_exit_one_with_close_refused_on_stderr_and_empty_stdout() {
    let project = Project::with_git("acme");
    commit_workflow(
        &project,
        "version = 1\n\n[native]\nchecks = []\n\n[prefix.chore]\nrequire = [\"agent-premise\"]\n",
    );
    forge(
        &project,
        agent_author(),
        vec![node_item(W1, "work-item", chore_work_item_data("Payroll"))],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "close", W1],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "close-refused",
                "message": "a refuse question failed, and --force does not override it: fix its cause before the merge, use --abandon for work that will not be delivered, or --failed-delivery --note when the evaluated commit is already on the integration branch",
                "details": [{
                    "path": "/questions/0",
                    "code": "refuse",
                    "message": "the gate question did not pass",
                    "context": { "label": "requires:agent-premise" },
                    "next_step": "record the agent premise of the technical choice",
                }],
            }
        })
    );
}

#[test]
fn it_should_exit_one_with_close_warnings_on_stderr_and_empty_stdout() {
    let project = Project::with_git("acme");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(W1, "work-item", chore_work_item_data("Payroll")),
            node_item(
                "decisions.d1",
                "decision",
                decision_data("Use SQLite", Some(W1)),
            ),
        ],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "close", W1],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "close-warnings",
                "message": "only warn questions failed: --force --note closes the work item, with the owner's authorization",
                "details": [{
                    "path": "/questions/0",
                    "code": "warn",
                    "message": "the gate question did not pass",
                    "context": { "label": "decisions-anchored" },
                    "next_step": "if a confirmed guideline or premise genuinely supports the decision, record a rests-on to it; otherwise leave this warning open and report it to the owner",
                }],
            }
        })
    );
}

#[test]
fn it_should_exit_zero_on_an_intact_chain_in_agent_verify() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "agent", "verify"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(stdout, "✔ verify · chain ok · 0 records\n");
}

#[test]
fn it_should_exit_zero_on_an_intact_chain_in_human_verify() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "human", "verify"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(stdout, "✔ verify · chain ok · 0 records\n");
}
