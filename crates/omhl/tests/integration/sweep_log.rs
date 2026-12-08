use crate::support;

use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode, Stdio};

use omhl::mechanical::sweep::{RUN_MARKER_VAR, RunMarker, root_hash};
use serde_json::json;
use support::agent_author;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{node_item, work_item_data};
use support::project::Project;
use support::sweep_lock::serialize_sweeps;

const MEBIBYTE: usize = 1024 * 1024;

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn branch_project() -> Project {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["checkout", "-q", "-b", "feat/wi-w1__x"]);
    forge(
        &project,
        agent_author(),
        vec![node_item(
            "work-items.w1",
            "work-item",
            work_item_data("Payroll"),
        )],
    );

    project
}

/// A process that carries the run marker of a runner that already exited; returns it with the runner pid.
fn spawn_project_stray(project: &Project) -> (ChildGuard, u32) {
    let root = fs::canonicalize(project.dir()).expect("project root resolves");
    let pidns = fs::read_link("/proc/self/ns/pid")
        .expect("pid namespace is readable")
        .to_string_lossy()
        .trim_start_matches("pid:[")
        .trim_end_matches(']')
        .parse()
        .expect("pid namespace link carries an inode");
    let mut gone = Command::new("true").spawn().expect("short process spawns");
    let owner = gone.id();
    gone.wait().expect("short process is reaped");
    let marker = RunMarker {
        pid: owner,
        start: 1,
        pidns,
        root: root_hash(&root),
    };
    let stray = Command::new("sleep")
        .arg("30")
        .env(RUN_MARKER_VAR, marker.encode())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("stray sleep spawns");

    (ChildGuard(stray), owner)
}

#[test]
fn it_should_append_the_swept_stray_to_the_sweep_log_when_check_run_starts() {
    let _serial = serialize_sweeps();
    let project = branch_project();
    let (stray, owner) = spawn_project_stray(&project);

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let log = fs::read_to_string(project.xdg().join("omhl/sweep.jsonl")).expect("sweep log exists");
    let mut line = json_line(&log);
    line["ts"] = json!("<ts>");
    assert_eq!(
        line,
        json!({
            "cwd": std::env::current_dir().expect("the test has a cwd"),
            "pid": std::process::id(),
            "swept": [{ "comm": "sleep", "owner_pid": owner, "pid": stray.0.id() }],
            "ts": "<ts>",
        })
    );
}

#[test]
fn it_should_rotate_a_sweep_log_over_one_mebibyte_before_appending_the_swept_stray() {
    let _serial = serialize_sweeps();
    let project = branch_project();
    let log_path = project.xdg().join("omhl/sweep.jsonl");
    let old = "x".repeat(MEBIBYTE + 1);
    fs::write(&log_path, &old).expect("old sweep log is written");
    let (stray, owner) = spawn_project_stray(&project);

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let rotated =
        fs::read_to_string(project.xdg().join("omhl/sweep.jsonl.1")).expect("rotated log exists");
    assert!(rotated == old, "the rotated log keeps the old bytes");
    let mut line = json_line(&fs::read_to_string(&log_path).expect("new sweep log exists"));
    line["ts"] = json!("<ts>");
    assert_eq!(
        line,
        json!({
            "cwd": std::env::current_dir().expect("the test has a cwd"),
            "pid": std::process::id(),
            "swept": [{ "comm": "sleep", "owner_pid": owner, "pid": stray.0.id() }],
            "ts": "<ts>",
        })
    );
}

#[test]
fn it_should_append_to_a_sweep_log_of_exactly_one_mebibyte_without_rotating_it() {
    let _serial = serialize_sweeps();
    let project = branch_project();
    let log_path = project.xdg().join("omhl/sweep.jsonl");
    let old = format!("{}\n", "x".repeat(MEBIBYTE - 1));
    fs::write(&log_path, &old).expect("old sweep log is written");
    let (stray, owner) = spawn_project_stray(&project);

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "check", "run", "--event", "before-push"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let log = fs::read_to_string(&log_path).expect("sweep log exists");
    let mut line = json_line(log.strip_prefix(&old).expect("the old lines are kept"));
    line["ts"] = json!("<ts>");
    assert_eq!(
        line,
        json!({
            "cwd": std::env::current_dir().expect("the test has a cwd"),
            "pid": std::process::id(),
            "swept": [{ "comm": "sleep", "owner_pid": owner, "pid": stray.0.id() }],
            "ts": "<ts>",
        })
    );
    assert!(!project.xdg().join("omhl/sweep.jsonl.1").exists());
}
