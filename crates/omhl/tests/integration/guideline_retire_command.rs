use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::git::{commit_marker, git_ok};
use support::guideline_retire::{REASON, no_destination_warning};
use support::hook::json_line;
use support::inproc::run_cli_at;
use tempfile::TempDir;

const GUIDELINE_ID: &str = "guidelines.brief";
const GUIDELINE_TOML: &str = "kind = \"business\"\ntext = \"Keep briefs concise.\"\n";

fn get_guideline(sub: &Path, xdg: &Path) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        sub,
        xdg,
        false,
        &["--format", "json", "get", GUIDELINE_ID],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    json_line(&stdout)
}

#[derive(Clone, Copy)]
enum FileLocation {
    WorkingTree,
    OriginMain,
    Gone,
}

fn setup_nested_repo(location: FileLocation) -> (TempDir, PathBuf, TempDir) {
    let outer = TempDir::new().expect("outer dir created");
    let xdg = TempDir::new().expect("xdg dir created");
    let bare = TempDir::new().expect("bare remote created");
    let sub = outer.path().join("sub");
    fs::create_dir_all(sub.join(".omhl/guidelines")).expect("nested guidelines dir created");
    fs::write(sub.join(".omhl.toml"), "version = 1\ntenant = \"acme\"\n").expect("marker written");
    let gfile = sub.join(".omhl/guidelines/brief.toml");
    fs::write(&gfile, GUIDELINE_TOML).expect("guideline written");

    commit_marker(outer.path());

    let (load_code, _, load_err) =
        run_cli_at(&sub, xdg.path(), false, &["--format", "json", "load"], "");
    assert_eq!(load_code, ExitCode::SUCCESS, "{load_err}");

    if matches!(location, FileLocation::Gone) {
        fs::remove_file(&gfile).expect("guideline removed before push");
        git_ok(outer.path(), &["add", "-A"]);
        git_ok(outer.path(), &["commit", "-q", "-m", "drop guideline"]);
    }

    let bare_arg = bare.path().to_string_lossy().into_owned();
    git_ok(bare.path(), &["init", "--bare", "-q", "-b", "main"]);
    git_ok(outer.path(), &["remote", "add", "origin", &bare_arg]);
    git_ok(outer.path(), &["push", "-q", "origin", "main"]);
    git_ok(outer.path(), &["fetch", "-q", "origin", "main"]);

    if matches!(location, FileLocation::OriginMain) {
        fs::remove_file(&gfile).expect("guideline removed locally");
    }

    (outer, sub, xdg)
}

#[test]
fn it_should_retire_guideline_in_nested_root_when_file_exists_in_working_tree() {
    let (_outer, sub, xdg) = setup_nested_repo(FileLocation::WorkingTree);

    let (code, stdout, stderr) = run_cli_at(
        &sub,
        xdg.path(),
        false,
        &[
            "--format",
            "json",
            "guideline",
            "retire",
            GUIDELINE_ID,
            "--reason",
            REASON,
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retired": GUIDELINE_ID,
            "superseded_by": null,
            "reason": REASON,
            "warnings": no_destination_warning(),
        })
    );
    assert_eq!(
        get_guideline(&sub, xdg.path())["node"]["data"]["force"],
        json!("retired")
    );
}

#[test]
fn it_should_retire_guideline_in_nested_root_when_file_exists_in_origin_main() {
    let (_outer, sub, xdg) = setup_nested_repo(FileLocation::OriginMain);

    let (code, stdout, stderr) = run_cli_at(
        &sub,
        xdg.path(),
        false,
        &[
            "--format",
            "json",
            "guideline",
            "retire",
            GUIDELINE_ID,
            "--reason",
            REASON,
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retired": GUIDELINE_ID,
            "superseded_by": null,
            "reason": REASON,
            "warnings": no_destination_warning(),
        })
    );
    assert_eq!(
        get_guideline(&sub, xdg.path())["node"]["data"]["force"],
        json!("retired")
    );
}

#[test]
fn it_should_retire_guideline_in_nested_root_when_file_is_gone_everywhere() {
    let (_outer, sub, xdg) = setup_nested_repo(FileLocation::Gone);

    let (code, stdout, stderr) = run_cli_at(
        &sub,
        xdg.path(),
        false,
        &[
            "--format",
            "json",
            "guideline",
            "retire",
            GUIDELINE_ID,
            "--reason",
            REASON,
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retired": GUIDELINE_ID,
            "superseded_by": null,
            "reason": REASON,
            "warnings": no_destination_warning(),
        })
    );
}
