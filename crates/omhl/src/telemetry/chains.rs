//! Chains of command runs, what repeats in them and how many attempts follow a refusal.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::Duration;

use super::{Run, Who};
use crate::app::USAGE_ERROR;

/// Without a session, a run links to the previous one when it starts at most this long after it ended.
pub(crate) const LINK_GAP: Duration = Duration::from_secs(10 * 60);

/// Command, code, field and source of the refusals that are added up, in the order ties take.
type CountedKey<'a> = (Option<&'a str>, &'a str, Option<&'a str>, Source);

const PAGED_COMMAND: &str = "list";
const PAGE_OPTION: &str = "--after-seq";

/// Command runs of one caller, ordered by start.
#[derive(Debug)]
pub(crate) struct Chain<'a> {
    /// Built by time, because the runs have no session.
    pub approximate: bool,
    pub runs: Vec<&'a Run>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Repeat {
    pub command: String,
    pub repeats: u64,
    /// The most runs of the command in a row.
    pub longest: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sequence {
    pub first: String,
    pub then: String,
    pub count: u64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ChainCounts {
    pub repeated: Vec<Repeat>,
    pub sequences: Vec<Sequence>,
    pub paging: u64,
}

/// The refusals of one command, code and field, and how the later runs went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Followed {
    pub command: String,
    pub code: String,
    pub field: Option<String>,
    pub count: u64,
    pub later_success: u64,
    /// Summed over the refusals that had a later success.
    pub attempts: u64,
}

impl Followed {
    /// Average attempts in tenths, rounded; `None` when no refusal had a later success.
    pub(crate) fn average_tenths(&self) -> Option<u64> {
        (self.attempts * 10 + self.later_success / 2).checked_div(self.later_success)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Source {
    UsageError,
    Hook,
    GitHook,
}

/// Refusals that no later run can answer for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Counted {
    pub source: Source,
    pub code: String,
    /// The kind of a usage error.
    pub field: Option<String>,
    /// Absent on a usage error that matched no command.
    pub command: Option<String>,
    pub count: u64,
}

/// Hook runs, git hook runs and lines that are no command line stay out.
pub(crate) fn chains<'a>(runs: impl IntoIterator<Item = &'a Run>) -> Vec<Chain<'a>> {
    let mut ordered: Vec<&Run> = runs
        .into_iter()
        .filter(|run| !run.caller.is_hook() && run.command_line().is_some())
        .collect();
    ordered.sort_by_key(|run| run.at_ns);

    let mut sessions: BTreeMap<(&str, &str, Option<&str>), Vec<&Run>> = BTreeMap::new();
    let mut linked: BTreeMap<(&str, Option<&str>), Vec<Vec<&Run>>> = BTreeMap::new();
    for run in ordered {
        let (project, role) = (run.project.as_str(), run.role.as_deref());
        if let Some(session) = &run.session {
            sessions
                .entry((project, session, role))
                .or_default()
                .push(run);
            continue;
        }
        let segments = linked.entry((project, role)).or_default();
        match segments
            .last_mut()
            .filter(|segment| segment.last().is_some_and(|last| links(last, run)))
        {
            Some(segment) => segment.push(run),
            None => segments.push(vec![run]),
        }
    }

    let exact = sessions.into_values().map(|runs| Chain {
        approximate: false,
        runs,
    });
    let approximate = linked.into_values().flatten().map(|runs| Chain {
        approximate: true,
        runs,
    });

    exact.chain(approximate).collect()
}

fn links(previous: &Run, next: &Run) -> bool {
    let end = previous
        .at_ns
        .saturating_add(previous.duration_us.saturating_mul(1_000));

    u128::from(next.at_ns.saturating_sub(end)) <= LINK_GAP.as_nanos()
}

/// Repeats, pairs of different commands and paging of the exact or of the approximate chains.
pub(crate) fn chain_counts(chains: &[Chain<'_>], approximate: bool) -> ChainCounts {
    let mut repeated: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    let mut sequences: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    let mut paging = 0;
    for chain in chains
        .iter()
        .filter(|chain| chain.approximate == approximate)
    {
        let mut previous = None;
        let mut in_a_row = 0;
        for run in &chain.runs {
            let Some(command) = run.command_line() else {
                continue;
            };
            let same = previous == Some(command);
            // A next page is not the agent asking again: it leaves the chain as it was.
            if same && command == PAGED_COMMAND && run.options.iter().any(|o| o == PAGE_OPTION) {
                paging += 1;
                continue;
            }
            if same {
                in_a_row += 1;
                let (repeats, longest) = repeated.entry(command).or_default();
                *repeats += 1;
                *longest = in_a_row.max(*longest);
            } else {
                if let Some(previous) = previous {
                    *sequences.entry((previous, command)).or_default() += 1;
                }
                in_a_row = 1;
            }
            previous = Some(command);
        }
    }

    let mut repeated: Vec<Repeat> = repeated
        .into_iter()
        .map(|(command, (repeats, longest))| Repeat {
            command: command.to_owned(),
            repeats,
            longest,
        })
        .collect();
    repeated.sort_by_key(|repeat| Reverse(repeat.repeats));
    let mut sequences: Vec<Sequence> = sequences
        .into_iter()
        .map(|((first, then), count)| Sequence {
            first: first.to_owned(),
            then: then.to_owned(),
            count,
        })
        .collect();
    sequences.sort_by_key(|pair| Reverse(pair.count));

    ChainCounts {
        repeated,
        sequences,
        paging,
    }
}

/// Follows each refusal to the first success of the same command and target; most attempts first.
pub(crate) fn follow_refusals(chains: &[Chain<'_>], approximate: bool) -> Vec<Followed> {
    let mut followed: BTreeMap<(&str, &str, Option<&str>), Followed> = BTreeMap::new();
    for chain in chains
        .iter()
        .filter(|chain| chain.approximate == approximate)
    {
        let mut later_runs = chain.runs.iter();
        while let Some(refused) = later_runs.next() {
            let (Some(command), Some(code)) = (refused.command_line(), refused.code.as_deref())
            else {
                continue;
            };
            let target = refused.target.first();
            let success = later_runs
                .clone()
                .filter(|later| {
                    later.command == refused.command
                        && (target.is_none() || later.target.first() == target)
                })
                .zip(1..)
                .find(|(later, _)| later.code.is_none());
            let entry = followed
                .entry((command, code, refused.field.as_deref()))
                .or_insert_with(|| Followed {
                    command: command.to_owned(),
                    code: code.to_owned(),
                    field: refused.field.clone(),
                    count: 0,
                    later_success: 0,
                    attempts: 0,
                });
            entry.count += 1;
            if let Some((_, attempts)) = success {
                entry.later_success += 1;
                entry.attempts += attempts;
            }
        }
    }

    let mut followed: Vec<Followed> = followed.into_values().collect();
    followed.sort_by(|a, b| {
        // Médias comparadas em cruz, sem ponto flutuante; sem sucesso posterior não há média e vai ao fim.
        let cross = |x: &Followed, y: &Followed| {
            u128::from(x.attempts) * u128::from(y.later_success.max(1))
        };
        cross(b, a).cmp(&cross(a, b)).then(b.count.cmp(&a.count))
    });

    followed
}

/// Usage errors and the refusals of `omhl hook` and git hook runs, most frequent first.
pub(crate) fn counted_refusals<'a>(runs: impl IntoIterator<Item = &'a Run>) -> Vec<Counted> {
    let mut counts: BTreeMap<CountedKey<'_>, u64> = BTreeMap::new();
    for run in runs {
        let Some(code) = run.code.as_deref() else {
            continue;
        };
        let source = match run.caller {
            _ if code == USAGE_ERROR => Source::UsageError,
            Who::ClaudeHook => Source::Hook,
            Who::GitHook => Source::GitHook,
            Who::Agent | Who::Unmarked => continue,
        };
        *counts
            .entry((run.command.as_deref(), code, run.field.as_deref(), source))
            .or_default() += 1;
    }

    let mut counted: Vec<Counted> = counts
        .into_iter()
        .map(|((command, code, field, source), count)| Counted {
            source,
            code: code.to_owned(),
            field: field.map(str::to_owned),
            command: command.map(str::to_owned),
            count,
        })
        .collect();
    counted.sort_by_key(|refusal| Reverse(refusal.count));

    counted
}

#[cfg(test)]
mod tests;
