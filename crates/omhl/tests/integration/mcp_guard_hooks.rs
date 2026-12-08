use crate::support;

use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use omhl::app::{ProviderAccess, WriteToolEvent, write_tool_warning};
use omhl::runner::{RunError, RunReport};
use omhl::workflow::config::parse_workflow;
use serde_json::json;
use support::git::git_ok;
use support::hook::{json_line, pre_tool_use};
use support::inproc::run_cli_at;
use support::project::{Project, database_exists};
use support::runner::FakeRunner;
use tempfile::TempDir;

const PROVIDER_ON: &str = "version = 1\n\n[provider]\nname = \"github\"\n";
const PROVIDER_OFF: &str = "version = 1\n";
const BROKEN_WORKFLOW: &str = "version = 1\ncolour = true\n";
const INVALID_WORKFLOW_NEXT_STEP: &str =
    "fix the workflow file named in the message; `omhl load --dry-run` details the problem";
const FALLBACK_WARNING: &str = "protected-branch-push: the default branch could not be read, so this warning covers only main; main receives the delivery through a pull request; this write does not go through the git hooks, and only the branch protection configured on GitHub blocks it";

#[test]
fn it_should_exit_one_with_invalid_json_on_stderr_when_mcp_merge_guard_receives_invalid_stdin() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "mcp-merge-guard"],
        "not json{{",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("input-invalid-json"));
}

#[test]
fn it_should_exit_one_with_invalid_input_on_stderr_when_mcp_merge_guard_misses_cwd() {
    let project = Project::with_git("acme");
    let payload = pre_tool_use(
        "mcp__github__merge_pull_request",
        None,
        &json!({ "owner": "acme", "repo": "widgets" }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "mcp-merge-guard"],
        &payload,
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("invalid-hook-input"));
}

#[test]
fn it_should_exit_one_with_probe_failed_on_stderr_when_mcp_merge_guard_fails_git() {
    let project = Project::with_broken_gitfile(PROVIDER_ON);
    let payload = pre_tool_use(
        "mcp__github__merge_pull_request",
        Some(project.dir()),
        &json!({ "owner": "acme", "repo": "widgets" }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "mcp-merge-guard"],
        &payload,
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("probe-failed"));
}

#[test]
fn it_should_warn_covering_main_on_mcp_write_when_workflow_toml_is_invalid() {
    let project = Project::with_workflow(Some("not toml = ["));
    let payload = pre_tool_use(
        "mcp__github__create_or_update_file",
        Some(project.dir()),
        &json!({ "owner": "acme", "repo": "widgets", "branch": "trunk" }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "mcp-write-warning"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": FALLBACK_WARNING,
            }
        })
    );
}

#[test]
fn it_should_warn_covering_main_on_mcp_write_when_git_fails() {
    let project = Project::with_broken_gitfile(PROVIDER_ON);
    let payload = pre_tool_use(
        "mcp__github__create_or_update_file",
        Some(project.dir()),
        &json!({ "owner": "acme", "repo": "widgets", "branch": "trunk" }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "mcp-write-warning"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": FALLBACK_WARNING,
            }
        })
    );
}

#[test]
fn it_should_warn_covering_main_on_mcp_write_when_default_branch_lookup_fails() {
    let project = Project::with_workflow(Some(PROVIDER_ON));
    git_ok(
        project.dir(),
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/widgets.git",
        ],
    );
    let view_argv = vec![
        "gh".to_owned(),
        "repo".to_owned(),
        "view".to_owned(),
        "github.com/acme/widgets".to_owned(),
        "--json".to_owned(),
        "defaultBranchRef".to_owned(),
    ];
    let failed: Result<RunReport, RunError> = Ok(RunReport {
        exit_code: Some(1),
        stdout: Vec::new(),
        stderr: Vec::new(),
        timed_out: false,
        truncated: false,
        duration: Duration::ZERO,
    });
    let (runner, _received) = FakeRunner::new(vec![(view_argv, failed)]);
    let access = ProviderAccess {
        runner: &runner,
        timeout: Duration::from_millis(50),
    };
    let event = WriteToolEvent {
        cwd: project.dir().to_path_buf(),
        owner: Some("acme".to_owned()),
        repo: Some("widgets".to_owned()),
        branch: Some("trunk".to_owned()),
    };

    let outcome = write_tool_warning(&event, &access).expect("warning returned");

    assert_eq!(outcome.deny, None);
    assert_eq!(outcome.context, vec![FALLBACK_WARNING.to_owned()]);
}

#[test]
fn it_should_exit_one_with_invalid_workflow_on_stderr_when_mcp_merge_guard_reads_broken_workflow() {
    let project = Project::with_workflow(Some(BROKEN_WORKFLOW));
    git_ok(
        project.dir(),
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/widgets.git",
        ],
    );
    let workflow_file = project.dir().join(".omhl/workflow.toml");
    let message = parse_workflow(&workflow_file, BROKEN_WORKFLOW.as_bytes())
        .expect_err("workflow is refused")
        .message;
    let payload = pre_tool_use(
        "mcp__github__merge_pull_request",
        Some(project.dir()),
        &json!({ "owner": "acme", "repo": "widgets" }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "mcp-merge-guard"],
        &payload,
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": message,
                "details": [{
                    "path": "/workflow",
                    "code": "invalid-workflow-config",
                    "message": message,
                    "next_step": INVALID_WORKFLOW_NEXT_STEP,
                }],
            }
        })
    );
}

fn run_mcp_merge_guard(cwd: &Path, xdg: &Path) -> (ExitCode, String, String) {
    let payload = pre_tool_use(
        "mcp__github__merge_pull_request",
        Some(cwd),
        &json!({ "owner": "acme", "repo": "widgets" }),
    );

    run_cli_at(cwd, xdg, true, &["hook", "mcp-merge-guard"], &payload)
}

#[test]
fn it_should_exit_zero_with_empty_output_when_mcp_merge_guard_runs_without_a_marker() {
    let outside = TempDir::new().expect("outside dir is created");
    git_ok(outside.path(), &["init", "-q", "-b", "main"]);
    let xdg = TempDir::new().expect("xdg dir is created");

    let (code, stdout, stderr) = run_mcp_merge_guard(outside.path(), xdg.path());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(xdg.path()));
}

#[test]
fn it_should_exit_zero_with_empty_output_when_mcp_merge_guard_runs_without_the_provider_table() {
    let project = Project::with_workflow(Some(PROVIDER_OFF));

    let (code, stdout, stderr) = run_mcp_merge_guard(project.dir(), project.xdg());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_exit_zero_with_empty_output_when_mcp_merge_guard_runs_without_a_workflow_file() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_mcp_merge_guard(project.dir(), project.xdg());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_emit_no_warning_for_mcp_write_to_main_without_a_marker() {
    let outside = TempDir::new().expect("outside dir is created");
    git_ok(outside.path(), &["init", "-q", "-b", "main"]);
    let xdg = TempDir::new().expect("xdg dir is created");
    let payload = pre_tool_use(
        "mcp__github__create_or_update_file",
        Some(outside.path()),
        &json!({ "owner": "acme", "repo": "widgets", "branch": "main" }),
    );

    let (code, stdout, stderr) = run_cli_at(
        outside.path(),
        xdg.path(),
        true,
        &["hook", "mcp-write-warning"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}
