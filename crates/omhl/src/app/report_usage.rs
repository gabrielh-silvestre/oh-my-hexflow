//! `report usage`: the telemetry file of this machine as one value; it opens no database.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use super::error::AppError;
use super::report_codes::{CodeGroup, group_of};
use super::telemetry::FILE_NAME;
use crate::ports::clock::format_utc;
use crate::ports::telemetry::{self, Contents};
use crate::project::Env;
use crate::project::marker::find_marker;
use crate::project::paths::default_db_path;
use crate::telemetry::RETENTION;
use crate::telemetry::chains::{
    ChainCounts, Counted, Followed, Source, chain_counts, chains, counted_refusals, follow_refusals,
};
use crate::telemetry::usage::{CommandUse, Selection, select, usage};
use crate::telemetry::versions::versions;

const NOT_OBSERVABLE: [&str; 5] = [
    "write errors",
    "runs that do not return",
    "missing binary",
    "interrupted cleanup",
    "unreadable workflow.toml",
];

/// The order of the refusal lines; a code without a group comes last.
const GROUP_ORDER: [Option<CodeGroup>; 4] = [
    Some(CodeGroup::Protection),
    Some(CodeGroup::Friction),
    Some(CodeGroup::OmhlFailure),
    None,
];

pub(super) fn report_usage(
    start: &Path,
    env: &Env<'_>,
    all_projects: bool,
    commands: &[String],
) -> Result<Value, AppError> {
    let project = match all_projects {
        true => None,
        false => {
            let located = find_marker(start)?.ok_or_else(AppError::no_marker)?;
            Some(located.marker.tenant.as_str().to_owned())
        }
    };
    let path = default_db_path(env)?.with_file_name(FILE_NAME);
    let contents = telemetry::read(&path).map_err(|_| AppError::telemetry_unreadable())?;
    let mut report = Map::new();
    report.insert("all_projects".to_owned(), json!(all_projects));
    if let Some(project) = &project {
        report.insert("project".to_owned(), json!(project));
    }
    report.insert(
        "window_days".to_owned(),
        json!(RETENTION.as_secs() / 86_400),
    );
    report.insert("data".to_owned(), json!(contents.is_some()));
    if let Some(contents) = contents {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let now_ns = u64::try_from(since.as_nanos()).unwrap_or(u64::MAX);
        fill(&mut report, &contents, project.as_deref(), commands, now_ns);
    }

    Ok(Value::Object(report))
}

fn fill(
    report: &mut Map<String, Value>,
    contents: &Contents,
    project: Option<&str>,
    leaves: &[String],
    now_ns: u64,
) {
    let selection = select(&contents.events, project, now_ns);
    let usage = usage(&selection, leaves);
    let mut put = |key: &str, value: Value| {
        report.insert(key.to_owned(), value);
    };
    put("runs", json!(usage.runs));
    // The count is of one project, so adding projects up shows none.
    if let Some(records) = usage.records.filter(|_| project.is_some()) {
        put("records", json!(records));
    }
    if let Some(oldest) = usage.oldest_ns {
        let instant = format_utc(oldest / 1_000_000_000, 0);
        let day = instant.split('T').next().unwrap_or_default();
        put("oldest_detailed_event", json!(day));
    }
    put("inside_claude_code", json!(usage.inside));
    put("outside_claude_code", json!(usage.outside));
    put("hooks_not_collected_outside", json!(true));
    put(
        "hooks_collected",
        json!(usage.inside > 0 || usage.runs == 0),
    );
    put(
        "most_used",
        usage
            .most_used
            .iter()
            .map(|(command, runs)| json!({ "command": command, "runs": runs }))
            .collect(),
    );
    put("never_used", json!(usage.never_used));
    put("commands", commands_json(&usage.commands));
    for (key, value) in chains_json(&selection) {
        put(key, value);
    }
    put("versions", versions_json(&selection));
    put(
        "cleanups",
        json!({
            "count": selection.cleanups,
            "held_ms": selection.held_ms,
            "events_may_be_lost": selection.cleanups > 0,
        }),
    );
    put("unreadable_lines", json!(contents.unreadable));
    put("not_observable", json!(NOT_OBSERVABLE));
}

/// Every line carries every program seen, so that the lines compare.
fn commands_json(commands: &[CommandUse]) -> Value {
    let programs: BTreeSet<&str> = commands
        .iter()
        .flat_map(|entry| entry.sums.child_us.keys().map(String::as_str))
        .collect();

    commands
        .iter()
        .map(|entry| {
            let sums = &entry.sums;
            let children: BTreeMap<&str, u64> = programs
                .iter()
                .map(|program| {
                    let time = sums.child_us.get(*program).copied().unwrap_or_default();
                    (*program, time)
                })
                .collect();
            json!({
                "command": entry.command,
                "runs": sums.runs,
                "agent": entry.agent,
                "automatic": entry.automatic,
                "unidentified": entry.unidentified,
                "total_us": sums.duration_us,
                "lock_us": sums.lock_us,
                "child_us": children,
                "disk_us": sums.disk_us,
                "other_us": entry.other_us(),
                "output_bytes": sums.output_bytes,
            })
        })
        .collect()
}

fn chains_json(selection: &Selection<'_>) -> [(&'static str, Value); 5] {
    let chains = chains(selection.window_runs.iter().copied());
    let counts = |approximate| counts_json(&chain_counts(&chains, approximate));
    let followed = |approximate| followed_json(&follow_refusals(&chains, approximate));
    let counted = counted_json(&counted_refusals(selection.window_runs.iter().copied()));

    [
        ("chains", counts(false)),
        ("approximate_chains", counts(true)),
        ("refusals", followed(false)),
        ("approximate_refusals", followed(true)),
        ("counted_refusals", counted),
    ]
}

fn counts_json(counts: &ChainCounts) -> Value {
    let repeated: Vec<Value> = counts
        .repeated
        .iter()
        .map(|repeat| {
            json!({
                "command": repeat.command,
                "repeats": repeat.repeats,
                "longest": repeat.longest,
            })
        })
        .collect();
    let sequences: Vec<Value> = counts
        .sequences
        .iter()
        .map(|pair| json!({ "first": pair.first, "then": pair.then, "count": pair.count }))
        .collect();

    json!({ "repeated": repeated, "sequences": sequences, "paging": counts.paging })
}

fn group_name(code: &str) -> Option<&'static str> {
    group_of(code).map(CodeGroup::as_str)
}

fn by_group<T>(items: &[T], code: fn(&T) -> &str) -> impl Iterator<Item = &T> {
    GROUP_ORDER.into_iter().flat_map(move |group| {
        items
            .iter()
            .filter(move |item| group_of(code(item)) == group)
    })
}

fn followed_json(followed: &[Followed]) -> Value {
    by_group(followed, |refusal| &refusal.code)
        .map(|refusal| {
            let mut entry = json!({
                "command": refusal.command,
                "code": refusal.code,
                "count": refusal.count,
            });
            if let Some(field) = &refusal.field {
                entry["field"] = json!(field);
            }
            // Um código sem grupo mostra só a contagem.
            let Some(group) = group_name(&refusal.code) else {
                return entry;
            };
            entry["group"] = json!(group);
            entry["later_success"] = json!(refusal.later_success);
            entry["no_later_success"] = json!(refusal.count - refusal.later_success);
            if let Some(tenths) = refusal.average_tenths() {
                let tenths = u32::try_from(tenths).unwrap_or(u32::MAX);
                entry["average_attempts"] = json!(f64::from(tenths) / 10.0);
            }

            entry
        })
        .collect()
}

fn counted_json(counted: &[Counted]) -> Value {
    by_group(counted, |refusal| &refusal.code)
        .map(|refusal| {
            let source = match refusal.source {
                Source::UsageError => "usage-error",
                Source::Hook => "hook",
                Source::GitHook => "git-hook",
            };
            let mut entry =
                json!({ "code": refusal.code, "source": source, "count": refusal.count });
            for (key, value) in [
                ("group", group_name(&refusal.code)),
                ("field", refusal.field.as_deref()),
                ("command", refusal.command.as_deref()),
            ] {
                if let Some(value) = value {
                    entry[key] = json!(value);
                }
            }

            entry
        })
        .collect()
}

fn versions_json(selection: &Selection<'_>) -> Value {
    let versions = versions(
        selection.runs.iter().copied(),
        selection.totals.iter().copied(),
    );
    let commands: Vec<Value> = versions
        .commands
        .iter()
        .map(|command| {
            let of: Vec<Value> = command
                .versions
                .iter()
                .map(|(version, sums)| {
                    let mut entry = json!({
                        "version": version,
                        "runs": sums.runs,
                        "mean_us": sums.duration_us.checked_div(sums.runs).unwrap_or_default(),
                    });
                    if let Some(records) = sums.records.checked_div(sums.records_runs) {
                        entry["mean_records"] = json!(records);
                    }

                    entry
                })
                .collect();

            json!({ "command": command.command, "versions": of })
        })
        .collect();
    let refusals: Vec<Value> = versions
        .refusals
        .iter()
        .map(|of| {
            let in_group = |group: Option<CodeGroup>| of.count(|code| group_of(code) == group);

            json!({
                "version": of.version,
                "friction": in_group(Some(CodeGroup::Friction)),
                "protection": in_group(Some(CodeGroup::Protection)),
                "omhl_failure": in_group(Some(CodeGroup::OmhlFailure)),
                "no_group": in_group(None),
            })
        })
        .collect();

    json!({ "scope": "all time", "commands": commands, "refusals": refusals })
}
