use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::checks::{EVENT_COMMIT, write_check};
use support::forge::{forge, with_forged_hexlog};
use support::gate::{append_acme, relation_item, retirement_item};
use support::git::commit_marker;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::loader_author;
use support::omhl::{check_data, node_item};
use support::project::Project;

const ORPHAN_NOTE: &str = "NOTE: 1 check(s) have no file in this working tree: checks.orphan-check; if this branch or worktree predates the check, rebase it onto main (or restore the file); omhl check retire <id> is permanent for every clone and branch (the id never comes back), so run it only after the file removal is merged";

#[test]
fn it_should_refuse_unknown_after_target_and_write_nothing() {
    let project = Project::new("acme");
    write_check(
        &project,
        "a",
        &format!("{EVENT_COMMIT}how = \"Run A.\"\nblocking = true\nafter = [\"checks.missing\"]\n"),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "load"],
        "",
    );

    // a refused load prints nothing on stdout: only a read shows the store stayed empty
    let (list_code, listed, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "list", "--type", "check"],
        "",
    );
    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "extensions-invalid",
                "message": "extensions are invalid: 1 error(s) shown, 0 omitted; nothing was loaded",
                "details": [{
                    "path": ".omhl/checks/a.toml",
                    "code": "unknown-after-target",
                    "message": "checks.missing is not declared, native or live in the store",
                }],
            }
        })
    );
    assert_eq!(list_code, ExitCode::SUCCESS);
    assert_eq!(json_line(&listed), json!({ "items": [] }));
}

#[test]
fn it_should_warn_relation_retired_and_load_the_rest_when_after_relation_is_retired() {
    let project = Project::new("acme");
    write_check(
        &project,
        "b",
        &format!("{EVENT_COMMIT}how = \"Run B.\"\nblocking = true\n"),
    );
    write_check(
        &project,
        "a",
        &format!("{EVENT_COMMIT}how = \"Run A.\"\nblocking = true\nafter = [\"checks.b\"]\n"),
    );
    write_check(
        &project,
        "c",
        &format!("{EVENT_COMMIT}how = \"Run C.\"\nblocking = true\n"),
    );
    with_forged_hexlog(&project, |hexlog| {
        let stored = append_acme(
            hexlog,
            vec![
                node_item(
                    "checks.b",
                    "check",
                    check_data("before-commit", "Run B.", true),
                ),
                node_item(
                    "checks.a",
                    "check",
                    check_data("before-commit", "Run A.", true),
                ),
                relation_item("after", "checks.a", "checks.b"),
            ],
        );
        // the retirement names the record of the relation, so it takes a second append
        append_acme(
            hexlog,
            vec![retirement_item("after", "checks.a", "checks.b", &stored[2])],
        );
    });

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "load"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "tenant": "acme",
            "dry_run": false,
            "created": ["checks.c"],
            "revised": [],
            "unchanged": ["checks.a", "checks.b"],
            "skipped": [],
            "relations_created": [],
            "orphans": [],
            "orphan_relations": [],
            "warnings": [{
                "path": ".omhl/checks/a.toml",
                "code": "relation-retired",
                "message": "the relation to checks.b is retired; no relation planned",
            }],
        })
    );
}

#[test]
fn it_should_write_loosening_revision_when_owner_override_is_passed_outside_claude_code() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            "checks.lint",
            "check",
            check_data("before-commit", "Run lint.", true),
        )],
    );
    write_check(
        &project,
        "lint",
        &format!("{EVENT_COMMIT}how = \"Run lint.\"\nblocking = false\n"),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "load", "--owner-override"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "tenant": "acme",
            "dry_run": false,
            "created": [],
            "revised": ["checks.lint"],
            "unchanged": [],
            "skipped": [],
            "relations_created": [],
            "orphans": [],
            "orphan_relations": [],
            "warnings": [],
        })
    );
}

#[test]
fn it_should_refuse_owner_override_on_load_inside_claude_code_before_reading_stdin() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["--format", "json", "load", "--owner-override"],
        "{not-json",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "owner-override",
                "message": "--owner-override is for the owner, outside Claude Code; do not pass it in a command",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_owner_override_on_check_retire_inside_claude_code_before_reading_stdin() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &[
            "--format",
            "json",
            "check",
            "retire",
            "checks.lint",
            "--owner-override",
        ],
        "{not-json",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "owner-override",
                "message": "--owner-override is for the owner, outside Claude Code; do not pass it in a command",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_list_orphaned_checks_in_session_start_note_saying_retire_is_permanent() {
    let project = Project::new("acme");
    commit_marker(project.dir());
    forge(
        &project,
        loader_author(),
        vec![node_item(
            "checks.orphan-check",
            "check",
            check_data("before-commit", "Run check.", true),
        )],
    );
    let payload = json!({ "cwd": project.dir().to_string_lossy() }).to_string();

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "session-start"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let context = json_line(&stdout)["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext string")
        .to_owned();
    // the context ends with notices that depend on the machine, so only the note line is compared
    assert!(
        context.contains(&format!("\n{ORPHAN_NOTE}\n")),
        "context: {context}"
    );
}

const GUIDELINE_ORPHAN_NOTE: &str = "NOTE: 1 guideline(s) have no file in this working tree: guidelines.tone; if this branch or worktree predates the guideline, rebase it onto main (or restore the file)";

fn session_start_context(project: &Project) -> String {
    let payload = json!({ "cwd": project.dir().to_string_lossy() }).to_string();
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["hook", "session-start"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    json_line(&stdout)["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext string")
        .to_owned()
}

fn load_then_remove_guideline(project: &Project) {
    commit_marker(project.dir());
    let file = project.dir().join(".omhl/guidelines/tone.toml");
    std::fs::create_dir_all(file.parent().expect("guidelines dir")).expect("dir is created");
    std::fs::write(&file, "kind = \"business\"\ntext = \"Keep tone brief.\"\n")
        .expect("guideline file is written");
    let (code, _, stderr) = run_cli_at(project.dir(), project.xdg(), false, &["load"], "");
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    std::fs::remove_file(&file).expect("guideline file is removed");
}

#[test]
fn it_should_list_an_orphaned_guideline_in_the_session_start_note() {
    let project = Project::new("acme");
    load_then_remove_guideline(&project);

    let context = session_start_context(&project);

    assert!(
        context.contains(&format!("\n{GUIDELINE_ORPHAN_NOTE}\n")),
        "context: {context}"
    );
    assert!(!context.contains("check(s) have no file"), "{context}");
}

#[test]
fn it_should_keep_the_check_line_next_to_the_guideline_line_in_the_session_start_note() {
    let project = Project::new("acme");
    load_then_remove_guideline(&project);
    forge(
        &project,
        loader_author(),
        vec![node_item(
            "checks.orphan-check",
            "check",
            check_data("before-commit", "Run check.", true),
        )],
    );

    let context = session_start_context(&project);

    assert!(
        context.contains(&format!("\n{ORPHAN_NOTE}\n{GUIDELINE_ORPHAN_NOTE}\n")),
        "context: {context}"
    );
}
