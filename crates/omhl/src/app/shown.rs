//! The decision and excerpt warnings a run shows: counted by code for the telemetry, and read back for the report.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use super::output::EXCERPT_LINE_DIFFERS;
use super::review_warnings::{MISSING, STALE, UNSUPPORTED};
use super::telemetry::FILE_NAME;
use crate::ports::telemetry;
use crate::project::Env;
use crate::project::marker::find_marker;
use crate::project::paths::default_db_path;
use crate::telemetry::Event;
use crate::workflow::config::telemetry_enabled;

const CODES: [&str; 4] = [MISSING, STALE, UNSUPPORTED, EXCERPT_LINE_DIFFERS];
const UNAVAILABLE: &str = "unavailable";

/// The `warnings` of an output counted by code; a code outside the list is not counted.
pub fn warning_counts<'a>(warnings: impl IntoIterator<Item = &'a Value>) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for warning in warnings {
        let code = warning["code"].as_str();
        if let Some(code) = code.filter(|code| CODES.contains(code)) {
            *counts.entry(code.to_owned()).or_default() += 1;
        }
    }

    counts
}

/// Times each code was shown in this project, or `unavailable` when the telemetry is off or unreadable.
pub(super) fn shown_counts(start: &Path, env: &Env<'_>) -> Value {
    read_counts(start, env).unwrap_or_else(|| json!(UNAVAILABLE))
}

fn read_counts(start: &Path, env: &Env<'_>) -> Option<Value> {
    let located = find_marker(start).ok().flatten()?;
    let workflow = telemetry::main_workflow(&located.root).ok()?;
    if !telemetry_enabled(&workflow) {
        return None;
    }
    let path = default_db_path(env).ok()?.with_file_name(FILE_NAME);
    let events = telemetry::read(&path).ok()?.map(|contents| contents.events);

    let project = located.marker.tenant.as_str();
    let mut counts: BTreeMap<&str, u64> = CODES.iter().map(|code| (*code, 0)).collect();
    for event in events.iter().flatten() {
        let warnings = match event {
            Event::Run(run) if run.project == project => &run.warnings,
            Event::Total(total) if total.key.project == project => &total.sums.warnings,
            _ => continue,
        };
        for (code, total) in &mut counts {
            // A hand-edited line must not panic the run that reads it.
            *total = total
                .checked_add(warnings.get(*code).copied().unwrap_or_default())
                .unwrap_or(u64::MAX);
        }
    }

    Some(json!(counts))
}
