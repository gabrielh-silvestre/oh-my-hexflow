use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use hexcore::Snapshot;
use serde_json::{Value, json};

use super::error::CheckDetail;
use crate::mechanical::evaluate::Evaluation;
use crate::mechanical::plan::PlannedCheck;
use crate::mechanical::redact::Redactor;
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
        let index = match self.entries.iter().position(|entry| entry.check == check) {
            Some(position) => position,
            None => {
                self.entries.push(CorrectionEntry {
                    check: check.to_owned(),
                    files: Vec::new(),
                    error: None,
                });
                self.entries.len() - 1
            }
        };
        &mut self.entries[index]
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
    Failed(CheckDetail),
}

pub(super) struct FixRequest<'a> {
    pub(super) runner: &'a dyn CommandRunner,
    pub(super) probe: &'a dyn SnapshotProbe,
    pub(super) check: &'a PlannedCheck,
    pub(super) argv: &'a [String],
    pub(super) checked_tree: &'a Snapshot,
    pub(super) timeout_secs: u32,
    pub(super) cwd: &'a Path,
    pub(super) project_root: &'a Path,
    pub(super) env_remove: &'a [&'a str],
    pub(super) max_stream_bytes: u64,
    pub(super) redactor: &'a Redactor,
    pub(super) tail_fn: fn(&[u8]) -> Vec<String>,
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

    let run_result = request.runner.run(&run_spec);

    // Undo any staging the fixer did itself so the index stays at `checked_tree` and worktree edits stay visible.
    if let Err(outcome) = ensure_index_at_checked_tree(request, corrections) {
        return outcome;
    }

    let report = match run_result {
        Ok(report) => report,
        Err(run_error) => {
            let files = request.probe.changed_tracked_files().unwrap_or_default();
            let os_error = redact_text(request.redactor, &run_error.message);
            let message = match run_error.kind {
                RunErrorKind::NotFound => "fix command was not found".to_owned(),
                RunErrorKind::PermissionDenied => "fix command is not executable".to_owned(),
                RunErrorKind::ParentGone => "parent process exited during fix".to_owned(),
                RunErrorKind::Spawn | RunErrorKind::Io => {
                    format!("fix command could not start: {os_error}")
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
                    "os_error": os_error,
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
                "output_tail": redacted_output_tail(&report, request.redactor, request.tail_fn),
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
                "output_tail": redacted_output_tail(&report, request.redactor, request.tail_fn),
            }),
        );
    }

    let files = match request.probe.changed_tracked_files() {
        Ok(files) => files,
        Err(_) => {
            return fix_failed(
                request.check,
                corrections,
                Vec::new(),
                "git could not inspect worktree after fix".to_owned(),
                json!({
                    "kind": "probe-failed",
                    "check": request.check.id,
                }),
            );
        }
    };

    if files.is_empty() {
        corrections.exhaust(request.check.id.as_str());
        return FixOutcome::NoChanges;
    }

    if request.probe.stage_tracked().is_err() {
        if request
            .probe
            .restore_index_tree(request.checked_tree)
            .is_err()
        {
            return index_restore_failed(request, corrections, files);
        }
        return fix_failed(
            request.check,
            corrections,
            files,
            "git could not stage corrected files; run git add -u to see why".to_owned(),
            json!({
                "kind": "stage-failed",
                "check": request.check.id,
            }),
        );
    }

    corrections.record_success(request.check.id.as_str(), files);
    FixOutcome::Staged
}

fn ensure_index_at_checked_tree(
    request: &FixRequest<'_>,
    corrections: &mut Corrections,
) -> Result<(), FixOutcome> {
    match request.probe.index_tree_snapshot() {
        Ok(None) => return Ok(()),
        Ok(Some(tree)) if &tree == request.checked_tree => return Ok(()),
        Ok(Some(_)) | Err(_) => {}
    }

    if request
        .probe
        .restore_index_tree(request.checked_tree)
        .is_err()
    {
        let files = request.probe.changed_tracked_files().unwrap_or_default();
        return Err(index_restore_failed(request, corrections, files));
    }

    Ok(())
}

fn index_restore_failed(
    request: &FixRequest<'_>,
    corrections: &mut Corrections,
    files: Vec<String>,
) -> FixOutcome {
    fix_failed(
        request.check,
        corrections,
        files,
        "git could not restore the index after fix; the index may hold changes from the correction"
            .to_owned(),
        json!({
            "kind": "index-restore-failed",
            "check": request.check.id,
        }),
    )
}

fn redacted_output_tail(
    report: &RunReport,
    redactor: &Redactor,
    tail_fn: fn(&[u8]) -> Vec<String>,
) -> Value {
    let stdout = redactor.redact(&report.stdout);
    let stderr = redactor.redact(&report.stderr);
    json!({ "stdout": tail_fn(&stdout), "stderr": tail_fn(&stderr) })
}

fn redact_text(redactor: &Redactor, text: &str) -> String {
    String::from_utf8_lossy(&redactor.redact(text.as_bytes())).into_owned()
}

fn fix_failed(
    check: &PlannedCheck,
    corrections: &mut Corrections,
    files: Vec<String>,
    message: String,
    context: Value,
) -> FixOutcome {
    corrections.record_failure(check.id.as_str(), files, message.clone());
    FixOutcome::Failed(CheckDetail {
        check: check.id.as_str().to_owned(),
        code: "fix-failed",
        message,
        context: Some(context),
    })
}
