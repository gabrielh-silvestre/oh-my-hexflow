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

const GUIDELINE_ID: &str = "guidelines.tone";

/// Projeto em que o check ficou no lugar da diretiva aposentada.
fn project_with_check_as_destination() -> Project {
    let project = Project::with_git("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                CHECK_ID,
                "check",
                check_data("before-commit", "Run lint", true),
            ),
            node_item(
                GUIDELINE_ID,
                "guideline",
                json!({ "text": "Keep the code formatted", "kind": "business" }),
            ),
        ],
    );
    publish_origin_main(project.dir());
    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "guideline",
            "retire",
            GUIDELINE_ID,
            "--by",
            CHECK_ID,
            "--reason",
            "The check covers it",
        ],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    project
}

fn guideline_json(project: &Project) -> serde_json::Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["get", GUIDELINE_ID, "--format", "json"],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    json_line(&stdout)
}

#[test]
fn it_should_warn_that_the_retired_check_was_the_destination_of_a_guideline() {
    let project = project_with_check_as_destination();
    let before = guideline_json(&project);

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

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retired": CHECK_ID,
            "warnings": [{
                "code": "retired-check-was-destination",
                "guideline": GUIDELINE_ID,
                "message": "the check took the place of this guideline and nothing covers the rule now",
            }],
        })
    );
    assert_eq!(guideline_json(&project), before);
}

#[test]
fn it_should_print_the_warning_of_a_destination_check_in_the_default_text() {
    let project = project_with_check_as_destination();

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "retire", CHECK_ID, "--owner-override"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(
        stdout.trim_end(),
        "⚠ check retire · retired checks.lint · 1 warning\n- warning · retired-check-was-destination · guidelines.tone · the check took the place of this guideline and nothing covers the rule now"
    );
}
