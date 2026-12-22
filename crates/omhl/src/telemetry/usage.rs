//! What was used in the window: runs, callers, times and cleanups.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::compact::day_of;
use super::{Event, RETENTION, Run, Sums, Total, Who, command_line};

/// The first word of the commands that Claude Code calls, which are hooks and not commands.
const HOOK_PREFIX: &str = "hook ";

/// The events of one project, or of all of them, split by the window.
#[derive(Debug, Default)]
pub(crate) struct Selection<'a> {
    pub runs: Vec<&'a Run>,
    pub totals: Vec<&'a Total>,
    pub window_runs: Vec<&'a Run>,
    /// Folded hook passes whose day is in the window.
    pub window_passes: Vec<&'a Total>,
    pub cleanups: u64,
    pub held_ms: u64,
}

/// `project` is `None` to add up every project; cleanups belong to the file, not to a project.
pub(crate) fn select<'a>(events: &'a [Event], project: Option<&str>, now_ns: u64) -> Selection<'a> {
    let cutoff = now_ns.saturating_sub(u64::try_from(RETENTION.as_nanos()).unwrap_or(u64::MAX));
    let first_day = day_of(cutoff);
    let shown = |of: &str| project.is_none_or(|project| project == of);
    let mut selection = Selection::default();
    for event in events {
        match event {
            Event::Run(run) if shown(&run.project) => {
                selection.runs.push(run);
                if run.at_ns >= cutoff {
                    selection.window_runs.push(run);
                }
            }
            Event::Total(total) if shown(&total.key.project) => {
                selection.totals.push(total);
                if total.key.day.as_ref().is_some_and(|day| *day >= first_day) {
                    selection.window_passes.push(total);
                }
            }
            Event::Cleanup { at_ns, held_ms } if *at_ns >= cutoff => {
                selection.cleanups += 1;
                selection.held_ms = selection.held_ms.saturating_add(*held_ms);
            }
            _ => {}
        }
    }

    selection
}

/// A command or hook of the window, split by who called it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct CommandUse {
    pub command: String,
    pub agent: u64,
    pub automatic: u64,
    pub unidentified: u64,
    pub sums: Sums,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Usage {
    pub runs: u64,
    pub inside: u64,
    pub outside: u64,
    pub oldest_ns: Option<u64>,
    /// Of the latest run that has a count.
    pub records: Option<u64>,
    /// Commands, hooks left out, most runs first.
    pub most_used: Vec<(String, u64)>,
    pub never_used: Vec<String>,
    /// Commands and hooks, most total time first.
    pub commands: Vec<CommandUse>,
}

impl CommandUse {
    /// What is left of the total after the parts that are measured.
    pub(crate) fn other_us(&self) -> u64 {
        [self.sums.lock_us, self.sums.disk_us]
            .into_iter()
            .chain(self.sums.child_us.values().copied())
            .fold(self.sums.duration_us, u64::saturating_sub)
    }
}

/// `leaves` are the commands the CLI has, to tell which of them never ran.
pub(crate) fn usage(selection: &Selection<'_>, leaves: &[String]) -> Usage {
    let mut usage = Usage {
        oldest_ns: selection.window_runs.iter().map(|run| run.at_ns).min(),
        records: selection
            .window_runs
            .iter()
            .filter_map(|run| Some((run.at_ns, run.records?)))
            .max()
            .map(|(_, records)| records),
        ..Usage::default()
    };
    let mut commands: BTreeMap<&str, CommandUse> = BTreeMap::new();
    for run in &selection.window_runs {
        usage.runs = usage.runs.saturating_add(1);
        let side = match run.claude {
            true => &mut usage.inside,
            false => &mut usage.outside,
        };
        *side = side.saturating_add(1);
        let Some(command) = run.command_line() else {
            continue;
        };
        let entry = commands.entry(command).or_default();
        let caller = match run.caller {
            Who::ClaudeHook | Who::Agent => &mut entry.agent,
            Who::GitHook => &mut entry.automatic,
            Who::Unmarked => &mut entry.unidentified,
        };
        *caller = caller.saturating_add(1);
        entry.sums.add(&run.sums());
    }
    // A pass is always a run of a Claude Code hook.
    for total in &selection.window_passes {
        usage.runs = usage.runs.saturating_add(total.sums.runs);
        usage.inside = usage.inside.saturating_add(total.sums.runs);
        let Some(command) = total.key.command.as_deref() else {
            continue;
        };
        let entry = commands.entry(command).or_default();
        entry.agent = entry.agent.saturating_add(total.sums.runs);
        entry.sums.add(&total.sums);
    }

    let used: BTreeSet<&str> = commands
        .keys()
        .copied()
        .chain(selection.totals.iter().filter_map(|total| {
            command_line(total.key.command.as_deref(), total.key.code.as_deref())
        }))
        .collect();
    usage.never_used = leaves
        .iter()
        .filter(|leaf| !used.contains(leaf.as_str()))
        .cloned()
        .collect();
    usage.commands = commands
        .into_iter()
        .map(|(command, entry)| CommandUse {
            command: command.to_owned(),
            ..entry
        })
        .collect();
    usage.most_used = usage
        .commands
        .iter()
        .filter(|entry| !entry.command.starts_with(HOOK_PREFIX))
        .map(|entry| (entry.command.clone(), entry.sums.runs))
        .collect();
    usage.most_used.sort_by_key(|(_, runs)| Reverse(*runs));
    usage
        .commands
        .sort_by_key(|entry| Reverse(entry.sums.duration_us));

    usage
}
