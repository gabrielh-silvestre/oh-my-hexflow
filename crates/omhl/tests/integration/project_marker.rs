use std::fs;
use std::process::ExitCode;

use crate::support;
use serde_json::json;
use support::hook::{json_line, pre_tool_use};
use support::inproc::run_cli_at;
use support::project::Project;
use tempfile::TempDir;

const CANARY: &str = "CANARY-secret-9b2a";
const INVALID_MARKER_CONTENT: &str = "version = 99\ntenant = \"acme\"\n";

fn empty_load_dry_run_report(tenant: &str) -> serde_json::Value {
    json!({
        "tenant": tenant,
        "dry_run": true,
        "created": [],
        "revised": [],
        "unchanged": [],
        "skipped": [],
        "relations_created": [],
        "orphans": [],
        "orphan_relations": [],
        "warnings": [],
    })
}

fn discover_project_at(
    start: &std::path::Path,
    xdg: &std::path::Path,
) -> (ExitCode, String, String) {
    run_cli_at(
        start,
        xdg,
        false,
        &["--format", "json", "load", "--dry-run"],
        "",
    )
}

#[test]
fn it_should_use_the_marker_of_the_start_directory() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = discover_project_at(project.dir(), project.xdg());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), empty_load_dry_run_report("acme"));
}

#[test]
fn it_should_use_the_marker_of_an_ancestor_when_the_start_directory_has_none() {
    let parent = Project::new("acme");
    let child = parent.dir().join("sub");
    fs::create_dir_all(&child).expect("child dir created");

    let (code, stdout, stderr) = discover_project_at(&child, parent.xdg());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), empty_load_dry_run_report("acme"));
}

#[test]
fn it_should_use_the_nearest_marker_when_the_start_directory_and_an_ancestor_both_have_one() {
    let parent = Project::new("outer");
    let child = parent.dir().join("sub");
    fs::create_dir_all(&child).expect("child dir created");
    fs::write(
        child.join(".omhl.toml"),
        "version = 1\ntenant = \"inner\"\n",
    )
    .expect("child marker written");

    let (code, stdout, stderr) = discover_project_at(&child, parent.xdg());

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), empty_load_dry_run_report("inner"));
}

#[test]
fn it_should_refuse_invalid_marker_with_invalid_marker_code_without_echoing_content() {
    let dir = TempDir::new().expect("project dir created");
    let xdg = TempDir::new().expect("xdg dir created");
    fs::write(
        dir.path().join(".omhl.toml"),
        format!("not = [valid {CANARY}"),
    )
    .expect("marker written");

    let (code, stdout, stderr) = run_cli_at(
        dir.path(),
        xdg.path(),
        false,
        &["--format", "json", "project"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(json_line(&stderr)["error"]["code"], json!("invalid-marker"));
    assert!(!stderr.contains(CANARY), "stderr: {stderr}");
}

#[test]
fn it_should_stop_at_invalid_nearest_marker_without_climbing_to_ancestor() {
    let parent = Project::new("acme");
    let child = parent.dir().join("sub");
    fs::create_dir_all(&child).expect("child dir created");
    fs::write(child.join(".omhl.toml"), INVALID_MARKER_CONTENT)
        .expect("invalid child marker written");

    let (code, stdout, stderr) = run_cli_at(
        &child,
        parent.xdg(),
        false,
        &["--format", "json", "project"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(json_line(&stderr)["error"]["code"], json!("invalid-marker"));
}

#[test]
fn it_should_skip_invalid_nearest_marker_in_spec_lock_and_use_valid_ancestor_marker() {
    let parent = Project::with_git("acme");
    let spec_dir = parent.dir().join(".omhl/specs/wi-w1__login");
    fs::create_dir_all(&spec_dir).expect("spec dir created");
    let part = spec_dir.join("part-01.md");
    fs::write(&part, "## Objective\n\nLogin.\n").expect("part written");
    fs::write(spec_dir.join(".frozen"), "").expect("freeze mark written");
    let child = parent.dir().join("sub");
    fs::create_dir_all(&child).expect("child dir created");
    fs::write(child.join(".omhl.toml"), INVALID_MARKER_CONTENT)
        .expect("invalid child marker written");
    let payload = pre_tool_use(
        "Write",
        Some(&child),
        &json!({ "file_path": part, "content": "changed\n" }),
    );

    let (code, stdout, stderr) = run_cli_at(
        &child,
        parent.xdg(),
        false,
        &["hook", "spec-lock"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let parsed = json_line(&stdout);
    assert_eq!(
        parsed["hookSpecificOutput"]["permissionDecision"],
        json!("deny")
    );
    let reason = parsed["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .expect("deny reason");
    assert!(reason.starts_with("spec-frozen:"), "reason: {reason}");
}

#[test]
fn it_should_report_invalid_marker_in_spec_lock_when_only_invalid_marker_exists() {
    let dir = TempDir::new().expect("dir created");
    let xdg = TempDir::new().expect("xdg created");
    fs::write(dir.path().join(".omhl.toml"), INVALID_MARKER_CONTENT)
        .expect("invalid marker written");
    let target = dir.path().join(".omhl/specs/wi-w1__login/part-01.md");
    let payload = pre_tool_use(
        "Write",
        Some(dir.path()),
        &json!({ "file_path": target, "content": "hi\n" }),
    );

    let (code, stdout, stderr) = run_cli_at(
        dir.path(),
        xdg.path(),
        false,
        &["hook", "spec-lock"],
        &payload,
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, "");
    assert_eq!(json_line(&stderr)["error"]["code"], json!("invalid-marker"));
}

#[test]
fn it_should_deny_spec_lock_edit_that_turns_valid_marker_invalid_with_marker_protected() {
    let project = Project::with_workflow(None);
    let marker = project.dir().join(".omhl.toml");
    let payload = pre_tool_use(
        "Write",
        Some(project.dir()),
        &json!({ "file_path": marker, "content": INVALID_MARKER_CONTENT }),
    );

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
                "permissionDecisionReason": format!(
                    "marker-protected: this edit would leave {} without a valid project marker, which the spec lock relies on; keep it a valid marker or ask the owner, and do not change it through any tool",
                    marker.display()
                ),
            }
        })
    );
}
