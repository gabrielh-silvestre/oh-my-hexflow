use omhl::git_snapshot::SnapshotKind;
use std::fs;
use std::process::ExitCode;
use std::time::Duration;

use crate::support;

use omhl::provider::Strategy;
use omhl::runner::RunReport;
use serde_json::{Value, json};
use support::agent_author;
use support::gh_mock::{MERGE_COMMIT, err_report, ok_report, pr_json, state_json};
use support::git::git_ok;
use support::inproc::run_cli_at;
use support::merge::{CI_GREEN, PROVIDER_ON, PROVIDER_REQUIRE_CI};
use support::merge_app::forge_more;
use support::merge_app::{MergeCase, ORIGIN, W1, W1_BRANCH};
use support::omhl::{
    attestation_data, attestation_id_for, attestation_item, decision_data, node_item, with_snapshot,
};

const PR_ID: &str = "work-items.w1.github-42";

const MANUAL_NOTE: &str = "written by hand before merge";

fn forge_manual_ci_attestation(case: &MergeCase, outcome: &str) {
    let snapshot = SnapshotKind::GitCommit
        .snapshot(&case.head)
        .expect("valid snapshot");
    let id = attestation_id_for(&snapshot, CI_GREEN, W1);
    let mut hand_written = attestation_data(CI_GREEN, W1, outcome, outcome != "failed");
    hand_written["note"] = json!(MANUAL_NOTE);
    forge_more(
        &case.project,
        agent_author(),
        vec![with_snapshot(
            node_item(&id, "attestation", hand_written),
            &snapshot,
        )],
    );
}

fn answer_ci(case: &mut MergeCase, conclusion: &str) {
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("build", "COMPLETED", conclusion)],
            })
            .to_string(),
        ),
    );
}

fn only_ci_attestation(case: &MergeCase) -> Value {
    let attestations = case.list("attestation");
    let items = attestations["items"].as_array().expect("nodes array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["data"]["check"], json!(CI_GREEN));

    items[0].clone()
}

fn check_run_json(name: &str, status: &str, conclusion: &str) -> Value {
    json!({
        "__typename": "CheckRun",
        "name": name,
        "status": status,
        "conclusion": conclusion,
    })
}

fn graphql_required(head: &str, items: &[(&str, bool)]) -> Value {
    let nodes: Vec<Value> = items
        .iter()
        .map(|(name, required)| json!({ "__typename": "CheckRun", "name": name, "isRequired": required }))
        .collect();
    json!([{
        "data": {
            "repository": {
                "pullRequest": {
                    "commits": {
                        "nodes": [{
                            "commit": {
                                "oid": head,
                                "statusCheckRollup": { "contexts": { "nodes": nodes } }
                            }
                        }]
                    }
                }
            }
        }
    }])
}

#[test]
fn it_should_stop_before_ci_when_a_before_merge_check_fails() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    let checks_dir = case.project.dir().join(".omhl/checks");
    fs::create_dir_all(&checks_dir).expect("checks dir created");
    fs::write(
        checks_dir.join("lint.toml"),
        "when = { vocabulary = \"closed\", event = \"before-merge\" }\nhow = \"Run lint.\"\nblocking = true\nrun = [\"false\"]\ntimeout_secs = 10\nexpect = [{ exit = 0, outcome = \"passed\" }, { exit = 1, outcome = \"failed\" }]\n",
    )
    .expect("check file written");
    git_ok(case.project.dir(), &["add", "-A"]);
    git_ok(case.project.dir(), &["commit", "-q", "-m", "add check"]);
    let head = git_ok(case.project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "OPEN", &head, "main", false)]).to_string()),
    );
    let (load_code, _, load_err) = run_cli_at(
        case.project.dir(),
        case.project.xdg(),
        false,
        &["--format", "json", "load"],
        "",
    );
    assert_eq!(load_code, ExitCode::SUCCESS, "{load_err}");

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("failing before-merge check stops merge");

    assert_eq!(error["error"]["code"], json!("checks-failed"));
    let calls = case.calls();
    assert_eq!(calls.len(), 5);
    assert_eq!(
        calls[4].argv,
        vec![
            "gh",
            "repo",
            "view",
            "github.com/acme/widgets",
            "--json",
            "defaultBranchRef",
        ]
    );
}

#[test]
fn it_should_attest_passed_with_warning_when_no_ci_contexts_exist_and_require_ci_is_false() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("merge succeeds without CI when require_ci is false");

    assert_eq!(result["work_item"], json!(W1));
    let attestations = case.list("attestation");
    let items = attestations["items"].as_array().expect("nodes array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["data"]["check"], json!(CI_GREEN));
    assert_eq!(items[0]["data"]["outcome"], json!("passed_with_warning"));
    assert_eq!(items[0]["data"]["note"], json!("no CI seen at that SHA"));
}

#[test]
fn it_should_refuse_with_ci_required_missing_when_no_ci_contexts_exist_and_require_ci_is_true() {
    let case = MergeCase::new(Some(PROVIDER_REQUIRE_CI));

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("missing CI with require_ci=true is refused");

    assert_eq!(error["error"]["code"], json!("ci-required-missing"));
    assert_eq!(
        case.list("attestation")["items"].as_array().map(Vec::len),
        Some(0)
    );
}

#[test]
fn it_should_refuse_with_ci_running_even_with_force_note() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("build", "IN_PROGRESS", "")],
            })
            .to_string(),
        ),
    );

    let error = case
        .merge(W1, Strategy::Merge, Some("owner approved"))
        .expect_err("running CI is refused even with force");

    assert_eq!(error["error"]["code"], json!("ci-running"));
}

#[test]
fn it_should_refuse_with_ci_not_green_for_required_red_check_even_with_force() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("test", "COMPLETED", "FAILURE")],
            })
            .to_string(),
        ),
    );
    case.gh.set(
        "graphql",
        ok_report(&graphql_required(&case.head, &[("test", true)]).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, Some("owner approved"))
        .expect_err("required red check is refused even with force");

    assert_eq!(error["error"]["code"], json!("ci-not-green"));
}

#[test]
fn it_should_refuse_with_ci_not_green_for_red_check_of_unknown_requiredness_even_with_force() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("unknown-check", "COMPLETED", "FAILURE")],
            })
            .to_string(),
        ),
    );

    let error = case
        .merge(W1, Strategy::Merge, Some("owner approved"))
        .expect_err("unknown-requiredness red check is refused even with force");

    assert_eq!(error["error"]["code"], json!("ci-not-green"));
}

#[test]
fn it_should_refuse_with_ci_not_green_for_non_required_red_check_without_force() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("lint", "COMPLETED", "FAILURE")],
            })
            .to_string(),
        ),
    );
    case.gh.set(
        "graphql",
        ok_report(&graphql_required(&case.head, &[("lint", false)]).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("non-required red check without force is refused");

    assert_eq!(error["error"]["code"], json!("ci-not-green"));
}

#[test]
fn it_should_attest_passed_with_warning_and_not_force_close_for_non_required_red_with_force() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("lint", "COMPLETED", "FAILURE")],
            })
            .to_string(),
        ),
    );
    case.gh.set(
        "graphql",
        ok_report(&graphql_required(&case.head, &[("lint", false)]).to_string()),
    );

    let result = case
        .merge(W1, Strategy::Merge, Some("owner approved"))
        .expect("non-required red check with force succeeds");

    let attestations = case.list("attestation");
    let items = attestations["items"].as_array().expect("nodes array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["data"]["outcome"], json!("passed_with_warning"));
    assert_eq!(
        items[0]["data"]["note"],
        json!(
            "red CI checks not required by branch protection: lint; owner authorization: owner approved"
        )
    );
    assert_eq!(
        &result["steps"].as_array().expect("steps array")[..8],
        &[
            json!({ "step": "lookup", "result": "done" }),
            json!({ "step": "head", "result": "done" }),
            json!({ "step": "base", "result": "done", "expected": "main", "actual": "main" }),
            json!({ "step": "checks", "result": "done" }),
            json!({ "step": "ci", "result": "passed_with_warning", "forced": ["lint"] }),
            json!({ "step": "gate", "result": "passed", "overridden": [] }),
            json!({ "step": "merge", "result": "done" }),
            json!({ "step": "close", "result": "done" }),
        ]
    );
}

#[test]
fn it_should_ignore_prior_hand_written_ci_green_attestation_and_write_fresh_one() {
    let case = MergeCase::new(Some(PROVIDER_ON));
    forge_manual_ci_attestation(&case, "failed");

    case.merge(W1, Strategy::Merge, None)
        .expect("merge succeeds with fresh CI");

    let calls = case.calls();
    assert_eq!(calls.len(), 8);
    assert_eq!(
        calls[5].argv,
        vec![
            "gh",
            "pr",
            "view",
            "42",
            "--repo",
            "github.com/acme/widgets",
            "--json",
            "headRefOid,statusCheckRollup",
        ]
    );
    let attestations = case.list("attestation");
    let items = attestations["items"].as_array().expect("nodes array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["data"]["outcome"], json!("passed_with_warning"));
    assert_eq!(items[0]["data"]["note"], json!("no CI seen at that SHA"));
}

#[test]
fn it_should_replace_a_manual_passed_attestation_with_the_passed_outcome_read_from_green_ci() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    answer_ci(&mut case, "SUCCESS");
    forge_manual_ci_attestation(&case, "passed");

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("merge goes on over the manual attestation");

    assert_eq!(result["work_item"], json!(W1));
    let attestation = only_ci_attestation(&case);
    assert_eq!(attestation["data"]["outcome"], json!("passed"));
    assert_ne!(attestation["data"]["note"], json!(MANUAL_NOTE));
}

#[test]
fn it_should_replace_a_manual_passed_with_warning_attestation_with_the_passed_outcome_read_from_green_ci()
 {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    answer_ci(&mut case, "SUCCESS");
    forge_manual_ci_attestation(&case, "passed_with_warning");

    case.merge(W1, Strategy::Merge, None)
        .expect("merge goes on over the manual attestation");

    let attestation = only_ci_attestation(&case);
    assert_eq!(attestation["data"]["outcome"], json!("passed"));
    assert_eq!(attestation["data"]["ok"], json!(true));
}

#[test]
fn it_should_replace_a_manual_passed_attestation_with_passed_with_warning_when_no_ci_is_seen_and_require_ci_is_off()
 {
    let case = MergeCase::new(Some(PROVIDER_ON));
    forge_manual_ci_attestation(&case, "passed");

    case.merge(W1, Strategy::Merge, None)
        .expect("merge goes on without CI when require_ci is off");

    let attestation = only_ci_attestation(&case);
    assert_eq!(attestation["data"]["outcome"], json!("passed_with_warning"));
    assert_eq!(attestation["data"]["note"], json!("no CI seen at that SHA"));
}

#[test]
fn it_should_refuse_with_ci_not_green_and_keep_the_manual_passed_attestation_when_ci_is_red() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    answer_ci(&mut case, "FAILURE");
    forge_manual_ci_attestation(&case, "passed");
    let before = case.list("attestation");

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("red CI is refused whatever the manual attestation says");

    assert_eq!(error["error"]["code"], json!("ci-not-green"));
    assert_eq!(case.list("attestation"), before);
    assert_eq!(
        only_ci_attestation(&case)["data"]["note"],
        json!(MANUAL_NOTE)
    );
}

#[test]
fn it_should_refuse_as_ci_required_missing_and_keep_the_manual_attestation_when_require_ci_is_on() {
    let case = MergeCase::new(Some(PROVIDER_REQUIRE_CI));
    forge_manual_ci_attestation(&case, "passed");
    let before = case.list("attestation");

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("missing CI with require_ci=true is refused");

    assert_eq!(error["error"]["code"], json!("ci-required-missing"));
    assert_eq!(case.list("attestation"), before);
    assert_eq!(
        only_ci_attestation(&case)["data"]["note"],
        json!(MANUAL_NOTE)
    );
}

#[test]
fn it_should_refuse_with_close_refused_without_ci_attestation_or_gh_merge() {
    let case = MergeCase::with_origin(Some(PROVIDER_ON), ORIGIN, "feat");

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("failing refuse question stops merge before CI attestation and gh merge");

    assert_eq!(error["error"]["code"], json!("close-refused"));
    assert_eq!(
        case.list("attestation")["items"].as_array().map(Vec::len),
        Some(0)
    );
    let calls = case.calls();
    assert_eq!(calls.len(), 6);
    assert_eq!(
        calls[5].argv,
        vec![
            "gh",
            "pr",
            "view",
            "42",
            "--repo",
            "github.com/acme/widgets",
            "--json",
            "headRefOid,statusCheckRollup",
        ]
    );
}

#[test]
fn it_should_refuse_with_close_warnings_and_record_nothing_when_only_warn_question_fails() {
    let case = MergeCase::with_items(
        Some(PROVIDER_ON),
        vec![node_item(
            "decisions.d1",
            "decision",
            decision_data("Use SQLite", Some(W1)),
        )],
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("failing warn question without force is refused");

    assert_eq!(error["error"]["code"], json!("close-warnings"));
    assert_eq!(
        case.list("attestation")["items"].as_array().map(Vec::len),
        Some(0)
    );
}

#[test]
fn it_should_skip_gh_merge_and_return_merge_pending_without_attestation_when_auto_merge_is_on() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "OPEN", &case.head, "main", true)]).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("auto-merge returns merge-pending");

    assert_eq!(error["error"]["code"], json!("merge-pending"));
    assert_eq!(
        case.list("attestation")["items"].as_array().map(Vec::len),
        Some(0)
    );
    let calls = case.calls();
    assert_eq!(calls.len(), 6);
}

#[test]
fn it_should_attest_ci_then_call_gh_pr_merge_with_match_head_commit_and_merge_strategy() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("default merge succeeds");

    assert_eq!(result["pull_request"]["strategy"], json!("merge"));
    let merge_call = case
        .calls()
        .into_iter()
        .find(|call| {
            call.argv.starts_with(&[
                "gh".to_owned(),
                "pr".to_owned(),
                "merge".to_owned(),
                "42".to_owned(),
            ])
        })
        .expect("gh pr merge 42 was called");
    assert_eq!(
        merge_call.argv,
        vec![
            "gh",
            "pr",
            "merge",
            "42",
            "--repo",
            "github.com/acme/widgets",
            "--match-head-commit",
            case.head.as_str(),
            "--merge",
        ]
    );
}

#[test]
fn it_should_pass_squash_flag_to_gh_pr_merge() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let result = case
        .merge(W1, Strategy::Squash, None)
        .expect("squash merge succeeds");

    assert_eq!(result["pull_request"]["strategy"], json!("squash"));
    let merge_call = case
        .calls()
        .into_iter()
        .find(|call| {
            call.argv.starts_with(&[
                "gh".to_owned(),
                "pr".to_owned(),
                "merge".to_owned(),
                "42".to_owned(),
            ])
        })
        .expect("gh pr merge 42 was called");
    assert!(merge_call.argv.contains(&"--squash".to_owned()));
}

#[test]
fn it_should_pass_rebase_flag_to_gh_pr_merge() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let result = case
        .merge(W1, Strategy::Rebase, None)
        .expect("rebase merge succeeds");

    assert_eq!(result["pull_request"]["strategy"], json!("rebase"));
    let merge_call = case
        .calls()
        .into_iter()
        .find(|call| {
            call.argv.starts_with(&[
                "gh".to_owned(),
                "pr".to_owned(),
                "merge".to_owned(),
                "42".to_owned(),
            ])
        })
        .expect("gh pr merge 42 was called");
    assert!(merge_call.argv.contains(&"--rebase".to_owned()));
}

#[test]
fn it_should_reject_squash_together_with_rebase_with_usage_exit_code() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let (code, stdout, stderr) = run_cli_at(
        case.project.dir(),
        case.project.xdg(),
        false,
        &["merge", W1, "--squash", "--rebase"],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr.lines().next(),
        Some("error: the argument '--squash' cannot be used with '--rebase'")
    );
}

#[test]
fn it_should_close_work_item_and_record_pull_request_node_atomically_when_merged() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("merge succeeds");

    assert_eq!(result["pull_request"]["id"], json!(PR_ID));
    assert_eq!(case.get(W1)["data"]["status"], json!("closed"));
    assert_eq!(case.get(PR_ID)["data"]["merge_commit"], json!(MERGE_COMMIT));
}

#[test]
fn it_should_keep_the_solo_flow_of_the_work_item_closed_by_the_merge() {
    let data = json!({ "title": "t", "status": "open", "type": "chore", "flow": "solo" });
    let case = MergeCase::with_work_item_data(Some(PROVIDER_ON), data.clone());
    let open = case.get(W1)["data"].clone();
    assert_eq!(open, data);

    case.merge(W1, Strategy::Merge, None)
        .expect("merge succeeds");

    let closed = case.get(W1)["data"].clone();
    assert_eq!(closed["status"], json!("closed"));
    assert_eq!(closed["flow"], json!("solo"));
}

#[test]
fn it_should_refuse_with_base_mismatch_and_keep_item_open_and_attestation_when_merged_into_other_base()
 {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "state",
        ok_report(&state_json("MERGED", &case.head, "develop", Some(MERGE_COMMIT)).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("merged into other base is refused");

    assert_eq!(error["error"]["code"], json!("pull-request-base-mismatch"));
    assert_eq!(case.get(W1)["data"]["status"], json!("open"));
    assert_eq!(
        case.list("attestation")["items"].as_array().map(Vec::len),
        Some(1)
    );
}

#[test]
fn it_should_return_merge_pending_without_pr_node_when_reread_is_still_open() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "state",
        ok_report(&state_json("OPEN", &case.head, "main", None).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("still-open PR returns merge-pending");

    assert_eq!(error["error"]["code"], json!("merge-pending"));
    assert_eq!(case.get(W1)["data"]["status"], json!("open"));
    assert_eq!(
        case.list("pull-request")["items"].as_array().map(Vec::len),
        Some(0)
    );
}

#[test]
fn it_should_refuse_with_merge_refused_when_reread_is_closed_without_merge() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "state",
        ok_report(&state_json("CLOSED", &case.head, "main", None).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("closed without merge is refused");

    assert_eq!(error["error"]["code"], json!("merge-refused"));
}

#[test]
fn it_should_refuse_with_merge_refused_when_reread_is_merged_at_another_commit() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    let other_sha = "1".repeat(40);
    case.gh.set(
        "state",
        ok_report(&state_json("MERGED", &other_sha, "main", Some(MERGE_COMMIT)).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("merged at another commit is refused");

    assert_eq!(error["error"]["code"], json!("merge-refused"));
}

#[test]
fn it_should_close_when_gh_merge_fails_but_reread_shows_merged_at_head() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set("merge", err_report(1, "transient error"));

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("reread MERGED at HEAD still closes");

    assert_eq!(result["work_item"], json!(W1));
    assert_eq!(case.get(W1)["data"]["status"], json!("closed"));
}

#[test]
fn it_should_refuse_with_merge_refused_showing_gh_error_first_when_both_merge_and_reread_fail() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set("merge", err_report(1, "merge boom"));
    case.gh.set("state", err_report(1, "network down"));

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("both failing returns merge-refused");

    assert_eq!(error["error"]["code"], json!("merge-refused"));
    assert_eq!(
        error["error"]["message"],
        json!(
            "GitHub did not merge the pull request: merge boom; the state read that followed also failed: probe-failed at /snapshot: gh failed: network down"
        )
    );
}

#[test]
fn it_should_refuse_a_timed_out_merge_call_with_a_readable_message() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "merge",
        Ok(RunReport {
            exit_code: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
            timed_out: true,
            truncated: false,
            duration: Duration::from_secs(30),
        }),
    );
    case.gh.set(
        "state",
        ok_report(&state_json("OPEN", &case.head, "main", None).to_string()),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("a timed out merge call that left the PR open is refused");

    assert_eq!(error["error"]["code"], json!("merge-refused"));
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("timed out"), "{message}");
    for debug in ["{", "Failed {", "Timeout"] {
        assert!(!message.contains(debug), "{debug} in {message}");
    }
}

#[test]
fn it_should_resume_on_already_merged_pr_skipping_checks_ci_and_gh_merge_without_strategy() {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    let snapshot = SnapshotKind::GitCommit
        .snapshot(&case.head)
        .expect("valid snapshot");
    forge_more(
        &case.project,
        agent_author(),
        vec![attestation_item(&snapshot, CI_GREEN, W1)],
    );
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "MERGED", &case.head, "main", false)]).to_string()),
    );
    case.gh.set(
        "state",
        ok_report(&state_json("MERGED", &case.head, "main", Some(MERGE_COMMIT)).to_string()),
    );

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("resume on merged PR succeeds");

    assert!(result["pull_request"].get("strategy").is_none());
    assert_eq!(
        &result["steps"].as_array().expect("steps array")[..8],
        &[
            json!({ "step": "lookup", "result": "done" }),
            json!({ "step": "head", "result": "done" }),
            json!({ "step": "base", "result": "done", "expected": "main", "actual": "main" }),
            json!({ "step": "checks", "result": "skipped" }),
            json!({ "step": "ci", "result": "skipped" }),
            json!({ "step": "gate", "result": "passed", "overridden": [] }),
            json!({ "step": "merge", "result": "skipped" }),
            json!({ "step": "close", "result": "done" }),
        ]
    );
    let calls = case.calls();
    assert_eq!(calls.len(), 6);
    assert_eq!(
        calls[5].argv,
        vec![
            "gh",
            "pr",
            "view",
            "42",
            "--repo",
            "github.com/acme/widgets",
            "--json",
            "state,autoMergeRequest,baseRefName,headRefOid,mergeCommit",
        ]
    );
}

#[test]
fn it_should_refuse_with_pull_request_record_exists_and_not_overwrite_or_close() {
    let case = MergeCase::with_items(
        Some(PROVIDER_ON),
        vec![node_item(
            PR_ID,
            "pull-request",
            json!({
                "title": "PR 42",
                "status": "open",
                "provider": "github",
                "repo": "acme/widgets",
                "number": 42,
                "branch": W1_BRANCH,
                "merge_commit": "0".repeat(40),
            }),
        )],
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("existing PR record is refused");

    assert_eq!(error["error"]["code"], json!("pull-request-record-exists"));
    assert_eq!(case.get(W1)["data"]["status"], json!("open"));
    assert_eq!(
        case.get(PR_ID)["data"]["merge_commit"],
        json!("0".repeat(40))
    );
}

#[test]
fn it_should_record_owner_repo_for_github_com() {
    let case = MergeCase::new(Some(PROVIDER_ON));

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("github.com merge succeeds");

    assert_eq!(result["pull_request"]["repo"], json!("acme/widgets"));
}

#[test]
fn it_should_record_host_owner_repo_for_custom_host() {
    let case = MergeCase::with_origin(
        Some("version = 1\n\n[provider]\nname = \"github\"\nhost = \"git.example.com\"\n"),
        "https://git.example.com/acme/widgets.git",
        "chore",
    );

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("enterprise host merge succeeds");

    assert_eq!(
        result["pull_request"]["repo"],
        json!("git.example.com/acme/widgets")
    );
}

// O CI de um PR já mergeado sem a attestation

/// O PR 42 `MERGED` no `HEAD` com a base `main`, sem nenhuma attestation de CI gravada.
fn merged_pull_request_without_attestation() -> MergeCase {
    let mut case = MergeCase::new(Some(PROVIDER_ON));
    case.gh.set(
        "list",
        ok_report(&json!([pr_json(42, "MERGED", &case.head, "main", false)]).to_string()),
    );
    assert_eq!(
        case.list("attestation")["items"].as_array().map(Vec::len),
        Some(0)
    );

    case
}

#[test]
fn it_should_read_green_ci_and_close_a_merged_pull_request_without_the_ci_attestation() {
    let mut case = merged_pull_request_without_attestation();
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("build", "COMPLETED", "SUCCESS")],
            })
            .to_string(),
        ),
    );

    let result = case
        .merge(W1, Strategy::Merge, None)
        .expect("green CI on a merged PR closes the work item");

    assert_eq!(
        result["steps"].as_array().expect("steps array")[4],
        json!({ "step": "ci", "result": "passed", "forced": [] })
    );
    assert_eq!(
        result["steps"].as_array().expect("steps array")[7],
        json!({ "step": "close", "result": "done" })
    );
    let attestations = case.list("attestation")["items"]
        .as_array()
        .cloned()
        .expect("attestations array");
    assert_eq!(attestations.len(), 1);
    assert_eq!(attestations[0]["data"]["check"], json!(CI_GREEN));
    assert_eq!(attestations[0]["data"]["outcome"], json!("passed"));
    assert_eq!(case.get(W1)["data"]["status"], json!("closed"));
    assert!(
        !case.calls().iter().any(|call| call.argv.starts_with(&[
            "gh".to_owned(),
            "pr".to_owned(),
            "merge".to_owned(),
            "42".to_owned(),
        ])),
        "gh pr merge ran on an already merged pull request"
    );
}

fn assert_no_ci_attestation_and_item_open(case: &MergeCase) {
    assert_eq!(
        case.list("attestation")["items"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(case.get(W1)["data"]["status"], json!("open"));
}

#[test]
fn it_should_refuse_with_ci_running_on_a_merged_pull_request_without_the_ci_attestation() {
    let mut case = merged_pull_request_without_attestation();
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("build", "IN_PROGRESS", "")],
            })
            .to_string(),
        ),
    );

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("running CI on a merged PR is refused");

    assert_eq!(error["error"]["code"], json!("ci-running"));
    assert_eq!(
        error["error"]["details"][0]["next_step"],
        json!("wait for the CI to finish and run omhl merge again")
    );
    assert_no_ci_attestation_and_item_open(&case);
}

#[test]
fn it_should_refuse_with_probe_failed_when_the_ci_cannot_be_read_on_a_merged_pull_request() {
    let mut case = merged_pull_request_without_attestation();
    case.gh
        .set("checks", err_report(1, "gh: connection refused"));

    let error = case
        .merge(W1, Strategy::Merge, None)
        .expect_err("a failed CI read on a merged PR is refused");

    assert_eq!(error["error"]["code"], json!("probe-failed"));
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("gh: connection refused")),
        "{error}"
    );
    assert_no_ci_attestation_and_item_open(&case);
}

#[test]
fn it_should_refuse_with_ci_not_green_on_a_merged_pull_request_even_with_force() {
    let mut case = merged_pull_request_without_attestation();
    case.gh.set(
        "checks",
        ok_report(
            &json!({
                "headRefOid": case.head,
                "statusCheckRollup": [check_run_json("test", "COMPLETED", "FAILURE")],
            })
            .to_string(),
        ),
    );
    case.gh.set(
        "graphql",
        ok_report(&graphql_required(&case.head, &[("test", true)]).to_string()),
    );

    let error = case
        .merge(
            W1,
            Strategy::Merge,
            Some("owner approved merging with test red"),
        )
        .expect_err("red CI on a merged PR is refused even with --force");

    assert_eq!(error["error"]["code"], json!("ci-not-green"));
    let next = error["error"]["details"][0]["next_step"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let close = next
        .find("omhl close")
        .expect("the next step names omhl close");
    let base = next.find("--base").expect("the next step names --base");
    let failed_delivery = next
        .find("omhl close --failed-delivery --note")
        .expect("the next step names the failed delivery close");

    assert!(close < base && base < failed_delivery, "{next}");
    assert!(!next.contains("--force"), "{next}");
    assert_no_ci_attestation_and_item_open(&case);
}
