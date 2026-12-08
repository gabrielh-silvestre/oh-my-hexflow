use crate::support;

use std::process::ExitCode;

use serde_json::json;
use support::hook::{json_line, pre_tool_use};
use support::inproc::{base_env, run_cli_with_env};
use support::merge::PROVIDER_ON;
use support::merge_app::{ORIGIN, project_with_origin};
use support::project::Project;

const MERGE_DENIAL_REASON: &str = "merge-through-omhl: with the provider integration on, the agent merges only through omhl merge <work-item> [--squash|--rebase], which checks the CI and the delivery gate before the merge and closes the work item; the owner can still merge on GitHub";

fn run_command_guard(
    project: &Project,
    command: &str,
    gh_repo: Option<&str>,
) -> (ExitCode, String, String) {
    let mut env = base_env(project.xdg(), true);
    env.gh_repo = gh_repo.map(str::to_owned);
    let stdin = pre_tool_use("Bash", Some(project.dir()), &json!({ "command": command }));

    run_cli_with_env(project.dir(), &env, &["hook", "command-guard"], &stdin)
}

fn assert_denied(code: ExitCode, stdout: &str, stderr: &str) {
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": MERGE_DENIAL_REASON,
            }
        })
    );
}

#[test]
fn it_should_deny_gh_pr_merge_with_short_repo_flag_before_pr() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);

    let (code, stdout, stderr) = run_command_guard(&project, "gh -R acme/widgets pr merge 7", None);

    assert_denied(code, &stdout, &stderr);
}

#[test]
fn it_should_deny_gh_pr_merge_with_long_repo_flag_before_pr() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);

    let (code, stdout, stderr) =
        run_command_guard(&project, "gh --repo acme/widgets pr merge 7", None);

    assert_denied(code, &stdout, &stderr);
}

#[test]
fn it_should_deny_gh_pr_merge_with_equals_repo_flag_before_pr() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);

    let (code, stdout, stderr) =
        run_command_guard(&project, "gh --repo=acme/widgets pr merge 7", None);

    assert_denied(code, &stdout, &stderr);
}

#[test]
fn it_should_deny_gh_pr_merge_with_glued_repo_flag_before_pr() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);

    let (code, stdout, stderr) = run_command_guard(&project, "gh -Racme/widgets pr merge 7", None);

    assert_denied(code, &stdout, &stderr);
}

#[test]
fn it_should_let_gh_pr_merge_pass_when_hook_env_gh_repo_points_to_another_repo() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);

    let (code, stdout, stderr) = run_command_guard(&project, "gh pr merge 7", Some("other/tools"));

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_gh_pr_merge_when_hook_env_gh_repo_points_to_this_repo() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);

    let (code, stdout, stderr) = run_command_guard(&project, "gh pr merge 7", Some("acme/widgets"));

    assert_denied(code, &stdout, &stderr);
}

#[test]
fn it_should_prefer_the_repo_flag_over_hook_env_gh_repo_when_flag_targets_this_repo() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);

    let (code, stdout, stderr) = run_command_guard(
        &project,
        "gh pr merge 7 -R acme/widgets",
        Some("other/tools"),
    );

    assert_denied(code, &stdout, &stderr);
}

#[test]
fn it_should_prefer_the_repo_flag_over_hook_env_gh_repo_when_flag_targets_another_repo() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);

    let (code, stdout, stderr) = run_command_guard(
        &project,
        "gh pr merge 7 -R other/tools",
        Some("acme/widgets"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}
