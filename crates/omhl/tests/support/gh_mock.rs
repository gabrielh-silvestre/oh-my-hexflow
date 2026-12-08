//! Prefix-matching `gh` mock returning default answers per subcommand; `FakeRunner` only matches exact full `argv`.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use ::omhl::runner::{CommandRunner, RunError, RunErrorKind, RunReport, RunSpec};
use serde_json::{Value, json};

pub use super::gh::{API_HELP_WITH_SLURP, HELP_WITH_PIN, MERGE_COMMIT};

pub struct GhMock {
    sent: mpsc::Sender<RunSpec>,
    answers: BTreeMap<&'static str, Result<RunReport, RunError>>,
}

impl GhMock {
    pub fn new(head: &str) -> (GhMock, mpsc::Receiver<RunSpec>) {
        let (sent, received) = mpsc::channel();
        let mut answers = BTreeMap::new();
        answers.insert("auth", ok_report(""));
        answers.insert("merge-help", ok_report(HELP_WITH_PIN));
        answers.insert("api-help", ok_report(API_HELP_WITH_SLURP));
        answers.insert(
            "default",
            ok_report(&json!({ "defaultBranchRef": { "name": "main" } }).to_string()),
        );
        answers.insert(
            "fork",
            ok_report(&json!({ "isFork": false, "parent": null }).to_string()),
        );
        answers.insert(
            "list",
            ok_report(&json!([pr_json(42, "OPEN", head, "main", false)]).to_string()),
        );
        answers.insert(
            "checks",
            ok_report(&json!({ "headRefOid": head, "statusCheckRollup": [] }).to_string()),
        );
        answers.insert(
            "graphql",
            ok_report(
                &json!([{
                    "data": {
                        "repository": {
                            "pullRequest": {
                                "commits": {
                                    "nodes": [{
                                        "commit": {
                                            "oid": head,
                                            "statusCheckRollup": { "contexts": { "nodes": [] } }
                                        }
                                    }]
                                }
                            }
                        }
                    }
                }])
                .to_string(),
            ),
        );
        answers.insert("merge", ok_report(""));
        answers.insert(
            "state",
            ok_report(&state_json("MERGED", head, "main", Some(MERGE_COMMIT)).to_string()),
        );
        (GhMock { sent, answers }, received)
    }

    pub fn set(&mut self, key: &'static str, response: Result<RunReport, RunError>) {
        self.answers.insert(key, response);
    }
}

impl CommandRunner for GhMock {
    fn run(&self, spec: &RunSpec) -> Result<RunReport, RunError> {
        let _ = self.sent.send(spec.clone());
        let line = spec.argv[1..].join(" ");
        let key = if line.starts_with("auth status") {
            "auth"
        } else if line.starts_with("pr merge --help") {
            "merge-help"
        } else if line.starts_with("api --help") {
            "api-help"
        } else if line.starts_with("pr list") {
            "list"
        } else if line.starts_with("pr view") && line.contains("statusCheckRollup") {
            "checks"
        } else if line.starts_with("pr view") && line.contains("mergeCommit") {
            "state"
        } else if line.starts_with("pr merge ") {
            "merge"
        } else if line.starts_with("api graphql") {
            "graphql"
        } else if line.starts_with("repo view") && line.contains("isFork") {
            "fork"
        } else if line.starts_with("repo view") {
            "default"
        } else {
            return Err(RunError {
                kind: RunErrorKind::Spawn,
                message: format!("unexpected gh call: {line}"),
            });
        };
        self.answers.get(key).cloned().unwrap_or_else(|| {
            Err(RunError {
                kind: RunErrorKind::Spawn,
                message: format!("missing answer for {key}"),
            })
        })
    }
}

pub fn ok_report(stdout: &str) -> Result<RunReport, RunError> {
    Ok(RunReport {
        exit_code: Some(0),
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
        timed_out: false,
        truncated: false,
        duration: Duration::ZERO,
    })
}

pub fn err_report(exit: i32, stderr: &str) -> Result<RunReport, RunError> {
    Ok(RunReport {
        exit_code: Some(exit),
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
        timed_out: false,
        truncated: false,
        duration: Duration::ZERO,
    })
}

pub fn pr_json(number: u64, state: &str, head: &str, base: &str, auto_merge: bool) -> Value {
    json!({
        "number": number,
        "state": state,
        "headRefOid": head,
        "isCrossRepository": false,
        "baseRefName": base,
        "autoMergeRequest": if auto_merge { json!({ "enabledAt": "2026-11-01T00:00:00Z" }) } else { Value::Null },
    })
}

pub fn state_json(state: &str, head: &str, base: &str, merge_commit: Option<&str>) -> Value {
    json!({
        "state": state,
        "autoMergeRequest": Value::Null,
        "baseRefName": base,
        "headRefOid": head,
        "mergeCommit": merge_commit.map(|oid| json!({ "oid": oid })).unwrap_or(Value::Null),
    })
}
