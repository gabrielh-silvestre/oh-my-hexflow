use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::error::{AppError, CheckDetail};
use crate::mechanical::evaluate::Evaluation;
use crate::mechanical::plan::PlannedCheck;
use crate::mechanical::spec::Outcome;
use crate::probe::SnapshotProbe;
use crate::runner::{CommandRunner, RunErrorKind, RunReport, RunSpec};

pub(super) const MAX_FIX_ATTEMPTS: u8 = 2;

#[derive(Default)]
pub(super) struct Corrections {
    entries: Vec<CorrectionEntry>,
    attempts: HashMap<String, u8>,
}

struct CorrectionEntry {
    check: String,
    files: Vec<String>,
    error: Option<String>,
}

impl Corrections {
    pub(super) fn attempts(&self, check: &str) -> u8 {
        self.attempts.get(check).copied().unwrap_or(0)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn record_success(&mut self, check: &str, files: Vec<String>) {
        *self.attempts.entry(check.to_owned()).or_insert(0) += 1;
        let entry = self.entry_mut(check);
        merge_files(&mut entry.files, files);
    }

    pub(super) fn record_failure(&mut self, check: &str, files: Vec<String>, error: String) {
        let entry = self.entry_mut(check);
        merge_files(&mut entry.files, files);
        entry.error = Some(error);
    }

    pub(super) fn exhaust(&mut self, check: &str) {
        self.attempts.insert(check.to_owned(), MAX_FIX_ATTEMPTS);
    }

    pub(super) fn to_json(&self) -> Value {
        Value::Array(
            self.entries
                .iter()
                .map(|entry| {
                    let mut object = json!({
                        "check": entry.check,
                        "files": entry.files,
                    });
                    if let Some(error) = &entry.error {
                        object["error"] = json!(error);
                    }
                    object
                })
                .collect(),
        )
    }

    fn entry_mut(&mut self, check: &str) -> &mut CorrectionEntry {
        if let Some(position) = self.entries.iter().position(|entry| entry.check == check) {
            return &mut self.entries[position];
        }
        self.entries.push(CorrectionEntry {
            check: check.to_owned(),
            files: Vec::new(),
            error: None,
        });
        self.entries
            .last_mut()
            .expect("entry was just pushed to corrections")
    }
}

fn merge_files(existing: &mut Vec<String>, added: Vec<String>) {
    for path in added {
        if !existing.contains(&path) {
            existing.push(path);
        }
    }
}

pub(super) fn is_conclusive_failure(evaluation: &Evaluation, report: &RunReport) -> bool {
    evaluation.outcome == Outcome::Failed
        && !report.timed_out
        && report.exit_code.is_some()
        && !evaluation.pattern_unchecked
}

pub(super) enum FixOutcome {
    Staged,
    NoChanges,
    Failed {
        error: fn(Vec<CheckDetail>) -> AppError,
        detail: CheckDetail,
    },
}

pub(super) struct FixRequest<'a> {
    pub(super) runner: &'a dyn CommandRunner,
    pub(super) probe: &'a dyn SnapshotProbe,
    pub(super) check: &'a PlannedCheck,
    pub(super) argv: &'a [String],
    pub(super) timeout_secs: u32,
    pub(super) cwd: &'a Path,
    pub(super) project_root: &'a Path,
    pub(super) env_remove: &'a [&'a str],
    pub(super) max_stream_bytes: u64,
    pub(super) output_tail_fn: fn(&RunReport) -> Value,
}

pub(super) fn try_fix(request: &FixRequest<'_>, corrections: &mut Corrections) -> FixOutcome {
    let run_spec = RunSpec {
        argv: request.argv.to_vec(),
        cwd: request.cwd.to_path_buf(),
        project_root: request.project_root.to_path_buf(),
        timeout: Duration::from_secs(u64::from(request.timeout_secs)),
        env_set: Vec::new(),
        env_remove: request
            .env_remove
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        max_stream_bytes: request.max_stream_bytes,
    };

    let report = match request.runner.run(&run_spec) {
        Ok(report) => report,
        Err(run_error) => {
            let files = request.probe.changed_tracked_files().unwrap_or_default();
            let message = match run_error.kind {
                RunErrorKind::NotFound => "fix command was not found".to_owned(),
                RunErrorKind::PermissionDenied => "fix command is not executable".to_owned(),
                RunErrorKind::ParentGone => "parent process exited during fix".to_owned(),
                RunErrorKind::Spawn | RunErrorKind::Io => {
                    format!("fix command could not start: {}", run_error.message)
                }
            };
            return fix_failed(
                request.check,
                corrections,
                files,
                message,
                json!({
                    "kind": "fix-failed",
                    "check": request.check.id,
                    "os_error": run_error.message,
                }),
            );
        }
    };

    if report.timed_out {
        let files = request.probe.changed_tracked_files().unwrap_or_default();
        return fix_failed(
            request.check,
            corrections,
            files,
            format!("fix command timed out after {}s", request.timeout_secs),
            json!({
                "kind": "fix-timed-out",
                "check": request.check.id,
                "timeout_secs": request.timeout_secs,
                "timed_out": true,
                "output_tail": (request.output_tail_fn)(&report),
            }),
        );
    }

    if report.exit_code.is_none() {
        let files = request.probe.changed_tracked_files().unwrap_or_default();
        return fix_failed(
            request.check,
            corrections,
            files,
            "fix command terminated by signal".to_owned(),
            json!({
                "kind": "fix-signaled",
                "check": request.check.id,
                "output_tail": (request.output_tail_fn)(&report),
            }),
        );
    }

    let files = match request.probe.changed_tracked_files() {
        Ok(files) => files,
        Err(probe_err) => {
            return fix_failed(
                request.check,
                corrections,
                Vec::new(),
                format!(
                    "git could not inspect worktree after fix: {}",
                    probe_err.message
                ),
                json!({
                    "kind": "probe-failed",
                    "check": request.check.id,
                    "os_error": probe_err.message,
                }),
            );
        }
    };

    if files.is_empty() {
        corrections.exhaust(request.check.id.as_str());
        return FixOutcome::NoChanges;
    }

    if let Err(stage_err) = request.probe.stage_tracked() {
        return fix_failed(
            request.check,
            corrections,
            files,
            format!("git could not stage corrected files: {}", stage_err.message),
            json!({
                "kind": "stage-failed",
                "check": request.check.id,
                "os_error": stage_err.message,
            }),
        );
    }

    corrections.record_success(request.check.id.as_str(), files);
    FixOutcome::Staged
}

fn fix_failed(
    check: &PlannedCheck,
    corrections: &mut Corrections,
    files: Vec<String>,
    message: String,
    context: Value,
) -> FixOutcome {
    corrections.record_failure(check.id.as_str(), files, message.clone());
    FixOutcome::Failed {
        error: AppError::check_not_run,
        detail: CheckDetail {
            check: check.id.as_str().to_owned(),
            code: "fix-failed",
            message,
            context: Some(context),
        },
    }
}
