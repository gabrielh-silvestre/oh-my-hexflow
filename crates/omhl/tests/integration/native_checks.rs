use crate::support;

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Value, json};
use support::checks::run_check_with_parent;
use support::ext::{ExtTree, write_check_file};
use support::forge::forge;
use support::git::git_ok;
use support::hook::{bash_call, json_line};
use support::inproc::{base_env, run_cli_at, run_cli_with_env};
use support::omhl::{check_data, node_item, work_item_data};
use support::project::Project;
use support::{agent_author, loader_author};
use tempfile::TempDir;

const RUN_TESTS: &str = "checks.run-tests";
const CI_GREEN: &str = "checks.ci-green-before-merge";
const W1: &str = "work-items.w1";
const VERIFIER_DENIAL: &str = "command-outside-matrix: omhl:verifier may run only these omhl commands (plus -h/--help, -V/--version and <group> help): append, spec validate, list, get, tree, render, verify, byproduct, report answers, report recurrences, report retro, report decision-reviews, help";

fn seed_work_item(project: &Project, id: &str, kind: &str) {
    let mut data = work_item_data("task");
    data["type"] = json!(kind);
    forge(
        project,
        agent_author(),
        vec![node_item(id, "work-item", data)],
    );
}

fn run_tests_workflow(word: &str, marker: &Path) -> String {
    format!(
        "version = 1\n\n[native]\nchecks = [\"checks.run-tests\"]\n\n[native.run.\"checks.run-tests\"]\nrun = [\"sh\", \"-c\", \"echo {word} >> {}\"]\ntimeout_secs = 10\n",
        marker.display()
    )
}

fn run_verifier_command(command: &str) -> (ExitCode, String, String) {
    let plugin_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut env = base_env(Path::new("/"), true);
    env.xdg_data_home = None;
    env.plugin_root = Some(plugin_root.as_os_str());

    run_cli_with_env(
        Path::new("/"),
        &env,
        &["hook", "agent-role"],
        &bash_call(command, Some("oh-my-hexflow:verifier")),
    )
}

#[test]
fn it_should_run_nothing_for_run_tests_when_enabled_without_native_run_table() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[native]\nchecks = [\"checks.run-tests\"]\n",
    ));
    seed_work_item(&project, W1, "chore");
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__setup"]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": W1,
            "snapshot": "<snap>",
            "recorded": true,
            "results": [],
            "blocked": [],
            "checks_planned": 0,
            "warnings": [{ "code": "no-checks-for-event" }],
        })
    );
}

#[test]
fn it_should_run_native_run_tests_store_byproduct_and_record_a_sealed_attestation() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[native]\nchecks = [\"checks.run-tests\"]\n\n[native.run.\"checks.run-tests\"]\nrun = [\"echo\", \"ok\"]\ntimeout_secs = 10\n",
    ));
    seed_work_item(&project, W1, "chore");
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__setup"]);

    let (code, stdout, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        None,
        None,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    output["results"][0]["duration_ms"] = json!("<ms>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": W1,
            "snapshot": "<snap>",
            "recorded": true,
            "results": [{
                "check": RUN_TESTS,
                "outcome": "passed",
                "ok": true,
                "blocking": true,
                "exit_code": 0,
                "duration_ms": "<ms>",
                "timed_out": false,
                "truncated": false,
            }],
            "blocked": [],
            "checks_planned": 1,
        })
    );
    // The run output does not carry the attestation, so the stored one is read back.
    let (_, stored, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["byproduct", RUN_TESTS, W1, "--format", "json"],
        "",
    );
    assert_eq!(
        json_line(&stored),
        json!({
            "check": RUN_TESTS,
            "work_item": W1,
            "outcome": "passed",
            "byproduct": "37f02437dd2ac574e241286d50ea54a38959ea7730c88dfb04629a26e5bbfb8a",
            "lines": ["ok"],
        })
    );
}

#[test]
fn it_should_run_both_in_force_and_evaluated_native_run_tests_when_they_differ() {
    let scratch = TempDir::new().expect("scratch dir is created");
    let marker = scratch.path().join("ran");
    let project = Project::with_workflow(Some(&run_tests_workflow("in-force", &marker)));
    seed_work_item(&project, W1, "chore");
    let wt_path = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "chore/wi-w1__setup",
            &wt_path.to_string_lossy(),
            "main",
        ],
    );
    fs::write(
        wt_path.join(".omhl/workflow.toml"),
        run_tests_workflow("evaluated", &marker),
    )
    .expect("worktree workflow is written");
    git_ok(&wt_path, &["add", ".omhl/workflow.toml"]);

    let (code, stdout, stderr) = run_check_with_parent(
        &wt_path,
        project.xdg(),
        None,
        None,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    output["results"][0]["duration_ms"] = json!("<ms>");
    output["results"][1]["duration_ms"] = json!("<ms>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": W1,
            "snapshot": "<snap>",
            "recorded": true,
            "results": [{
                "check": RUN_TESTS,
                "outcome": "passed",
                "ok": true,
                "blocking": true,
                "exit_code": 0,
                "duration_ms": "<ms>",
                "timed_out": false,
                "truncated": false,
            }, {
                "check": RUN_TESTS,
                "outcome": "passed",
                "ok": true,
                "blocking": true,
                "exit_code": 0,
                "duration_ms": "<ms>",
                "timed_out": false,
                "truncated": false,
            }],
            "blocked": [],
            "checks_planned": 2,
        })
    );
    assert_eq!(
        fs::read_to_string(&marker).expect("marker is readable"),
        "in-force\nevaluated\n"
    );
}

fn gate_delivery_question<'a>(report: &'a Value, label: &str) -> &'a Value {
    report["questions"]
        .as_array()
        .expect("questions is an array")
        .iter()
        .find(|question| question["label"] == label)
        .unwrap_or_else(|| panic!("question `{label}` missing from {report}"))
}

#[test]
fn it_should_ask_both_sealed_spec_digest_questions_when_in_force_and_evaluated_run_tests_differ() {
    let scratch = TempDir::new().expect("scratch dir is created");
    let marker = scratch.path().join("ran");
    let project = Project::with_workflow(Some(&run_tests_workflow("in-force", &marker)));
    seed_work_item(&project, W1, "chore");
    let wt_path = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "chore/wi-w1__setup",
            &wt_path.to_string_lossy(),
            "main",
        ],
    );
    fs::write(
        wt_path.join(".omhl/workflow.toml"),
        run_tests_workflow("evaluated", &marker),
    )
    .expect("worktree workflow is written");
    git_ok(&wt_path, &["add", ".omhl/workflow.toml"]);
    git_ok(&wt_path, &["commit", "-q", "-m", "evaluated workflow"]);

    let (code, stdout, stderr) = run_cli_at(
        &wt_path,
        project.xdg(),
        false,
        &["--format", "json", "gate-delivery", W1],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["passed"], json!(false));
    assert_eq!(
        gate_delivery_question(&report, "spec-digest-match:checks.run-tests"),
        &json!({
            "class": "refuse",
            "failing": [],
            "kind": "occurred",
            "label": "spec-digest-match:checks.run-tests",
            "matched": 0,
            "omitted": 0,
            "next_step": "run the project's test suite and confirm it passes before creating a commit",
            "passed": false,
        })
    );
    assert_eq!(
        gate_delivery_question(&report, "spec-digest-match:checks.run-tests@head"),
        &json!({
            "class": "refuse",
            "failing": [],
            "kind": "occurred",
            "label": "spec-digest-match:checks.run-tests@head",
            "matched": 0,
            "omitted": 0,
            "next_step": "run the project's test suite and confirm it passes before creating a commit",
            "passed": false,
        })
    );
}

#[test]
fn it_should_run_native_run_tests_once_when_in_force_and_evaluated_commands_match() {
    let scratch = TempDir::new().expect("scratch dir is created");
    let marker = scratch.path().join("ran");
    let project = Project::with_workflow(Some(&run_tests_workflow("in-force", &marker)));
    seed_work_item(&project, W1, "chore");
    let wt_path = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "chore/wi-w1__setup",
            &wt_path.to_string_lossy(),
            "main",
        ],
    );
    fs::write(
        wt_path.join(".omhl/workflow.toml"),
        format!(
            "{}\n[worktree]\ndir = \".wt\"\n",
            run_tests_workflow("in-force", &marker)
        ),
    )
    .expect("worktree workflow is written");
    git_ok(&wt_path, &["add", ".omhl/workflow.toml"]);

    let (code, stdout, stderr) = run_check_with_parent(
        &wt_path,
        project.xdg(),
        None,
        None,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    output["results"][0]["duration_ms"] = json!("<ms>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": W1,
            "snapshot": "<snap>",
            "recorded": true,
            "results": [{
                "check": RUN_TESTS,
                "outcome": "passed",
                "ok": true,
                "blocking": true,
                "exit_code": 0,
                "duration_ms": "<ms>",
                "timed_out": false,
                "truncated": false,
            }],
            "blocked": [],
            "checks_planned": 1,
        })
    );
    assert_eq!(
        fs::read_to_string(&marker).expect("marker is readable"),
        "in-force\n"
    );
}

#[test]
fn it_should_refuse_check_run_for_disabled_native_check_with_check_not_found() {
    let project = Project::with_workflow(Some("version = 1\n"));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "run", "--check", RUN_TESTS, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "check-not-found",
                "message": "check-not-found",
                "details": [{
                    "path": "/check",
                    "code": "check-not-found",
                    "message": "check-not-found",
                    "next_step": "enable it in [native] checks of .omhl/workflow.toml",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_check_run_for_enabled_native_check_without_a_command() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[native]\nchecks = [\"checks.ci-green-before-merge\"]\n",
    ));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "run", "--check", CI_GREEN, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "check-not-mechanical",
                "message": "the check has no command",
                "details": [{
                    "path": "/check",
                    "code": "check-not-mechanical",
                    "message": "the check has no command",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_check_run_for_run_tests_enabled_without_a_run_table() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[native]\nchecks = [\"checks.run-tests\"]\n",
    ));

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["check", "run", "--check", RUN_TESTS, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "check-not-mechanical",
                "message": "the check has no command",
                "details": [{
                    "path": "/check",
                    "code": "check-not-mechanical",
                    "message": "the check has no command",
                }],
            }
        })
    );
}

#[test]
fn it_should_warn_native_run_ignored_when_native_is_disabled_in_its_own_file() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[native.run.\"checks.run-tests\"]\nrun = [\"echo\", \"ok\"]\ntimeout_secs = 10\n",
    ));
    seed_work_item(&project, W1, "chore");
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__setup"]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": W1,
            "snapshot": "<snap>",
            "recorded": true,
            "results": [],
            "blocked": [],
            "checks_planned": 0,
            "warnings": [
                {
                    "code": "native-run-ignored",
                    "check": RUN_TESTS,
                    "from": "main-directory",
                    "hint": "enable the native in [native] checks or delete the table [native.run.\"checks.run-tests\"]",
                },
                { "code": "no-checks-for-event" },
            ],
        })
    );
}

#[test]
fn it_should_run_project_checks_and_warn_invalid_workflow_config_when_main_workflow_is_invalid() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[native]\nchecks = [\"checks.run-tests\"]\n\n[native.run.\"checks.run-tests\"]\nrun = [\"echo\", \"ok\"]\ntimeout_secs = 10\n",
    ));
    let mut work_item = work_item_data("task");
    work_item["type"] = json!("chore");
    let mut check = check_data("before-commit", "run check", true);
    check["run"] = json!(["sh", "-c", "true"]);
    check["timeout_secs"] = json!(60);
    check["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    write_check_file(project.dir(), "checks.lint", &check);
    forge(
        &project,
        loader_author(),
        vec![
            node_item(W1, "work-item", work_item),
            node_item("checks.lint", "check", check),
        ],
    );
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__setup"]);
    project.write_workflow("not toml = [");
    // The check file put .omhl in the exclude list, so only tracked files are staged.
    git_ok(project.dir(), &["add", "-u"]);

    let (code, stdout, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        None,
        None,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    output["results"][0]["duration_ms"] = json!("<ms>");
    // The message names the temporary path of the refused file.
    output["warnings"][0]["message"] = json!("<message>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": W1,
            "snapshot": "<snap>",
            "recorded": true,
            "results": [{
                "check": "checks.lint",
                "outcome": "passed",
                "ok": true,
                "blocking": true,
                "exit_code": 0,
                "duration_ms": "<ms>",
                "timed_out": false,
                "truncated": false,
            }],
            "blocked": [],
            "checks_planned": 1,
            "warnings": [{
                "code": "invalid-workflow-config",
                "message": "<message>",
                "hint": "fix the workflow file named in the message; `omhl load --dry-run` details the problem",
            }],
        })
    );
}

#[test]
fn it_should_deny_check_run_to_an_agent_role_as_outside_its_matrix() {
    let (code, stdout, stderr) = run_verifier_command("omhl check run --event before-commit");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": VERIFIER_DENIAL,
            }
        })
    );
}

#[test]
fn it_should_deny_check_sweep_to_an_agent_role_as_outside_its_matrix() {
    let (code, stdout, stderr) = run_verifier_command("omhl check sweep");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": VERIFIER_DENIAL,
            }
        })
    );
}

#[test]
fn it_should_deny_check_retire_to_an_agent_role_as_outside_its_matrix() {
    let (code, stdout, stderr) = run_verifier_command("omhl check retire checks.lint");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": VERIFIER_DENIAL,
            }
        })
    );
}

#[test]
fn it_should_deny_byproduct_prune_to_an_agent_role_as_outside_its_matrix() {
    let (code, stdout, stderr) = run_verifier_command("omhl byproduct prune");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": VERIFIER_DENIAL,
            }
        })
    );
}

#[test]
fn it_should_still_run_run_tests_and_a_project_check_stored_after_it() {
    let dir = TempDir::new().expect("the marker directory is created");
    let marker = dir.path().join("order.log");
    let project = Project::with_workflow(Some(&run_tests_workflow("native", &marker)));
    seed_work_item(&project, W1, "chore");
    ExtTree::at(project.dir()).check(
        "aaa",
        &format!(
            "blocking = true\nhow = \"run aaa\"\nafter = [\"checks.run-tests\"]\nrun = [\"sh\", \"-c\", \"echo aaa >> {}\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
            marker.display()
        ),
    );
    git_ok(project.dir(), &["add", ".omhl/checks/aaa.toml"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "add aaa check"]);
    let (load_code, _, load_err) = run_cli_at(project.dir(), project.xdg(), false, &["load"], "");
    assert_eq!(load_code, ExitCode::SUCCESS, "stderr: {load_err}");
    git_ok(project.dir(), &["switch", "-q", "-c", "chore/wi-w1__setup"]);

    let (code, stdout, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        None,
        None,
        &[
            "check",
            "run",
            "--event",
            "before-commit",
            "--format",
            "json",
        ],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let mut output = json_line(&stdout);
    output["snapshot"] = json!("<snap>");
    output["results"][0]["duration_ms"] = json!("<ms>");
    output["results"][1]["duration_ms"] = json!("<ms>");
    assert_eq!(
        output,
        json!({
            "event": "before-commit",
            "work_item": W1,
            "snapshot": "<snap>",
            "recorded": true,
            "results": [
                {
                    "check": "checks.aaa",
                    "outcome": "passed",
                    "ok": true,
                    "blocking": true,
                    "exit_code": 0,
                    "duration_ms": "<ms>",
                    "timed_out": false,
                    "truncated": false,
                },
                {
                    "check": RUN_TESTS,
                    "outcome": "passed",
                    "ok": true,
                    "blocking": true,
                    "exit_code": 0,
                    "duration_ms": "<ms>",
                    "timed_out": false,
                    "truncated": false,
                },
            ],
            "blocked": [],
            "checks_planned": 2,
        })
    );
    assert_eq!(
        fs::read_to_string(&marker).expect("the marker file is written"),
        "aaa\nnative\n"
    );
}
