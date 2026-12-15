use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread;
use std::time::Duration;

use crate::support;
use omhl::ports::process::ProcessRunner;
use omhl::runner::{CommandRunner, RunSpec};
use serde_json::{Value, json};
use support::checks::{mechanical_check_data, run_check_with_parent};
use support::ext::write_check_file;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{check_data, node_item, work_item_data};
use support::project::Project;
use support::sweep_lock::serialize_sweeps;
use support::{agent_author, forge::forge, loader_author};

const WORK_ITEM: &str = "work-items.w1";
const BRANCH: &str = "feat/wi-w1__x";

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn seed_work_item_and_check(project: &Project, name: &str, event: &str, command: &str) {
    let data = mechanical_check_data(event, command);
    forge(
        project,
        agent_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            node_item(&format!("checks.{name}"), "check", data),
        ],
    );
}

fn setup_branch_project() -> Project {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["checkout", "-q", "-b", BRANCH]);

    project
}

#[test]
fn it_should_exit_two_with_usage_error_when_neither_event_nor_check_is_given() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) =
        run_cli_at(project.dir(), project.xdg(), false, &["check", "run"], "");

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert!(stderr.contains("--event <EVENT>|--check <CHECK>"));
}

#[test]
fn it_should_exit_two_with_usage_error_when_both_event_and_check_are_given() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "run",
            "--event",
            "before-push",
            "--check",
            "checks.lint",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert!(stderr.contains("cannot be used with"));
}

#[test]
fn it_should_exit_two_with_usage_error_when_pre_push_is_given_without_event() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "run", "--check", "checks.lint", "--pre-push"],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert!(stderr.contains("--pre-push is only valid with --event before-push"));
}

#[test]
fn it_should_exit_two_with_usage_error_when_pre_commit_is_given_without_event() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "run", "--pre-commit", "--check", "checks.lint"],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert!(stderr.contains("--event"), "stderr: {stderr}");
}

#[test]
fn it_should_exit_two_with_usage_error_when_pre_commit_is_given_with_another_event() {
    let project = Project::with_git("acme");

    let usages: Vec<(ExitCode, bool, bool)> = ["before-push", "before-merge"]
        .into_iter()
        .map(|event| {
            let (code, stdout, stderr) = run_cli_at(
                project.dir(),
                project.xdg(),
                false,
                &["check", "run", "--event", event, "--pre-commit"],
                "",
            );

            (
                code,
                stdout.is_empty(),
                stderr.contains("--pre-commit is only valid with --event before-commit"),
            )
        })
        .collect();

    assert_eq!(usages, [(ExitCode::from(2), true, true); 2]);
}

#[test]
fn it_should_take_pre_commit_with_the_before_commit_event_as_a_valid_usage() {
    let project = Project::with_git("acme");

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "run", "--event", "before-commit", "--pre-commit"],
        "",
    );

    assert_ne!(code, ExitCode::from(2), "stderr: {stderr}");
    assert!(!stderr.contains("--pre-commit"), "stderr: {stderr}");
}

#[test]
fn it_should_exit_two_with_usage_error_when_event_is_outside_the_three_runnable_events() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "run",
            "--event",
            "before-publishing-review-comments",
        ],
        "",
    );

    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, "");
    assert!(stderr.contains("invalid value 'before-publishing-review-comments'"));
}

#[test]
fn it_should_skip_and_warn_check_orphaned_at_before_commit_when_check_file_was_deleted() {
    let project = setup_branch_project();
    seed_work_item_and_check(&project, "orphan", "before-commit", "true");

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
            "before-commit",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["results"], json!([]));
    assert_eq!(
        report["warnings"],
        json!([{
            "code": "check-orphaned",
            "check": "checks.orphan",
            "hint": "the check file is missing in this working tree; if this branch or worktree predates the check, rebase it onto main (or restore the file); omhl check retire <check-id> is permanent for every clone and branch (the id never comes back), so run it only after the file removal is merged",
        }])
    );
}

#[test]
fn it_should_skip_and_warn_check_orphaned_at_before_push_when_check_file_was_deleted() {
    let project = setup_branch_project();
    seed_work_item_and_check(&project, "orphan", "before-push", "true");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["results"], json!([]));
    assert_eq!(
        report["warnings"],
        json!([{
            "code": "check-orphaned",
            "check": "checks.orphan",
            "hint": "the check file is missing in this working tree; if this branch or worktree predates the check, rebase it onto main (or restore the file); omhl check retire <check-id> is permanent for every clone and branch (the id never comes back), so run it only after the file removal is merged",
        }])
    );
}

#[test]
fn it_should_skip_and_warn_check_orphaned_at_before_merge_when_check_file_was_deleted() {
    let project = setup_branch_project();
    seed_work_item_and_check(&project, "orphan", "before-merge", "true");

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
            "before-merge",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["results"], json!([]));
    assert_eq!(
        report["warnings"],
        json!([{
            "code": "check-orphaned",
            "check": "checks.orphan",
            "hint": "the check file is missing in this working tree; if this branch or worktree predates the check, rebase it onto main (or restore the file); omhl check retire <check-id> is permanent for every clone and branch (the id never comes back), so run it only after the file removal is merged",
        }])
    );
}

#[test]
fn it_should_refuse_with_spec_stale_and_run_other_checks_when_check_file_is_unparseable() {
    let project = setup_branch_project();
    let mut check = check_data("before-push", "run check", true);
    check["run"] = json!(["sh", "-c", "true"]);
    check["timeout_secs"] = json!(60);
    check["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    write_check_file(project.dir(), "checks.a-broken", &check);
    write_check_file(project.dir(), "checks.b-good", &check);
    forge(
        &project,
        loader_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            node_item("checks.a-broken", "check", check.clone()),
            node_item("checks.b-good", "check", check),
        ],
    );
    fs::write(
        project.dir().join(".omhl/checks/a-broken.toml"),
        "not = [toml\n",
    )
    .expect("broken check file is written");

    let (code, stdout, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        None,
        None,
        &["--format", "json", "check", "run", "--event", "before-push"],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let parsed = json_line(&stderr);
    assert_eq!(parsed["error"]["code"], json!("check-not-run"));
    assert_eq!(
        parsed["error"]["details"][0]["path"],
        json!("checks.a-broken")
    );
    assert_eq!(parsed["error"]["details"][0]["code"], json!("spec-stale"));
    let (_, got, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "list", "--type", "attestation"],
        "",
    );
    let list = json_line(&got);
    assert_eq!(list["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(list["items"][0]["data"]["check"], json!("checks.b-good"));
}

#[test]
fn it_should_refuse_with_spec_stale_and_run_other_checks_when_check_file_digest_differs() {
    let project = setup_branch_project();
    let mut check = check_data("before-push", "run check", true);
    check["run"] = json!(["sh", "-c", "true"]);
    check["timeout_secs"] = json!(60);
    check["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    write_check_file(project.dir(), "checks.b-good", &check);
    forge(
        &project,
        loader_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            node_item("checks.a-stale", "check", check.clone()),
            node_item("checks.b-good", "check", check),
        ],
    );
    let mut changed = check_data("before-push", "run check", true);
    changed["run"] = json!(["sh", "-c", "echo changed"]);
    changed["timeout_secs"] = json!(60);
    changed["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    write_check_file(project.dir(), "checks.a-stale", &changed);

    let (code, stdout, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        None,
        None,
        &["--format", "json", "check", "run", "--event", "before-push"],
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let parsed = json_line(&stderr);
    assert_eq!(parsed["error"]["code"], json!("check-not-run"));
    assert_eq!(
        parsed["error"]["details"][0]["path"],
        json!("checks.a-stale")
    );
    assert_eq!(parsed["error"]["details"][0]["code"], json!("spec-stale"));
    let (_, got, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "list", "--type", "attestation"],
        "",
    );
    let list = json_line(&got);
    assert_eq!(list["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(list["items"][0]["data"]["check"], json!("checks.b-good"));
}

#[test]
fn it_should_sweep_stray_processes_of_the_project_root_silently_when_check_run_starts() {
    let _serial = serialize_sweeps();
    let project = setup_branch_project();
    forge(
        &project,
        agent_author(),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    );
    let runner = ProcessRunner::new();
    let probe_spec = RunSpec {
        argv: vec![
            "sh".to_owned(),
            "-c".to_owned(),
            "printf %s \"$OMHL_RUN_ID\"".to_owned(),
        ],
        cwd: project.dir().to_path_buf(),
        project_root: project.dir().to_path_buf(),
        env_set: Vec::new(),
        env_remove: Vec::new(),
        timeout: Duration::from_secs(5),
        max_stream_bytes: 1024,
    };
    let marker = String::from_utf8(runner.run(&probe_spec).expect("marker probe runs").stdout)
        .expect("marker is UTF-8");
    let root_hash = marker.rsplit(':').next().expect("marker has root hash");
    let ns_link = fs::read_link("/proc/self/ns/pid").expect("pid namespace is readable");
    let ns_inode = ns_link
        .to_str()
        .expect("ns link is UTF-8")
        .strip_prefix("pid:[")
        .and_then(|rest| rest.strip_suffix(']'))
        .expect("ns link has pid:[...] format");
    let mut dead = Command::new("true").spawn().expect("short process spawns");
    let dead_pid = dead.id();
    dead.wait().expect("dead child is reaped");
    let stray_marker = format!("v1:{dead_pid}:1:{ns_inode}:{root_hash}");
    let mut stray = ChildGuard(
        Command::new("sleep")
            .arg("30")
            .env("OMHL_RUN_ID", stray_marker)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .expect("stray sleep spawns"),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report: Value = json_line(&stdout);
    assert_eq!(report["checks_planned"], json!(0));
    let mut swept = false;
    for _ in 0..100 {
        if stray.0.try_wait().expect("try_wait succeeds").is_some() {
            swept = true;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(swept, "stray process was not swept");
}
