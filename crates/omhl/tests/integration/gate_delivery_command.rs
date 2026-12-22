use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::agent_author;
use support::checks::run_check_with_parent;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::merge_app::{chore_work_item_data, commit_workflow};
use support::omhl::{check_data, node_item};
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

const CI_GREEN: &str = "checks.ci-green-before-merge";
const CI_GREEN_TEXT: &str = "wait until every check run on the head commit is green; if one fails, fix it, push, and run CI again";

fn gate_text(project: &Project) -> String {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["gate-delivery", WORK_ITEM],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    stdout
}

fn gate_json(project: &Project) -> Value {
    let (code, stdout, stderr) = run_gate_delivery_at(project, project.dir());
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    json_line(&stdout)
}

#[test]
fn it_should_show_the_text_of_a_native_check_until_it_is_attested() {
    let project = Project::with_git("acme");
    seed_chore_work_item(&project);
    commit_workflow(
        &project,
        "version = 1\n\n[native]\nchecks = [\"checks.ci-green-before-merge\"]\n",
    );

    let before = gate_json(&project);
    let before_text = gate_text(&project);

    assert_eq!(
        question_by_label(&before, CI_GREEN)["next_step"],
        json!(CI_GREEN_TEXT)
    );
    assert!(
        before_text.contains(&format!("Next: {CI_GREEN_TEXT}.")),
        "{before_text}"
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["attest", CI_GREEN, WORK_ITEM, "--outcome", "passed"],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stdout}{stderr}");

    let after = gate_json(&project);
    let after_text = gate_text(&project);

    let question = question_by_label(&after, CI_GREEN);
    assert_eq!(question["passed"], json!(true), "{question}");
    assert_eq!(question.get("next_step"), None, "{question}");
    assert!(!after_text.contains(CI_GREEN_TEXT), "{after_text}");
}

#[test]
fn it_should_add_no_text_to_the_question_of_a_project_check_without_attestation() {
    let project = Project::with_git("acme");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", chore_work_item_data("Ship it")),
            node_item(
                "checks.review",
                "check",
                check_data("before-push", "Review by hand.", true),
            ),
        ],
    );
    commit_workflow(&project, "version = 1\n\n[native]\nchecks = []\n");

    let report = gate_json(&project);
    let text = gate_text(&project);

    let question = question_by_label(&report, "checks.review");
    assert_eq!(question["passed"], json!(false), "{question}");
    assert_eq!(question.get("next_step"), None, "{question}");
    assert!(!text.contains("Review by hand."), "{text}");
}

const RUN_TESTS: &str = "checks.run-tests";
const RUN_TESTS_TEXT: &str =
    "run the project's test suite and confirm it passes before creating a commit";
const SEALED_RUN_TESTS: &str = "spec-digest-match:checks.run-tests";

fn run_tests_with_command(command: &str) -> String {
    format!(
        "version = 1\n\n[native]\nchecks = [\"{RUN_TESTS}\"]\n\n[native.run.\"{RUN_TESTS}\"]\nrun = [\"{command}\"]\ntimeout_secs = 60\n"
    )
}

#[test]
fn it_should_show_the_text_of_a_native_check_attested_with_an_old_definition() {
    let project = Project::with_git("acme");
    seed_chore_work_item(&project);
    commit_workflow(&project, &run_tests_with_command("true"));
    git_ok(
        project.dir(),
        &["checkout", "-q", "-b", "chore/wi-w1__setup"],
    );
    let (code, stdout, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        None,
        None,
        &["check", "run", "--check", RUN_TESTS],
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stdout}{stderr}");
    let current = gate_json(&project);
    let sealed = question_by_label(&current, SEALED_RUN_TESTS);
    assert_eq!(sealed["passed"], json!(true), "{sealed}");
    assert_eq!(sealed.get("next_step"), None, "{sealed}");

    commit_workflow(&project, &run_tests_with_command("pwd"));
    let report = gate_json(&project);
    let text = gate_text(&project);

    let sealed = question_by_label(&report, SEALED_RUN_TESTS);
    assert_eq!(sealed["passed"], json!(false), "{sealed}");
    assert_eq!(sealed["next_step"], json!(RUN_TESTS_TEXT), "{sealed}");
    // a pergunta simples e a selada levam o mesmo texto, que a saída padrão imprime uma vez
    assert_eq!(text.matches(RUN_TESTS_TEXT).count(), 1, "{text}");
}
