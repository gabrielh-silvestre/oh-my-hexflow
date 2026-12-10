use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::agent_author;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::merge_app::{chore_work_item_data, commit_workflow};
use support::omhl::node_item;
use support::project::Project;
use tempfile::TempDir;

const WORK_ITEM: &str = "work-items.w1";

fn run_gate_delivery_at(project: &Project, dir: &Path) -> (ExitCode, String, String) {
    run_cli_at(
        dir,
        project.xdg(),
        false,
        &["--format", "json", "gate-delivery", WORK_ITEM],
        "",
    )
}

fn seed_chore_work_item(project: &Project) {
    forge(
        project,
        agent_author(),
        vec![node_item(
            WORK_ITEM,
            "work-item",
            chore_work_item_data("Ship it"),
        )],
    );
}

fn question_by_label<'a>(report: &'a Value, label: &str) -> &'a Value {
    report["questions"]
        .as_array()
        .expect("questions is an array")
        .iter()
        .find(|question| question["label"] == label)
        .unwrap_or_else(|| panic!("question `{label}` missing from {report}"))
}

#[test]
fn it_should_ask_spec_digest_match_when_a_native_check_has_a_run_command() {
    let project = Project::with_git("acme");
    seed_chore_work_item(&project);
    commit_workflow(
        &project,
        "version = 1\n\n[native]\nchecks = [\"checks.run-tests\"]\n\n[native.run.\"checks.run-tests\"]\nrun = [\"true\"]\ntimeout_secs = 60\n",
    );

    let (code, stdout, stderr) = run_gate_delivery_at(&project, project.dir());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["passed"], json!(false));
    let digest_question = question_by_label(&report, "spec-digest-match:checks.run-tests");
    assert_eq!(digest_question["passed"], json!(false));
    assert_eq!(digest_question["kind"], json!("occurred"));
    assert_eq!(digest_question["matched"], json!(0));
}

#[test]
fn it_should_fail_requires_technical_premise_confirmed_when_unmet_by_type() {
    let project = Project::with_git("acme");
    seed_chore_work_item(&project);
    commit_workflow(
        &project,
        "version = 1\n\n[native]\nchecks = []\n\n[prefix.chore]\nrequire = [\"technical-premise-confirmed\"]\n",
    );

    let (code, stdout, stderr) = run_gate_delivery_at(&project, project.dir());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["passed"], json!(false));
    let question = question_by_label(&report, "requires:technical-premise-confirmed");
    assert_eq!(question["passed"], json!(false));
    assert_eq!(question["kind"], json!("requirement"));
}

#[test]
fn it_should_fail_requires_agent_premise_when_unmet_by_type() {
    let project = Project::with_git("acme");
    seed_chore_work_item(&project);
    commit_workflow(
        &project,
        "version = 1\n\n[native]\nchecks = []\n\n[prefix.chore]\nrequire = [\"agent-premise\"]\n",
    );

    let (code, stdout, stderr) = run_gate_delivery_at(&project, project.dir());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["passed"], json!(false));
    let question = question_by_label(&report, "requires:agent-premise");
    assert_eq!(question["passed"], json!(false));
    assert_eq!(question["kind"], json!("requirement"));
}

#[test]
fn it_should_refuse_gate_delivery_with_snapshot_dirty_when_working_tree_is_dirty() {
    let project = Project::with_git("acme");
    seed_chore_work_item(&project);
    fs::write(project.dir().join("dirty.txt"), "uncommitted\n").expect("dirty file is written");

    let (code, stdout, stderr) = run_gate_delivery_at(&project, project.dir());

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("snapshot-dirty"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/snapshot"));
}

#[test]
fn it_should_emit_native_run_ignored_warning_from_main_directory_for_disabled_native() {
    let project = Project::with_git("acme");
    seed_chore_work_item(&project);
    commit_workflow(
        &project,
        "version = 1\n\n[native]\nchecks = []\n\n[native.run.\"checks.run-tests\"]\nrun = [\"true\"]\ntimeout_secs = 60\n",
    );

    let (code, stdout, stderr) = run_gate_delivery_at(&project, project.dir());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["passed"], json!(true));
    assert_eq!(
        report["warnings"],
        json!([{
            "code": "native-run-ignored",
            "check": "checks.run-tests",
            "from": "main-directory",
            "hint": "enable the native in [native] checks or delete the table [native.run.\"checks.run-tests\"]",
        }])
    );
}

#[test]
fn it_should_emit_native_run_ignored_warning_from_head_when_present_only_at_head() {
    let project = Project::with_git("acme");
    seed_chore_work_item(&project);
    commit_workflow(&project, "version = 1\n\n[native]\nchecks = []\n");
    let scratch = TempDir::new().expect("scratch dir is created");
    let linked = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/wi-w1__run-warn",
            &linked.to_string_lossy(),
        ],
    );
    let wt_omhl = linked.join(".omhl");
    fs::create_dir_all(&wt_omhl).expect("wt .omhl dir is created");
    fs::write(
        wt_omhl.join("workflow.toml"),
        "version = 1\n\n[native]\nchecks = []\n\n[native.run.\"checks.run-tests\"]\nrun = [\"true\"]\ntimeout_secs = 60\n",
    )
    .expect("wt workflow is written");
    git_ok(&linked, &["add", "-A"]);
    git_ok(
        &linked,
        &["commit", "-q", "-m", "add ignored run on branch"],
    );

    let (code, stdout, stderr) = run_gate_delivery_at(&project, &linked);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["passed"], json!(true));
    assert_eq!(
        report["warnings"],
        json!([{
            "code": "native-run-ignored",
            "check": "checks.run-tests",
            "from": "HEAD",
            "hint": "enable the native in [native] checks or delete the table [native.run.\"checks.run-tests\"]",
        }])
    );
}

#[test]
fn it_should_pass_gate_delivery_with_no_divergence_question_when_work_item_has_open_divergence() {
    let project = Project::with_git("acme");
    commit_workflow(&project, "version = 1\n\n[native]\nchecks = []\n");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", chore_work_item_data("Ship it")),
            node_item(
                "divergences.d1",
                "divergence",
                json!({
                    "source_ref": "part-01.md#L1",
                    "kind": "missing",
                    "text": "spec needed a change",
                    "evidence": [{ "source": "src/lib.rs", "summary": "extra check" }],
                    "resolution": "open",
                    "work_item": WORK_ITEM,
                }),
            ),
        ],
    );

    let (code, stdout, stderr) = run_gate_delivery_at(&project, project.dir());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["passed"], json!(true));
    let questions: Vec<(&str, bool)> = report["questions"]
        .as_array()
        .expect("questions is an array")
        .iter()
        .map(|q| {
            (
                q["label"].as_str().expect("label is string"),
                q["passed"].as_bool().expect("passed is bool"),
            )
        })
        .collect();
    assert_eq!(
        questions,
        vec![
            ("no-open-contradiction", true),
            ("decisions-anchored", true),
            ("anchors-confirmed", true),
        ]
    );
}
