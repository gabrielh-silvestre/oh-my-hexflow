use std::fs;
use std::process::ExitCode;

use crate::support;
use omhl::app::action::Action;
use omhl::provider::Strategy;
use serde_json::{Value, json};
use support::agent_author;
use support::forge::forge;
use support::gh_mock::{err_report, ok_report, state_json};
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::merge::{CI_GREEN, PROVIDER_ON, W1};
use support::merge_app::{MergeCase, commit_workflow};
use support::omhl::{check_data, node_item, work_item_data};
use support::project::Project;

const WORK_ITEM: &str = "work-items.w1";
const MANUAL_CHECK: &str = "checks.manual";
const RUN_TESTS: &str = "checks.run-tests";

fn run_cli(project: &Project, args: &[&str]) -> (ExitCode, String, String) {
    run_cli_at(project.dir(), project.xdg(), false, args, "")
}

fn seed_manual_and_work_item(project: &Project) {
    forge(
        project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            node_item(
                MANUAL_CHECK,
                "check",
                check_data("before-commit", "review it", true),
            ),
        ],
    );
}

fn head_sha(project: &Project) -> String {
    git_ok(project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned()
}

fn assert_refusal(stderr: &str, code: &str, path: &str) {
    let parsed: Value = json_line(stderr);
    assert_eq!(parsed["error"]["code"], json!(code));
    assert_eq!(parsed["error"]["details"][0]["path"], json!(path));
}

#[test]
fn it_should_record_ok_attestation_at_head_and_print_summary_for_passed_outcome() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);
    let head = head_sha(&project);
    let expected = format!(
        "✔ attest · {MANUAL_CHECK} · {WORK_ITEM} · passed · snapshot {}\n",
        &head[..7]
    );

    let (code, stdout, stderr) = run_cli(
        &project,
        &["attest", MANUAL_CHECK, WORK_ITEM, "--outcome", "passed"],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, expected);
    assert_eq!(stderr, "");
}

#[test]
fn it_should_record_ok_true_and_print_warning_symbol_for_passed_with_warning_outcome() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);
    let head = head_sha(&project);
    let expected = format!(
        "⚠ attest · {MANUAL_CHECK} · {WORK_ITEM} · passed_with_warning · snapshot {}\n",
        &head[..7]
    );

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "passed_with_warning",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, expected);
    assert_eq!(stderr, "");
    let (_, got, _) = run_cli(
        &project,
        &["--format", "json", "list", "--type", "attestation"],
    );
    let parsed: Value = json_line(&got);
    assert_eq!(parsed["items"][0]["data"]["ok"], json!(true));
}

#[test]
fn it_should_record_ok_false_and_print_warning_symbol_for_failed_outcome() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);
    let head = head_sha(&project);
    let expected = format!(
        "⚠ attest · {MANUAL_CHECK} · {WORK_ITEM} · failed · snapshot {}\n",
        &head[..7]
    );

    let (code, stdout, stderr) = run_cli(
        &project,
        &["attest", MANUAL_CHECK, WORK_ITEM, "--outcome", "failed"],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, expected);
    assert_eq!(stderr, "");
    let (_, got, _) = run_cli(
        &project,
        &["--format", "json", "list", "--type", "attestation"],
    );
    let parsed: Value = json_line(&got);
    assert_eq!(parsed["items"][0]["data"]["ok"], json!(false));
}

#[test]
fn it_should_store_and_print_the_note_when_note_flag_is_passed() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);
    let head = head_sha(&project);
    let expected = format!(
        "✔ attest · {MANUAL_CHECK} · {WORK_ITEM} · passed · snapshot {}\n  note: reviewed locally\n",
        &head[..7]
    );

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "passed",
            "--note",
            "reviewed locally",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, expected);
    assert_eq!(stderr, "");
}

#[test]
fn it_should_print_one_json_line_with_attestation_chain_head_records_and_replayed() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);
    let head = head_sha(&project);

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(stdout.lines().count(), 1);
    let parsed: Value = json_line(&stdout);
    assert_eq!(parsed["replayed"], json!(false));
    assert_eq!(parsed["attestation"]["check"], json!(MANUAL_CHECK));
    assert_eq!(parsed["attestation"]["work_item"], json!(WORK_ITEM));
    assert_eq!(parsed["attestation"]["outcome"], json!("passed"));
    assert_eq!(parsed["attestation"]["ok"], json!(true));
    assert_eq!(
        parsed["attestation"]["snapshot"],
        json!({ "kind": "git-commit", "id": head })
    );
    assert!(parsed["chain_head"]["seq"].is_u64());
    assert_eq!(parsed["records"].as_array().map(Vec::len), Some(1));
}

#[test]
fn it_should_refuse_an_outcome_outside_the_three_accepted_values() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "skipped",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "invalid-arguments", "/outcome");
}

#[test]
fn it_should_refuse_manual_attest_for_a_project_check_that_has_a_run_command() {
    let project = Project::with_git("acme");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            node_item(
                "checks.fmt",
                "check",
                json!({
                    "when": { "vocabulary": "closed", "event": "before-commit" },
                    "how": "run cargo fmt --check",
                    "blocking": true,
                    "run": ["cargo", "fmt", "--check"],
                    "timeout_secs": 60,
                    "expect": [{ "exit": 0, "outcome": "passed" }]
                }),
            ),
        ],
    );

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            "checks.fmt",
            WORK_ITEM,
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "check-run-author", "/check");
}

#[test]
fn it_should_refuse_manual_attest_for_a_native_check_when_every_requirement_has_a_run_command() {
    let project = Project::with_git("acme");
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    );
    commit_workflow(
        &project,
        "version = 1\n\n[native]\nchecks = [\"checks.run-tests\"]\n\n[native.run.\"checks.run-tests\"]\nrun = [\"true\"]\ntimeout_secs = 60\n",
    );

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            RUN_TESTS,
            WORK_ITEM,
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "check-run-author", "/check");
}

#[test]
fn it_should_accept_manual_attest_for_a_native_check_when_main_workflow_is_invalid() {
    let project = Project::with_git("acme");
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    );
    commit_workflow(&project, "version = 1\n[native\n");

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            RUN_TESTS,
            WORK_ITEM,
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let parsed: Value = json_line(&stdout);
    assert_eq!(parsed["attestation"]["check"], json!(RUN_TESTS));
    assert_eq!(parsed["attestation"]["ok"], json!(true));
}

#[test]
fn it_should_record_a_revision_when_attesting_same_outcome_and_commit_with_new_note() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);
    let (_, first_out, _) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "passed",
            "--note",
            "first note",
        ],
    );
    let first_seq = json_line(&first_out)["records"][0]["seq"].clone();

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "passed",
            "--note",
            "revised note",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let parsed: Value = json_line(&stdout);
    assert_eq!(parsed["replayed"], json!(false));
    assert_eq!(parsed["attestation"]["note"], json!("revised note"));
    assert_eq!(parsed["records"].as_array().map(Vec::len), Some(1));
    assert_ne!(parsed["records"][0]["seq"], first_seq);
}

#[test]
fn it_should_refuse_changing_the_outcome_at_the_same_commit_through_attest() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);
    run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "passed",
        ],
    );

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "failed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "outcome-immutable", "/outcome");
}

/// Um merge de CI verde sobre um atestado manual `failed`, parado na recusa do `gh pr merge`: o
/// work item continua aberto e o resultado lido do CI fica gravado.
fn merged_over_a_manual_failed_attestation() -> MergeCase {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set("merge", err_report(1, "merge blocked"));
    case.gh.set(
        "state",
        ok_report(&state_json("OPEN", &case.head, "main", None).to_string()),
    );
    let (code, _, stderr) = run_cli_at(
        case.project.dir(),
        case.project.xdg(),
        false,
        &["attest", CI_GREEN, W1, "--outcome", "failed"],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("the gh merge is refused after the attestation");
    assert_eq!(error["error"]["code"], json!("merge-refused"));

    case
}

#[test]
fn it_should_refuse_attest_with_another_outcome_after_a_merge_replaced_the_outcome() {
    let case = merged_over_a_manual_failed_attestation();

    let (code, stdout, stderr) = run_cli_at(
        case.project.dir(),
        case.project.xdg(),
        false,
        &[
            "--format",
            "json",
            "attest",
            CI_GREEN,
            W1,
            "--outcome",
            "failed",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "outcome-immutable", "/outcome");
}

#[test]
fn it_should_refuse_a_raw_append_with_another_outcome_after_a_merge_replaced_the_outcome() {
    let case = merged_over_a_manual_failed_attestation();
    let stored = case.list("attestation");
    let node = &stored["items"][0];
    let request = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": node["id"],
                "type": "attestation",
                "data": {
                    "check": CI_GREEN,
                    "work_item": W1,
                    "outcome": "failed",
                    "ok": false,
                },
            },
            "snapshot": node["snapshot"],
            "base": node["record_id"],
        }]
    });

    let error = case
        .app_dispatch(&Action::Append { request })
        .expect_err("a raw append cannot change the outcome");

    assert_eq!(error["error"]["code"], json!("outcome-immutable"));
    assert_eq!(
        error["error"]["details"][0]["path"],
        json!("/items/0/body/data/outcome")
    );
}

#[test]
fn it_should_refuse_attest_with_snapshot_dirty_when_working_tree_is_dirty() {
    let project = Project::with_git("acme");
    seed_manual_and_work_item(&project);
    fs::write(project.dir().join("dirty.txt"), "uncommitted\n").expect("dirty file is written");

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "snapshot-dirty", "/snapshot");
}

#[test]
fn it_should_refuse_attest_with_probe_failed_outside_a_git_repo() {
    let project = Project::new("acme");
    seed_manual_and_work_item(&project);

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            WORK_ITEM,
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "probe-failed", "/snapshot");
}

#[test]
fn it_should_refuse_attest_with_invalid_input_at_check_when_check_id_is_malformed() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            "INVALID CHECK",
            WORK_ITEM,
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "INVALID_INPUT", "/check");
}

#[test]
fn it_should_refuse_attest_with_invalid_input_at_work_item_when_work_item_id_is_malformed() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            MANUAL_CHECK,
            "INVALID WORK ITEM",
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "INVALID_INPUT", "/work_item");
}

#[test]
fn it_should_refuse_attest_when_the_derived_attestation_id_exceeds_the_limit() {
    let project = Project::with_git("acme");
    let long_check = format!("checks.{}", "a".repeat(60));
    let long_work_item = format!("work-items.{}.{}", "b".repeat(60), "c".repeat(30));

    let (code, stdout, stderr) = run_cli(
        &project,
        &[
            "--format",
            "json",
            "attest",
            &long_check,
            &long_work_item,
            "--outcome",
            "passed",
        ],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_refusal(&stderr, "attestation-id-too-long", "/check");
}
