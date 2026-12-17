use std::collections::BTreeMap;

use super::{Event, RETENTION, Run, Sums, Total, TotalKey, Who};
use crate::ports::clock::format_utc;

const NANOS_PER_SEC: u64 = 1_000_000_000;
const RETENTION_NS: u64 = RETENTION.as_secs() * NANOS_PER_SEC;

/// The body of a rewritten file, without its first line.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Compacted {
    pub totals: Vec<Total>,
    /// Lines that stay as their original text.
    pub kept: Vec<Vec<u8>>,
}

/// The UTC day of an instant, as `YYYY-MM-DD`.
fn day_of(ns: u64) -> String {
    let mut day = format_utc(ns / NANOS_PER_SEC, 0);
    day.truncate("YYYY-MM-DD".len());

    day
}

/// A cleanup is due when the first line is not a head of today.
pub(crate) fn is_due(first: Option<&Event>, now_ns: u64) -> bool {
    match first {
        Some(Event::Head { at_ns }) => day_of(*at_ns) < day_of(now_ns),
        _ => true,
    }
}

/// Folds old runs and hook passes into totals; a line without an event was not understood and stays.
pub(crate) fn compact(lines: Vec<(Vec<u8>, Option<Event>)>, now_ns: u64) -> Compacted {
    let cutoff = now_ns.saturating_sub(RETENTION_NS);
    let first_day = day_of(cutoff);
    let mut totals: BTreeMap<TotalKey, Sums> = BTreeMap::new();
    let mut kept = Vec::new();
    for (text, event) in lines {
        match event {
            None => kept.push(text),
            Some(Event::Head { .. }) => {}
            Some(Event::Cleanup { at_ns, .. }) => {
                if at_ns >= cutoff {
                    kept.push(text);
                }
            }
            Some(Event::Run(run)) => {
                let pass = run.caller == Who::ClaudeHook && run.code.is_none();
                if !pass && run.at_ns >= cutoff {
                    kept.push(text);
                    continue;
                }
                let day = pass.then(|| day_of(run.at_ns));
                add(&mut totals, key_of(&run, day, &first_day), sums_of(run));
            }
            Some(Event::Total(total)) => {
                let mut key = total.key;
                key.day = key.day.filter(|day| *day >= first_day);
                add(&mut totals, key, total.sums);
            }
        }
    }

    Compacted {
        totals: totals
            .into_iter()
            .map(|(key, sums)| Total {
                key,
                sums,
                observed_ns: now_ns,
            })
            .collect(),
        kept,
    }
}

fn key_of(run: &Run, day: Option<String>, first_day: &str) -> TotalKey {
    TotalKey {
        version: run.version.clone(),
        project: run.project.clone(),
        role: run.role.clone(),
        command: run.command.clone(),
        code: run.code.clone(),
        field: run.field.clone(),
        day: day.filter(|day| day.as_str() >= first_day),
    }
}

fn sums_of(run: Run) -> Sums {
    Sums {
        runs: 1,
        duration_us: run.duration_us,
        lock_us: run.lock_us,
        disk_us: run.disk_us,
        child_us: run.child_us,
        output_bytes: run.output_bytes,
        records: run.records.unwrap_or_default(),
        records_runs: u64::from(run.records.is_some()),
    }
}

/// Saturating: a hand-edited line must not panic the run that cleans the file.
fn add(totals: &mut BTreeMap<TotalKey, Sums>, key: TotalKey, more: Sums) {
    let sums = totals.entry(key).or_default();
    for (into, value) in [
        (&mut sums.runs, more.runs),
        (&mut sums.duration_us, more.duration_us),
        (&mut sums.lock_us, more.lock_us),
        (&mut sums.disk_us, more.disk_us),
        (&mut sums.output_bytes, more.output_bytes),
        (&mut sums.records, more.records),
        (&mut sums.records_runs, more.records_runs),
    ] {
        *into = into.saturating_add(value);
    }
    for (program, time) in more.child_us {
        let into = sums.child_us.entry(program).or_default();
        *into = into.saturating_add(time);
    }
}

#[cfg(test)]
mod tests;
