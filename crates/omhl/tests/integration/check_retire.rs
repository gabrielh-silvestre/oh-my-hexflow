use crate::support;

use std::fs;
use std::process::ExitCode;

use serde_json::json;
use support::checks::write_check;
use support::forge::forge;
use support::git::publish_origin_main;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::loader_author;
use support::omhl::{check_data, node_item};
use support::project::Project;

const CHECK_ID: &str = "checks.lint";
const CHECK_TOML: &str =
    "blocking = true\nhow = \"Run lint\"\n\n[when]\nevent = \"before-commit\"\n";

fn seed_check(project: &Project) {
    forge(
        project,
        loader_author(),
        vec![node_item(
            CHECK_ID,
            "check",
            check_data("before-commit", "Run lint", true),
        )],
    );
}

#[test]
fn it_should_refuse_check_retire_for_an_invalid_semantic_id() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "retire", "Bad_Id", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("INVALID_INPUT"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/check"));
}

#[test]
fn it_should_refuse_check_retire_for_an_unknown_check_id() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "retire", CHECK_ID, "--format", "json"],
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
fn it_should_refuse_check_retire_for_an_already_retired_check() {
    let project = Project::with_git("acme");
    seed_check(&project);
    publish_origin_main(project.dir());
    // A forged retirement needs the record id of the check, which one forge call cannot know.
    run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "retire",
            CHECK_ID,
            "--owner-override",
            "--format",
            "json",
        ],
        "",
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "retire",
            CHECK_ID,
            "--owner-override",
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
fn it_should_refuse_check_retire_while_the_check_file_exists_in_the_working_tree() {
    let project = Project::with_git("acme");
    seed_check(&project);
    publish_origin_main(project.dir());
    write_check(&project, "lint", CHECK_TOML);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "retire",
            CHECK_ID,
            "--owner-override",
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
                "code": "check-not-orphaned",
                "message": "the check file still exists in the working tree or in origin/main",
                "details": [{
                    "path": "/check",
                    "code": "check-not-orphaned",
                    "message": "the check file still exists in the working tree or in origin/main",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_check_retire_while_the_check_file_still_exists_in_origin_main() {
    let project = Project::with_git("acme");
    seed_check(&project);
    write_check(&project, "lint", CHECK_TOML);
    publish_origin_main(project.dir());
    fs::remove_file(project.dir().join(".omhl/checks/lint.toml")).expect("check file removed");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "retire",
            CHECK_ID,
            "--owner-override",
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
                "code": "check-not-orphaned",
                "message": "the check file still exists in the working tree or in origin/main",
                "details": [{
                    "path": "/check",
                    "code": "check-not-orphaned",
                    "message": "the check file still exists in the working tree or in origin/main",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_check_retire_with_origin_main_unreadable_outside_git_and_record_nothing() {
    let project = Project::new("acme");
    seed_check(&project);
    let (_, before_verify, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["verify", "--format", "json"],
        "",
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "retire",
            CHECK_ID,
            "--owner-override",
            "--format",
            "json",
        ],
        "",
    );

    let (_, after_verify, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["verify", "--format", "json"],
        "",
    );
    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("origin-main-unreadable"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/check"));
    assert_eq!(json_line(&after_verify), json_line(&before_verify));
}

#[test]
fn it_should_refuse_check_retire_without_owner_override_and_keep_the_check_live() {
    let project = Project::with_git("acme");
    seed_check(&project);
    publish_origin_main(project.dir());
    let (_, check_before, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["get", CHECK_ID, "--format", "json"],
        "",
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "retire", CHECK_ID, "--format", "json"],
        "",
    );

    let (get_code, check_after, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["get", CHECK_ID, "--format", "json"],
        "",
    );
    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "check-loosening-refused",
                "message": "retiring a check is the owner's task, not the agent's",
                "details": [{
                    "path": "/check",
                    "code": "check-loosening-refused",
                    "message": "retiring a check is the owner's task, not the agent's",
                    "next_step": "ask the owner to retire it with --owner-override, run outside Claude Code",
                }],
            }
        })
    );
    assert_eq!(get_code, ExitCode::SUCCESS);
    assert_eq!(json_line(&check_after), json_line(&check_before));
}

#[test]
fn it_should_retire_an_orphan_check_with_owner_override_as_loader_and_keep_chain_valid() {
    let project = Project::with_git("acme");
    seed_check(&project);
    publish_origin_main(project.dir());

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "retire",
            CHECK_ID,
            "--owner-override",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "retired": CHECK_ID }));
    let (verify_code, verify_out, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["verify", "--format", "json"],
        "",
    );
    assert_eq!(verify_code, ExitCode::SUCCESS);
    assert_eq!(json_line(&verify_out)["ok"], json!(true));
    let (list_code, list_out, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["list", "--type", "check", "--format", "json"],
        "",
    );
    assert_eq!(list_code, ExitCode::SUCCESS);
    assert_eq!(json_line(&list_out)["items"], json!([]));
}
