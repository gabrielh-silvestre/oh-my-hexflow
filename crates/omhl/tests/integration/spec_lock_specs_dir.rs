use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::git::git_ok;
use support::hook::{json_line, pre_tool_use};
use support::inproc::run_cli_at;
use support::project::Project;
use tempfile::TempDir;

fn spec_dir_frozen_reason(workflow: &std::path::Path) -> String {
    format!(
        "spec-dir-frozen: this edit would change specs.dir from \".omhl/specs\" to \"other/specs\" in {} while the spec of work item wi-w1 is frozen, which would release the spec lock; only the owner changes specs.dir, outside Claude Code: ask the owner and do not change it through any tool",
        workflow.display()
    )
}

#[test]
fn it_should_deny_moving_specs_dir_in_main_workflow_when_work_item_has_frozen_spec() {
    let project = Project::with_workflow(Some("version = 1\n"));
    git_ok(project.dir(), &["branch", "feat/wi-w1__login"]);
    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec dir created");
    fs::write(spec_dir.join("part-01.md"), "## Objective\n\nLogin.\n").expect("part written");
    let workflow = project.dir().join(".omhl/workflow.toml");
    let payload = pre_tool_use(
        "Write",
        Some(project.dir()),
        &json!({
            "file_path": workflow,
            "content": "version = 1\n\n[specs]\ndir = \"other/specs\"\n",
        }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "spec-lock"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": spec_dir_frozen_reason(&workflow),
            }
        })
    );
}

#[test]
fn it_should_deny_moving_specs_dir_in_main_workflow_when_only_freeze_mark_remains() {
    let project = Project::with_workflow(Some("version = 1\n"));
    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec dir created");
    fs::write(spec_dir.join(".frozen"), "").expect("freeze mark written");
    let workflow = project.dir().join(".omhl/workflow.toml");
    let payload = pre_tool_use(
        "Edit",
        Some(project.dir()),
        &json!({
            "file_path": workflow,
            "old_string": "version = 1",
            "new_string": "version = 1\n\n[specs]\ndir = \"other/specs\"",
        }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "spec-lock"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": spec_dir_frozen_reason(&workflow),
            }
        })
    );
}

#[test]
fn it_should_allow_moving_specs_dir_in_main_workflow_when_no_work_item_branch_or_mark_exists() {
    let project = Project::with_workflow(Some("version = 1\n"));
    let workflow = project.dir().join(".omhl/workflow.toml");
    let payload = pre_tool_use(
        "Write",
        Some(project.dir()),
        &json!({
            "file_path": workflow,
            "content": "version = 1\n\n[specs]\ndir = \"other/specs\"\n",
        }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "spec-lock"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_allow_moving_specs_dir_in_linked_worktree_workflow_even_when_spec_is_frozen() {
    let project = Project::with_workflow(Some("version = 1\n"));
    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec dir created");
    fs::write(spec_dir.join(".frozen"), "").expect("freeze mark written");
    let scratch = TempDir::new().expect("scratch dir created");
    let wt: PathBuf = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/wi-w1__login",
            &wt.to_string_lossy(),
        ],
    );
    let wt_workflow = wt.join(".omhl/workflow.toml");
    let payload = pre_tool_use(
        "Write",
        Some(&wt),
        &json!({
            "file_path": wt_workflow,
            "content": "version = 1\n\n[specs]\ndir = \"other/specs\"\n",
        }),
    );

    let (code, stdout, stderr) =
        run_cli_at(&wt, project.xdg(), false, &["hook", "spec-lock"], &payload);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}
