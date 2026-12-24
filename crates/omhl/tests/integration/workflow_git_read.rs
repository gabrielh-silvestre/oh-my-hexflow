use omhl::git_snapshot::SnapshotKind;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::support;

use omhl::mechanical::spec_digest;
use serde_json::{Value, json};
use support::agent_author;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{
    attestation_data, evaluated_attestation_id_for, find_warning, forge_open_work_item, node_item,
    typed_work_item_data, with_snapshot,
};
use support::project::Project;
use tempfile::TempDir;

const WORK_ITEM: &str = "work-items.w1";

const INVALID_NATIVE_RUN_WORKFLOW: &str = "\
version = 1

[native]
checks = [\"checks.run-tests\"]

[native.run.\"checks.run-tests\"]
run = []
";

fn gate_delivery_report(project: &Project, wt: &Path) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        wt,
        project.xdg(),
        false,
        &["--format", "json", "gate-delivery", WORK_ITEM],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    json_line(&stdout)
}

fn linked_worktree_with_head_workflow(
    project: &Project,
    workflow: &str,
) -> (TempDir, std::path::PathBuf) {
    let wt_parent = TempDir::new().expect("temp dir");
    let wt = wt_parent.path().join("linked");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-b",
            "chore/wi-w1__x",
            wt.to_str().expect("utf-8 path"),
        ],
    );
    fs::write(wt.join(".omhl/workflow.toml"), workflow).expect("workflow written");
    git_ok(&wt, &["add", ".omhl/workflow.toml"]);
    git_ok(&wt, &["commit", "-m", "head workflow"]);
    (wt_parent, wt)
}

fn gate_body_without_chain_head(report: Value) -> Value {
    let mut body = report;
    body.as_object_mut()
        .expect("gate object")
        .remove("chain_head");
    body
}

#[test]
fn it_should_warn_evaluated_workflow_unreadable_not_utf8_at_head_in_gate_delivery() {
    let project = Project::with_workflow(Some("version = 1\n"));
    forge_open_work_item(&project, typed_work_item_data("Ship it"));
    let wt_parent = TempDir::new().expect("temp dir");
    let wt = wt_parent.path().join("linked");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-b",
            "chore/wi-w1__x",
            wt.to_str().expect("utf-8 path"),
        ],
    );
    fs::write(wt.join(".omhl/workflow.toml"), [0xff, 0xfe, 0x00]).expect("non-utf8 workflow");
    git_ok(&wt, &["add", ".omhl/workflow.toml"]);
    git_ok(&wt, &["commit", "-m", "non-utf8 workflow"]);

    let report = gate_delivery_report(&project, &wt);
    assert_eq!(
        find_warning(&report, "evaluated-workflow-unreadable"),
        &json!({
            "code": "evaluated-workflow-unreadable",
            "from": "HEAD",
            "reason": "not-utf8",
        })
    );
}

#[test]
fn it_should_warn_evaluated_workflow_unreadable_not_utf8_in_index_in_check_run() {
    let project = Project::with_workflow(Some("version = 1\n"));
    forge_open_work_item(&project, typed_work_item_data("Ship it"));
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__x"]);
    fs::write(
        project.dir().join(".omhl/workflow.toml"),
        [0xff, 0xfe, 0x00],
    )
    .expect("non-utf8 workflow");
    git_ok(project.dir(), &["add", ".omhl/workflow.toml"]);
    project.write_workflow("version = 1\n");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "check",
            "run",
            "--event",
            "before-commit",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let output = json_line(&stdout);
    assert_eq!(
        find_warning(&output, "evaluated-workflow-unreadable"),
        &json!({
            "code": "evaluated-workflow-unreadable",
            "from": "index",
            "reason": "not-utf8",
        })
    );
}

#[test]
fn it_should_warn_evaluated_workflow_unreadable_git_failed_in_check_run_when_index_is_corrupt() {
    let project = Project::with_workflow(Some("version = 1\n"));
    forge_open_work_item(&project, typed_work_item_data("Ship it"));
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__x"]);
    fs::write(project.dir().join(".git/index"), b"not-a-git-index").expect("corrupt index");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "check",
            "run",
            "--event",
            "before-commit",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let output = json_line(&stdout);
    let warning = find_warning(&output, "evaluated-workflow-unreadable");
    assert_eq!(warning["code"], json!("evaluated-workflow-unreadable"));
    assert_eq!(warning["from"], json!("index"));
    assert_eq!(warning["reason"], json!("git-failed"));
    assert!(
        !warning["message"].as_str().expect("message").is_empty(),
        "{warning}"
    );
}

#[test]
fn it_should_keep_parsing_and_require_digest_for_invalid_native_run_at_head_in_gate_delivery() {
    let project = Project::with_workflow(Some("version = 1\n"));
    forge_open_work_item(&project, typed_work_item_data("Ship it"));
    let (_wt_parent, wt) =
        linked_worktree_with_head_workflow(&project, INVALID_NATIVE_RUN_WORKFLOW);

    let report = gate_delivery_report(&project, &wt);

    assert_eq!(
        gate_body_without_chain_head(report),
        json!({
            "gate": "delivery",
            "passed": false,
            "questions": [
                {
                    "class": "refuse",
                    "failing": [],
                    "kind": "occurred",
                    "label": "checks.run-tests@head",
                    "matched": 0,
                    "omitted": 0,
                    "next_step": "run the project's test suite and confirm it passes before creating a commit",
                    "passed": false,
                },
                {
                    "class": "refuse",
                    "failing": [],
                    "kind": "occurred",
                    "label": "spec-digest-match:checks.run-tests@head",
                    "matched": 0,
                    "omitted": 0,
                    "next_step": "run the project's test suite and confirm it passes before creating a commit",
                    "passed": false,
                },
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
            ],
        })
    );
}

#[test]
fn it_should_meet_the_head_digest_question_with_an_attestation_of_the_raw_native_run_table_in_gate_delivery()
 {
    let project = Project::with_workflow(Some("version = 1\n"));
    let (_wt_parent, wt) =
        linked_worktree_with_head_workflow(&project, INVALID_NATIVE_RUN_WORKFLOW);
    let tree = git_ok(&wt, &["rev-parse", "HEAD^{tree}"]).trim().to_owned();
    let snapshot = SnapshotKind::GitTree
        .snapshot(&tree)
        .expect("valid tree snapshot");
    let id = evaluated_attestation_id_for(&snapshot, "checks.run-tests", WORK_ITEM);
    let mut data = attestation_data("checks.run-tests", WORK_ITEM, "passed", true);
    data["spec_digest"] = json!(spec_digest(&json!({ "run": [] })));
    data["command"] = json!(["true"]);
    data["exit_code"] = json!(0);
    data["duration_ms"] = json!(1);
    data["timed_out"] = json!(false);
    data["truncated"] = json!(false);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", typed_work_item_data("Ship it")),
            with_snapshot(node_item(&id, "attestation", data), &snapshot),
        ],
    );

    let report = gate_delivery_report(&project, &wt);

    assert_eq!(
        gate_body_without_chain_head(report),
        json!({
            "gate": "delivery",
            "passed": true,
            "questions": [
                {
                    "failing": [],
                    "kind": "occurred",
                    "label": "checks.run-tests@head",
                    "matched": 1,
                    "omitted": 0,
                    "passed": true,
                },
                {
                    "failing": [],
                    "kind": "occurred",
                    "label": "spec-digest-match:checks.run-tests@head",
                    "matched": 1,
                    "omitted": 0,
                    "passed": true,
                },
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
            ],
        })
    );
}

#[test]
fn it_should_not_meet_the_head_digest_question_with_an_attestation_of_the_table_with_defaults_filled_in_gate_delivery()
 {
    let project = Project::with_workflow(Some("version = 1\n"));
    let (_wt_parent, wt) =
        linked_worktree_with_head_workflow(&project, INVALID_NATIVE_RUN_WORKFLOW);
    let tree = git_ok(&wt, &["rev-parse", "HEAD^{tree}"]).trim().to_owned();
    let snapshot = SnapshotKind::GitTree
        .snapshot(&tree)
        .expect("valid tree snapshot");
    let id = evaluated_attestation_id_for(&snapshot, "checks.run-tests", WORK_ITEM);
    let mut data = attestation_data("checks.run-tests", WORK_ITEM, "passed", true);
    data["spec_digest"] = json!(spec_digest(&json!({
        "run": [],
        "expect": [{ "exit": 0, "outcome": "passed" }],
    })));
    data["command"] = json!(["true"]);
    data["exit_code"] = json!(0);
    data["duration_ms"] = json!(1);
    data["timed_out"] = json!(false);
    data["truncated"] = json!(false);
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", typed_work_item_data("Ship it")),
            with_snapshot(node_item(&id, "attestation", data), &snapshot),
        ],
    );

    let report = gate_delivery_report(&project, &wt);

    assert_eq!(
        gate_body_without_chain_head(report),
        json!({
            "gate": "delivery",
            "passed": false,
            "questions": [
                {
                    "failing": [],
                    "kind": "occurred",
                    "label": "checks.run-tests@head",
                    "matched": 1,
                    "omitted": 0,
                    "passed": true,
                },
                {
                    "class": "refuse",
                    "failing": [],
                    "kind": "occurred",
                    "label": "spec-digest-match:checks.run-tests@head",
                    "matched": 0,
                    "omitted": 0,
                    "next_step": "run the project's test suite and confirm it passes before creating a commit",
                    "passed": false,
                },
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
            ],
        })
    );
}
