use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::checks::{CHECK_TOML_MINIMAL, run_load};
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::project::Project;
use tempfile::TempDir;

fn seed_valid_checks(dir: &Path, count: usize) {
    fs::create_dir_all(dir).expect("target dir created");
    for index in 0..count {
        fs::write(
            dir.join(format!("item-{index:03}.toml")),
            CHECK_TOML_MINIMAL,
        )
        .expect("check file written");
    }
}

fn stored_checks(project: &Project) -> Value {
    let (_, stdout, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "list", "--type", "check"],
        "",
    );

    json_line(&stdout)
}

fn refusal(path: &str, code: &str, message: &str) -> Value {
    json!({
        "error": {
            "code": "extensions-invalid",
            "message": "extensions are invalid: 1 error(s) shown, 0 omitted; nothing was loaded",
            "details": [{ "path": path, "code": code, "message": message }],
        }
    })
}

fn report_with_warnings(warnings: &Value) -> Value {
    json!({
        "tenant": "acme",
        "dry_run": false,
        "created": [],
        "revised": [],
        "unchanged": [],
        "skipped": [],
        "relations_created": [],
        "orphans": [],
        "orphan_relations": [],
        "warnings": warnings,
    })
}

#[test]
fn it_should_return_empty_load_report_when_project_has_no_omhl_dir() {
    let project = Project::with_workflow(None);

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), report_with_warnings(&json!([])));
}

#[test]
fn it_should_refuse_symlinked_omhl_directory_and_write_nothing() {
    let project = Project::new("acme");
    let target = TempDir::new().expect("target dir created");
    // a valid check behind the link: following the link would store it
    seed_valid_checks(&target.path().join("checks"), 1);
    symlink(target.path(), project.dir().join(".omhl")).expect("symlink created");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(".omhl", "symlink", "entry is a symbolic link")
    );
    assert_eq!(stored_checks(&project), json!({ "items": [] }));
}

#[test]
fn it_should_refuse_symlinked_checks_directory() {
    let project = Project::new("acme");
    let target = TempDir::new().expect("target dir created");
    // a valid check behind the link: following the link would store it
    seed_valid_checks(target.path(), 1);
    fs::create_dir_all(project.dir().join(".omhl")).expect(".omhl created");
    symlink(target.path(), project.dir().join(".omhl/checks")).expect("symlink created");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(".omhl/checks", "symlink", "entry is a symbolic link")
    );
    assert_eq!(stored_checks(&project), json!({ "items": [] }));
}

#[test]
fn it_should_refuse_symlinked_guidelines_directory() {
    let project = Project::new("acme");
    let target = TempDir::new().expect("target dir created");
    // a valid check beside the link: a load that only skipped the link would store it
    seed_valid_checks(&project.dir().join(".omhl/checks"), 1);
    symlink(target.path(), project.dir().join(".omhl/guidelines")).expect("symlink created");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(".omhl/guidelines", "symlink", "entry is a symbolic link")
    );
    assert_eq!(stored_checks(&project), json!({ "items": [] }));
}

#[test]
fn it_should_refuse_regular_file_at_checks_directory_path() {
    let project = Project::new("acme");
    fs::create_dir_all(project.dir().join(".omhl")).expect(".omhl created");
    fs::write(project.dir().join(".omhl/checks"), "not a dir\n").expect("file written");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks",
            "not-regular-file",
            "entry is not a regular file or directory as expected"
        )
    );
}

#[test]
fn it_should_refuse_omhl_root_with_more_than_100_entries() {
    let project = Project::new("acme");
    seed_valid_checks(&project.dir().join(".omhl"), 101);

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl",
            "too-many-entries",
            "directory has more entries than allowed"
        )
    );
}

#[test]
fn it_should_refuse_checks_folder_with_more_than_100_entries() {
    let project = Project::new("acme");
    seed_valid_checks(&project.dir().join(".omhl/checks"), 101);

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks",
            "too-many-entries",
            "directory has more entries than allowed"
        )
    );
}

#[test]
fn it_should_refuse_guidelines_folder_with_more_than_100_entries() {
    let project = Project::new("acme");
    seed_valid_checks(&project.dir().join(".omhl/guidelines"), 101);

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/guidelines",
            "too-many-entries",
            "directory has more entries than allowed"
        )
    );
}

#[test]
fn it_should_warn_on_unexpected_entry_in_omhl_root_and_succeed() {
    let project = Project::new("acme");
    fs::create_dir_all(project.dir().join(".omhl")).expect(".omhl created");
    fs::write(project.dir().join(".omhl/scratch.txt"), "hi\n").expect("scratch written");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        report_with_warnings(&json!([{
            "path": ".omhl/scratch.txt",
            "code": "unknown-entry",
            "message": "entry is not part of the .omhl layout",
        }]))
    );
}

#[test]
fn it_should_warn_on_orphan_markdown_without_sibling_toml_and_succeed() {
    let project = Project::new("acme");
    fs::create_dir_all(project.dir().join(".omhl/checks")).expect("checks dir created");
    fs::write(project.dir().join(".omhl/checks/lonely.md"), "# Lonely\n").expect("md written");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        report_with_warnings(&json!([{
            "path": ".omhl/checks/lonely.md",
            "code": "orphan-markdown",
            "message": "markdown file has no sibling .toml",
        }]))
    );
}

#[test]
fn it_should_refuse_extension_file_with_bad_extension() {
    let project = Project::new("acme");
    fs::create_dir_all(project.dir().join(".omhl/checks")).expect("checks dir created");
    fs::write(project.dir().join(".omhl/checks/lint.yaml"), "foo: bar\n").expect("yaml written");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/lint.yaml",
            "bad-file-name",
            "file name is not a valid slug with a .toml or .md extension"
        )
    );
}

#[test]
fn it_should_refuse_extension_file_with_slug_over_63_chars() {
    let project = Project::new("acme");
    fs::create_dir_all(project.dir().join(".omhl/checks")).expect("checks dir created");
    let file = format!(".omhl/checks/{}.toml", "a".repeat(64));
    fs::write(project.dir().join(&file), CHECK_TOML_MINIMAL).expect("long slug written");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            &file,
            "bad-file-name",
            "file name is not a valid slug with a .toml or .md extension"
        )
    );
}

#[test]
fn it_should_refuse_extension_file_over_64_kib() {
    let project = Project::new("acme");
    fs::create_dir_all(project.dir().join(".omhl/checks")).expect("checks dir created");
    let big = format!("{CHECK_TOML_MINIMAL}# {}\n", "a".repeat(65 * 1024));
    fs::write(project.dir().join(".omhl/checks/big.toml"), big).expect("big file written");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/big.toml",
            "file-too-large",
            "file is larger than the allowed size"
        )
    );
}

#[test]
fn it_should_refuse_extension_file_with_invalid_utf8() {
    let project = Project::new("acme");
    fs::create_dir_all(project.dir().join(".omhl/checks")).expect("checks dir created");
    fs::write(
        project.dir().join(".omhl/checks/bad.toml"),
        [0xff, 0xfe, 0xfd],
    )
    .expect("invalid utf8 written");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/bad.toml",
            "not-utf8",
            "file is not valid UTF-8"
        )
    );
}
