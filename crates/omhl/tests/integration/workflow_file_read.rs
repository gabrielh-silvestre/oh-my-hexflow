use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::hook::{json_line, pre_tool_use};
use support::inproc::run_cli_at;
use support::omhl::{assert_invalid_workflow_refusal, forge_open_work_item, typed_work_item_data};
use support::project::Project;

const WORK_ITEM: &str = "work-items.w1";
const FREEZE_MARK: &str = ".frozen";
const INVALID_WORKFLOW_SYNTAX_REASON: &str = "not a valid workflow file at line 1, column 12";

fn spec_frozen_deny_reason(folder: &Path, amendment: &Path) -> String {
    format!(
        "spec-frozen: the spec in {} is frozen because the work item has a branch or the .frozen mark, or the mark could not be read; to correct it, record a divergence and create the amendment {} (Write of a new file)",
        folder.display(),
        amendment.display()
    )
}

#[test]
fn it_should_ask_no_native_question_in_gate_delivery_when_workflow_has_only_version_1() {
    let project = Project::with_workflow(Some("version = 1\n"));
    forge_open_work_item(&project, typed_work_item_data("Ship it"));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "gate-delivery", WORK_ITEM],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(
        report["questions"],
        json!([
            {
                "failing": [],
                "kind": "no-open-contradiction",
                "label": "no-open-contradiction",
                "matched": 0,
                "omitted": 0,
                "passed": true,
            },
            {
                "failing": [],
                "kind": "anchored",
                "label": "decisions-anchored",
                "matched": 0,
                "omitted": 0,
                "passed": true,
            },
            {
                "failing": [],
                "kind": "anchored",
                "label": "anchors-confirmed",
                "matched": 0,
                "omitted": 0,
                "passed": true,
            },
        ])
    );
}

#[test]
fn it_should_read_workflow_from_given_root_in_report_recurrences_outside_a_git_repo() {
    let project = Project::new("acme");
    project.write_workflow("version = 1\n\n[promotion]\nmin_work_items = 5\n");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "report", "recurrences"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "min": 5, "recurrences": [] }));
}

#[test]
fn it_should_refuse_gate_delivery_with_invalid_workflow_config_before_a_missing_work_item() {
    let project = Project::with_workflow(Some("version = [\n"));

    assert_invalid_workflow_refusal(
        &project,
        &["--format", "json", "gate-delivery", "work-items.missing"],
        INVALID_WORKFLOW_SYNTAX_REASON,
    );
}

#[test]
fn it_should_refuse_close_with_invalid_workflow_config_before_a_missing_work_item() {
    let project = Project::with_workflow(Some("version = [\n"));

    assert_invalid_workflow_refusal(
        &project,
        &["--format", "json", "close", "work-items.missing"],
        INVALID_WORKFLOW_SYNTAX_REASON,
    );
}

#[test]
fn it_should_fall_back_to_head_blob_in_spec_lock_when_main_workflow_is_unreadable() {
    let project = Project::with_workflow(Some("version = 1\n\n[specs]\ndir = \"docs/specs\"\n"));
    let folder = project.dir().join("docs/specs/wi-w1__login");
    fs::create_dir_all(&folder).expect("spec folder");
    let part = folder.join("part-01.md");
    fs::write(&part, "# Part 1\n").expect("part");
    fs::write(folder.join(FREEZE_MARK), "").expect("freeze mark");
    project.write_workflow("version = [\n");

    let payload = pre_tool_use("Edit", None, &json!({ "file_path": part }));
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
                "permissionDecisionReason": spec_frozen_deny_reason(
                    &folder,
                    &folder.join("amendment-01.md"),
                ),
            }
        })
    );
}

#[test]
fn it_should_fall_back_to_defaults_in_spec_lock_when_both_main_workflow_and_head_are_unreadable() {
    let project = Project::with_workflow(Some("version = [\n"));
    let folder = project.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&folder).expect("spec folder");
    let part = folder.join("part-01.md");
    fs::write(&part, "# Part 1\n").expect("part");
    fs::write(folder.join(FREEZE_MARK), "").expect("freeze mark");

    let payload = pre_tool_use("Edit", None, &json!({ "file_path": part }));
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
                "permissionDecisionReason": spec_frozen_deny_reason(
                    &folder,
                    &folder.join("amendment-01.md"),
                ),
            }
        })
    );
}
