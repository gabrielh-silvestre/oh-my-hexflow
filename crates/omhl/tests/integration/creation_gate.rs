use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::agent_author;
use support::forge::forge;
use support::git::commit_marker;
use support::hook::{json_line, pre_tool_use};
use support::inproc::run_cli_at;
use support::omhl::{node_item, work_item_data};
use support::project::{Project, database_exists};
use support::spec::write_valid_spec;
use support::unreadable::Unreadable;
use tempfile::TempDir;

const GATE_ON: &str = "version = 1\n\n[creation_gate]\nenabled = true\n";
const WORK_ITEM: &str = "work-items.w1";
const BRANCH: &str = "feat/wi-w1__login";

fn run_command_guard(cwd: &Path, xdg: &Path, command: &str) -> (ExitCode, String, String) {
    let payload = pre_tool_use("Bash", Some(cwd), &json!({ "command": command }));
    run_cli_at(cwd, xdg, false, &["hook", "command-guard"], &payload)
}

#[test]
fn it_should_deny_git_switch_c_when_creation_gate_is_on_and_matrix_is_not_met() {
    let project = Project::with_workflow(Some(GATE_ON));
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Login"))],
    );

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": format!(
                    "worktree-gate-refused: the branch {BRANCH} cannot be created yet (missing business-premise, spec); record what is missing for the work item (premise or spec), as omhl gate-worktree --branch {BRANCH} lists, and run the command again"
                ),
            }
        })
    );
}

#[test]
fn it_should_deny_git_worktree_add_b_when_creation_gate_is_on_and_matrix_is_not_met() {
    let project = Project::with_workflow(Some(GATE_ON));
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Login"))],
    );

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git worktree add -b {BRANCH} ../wt"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": format!(
                    "worktree-gate-refused: the branch {BRANCH} cannot be created yet (missing business-premise, spec); record what is missing for the work item (premise or spec), as omhl gate-worktree --branch {BRANCH} lists, and run the command again"
                ),
            }
        })
    );
}

#[test]
fn it_should_pass_when_creation_gate_is_on_and_requirements_are_met() {
    let project = Project::with_workflow(Some(GATE_ON));
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Login")),
            node_item(
                "premises.login-rule",
                "premise",
                json!({
                    "text": "Confirmed business premise",
                    "kind": "business",
                    "work_item": WORK_ITEM,
                    "status": "confirmed",
                    "confirmed_by": {
                        "by": "person:ana",
                        "question": "Is it right?",
                        "answer": "Yes, it is.",
                    },
                }),
            ),
        ],
    );
    write_valid_spec(&project, "wi-w1__login");

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_pass_when_creation_gate_is_on_and_branch_is_main() {
    let project = Project::with_workflow(Some(GATE_ON));

    let (code, stdout, stderr) =
        run_command_guard(project.dir(), project.xdg(), "git switch -c main");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_pass_when_creation_gate_is_on_and_branch_is_a_declared_exception() {
    let project = Project::with_workflow(Some(&format!(
        "{GATE_ON}\n[branch]\n[[branch.exception]]\npattern = \"develop\"\nmode = \"dry-run-with-mark\"\n"
    )));

    let (code, stdout, stderr) =
        run_command_guard(project.dir(), project.xdg(), "git switch -c develop");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_pass_silently_without_opening_database_when_creation_gate_table_is_absent() {
    let project = Project::with_workflow(Some("version = 1\n"));

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_pass_silently_without_opening_database_when_creation_gate_is_disabled() {
    let project = Project::with_workflow(Some("version = 1\n\n[creation_gate]\nenabled = false\n"));

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_pass_silently_without_opening_database_when_workflow_toml_is_absent() {
    let project = Project::with_workflow(None);

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
    assert!(!database_exists(project.xdg()));
}

#[test]
fn it_should_pass_with_warning_when_creation_gate_is_on_and_workflow_fails() {
    let project = Project::with_workflow(Some("version = 999\n"));

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": format!(
                    "creation-gate-unavailable: the creation gate could not decide on {BRANCH} (invalid-workflow-config); the command goes on, and gate-delivery and close still check the work item"
                ),
            }
        })
    );
}

#[test]
fn it_should_pass_with_warning_when_creation_gate_is_on_and_git_fails() {
    let project = Project::new("acme");
    project.write_workflow(GATE_ON);
    fs::write(project.dir().join(".git"), "gitdir: /nonexistent\n")
        .expect("broken git pointer is written");

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": format!(
                    "creation-gate-unavailable: the creation gate could not decide on {BRANCH} (probe-failed); the command goes on, and gate-delivery and close still check the work item"
                ),
            }
        })
    );
}

#[test]
fn it_should_pass_with_warning_when_creation_gate_is_on_and_database_fails() {
    let project = Project::with_workflow(Some(GATE_ON));
    let xdg_inside = project.dir().join(".xdg");
    fs::create_dir_all(&xdg_inside).expect("xdg inside project is created");

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        &xdg_inside,
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": format!(
                    "creation-gate-unavailable: the creation gate could not decide on {BRANCH} (db-inside-project); the command goes on, and gate-delivery and close still check the work item"
                ),
            }
        })
    );
}

#[test]
fn it_should_warn_without_decision_when_creation_gate_is_on_and_branch_is_a_shell_substitution() {
    let project = Project::with_workflow(Some(GATE_ON));

    let (code, stdout, stderr) =
        run_command_guard(project.dir(), project.xdg(), "git switch -c \"$NAME\"");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": "creation-gate-unavailable: the creation gate cannot read a branch name that only the shell knows; the command goes on, and gate-delivery and close still check the work item",
            }
        })
    );
}

#[test]
fn it_should_be_silent_for_shell_substitution_when_no_marker_exists() {
    let dir = TempDir::new().expect("repo dir is created");
    let xdg = TempDir::new().expect("xdg dir is created");
    fs::write(dir.path().join("README.md"), "hello\n").expect("file is written");
    commit_marker(dir.path());

    let (code, stdout, stderr) =
        run_command_guard(dir.path(), xdg.path(), "git switch -c \"$NAME\"");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_be_silent_for_shell_substitution_when_creation_gate_is_off() {
    let project = Project::with_workflow(Some("version = 1\n\n[creation_gate]\nenabled = false\n"));

    let (code, stdout, stderr) =
        run_command_guard(project.dir(), project.xdg(), "git switch -c \"$NAME\"");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_warn_with_invalid_workflow_config_for_shell_substitution_when_workflow_is_unreadable()
{
    let project = Project::with_workflow(Some(GATE_ON));
    let workflow = project.dir().join(".omhl/workflow.toml");
    let _guard = Unreadable::new(&workflow);

    let (code, stdout, stderr) =
        run_command_guard(project.dir(), project.xdg(), "git switch -c \"$NAME\"");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": "creation-gate-unavailable: the creation gate could not decide on a branch name that only the shell knows (invalid-workflow-config); the command goes on, and gate-delivery and close still check the work item",
            }
        })
    );
}

#[test]
fn it_should_deny_with_worktree_gate_refused_first_when_line_has_creation_and_provider_merge() {
    let project =
        Project::with_workflow(Some(&format!("{GATE_ON}\n[provider]\nname = \"github\"\n")));
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Login"))],
    );

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH} && gh pr merge 3"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": format!(
                    "worktree-gate-refused: the branch {BRANCH} cannot be created yet (missing business-premise, spec); record what is missing for the work item (premise or spec), as omhl gate-worktree --branch {BRANCH} lists, and run the command again"
                ),
            }
        })
    );
}

#[test]
fn it_should_show_parent_blockers_and_missing_atoms_in_creation_hook_text() {
    let project = Project::with_workflow(Some(GATE_ON));
    let mut parent = work_item_data("Login");
    parent["division"] = json!({
        "branch": "feat/wi-w1__other",
        "children": [{
            "id": "work-items.c1",
            "title": "Child 1",
            "depends_on": [],
        }],
    });
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", parent)],
    );

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let parsed = json_line(&stdout);
    let reason = parsed["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .expect("permissionDecisionReason");
    assert!(reason.contains("worktree-gate-refused"), "{reason}");
    assert!(reason.contains("business-premise"), "{reason}");
    assert!(reason.contains("division-branch-mismatch"), "{reason}");
    for recovery_step in [
        "division-branch-mismatch (expected feat/wi-w1__other): create or pass the recorded branch feat/wi-w1__other".to_string(),
        format!("division-not-approved: record division.confirmed_by on {WORK_ITEM}"),
        format!("parent-spec-invalid: fix omhl spec validate {WORK_ITEM}"),
    ] {
        assert!(
            reason.contains(&recovery_step),
            "{reason} lacks {recovery_step}"
        );
    }
}

#[test]
fn it_should_block_creation_hook_when_known_parent_spec_is_unreadable() {
    let project = Project::with_workflow(Some(GATE_ON));
    let mut parent = work_item_data("Login");
    parent["type"] = json!("chore");
    parent["division"] = json!({
        "branch": BRANCH,
        "children": [{
            "id": "work-items.c1",
            "title": "Child 1",
            "depends_on": [],
        }],
        "confirmed_by": {
            "by": "person:ana",
            "question": "Approve?",
            "answer": "yes",
        },
    });
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", parent)],
    );
    write_valid_spec(&project, "wi-w1__login");
    let _guard = Unreadable::new(&project.dir().join(".omhl/specs/wi-w1__login"));

    let (code, stdout, stderr) = run_command_guard(
        project.dir(),
        project.xdg(),
        &format!("git switch -c {BRANCH}"),
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let parsed = json_line(&stdout);
    assert_eq!(parsed["hookSpecificOutput"]["permissionDecision"], "deny");
    let reason = parsed["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .expect("permissionDecisionReason");
    assert!(reason.contains("worktree-gate-refused"), "{reason}");
    let recovery_step = format!(
        "parent-spec-unreadable: fix the unreadable spec folder or workflow for {WORK_ITEM}"
    );
    assert!(
        reason.contains(&recovery_step),
        "{reason} lacks {recovery_step}"
    );
}
