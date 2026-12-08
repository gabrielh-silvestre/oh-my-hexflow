use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use crate::support;
use serde_json::{Value, json};
use support::checks::run_check_with_parent;
use support::ext::write_check_file;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{check_data, node_item, work_item_data};
use support::project::Project;
use support::{agent_author, loader_author};
use tempfile::TempDir;

const WORK_ITEM: &str = "work-items.w1";
const BRANCH: &str = "feat/wi-w1__x";

fn seed_check_with_marker(project: &Project, event: &str, marker: &Path) {
    let command = format!("touch {}", marker.display());
    let mut data = check_data(event, "run check", true);
    data["run"] = json!(["sh", "-c", command]);
    data["timeout_secs"] = json!(60);
    data["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    write_check_file(project.dir(), "checks.probe", &data);
    forge(
        project,
        loader_author(),
        vec![node_item("checks.probe", "check", data)],
    );
}

fn commit_all(project: &Project, message: &str) {
    git_ok(project.dir(), &["add", "-A"]);
    git_ok(project.dir(), &["commit", "-q", "-m", message]);
}

#[test]
fn it_should_refuse_check_run_on_main_with_branch_protected_before_any_check() {
    let project = Project::with_git("acme");
    let scratch = TempDir::new().expect("scratch dir is created");
    let marker = scratch.path().join("ran");
    seed_check_with_marker(&project, "before-push", &marker);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let parsed = json_line(&stderr);
    assert_eq!(parsed["error"]["code"], json!("branch-protected"));
    assert!(!marker.exists(), "no check command ran");
}

#[test]
fn it_should_refuse_malformed_pre_push_stdin_with_push_input_invalid() {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["checkout", "-q", "-b", BRANCH]);
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "check",
            "run",
            "--event",
            "before-push",
            "--pre-push",
        ],
        "not-four-fields\n",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let parsed = json_line(&stderr);
    assert_eq!(parsed["error"]["code"], json!("push-input-invalid"));
    assert_eq!(
        parsed["error"]["details"][0]["context"]["kind"],
        json!("push-input-invalid")
    );
}

#[test]
fn it_should_refuse_detached_head_in_zero_branches_with_head_ambiguous() {
    let project = Project::with_git("acme");
    let scratch = TempDir::new().expect("scratch dir is created");
    let marker = scratch.path().join("ran");
    seed_check_with_marker(&project, "before-push", &marker);
    let base = git_ok(project.dir(), &["rev-parse", "HEAD"]);
    git_ok(project.dir(), &["checkout", "-q", "-b", BRANCH]);
    fs::write(project.dir().join("extra.txt"), "x\n").expect("extra file is written");
    commit_all(&project, "second commit");
    let orphan_sha = git_ok(project.dir(), &["rev-parse", "HEAD"]);
    git_ok(project.dir(), &["checkout", "-q", base.trim()]);
    git_ok(project.dir(), &["branch", "-D", BRANCH]);
    git_ok(project.dir(), &["checkout", "-q", orphan_sha.trim()]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let parsed = json_line(&stderr);
    assert_eq!(parsed["error"]["code"], json!("head-ambiguous"));
    assert!(!marker.exists(), "no check command ran");
}

#[test]
fn it_should_skip_running_commands_and_record_nothing_on_a_skip_exception_branch() {
    let project = Project::with_git("acme");
    let scratch = TempDir::new().expect("scratch dir is created");
    let marker = scratch.path().join("ran");
    project.write_workflow(
        "version = 1\n\n[[branch.exception]]\npattern = \"chore/skip\"\nmode = \"skip\"\n",
    );
    commit_all(&project, "declare skip exception");
    seed_check_with_marker(&project, "before-push", &marker);
    git_ok(project.dir(), &["checkout", "-q", "-b", "chore/skip"]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "stdout: {stdout} stderr: {stderr}");
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "event": "before-push",
            "branch": "chore/skip",
            "mode": "skip",
            "recorded": false,
            "results": [],
        })
    );
    assert!(!marker.exists(), "no check command ran");
}

#[test]
fn it_should_keep_invalid_workflow_config_warning_on_skip_exception_when_main_workflow_is_unreadable()
 {
    let project = Project::with_git("acme");
    let scratch = TempDir::new().expect("scratch dir is created");
    let linked = scratch.path().join("wt");
    project.write_workflow(
        "version = 1\n\n[[branch.exception]]\npattern = \"chore/skip\"\nmode = \"skip\"\n",
    );
    commit_all(&project, "declare skip exception");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "chore/skip",
            &linked.to_string_lossy(),
        ],
    );
    project.write_workflow("version = 1\n[broken\n");

    let (code, stdout, stderr) = run_cli_at(
        &linked,
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "stdout: {stdout} stderr: {stderr}");
    assert_eq!(stderr, "");
    let report: Value = json_line(&stdout);
    assert_eq!(report["mode"], json!("skip"));
    assert_eq!(report["recorded"], json!(false));
    assert_eq!(
        report["warnings"][0]["code"],
        json!("invalid-workflow-config")
    );
}

#[test]
fn it_should_honor_git_index_file_when_attesting_a_before_commit_check() {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["checkout", "-q", "-b", BRANCH]);
    let scratch = TempDir::new().expect("scratch dir is created");
    let marker = scratch.path().join("ran");
    let mut data = check_data("before-commit", "run check", true);
    data["run"] = json!(["sh", "-c", format!("touch {}", marker.display())]);
    data["timeout_secs"] = json!(60);
    data["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    write_check_file(project.dir(), "checks.probe", &data);
    forge(
        &project,
        loader_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            node_item("checks.probe", "check", data),
        ],
    );
    let custom_index = scratch.path().join("custom.index");
    fs::copy(project.dir().join(".git/index"), &custom_index).expect("index is copied");
    fs::write(project.dir().join("staged-in-custom.txt"), "hello\n").expect("new file is written");
    let run_with_index = |args: &[&str]| {
        let mut command = Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(&key);
            }
        }
        let output = command
            .env("GIT_INDEX_FILE", &custom_index)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .arg("-C")
            .arg(project.dir())
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("git runs");

        assert!(
            output.status.success(),
            "git {args:?} with custom index failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    run_with_index(&["add", "staged-in-custom.txt"]);
    let expected_tree = run_with_index(&["write-tree"]);
    let (code, stdout, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        Some(&custom_index),
        None,
        &[
            "--format",
            "json",
            "check",
            "run",
            "--event",
            "before-commit",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS, "stdout: {stdout} stderr: {stderr}");
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(
        report["snapshot"],
        json!({ "kind": "git-tree", "id": expected_tree })
    );
}
