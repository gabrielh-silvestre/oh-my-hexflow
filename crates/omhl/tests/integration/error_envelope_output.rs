use std::process::ExitCode;
use std::time::{Duration, Instant};

use ::omhl::app::App;
use ::omhl::app::action::{Action, Caller};
use ::omhl::app::retry::RetryPolicy;
use ::omhl::facade::OmhlDeps;
use serde_json::json;
use tempfile::TempDir;

use crate::support::FakeProbe;
use crate::support::hook::json_line;
use crate::support::inproc::run_cli_at;
use crate::support::omhl::acme;
use crate::support::project::Project;
use crate::support::raw::RawHarness;

const RESTS_ON_ARCHITECTURE_BATCH: &str = r#"{
  "items": [
    { "body": { "kind": "node", "id": "guidelines.source", "type": "guideline", "data": { "text": "keep it simple", "kind": "business", "confirmed_by": { "by": "person:gabriel", "question": "confirm source", "answer": "yes" } } } },
    { "body": { "kind": "node", "id": "guidelines.target", "type": "guideline", "data": { "text": "keep it layered", "kind": "architecture", "confirmed_by": { "by": "person:gabriel", "question": "confirm target", "answer": "yes" } } } },
    { "body": { "kind": "relation", "relation_type": "rests-on", "from": "guidelines.source", "to": "guidelines.target" } }
  ]
}"#;

#[test]
fn it_should_emit_the_guided_refusal_json_envelope_with_detail_and_next_step() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["append", "--format", "json"],
        RESTS_ON_ARCHITECTURE_BATCH,
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "rests-on-architecture",
                "message": "a guideline cannot rest on an architecture guideline; only a decision or a premise can",
                "details": [
                    {
                        "path": "/items/2/body/to",
                        "code": "rests-on-architecture",
                        "message": "a guideline cannot rest on an architecture guideline; only a decision or a premise can",
                        "next_step": "rest it on a business guideline, or record the link from a decision",
                    }
                ],
            }
        })
    );
}

#[test]
fn it_should_render_text_failure_header_without_details() {
    let temp = TempDir::new().expect("create tempdir");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) = run_cli_at(temp.path(), &xdg, false, &["list"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ no-marker · no .omhl.toml found in the project directory or any parent; a branch older than the marker needs a rebase onto main\n"
    );
}

#[test]
fn it_should_render_text_failure_header_detail_path_and_next_step() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["append"],
        RESTS_ON_ARCHITECTURE_BATCH,
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines,
        vec![
            "✘ rests-on-architecture · a guideline cannot rest on an architecture guideline; only a decision or a premise can",
            "  - /items/2/body/to",
            "Next: rest it on a business guideline, or record the link from a decision.",
        ]
    );
}

#[test]
fn it_should_return_non_busy_errors_immediately_without_waiting_on_retry_pauses() {
    let project = Project::new("acme");
    let raw = RawHarness::new();
    let probe = FakeProbe::failing();
    let deps = OmhlDeps {
        clock: &raw.clock,
        ids: &raw.ids,
        probe: &probe,
        session: &crate::support::NO_SESSION,
    };
    let retry = RetryPolicy {
        busy_timeout: Duration::from_millis(50),
        pauses: vec![Duration::from_secs(5)],
    };
    let mut app = App::open(&raw.db_path(), &acme(), deps, &retry)
        .expect("open app")
        .with_project_root(project.dir().to_path_buf());
    let caller = Caller::cli_with_role(false, None).expect("cli caller");
    let started = Instant::now();

    let error = app
        .dispatch(
            &caller,
            &Action::CheckRetire {
                check: "missing-check".to_owned(),
            },
        )
        .expect_err("missing check fails immediately");

    assert_eq!(
        error.to_json(),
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
    assert!(started.elapsed() < Duration::from_secs(1));
}
