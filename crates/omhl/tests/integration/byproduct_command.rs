use crate::support;

use std::fs;
use std::process::ExitCode;

use hexcore::AppendItem;
use omhl::byproduct::{ByproductHash, ByproductStore};
use omhl::ports::blob::BlobStore;
use serde_json::json;
use support::agent_author;
use support::checks::{blob_path, store_blob};
use support::forge::forge;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{
    acme, attestation_data, attestation_id_for, check_data, evaluated_attestation_id_for,
    node_item, with_snapshot, work_item_data,
};
use support::project::Project;
use support::snap;

const CHECK_ID: &str = "checks.lint";
const RUN_TESTS: &str = "checks.run-tests";
const W1: &str = "work-items.w1";

fn seed_attestation(project: &Project, hash: &str) {
    let mut data = attestation_data(CHECK_ID, W1, "failed", false);
    data["byproduct"] = json!(hash);
    forge(
        project,
        agent_author(),
        vec![
            node_item(
                CHECK_ID,
                "check",
                check_data("before-commit", "Run lint", true),
            ),
            node_item(W1, "work-item", work_item_data("task")),
            with_snapshot(
                node_item(
                    &attestation_id_for(&snap('a'), CHECK_ID, W1),
                    "attestation",
                    data,
                ),
                &snap('a'),
            ),
        ],
    );
}

fn run_tests_attestation(
    id: &str,
    snapshot: char,
    outcome: &str,
    hash: &ByproductHash,
) -> AppendItem {
    let mut data = attestation_data(RUN_TESTS, W1, outcome, outcome == "passed");
    data["byproduct"] = json!(hash.as_str());

    with_snapshot(node_item(id, "attestation", data), &snap(snapshot))
}

#[test]
fn it_should_refuse_byproduct_when_tail_is_above_500_before_any_lookup() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "byproduct",
            CHECK_ID,
            W1,
            "--tail",
            "501",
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
                "code": "invalid-arguments",
                "message": "tail must be between 1 and 500",
                "details": [{
                    "path": "/tail",
                    "code": "invalid-arguments",
                    "message": "tail must be between 1 and 500",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_byproduct_when_tail_is_zero_before_any_lookup() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--tail", "0", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-arguments",
                "message": "tail must be between 1 and 500",
                "details": [{
                    "path": "/tail",
                    "code": "invalid-arguments",
                    "message": "tail must be between 1 and 500",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_byproduct_when_work_item_exceeds_256_chars_before_any_lookup() {
    let project = Project::with_git("acme");
    let long_id = format!("work-items.{}", "a".repeat(250));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, &long_id, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-arguments",
                "message": "work_item must have at most 256 characters",
                "details": [{
                    "path": "/work_item",
                    "code": "invalid-arguments",
                    "message": "work_item must have at most 256 characters",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_byproduct_when_check_id_is_malformed() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", "Bad_Id", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("INVALID_INPUT"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/check"));
}

#[test]
fn it_should_refuse_byproduct_when_check_is_neither_native_nor_stored() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "check-not-found",
                "message": "check-not-found at /check",
                "details": [{
                    "path": "/check",
                    "code": "check-not-found",
                    "message": "check-not-found",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_byproduct_when_no_attestation_exists_for_the_pair() {
    let project = Project::with_git("acme");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(
                CHECK_ID,
                "check",
                check_data("before-commit", "Run lint", true),
            ),
            node_item(W1, "work-item", work_item_data("task")),
        ],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "attestation-not-found",
                "message": "no attestation exists for this check and work item",
                "details": [{
                    "path": "/work_item",
                    "code": "attestation-not-found",
                    "message": "no attestation exists for this check and work item",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_byproduct_when_the_blob_file_is_missing() {
    let project = Project::with_git("acme");
    let hash = store_blob(&project, b"ok\n", b"");
    seed_attestation(&project, hash.as_str());
    fs::remove_file(blob_path(&project, hash.as_str())).expect("blob file is removed");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "byproduct-missing",
                "message": "the attestation has no stored output",
                "details": [{
                    "path": "/work_item",
                    "code": "byproduct-missing",
                    "message": "the attestation has no stored output",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_byproduct_when_the_blob_has_a_bad_header() {
    let project = Project::with_git("acme");
    let store = BlobStore::new(&project.db_path(), &acme());
    let hash = store
        .put(b"not a byproduct header\n")
        .expect("raw blob stored");
    seed_attestation(&project, hash.as_str());

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "byproduct-missing",
                "message": "the attestation has no stored output",
                "details": [{
                    "path": "/work_item",
                    "code": "byproduct-missing",
                    "message": "the attestation has no stored output",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_byproduct_with_byproduct_corrupt_when_blob_bytes_do_not_match_hash() {
    let project = Project::with_git("acme");
    let hash = store_blob(&project, b"ok\n", b"");
    seed_attestation(&project, hash.as_str());
    fs::write(blob_path(&project, hash.as_str()), b"tampered\n").expect("tampered blob written");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "byproduct-corrupt",
                "message": "the stored output could not be read back intact",
                "details": [{
                    "path": "/work_item",
                    "code": "byproduct-corrupt",
                    "message": "the stored output could not be read back intact",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_byproduct_with_byproduct_unreadable_when_the_blob_cannot_be_opened() {
    let project = Project::with_git("acme");
    let hash = store_blob(&project, b"ok\n", b"");
    seed_attestation(&project, hash.as_str());
    let path = blob_path(&project, hash.as_str());
    let shard = path.parent().expect("the blob has a folder");
    // A file where the folder was fails the open for any user, root included.
    fs::remove_dir_all(shard).expect("blob folder is removed");
    fs::write(shard, b"not a folder\n").expect("file replaces the blob folder");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "byproduct-unreadable",
                "message": "the stored output file could not be read",
                "details": [{
                    "path": "/work_item",
                    "code": "byproduct-unreadable",
                    "message": "the stored output file could not be read",
                }],
            }
        })
    );
}

#[test]
fn it_should_redact_a_secret_when_reading_a_stored_blob() {
    let project = Project::with_git("acme");
    let hash = store_blob(&project, b"API_TOKEN=abcdef123456\n", b"");
    seed_attestation(&project, hash.as_str());

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": CHECK_ID,
            "work_item": W1,
            "outcome": "failed",
            "byproduct": hash.as_str(),
            "lines": ["API_TOKEN=[REDACTED]"],
        })
    );
}

#[test]
fn it_should_return_the_stdout_lines_before_the_stderr_lines() {
    let project = Project::with_git("acme");
    let hash = store_blob(&project, b"out1\nout2\n", b"err1\n");
    seed_attestation(&project, hash.as_str());

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": CHECK_ID,
            "work_item": W1,
            "outcome": "failed",
            "byproduct": hash.as_str(),
            "lines": ["out1", "out2", "err1"],
        })
    );
}

#[test]
fn it_should_return_only_the_last_lines_asked_by_tail() {
    let project = Project::with_git("acme");
    let hash = store_blob(&project, b"one\ntwo\nthree\n", b"");
    seed_attestation(&project, hash.as_str());

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--tail", "2", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": CHECK_ID,
            "work_item": W1,
            "outcome": "failed",
            "byproduct": hash.as_str(),
            "lines": ["two", "three"],
        })
    );
}

#[test]
fn it_should_return_the_last_50_lines_by_default() {
    let project = Project::with_git("acme");
    let stdout_bytes = format!("first\n{}", "x\n".repeat(50)).into_bytes();
    let hash = store_blob(&project, &stdout_bytes, b"");
    seed_attestation(&project, hash.as_str());

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": CHECK_ID,
            "work_item": W1,
            "outcome": "failed",
            "byproduct": hash.as_str(),
            "lines": vec!["x"; 50],
        })
    );
}

#[test]
fn it_should_cut_a_line_over_2000_chars_and_count_it() {
    let project = Project::with_git("acme");
    let stdout_bytes = format!("{}\n", "a".repeat(2001)).into_bytes();
    let hash = store_blob(&project, &stdout_bytes, b"");
    seed_attestation(&project, hash.as_str());

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": CHECK_ID,
            "work_item": W1,
            "outcome": "failed",
            "byproduct": hash.as_str(),
            "lines": ["a".repeat(2000)],
            "truncated_lines": 1,
        })
    );
}

#[test]
fn it_should_read_a_blob_stored_in_the_legacy_layout() {
    let project = Project::with_git("acme");
    let hash = store_blob(&project, b"ok\n", b"");
    seed_attestation(&project, hash.as_str());
    let legacy_dir = project.xdg().join("omhl/blobs").join(&hash.as_str()[..2]);
    fs::create_dir_all(&legacy_dir).expect("legacy folder is created");
    fs::rename(
        blob_path(&project, hash.as_str()),
        legacy_dir.join(hash.as_str()),
    )
    .expect("blob moves to the legacy layout");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", CHECK_ID, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": CHECK_ID,
            "work_item": W1,
            "outcome": "failed",
            "byproduct": hash.as_str(),
            "lines": ["ok"],
        })
    );
}

#[test]
fn it_should_ignore_a_failed_run_tests_attestation_of_an_older_snapshot() {
    let project = Project::with_git("acme");
    let first_hash = store_blob(&project, b"first\n", b"");
    let second_hash = store_blob(&project, b"second\n", b"");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(W1, "work-item", work_item_data("task")),
            run_tests_attestation(
                &attestation_id_for(&snap('a'), RUN_TESTS, W1),
                'a',
                "failed",
                &first_hash,
            ),
            run_tests_attestation(
                &attestation_id_for(&snap('b'), RUN_TESTS, W1),
                'b',
                "passed",
                &second_hash,
            ),
        ],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", RUN_TESTS, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": RUN_TESTS,
            "work_item": W1,
            "outcome": "passed",
            "byproduct": second_hash.as_str(),
            "lines": ["second"],
        })
    );
}

#[test]
fn it_should_select_the_latest_non_passed_run_tests_attestation_of_the_newest_snapshot() {
    let project = Project::with_git("acme");
    let first_hash = store_blob(&project, b"first\n", b"");
    let second_hash = store_blob(&project, b"second\n", b"");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(W1, "work-item", work_item_data("task")),
            run_tests_attestation(
                &attestation_id_for(&snap('a'), RUN_TESTS, W1),
                'a',
                "failed",
                &first_hash,
            ),
            run_tests_attestation(
                &evaluated_attestation_id_for(&snap('a'), RUN_TESTS, W1),
                'a',
                "passed",
                &second_hash,
            ),
        ],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", RUN_TESTS, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": RUN_TESTS,
            "work_item": W1,
            "outcome": "failed",
            "byproduct": first_hash.as_str(),
            "lines": ["first"],
        })
    );
}

#[test]
fn it_should_select_the_highest_seq_run_tests_attestation_when_all_passed() {
    let project = Project::with_git("acme");
    let first_hash = store_blob(&project, b"first\n", b"");
    let second_hash = store_blob(&project, b"second\n", b"");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(W1, "work-item", work_item_data("task")),
            run_tests_attestation(
                &attestation_id_for(&snap('a'), RUN_TESTS, W1),
                'a',
                "passed",
                &first_hash,
            ),
            run_tests_attestation(
                &evaluated_attestation_id_for(&snap('a'), RUN_TESTS, W1),
                'a',
                "passed",
                &second_hash,
            ),
        ],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", RUN_TESTS, W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "check": RUN_TESTS,
            "work_item": W1,
            "outcome": "passed",
            "byproduct": second_hash.as_str(),
            "lines": ["second"],
        })
    );
}
