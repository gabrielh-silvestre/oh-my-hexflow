use std::ffi::OsString;
use std::io::{self, Read};
use std::process::ExitCode;

use ::omhl::adapters::cli;
use ::omhl::project::Env;
use serde_json::json;

use crate::support::hook::json_line;
use crate::support::inproc::{base_env, run_cli_at, run_cli_with_env};
use crate::support::project::Project;
use tempfile::TempDir;

fn run_omhl_at_project<R: Read>(
    project: &Project,
    claude_code: bool,
    omhl_args: &[&str],
    stdin: &mut R,
) -> (ExitCode, String, String) {
    let env = base_env(project.xdg(), claude_code);
    let argv = [
        OsString::from("omhl"),
        OsString::from("--project-dir"),
        project.dir().as_os_str().to_owned(),
    ]
    .into_iter()
    .chain(omhl_args.iter().map(|arg| OsString::from(*arg)));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = cli::run(argv, stdin, &mut out, &mut err, &env);
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

struct FailingReader;

impl Read for FailingReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("read failed"))
    }
}

#[test]
fn it_should_refuse_json_input_larger_than_one_mib() {
    let project = Project::new("acme");
    let oversized = "a".repeat(1_048_577);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["append", "--format", "json"],
        &oversized,
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "input-too-large",
                "message": "input is larger than 1048576 bytes",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_non_utf8_json_input() {
    let project = Project::new("acme");
    let bytes: &[u8] = &[0xff, 0xfe];

    let (code, stdout, stderr) = run_omhl_at_project(
        &project,
        false,
        &["append", "--format", "json"],
        &mut &*bytes,
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "input-not-utf8",
                "message": "input is not valid UTF-8",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_json_input_nested_too_deeply() {
    let project = Project::new("acme");
    let nested = "[".repeat(130);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["append", "--format", "json"],
        &nested,
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "input-too-deep",
                "message": "input is nested too deeply",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_invalid_json_input_with_line_and_column() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["append", "--format", "json"],
        "{bad",
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "input-invalid-json",
                "message": "input is not valid JSON at line 1 column 2",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_unreadable_stdin() {
    let project = Project::new("acme");
    let mut reader = FailingReader;

    let (code, stdout, stderr) = run_omhl_at_project(
        &project,
        false,
        &["append", "--format", "json"],
        &mut reader,
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "input-unreadable",
                "message": "input could not be read",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_unreadable_pre_push_input_for_before_push_check_run() {
    let project = Project::new("acme");
    let mut reader = FailingReader;

    let (code, stdout, stderr) = run_omhl_at_project(
        &project,
        false,
        &[
            "check",
            "run",
            "--event",
            "before-push",
            "--pre-push",
            "--format",
            "json",
        ],
        &mut reader,
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "input-unreadable",
                "message": "input could not be read",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_report_the_owner_override_refusal_before_a_stdin_that_is_not_utf8() {
    let project = Project::new("acme");
    let bytes: &[u8] = &[0xff, 0xfe];

    let (code, stdout, stderr) = run_omhl_at_project(
        &project,
        true,
        &["append", "--owner-override", "--format", "json"],
        &mut &*bytes,
    );

    assert_eq!(code, ExitCode::FAILURE);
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
fn it_should_report_invalid_json_input_before_an_invalid_omhl_role() {
    let project = Project::new("acme");
    let env = Env {
        role: Some("omhl:wizard".into()),
        ..base_env(project.xdg(), true)
    };

    let (code, stdout, stderr) =
        run_cli_with_env(project.dir(), &env, &["append", "--format", "json"], "{bad");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "input-invalid-json",
                "message": "input is not valid JSON at line 1 column 2",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_report_an_invalid_omhl_role_before_a_missing_project_dir() {
    let temp = TempDir::new().expect("create tempdir");
    let missing = temp.path().join("does-not-exist");
    let xdg = temp.path().join("xdg");
    let env = Env {
        role: Some("omhl:wizard".into()),
        ..base_env(&xdg, false)
    };

    let (code, stdout, stderr) =
        run_cli_with_env(&missing, &env, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "role-unknown",
                "message": "OMHL_ROLE accepts only the seven hook-managed agent roles and is only accepted under Claude Code",
                "details": [
                    {
                        "path": "",
                        "code": "role-unknown",
                        "message": "OMHL_ROLE accepts only the seven hook-managed agent roles and is only accepted under Claude Code",
                        "next_step": "unset OMHL_ROLE, or set it to one of the seven hook-managed agent roles while running under Claude Code",
                    }
                ],
            }
        })
    );
}
