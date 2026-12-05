use crate::support;

use std::fs;
use std::process::ExitCode;

use serde_json::json;
use support::agent_author;
use support::forge::forge;
use support::git::git_ok;
use support::hook::{json_line, pre_tool_use};
use support::inproc::run_cli_at;
use support::omhl::{node_item, work_item_data};
use support::project::Project;

const W1: &str = "work-items.w1";

fn append_chore(project: &Project, id: &str) {
    let mut data = work_item_data("chore task");
    data["type"] = json!("chore");
    forge(
        project,
        agent_author(),
        vec![node_item(id, "work-item", data)],
    );
}

#[test]
fn it_should_default_the_branch_format_when_the_branch_table_is_absent() {
    let project = Project::with_workflow(Some("version = 1\n"));
    append_chore(&project, W1);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "gate-worktree",
            "--branch",
            "chore/wi-w1__setup",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "allowed": true,
            "branch": "chore/wi-w1__setup",
            "reason": "matrix-satisfied",
        })
    );
}

#[test]
fn it_should_have_no_integration_branch_when_the_branch_table_is_absent() {
    let project = Project::with_workflow(Some("version = 1\n"));
    append_chore(&project, W1);
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__setup"]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "delivery failed",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "delivery-not-integrated",
                "message": "the workflow declares no integration branch, so the delivery cannot be checked",
                "details": [{
                    "path": "/work_item",
                    "code": "delivery-not-integrated",
                    "message": "the workflow declares no integration branch, so the delivery cannot be checked",
                    "next_step": "declare the integration branch in branch.integration at the owner's request; without it, the only close left is --abandon",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_an_invalid_branch_format_with_invalid_workflow_config() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"<id>/<slug>/<slug>\"\n",
    ));
    let workflow_path = project.dir().join(".omhl/workflow.toml");
    let expected_message = format!(
        "{}: branch.format must have at most one <slug> at line 4, column 10",
        workflow_path.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "gate-worktree",
            "--branch",
            "feat/wi-w1__login",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": expected_message,
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_extract_the_work_item_from_a_custom_branch_format_in_spec_lock() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\n",
    ));
    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec dir is created");
    let spec_file = spec_dir.join("parte-01.md");
    fs::write(&spec_file, "## Objective\n\nAllow login.\n").expect("spec file is written");
    git_ok(project.dir(), &["switch", "-q", "-c", "work/w1/feat/login"]);
    let payload = pre_tool_use(
        "Edit",
        Some(project.dir()),
        &json!({ "file_path": spec_file }),
    );
    let expected_reason = format!(
        "spec-frozen: the spec in {} is frozen because the work item has a branch or the .frozen mark, or the mark could not be read; to correct it, record a divergence and create the amendment {} (Write of a new file)",
        spec_dir.display(),
        spec_dir.join("emenda-01.md").display()
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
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
                "permissionDecisionReason": expected_reason,
            }
        })
    );
}

#[test]
fn it_should_not_freeze_a_default_formatted_branch_under_a_custom_branch_format_in_spec_lock() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\n",
    ));
    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec dir is created");
    let spec_file = spec_dir.join("parte-01.md");
    fs::write(&spec_file, "## Objective\n\nAllow login.\n").expect("spec file is written");
    git_ok(project.dir(), &["switch", "-q", "-c", "feat/wi-w1__login"]);
    let payload = pre_tool_use(
        "Edit",
        Some(project.dir()),
        &json!({ "file_path": spec_file }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["hook", "spec-lock"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn it_should_extract_the_work_item_from_a_custom_branch_format_in_branch_created() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\n",
    ));
    let spec_dir = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec dir is created");
    fs::write(
        spec_dir.join("parte-01.md"),
        "## Objective\n\nAllow login.\n",
    )
    .expect("spec file is written");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "branch-created", "--branch", "work/w1/feat/login"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({ "marked": ["wi-w1__login"], "already": [] })
    );
}

#[test]
fn it_should_extract_the_work_item_and_type_from_a_custom_branch_format_in_gate_worktree() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\n",
    ));
    append_chore(&project, W1);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "gate-worktree",
            "--branch",
            "work/w1/chore/setup",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "allowed": true,
            "branch": "work/w1/chore/setup",
            "reason": "matrix-satisfied",
        })
    );
}

#[test]
fn it_should_extract_the_work_item_from_a_custom_branch_format_in_check_run() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\n",
    ));
    append_chore(&project, W1);
    git_ok(
        project.dir(),
        &["switch", "-q", "-c", "work/w1/chore/setup"],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": W1,
            "snapshot": "<snap>",
            "recorded": true,
            "results": [],
            "blocked": [],
            "checks_planned": 0,
            "warnings": [{ "code": "no-checks-for-event" }],
        })
    );
}

#[test]
fn it_should_extract_the_work_item_from_a_custom_branch_format_in_close() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nformat = \"work/<id>/<type>/<slug>\"\nintegration = \"develop\"\n",
    ));
    append_chore(&project, W1);
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(
        project.dir(),
        &["switch", "-q", "-c", "work/w1/chore/setup"],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["close", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["outcome"] = json!("<outcome>");
    output["report"]["chain_head"]["hash"] = json!("<hash>");
    assert_eq!(
        output,
        json!({
            "outcome": "<outcome>",
            "report": {
                "gate": "delivery",
                "passed": true,
                "questions": [
                    {
                        "label": "no-open-contradiction",
                        "kind": "no-open-contradiction",
                        "passed": true,
                        "matched": 0,
                        "failing": [],
                        "omitted": 0,
                    },
                    {
                        "label": "decisions-anchored",
                        "kind": "anchored",
                        "passed": true,
                        "matched": 0,
                        "failing": [],
                        "omitted": 0,
                    },
                    {
                        "label": "anchors-confirmed",
                        "kind": "anchored",
                        "passed": true,
                        "matched": 0,
                        "failing": [],
                        "omitted": 0,
                    },
                ],
                "chain_head": { "seq": 1, "hash": "<hash>" },
            },
            "retro": null,
        })
    );
}

#[test]
fn it_should_refuse_an_exception_with_an_unknown_mode() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[[branch.exception]]\npattern = \"poc/*\"\nmode = \"unknown\"\n",
    ));
    let workflow_path = project.dir().join(".omhl/workflow.toml");
    let expected_message = format!(
        "{}: branch.exception.mode must be dry-run-with-mark, dry-run or skip at line 5, column 8",
        workflow_path.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["gate-worktree", "--branch", "poc/x", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": expected_message,
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_an_exception_with_pattern_main() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[[branch.exception]]\npattern = \"main\"\nmode = \"skip\"\n",
    ));
    let workflow_path = project.dir().join(".omhl/workflow.toml");
    let expected_message = format!(
        "{}: branch.exception.pattern must be a branch name or prefix/*, other than main at line 4, column 11",
        workflow_path.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["gate-worktree", "--branch", "main", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": expected_message,
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_an_exception_with_an_invalid_git_branch_pattern() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[[branch.exception]]\npattern = \"a..b\"\nmode = \"skip\"\n",
    ));
    let workflow_path = project.dir().join(".omhl/workflow.toml");
    let expected_message = format!(
        "{}: branch.exception.pattern must be a branch name or prefix/*, other than main at line 4, column 11",
        workflow_path.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["gate-worktree", "--branch", "a..b", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": expected_message,
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_a_duplicate_exception_pattern() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[[branch.exception]]\npattern = \"poc/*\"\nmode = \"skip\"\n\n[[branch.exception]]\npattern = \"poc/*\"\nmode = \"dry-run\"\n",
    ));
    let workflow_path = project.dir().join(".omhl/workflow.toml");
    let expected_message = format!(
        "{}: branch.exception.pattern repeats another entry at line 8, column 11",
        workflow_path.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["gate-worktree", "--branch", "poc/x", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": expected_message,
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_treat_a_branch_matching_both_the_format_and_an_exception_as_a_work_item() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[[branch.exception]]\npattern = \"feat/*\"\nmode = \"skip\"\n",
    ));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "gate-worktree",
            "--branch",
            "feat/wi-w1__login",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "work-item-not-found",
                "message": "work-item-not-found at /branch",
                "details": [{
                    "path": "/branch",
                    "code": "work-item-not-found",
                    "message": "work-item-not-found",
                }],
            }
        })
    );
}

#[test]
fn it_should_apply_the_exact_exception_mode_over_matching_prefixes_in_check_run() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[[branch.exception]]\npattern = \"poc/*\"\nmode = \"skip\"\n\n[[branch.exception]]\npattern = \"poc/deep/*\"\nmode = \"skip\"\n\n[[branch.exception]]\npattern = \"poc/deep/keep\"\nmode = \"dry-run\"\n",
    ));
    git_ok(project.dir(), &["switch", "-q", "-c", "poc/deep/keep"]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": null,
            "snapshot": "<snap>",
            "recorded": false,
            "results": [],
            "blocked": [],
            "checks_planned": 0,
            "warnings": [{ "code": "no-checks-for-event" }],
        })
    );
}

#[test]
fn it_should_refuse_an_invalid_integration_branch_name_with_invalid_workflow_config() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[branch]\nintegration = \"refs/heads/x\"\n",
    ));
    let workflow_path = project.dir().join(".omhl/workflow.toml");
    let expected_message = format!(
        "{}: branch.integration must be a valid git branch name of at most 200 characters at line 4, column 15",
        workflow_path.display()
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "gate-worktree",
            "--branch",
            "feat/wi-w1__login",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": expected_message,
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_ignore_local_develop_worktree_workflow_and_same_named_tag_in_gate_delivery() {
    let project =
        Project::with_workflow(Some("version = 1\n\n[branch]\nintegration = \"integ\"\n"));
    append_chore(&project, W1);
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(project.dir(), &["tag", "integ"]);
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "chore/wi-w1__setup",
            ".worktrees/wt1",
        ],
    );
    let wt_dir = project.dir().join(".worktrees/wt1");
    fs::write(
        wt_dir.join(".omhl/workflow.toml"),
        "version = 1\n\n[branch]\nintegration = \"develop\"\n",
    )
    .expect("worktree workflow is written");
    git_ok(&wt_dir, &["add", ".omhl/workflow.toml"]);
    git_ok(&wt_dir, &["commit", "-q", "-m", "worktree workflow"]);

    let (code, stdout, stderr) = run_cli_at(
        &wt_dir,
        project.xdg(),
        false,
        &["gate-delivery", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "review-base-invalid",
                "message": "the integration branch declared in branch.integration has no local ref",
                "details": [{
                    "path": "/base",
                    "code": "review-base-invalid",
                    "message": "the integration branch declared in branch.integration has no local ref",
                    "next_step": "create or fetch the local branch named in branch.integration, or fix branch.integration",
                }],
            }
        })
    );
}

#[test]
fn it_should_ignore_local_develop_worktree_workflow_and_same_named_tag_in_close() {
    let project =
        Project::with_workflow(Some("version = 1\n\n[branch]\nintegration = \"integ\"\n"));
    append_chore(&project, W1);
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(project.dir(), &["tag", "integ"]);
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "chore/wi-w1__setup",
            ".worktrees/wt1",
        ],
    );
    let wt_dir = project.dir().join(".worktrees/wt1");
    fs::write(
        wt_dir.join(".omhl/workflow.toml"),
        "version = 1\n\n[branch]\nintegration = \"develop\"\n",
    )
    .expect("worktree workflow is written");
    git_ok(&wt_dir, &["add", ".omhl/workflow.toml"]);
    git_ok(&wt_dir, &["commit", "-q", "-m", "worktree workflow"]);

    let (code, stdout, stderr) = run_cli_at(
        &wt_dir,
        project.xdg(),
        false,
        &[
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "delivery failed",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "delivery-not-integrated",
                "message": "the evaluated commit is not in the local integration branch",
                "details": [{
                    "path": "/work_item",
                    "code": "delivery-not-integrated",
                    "message": "the evaluated commit is not in the local integration branch",
                    "next_step": "update the local integration branch from the remote without a new commit, or ask the owner for --abandon",
                }],
            }
        })
    );
}

#[test]
fn it_should_accept_close_from_worktree_when_main_dir_integration_branch_contains_head() {
    let project =
        Project::with_workflow(Some("version = 1\n\n[branch]\nintegration = \"integ\"\n"));
    append_chore(&project, W1);
    git_ok(project.dir(), &["branch", "integ"]);
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "chore/wi-w1__setup",
            ".worktrees/wt1",
        ],
    );
    let wt_dir = project.dir().join(".worktrees/wt1");

    let (code, stdout, stderr) = run_cli_at(
        &wt_dir,
        project.xdg(),
        false,
        &["close", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["outcome"] = json!("<outcome>");
    output["report"]["chain_head"]["hash"] = json!("<hash>");
    assert_eq!(
        output,
        json!({
            "outcome": "<outcome>",
            "report": {
                "gate": "delivery",
                "passed": true,
                "questions": [
                    {
                        "label": "no-open-contradiction",
                        "kind": "no-open-contradiction",
                        "passed": true,
                        "matched": 0,
                        "failing": [],
                        "omitted": 0,
                    },
                    {
                        "label": "decisions-anchored",
                        "kind": "anchored",
                        "passed": true,
                        "matched": 0,
                        "failing": [],
                        "omitted": 0,
                    },
                    {
                        "label": "anchors-confirmed",
                        "kind": "anchored",
                        "passed": true,
                        "matched": 0,
                        "failing": [],
                        "omitted": 0,
                    },
                ],
                "chain_head": { "seq": 1, "hash": "<hash>" },
            },
            "retro": null,
        })
    );
}
