use crate::support;

use std::path::Path;
use std::process::ExitCode;

use omhl::app::{BashEvent, ProviderAccess, command_guard};
use serde_json::json;
use support::hook::{json_line, pre_tool_use};
use support::inproc::{base_env, run_cli_at, run_cli_with_env};
use support::merge_app::project_with_origin;
use support::omhl::{forge_open_work_item, work_item_data};
use support::project::Project;
use support::runner::FakeRunner;
use tempfile::TempDir;

const GATE_ON: &str = "version = 1\n\n[creation_gate]\nenabled = true\n";
const PROVIDER_ON: &str = "version = 1\n\n[provider]\nname = \"github\"\n";
const BRANCH: &str = "feat/wi-w1__login";

fn run_command_guard(cwd: &Path, xdg: &Path, command: &str) -> (ExitCode, String, String) {
    let payload = pre_tool_use("Bash", Some(cwd), &json!({ "command": command }));
    run_cli_at(cwd, xdg, false, &["hook", "command-guard"], &payload)
}

fn expected_gate_denial() -> serde_json::Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": format!(
                "worktree-gate-refused: the branch {BRANCH} cannot be created yet (missing business-premise, spec); record what is missing for the work item (premise or spec), as omhl gate-worktree --branch {BRANCH} lists, and run the command again"
            ),
        }
    })
}

#[test]
fn it_should_deny_git_checkout_b_when_creation_gate_is_on_and_matrix_is_not_met() {
    let project = Project::with_workflow(Some(GATE_ON));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git checkout -b {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_gate_denial());
}

#[test]
fn it_should_deny_git_branch_when_creation_gate_is_on_and_matrix_is_not_met() {
    let project = Project::with_workflow(Some(GATE_ON));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git branch {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_gate_denial());
}

#[test]
fn it_should_deny_bundled_git_checkout_b_when_creation_gate_is_on_and_matrix_is_not_met() {
    let project = Project::with_workflow(Some(GATE_ON));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git checkout -b{BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_gate_denial());
}

#[test]
fn it_should_deny_git_switch_long_create_equals_when_creation_gate_is_on_and_matrix_is_not_met() {
    let project = Project::with_workflow(Some(GATE_ON));
    forge_open_work_item(&project, work_item_data("Login"));

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch --create={BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), expected_gate_denial());
}

#[test]
fn it_should_let_gh_pr_merge_pass_when_export_gh_repo_targets_this_repo_after_session_gh_repo_points_elsewhere()
 {
    let project = project_with_origin(Some(PROVIDER_ON), "https://github.com/acme/widgets.git");
    let xdg = TempDir::new().expect("xdg dir is created");
    let mut env = base_env(xdg.path(), true);
    env.xdg_data_home = None;
    env.gh_repo = Some("other/tools".to_owned());
    let payload = pre_tool_use(
        "Bash",
        Some(project.dir()),
        &json!({ "command": "export GH_REPO=acme/widgets; gh pr merge 12" }),
    );

    let (code, stdout, stderr) =
        run_cli_with_env(project.dir(), &env, &["hook", "command-guard"], &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_let_gh_pr_merge_pass_outside_a_git_repository() {
    let project = Project::new("acme");
    project.write_workflow(PROVIDER_ON);

    let (code, stdout, stderr) = run_command_guard(project.dir(), project.xdg(), "gh pr merge 3");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_deny_gh_pr_merge_with_probe_failed_and_merge_through_omhl_when_git_fails() {
    let project = Project::with_broken_gitfile(PROVIDER_ON);

    let (code, stdout, stderr) = run_command_guard(project.dir(), project.xdg(), "gh pr merge 3");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let decision = &json_line(&stdout)["hookSpecificOutput"];
    assert_eq!(decision["hookEventName"], json!("PreToolUse"));
    assert_eq!(decision["permissionDecision"], json!("deny"));
    let reason = decision["permissionDecisionReason"]
        .as_str()
        .expect("reason is a string");
    assert!(reason.starts_with("probe-failed:"), "{reason}");
    assert!(reason.contains("merge-through-omhl"), "{reason}");
}

#[test]
fn it_should_not_call_gh_for_push_warnings_when_the_line_is_already_denied() {
    let project =
        Project::with_workflow(Some(&format!("{GATE_ON}\n[provider]\nname = \"github\"\n")));
    forge_open_work_item(&project, work_item_data("Login"));
    let (runner, received) = FakeRunner::new(Vec::new());
    let access = ProviderAccess {
        runner: &runner,
        timeout: std::time::Duration::from_millis(50),
    };
    let env = base_env(project.xdg(), false);
    let event = BashEvent {
        cwd: project.dir().to_path_buf(),
        command: format!("git switch -c {BRANCH} && git push origin trunk"),
    };

    let outcome = command_guard(&event, &access, &env).expect("guard returns denial");

    let expected = expected_gate_denial();
    let expected_reason = expected["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .expect("reason is a string");
    assert_eq!(outcome.deny.as_deref(), Some(expected_reason));
    assert!(outcome.context.is_empty(), "{:?}", outcome.context);
    assert!(received.try_recv().is_err());
}
