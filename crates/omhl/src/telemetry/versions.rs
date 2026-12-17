//! The omhl versions side by side, over every run and total of a project.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::{Run, Sums, Total, command_line};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CommandVersions {
    pub command: String,
    /// Newest first.
    pub versions: Vec<(String, Sums)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct VersionRefusals {
    pub version: String,
    pub codes: BTreeMap<String, u64>,
}

impl VersionRefusals {
    /// The refusals of the codes `of` picks.
    pub(crate) fn count(&self, of: impl Fn(&str) -> bool) -> u64 {
        self.codes
            .iter()
            .filter(|(code, _)| of(code))
            .fold(0, |sum, (_, count)| sum.saturating_add(*count))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Versions {
    /// Only commands with runs in at least two versions, most runs first.
    pub commands: Vec<CommandVersions>,
    /// Every version with data, newest first.
    pub refusals: Vec<VersionRefusals>,
}

/// Numbers compare as numbers, so that 0.10.0 comes after 0.9.0.
fn newest_first(version: &str) -> Reverse<(Vec<u64>, &str)> {
    let numbers = version
        .split(['.', '-', '+'])
        .map_while(|part| part.parse().ok())
        .collect();

    Reverse((numbers, version))
}

pub(crate) fn versions<'a>(
    runs: impl IntoIterator<Item = &'a Run>,
    totals: impl IntoIterator<Item = &'a Total>,
) -> Versions {
    let mut commands: BTreeMap<&str, BTreeMap<&str, Sums>> = BTreeMap::new();
    let mut refusals: BTreeMap<&str, BTreeMap<String, u64>> = BTreeMap::new();
    let mut add = |version: &'a str, command: Option<&'a str>, code: Option<&str>, more: &Sums| {
        let codes = refusals.entry(version).or_default();
        if let Some(code) = code {
            let count = codes.entry(code.to_owned()).or_default();
            *count = count.saturating_add(more.runs);
        }
        if let Some(command) = command_line(command, code) {
            commands
                .entry(command)
                .or_default()
                .entry(version)
                .or_default()
                .add(more);
        }
    };
    for run in runs {
        add(
            &run.version,
            run.command.as_deref(),
            run.code.as_deref(),
            &run.sums(),
        );
    }
    for total in totals {
        add(
            &total.key.version,
            total.key.command.as_deref(),
            total.key.code.as_deref(),
            &total.sums,
        );
    }

    let mut commands: Vec<CommandVersions> = commands
        .into_iter()
        .filter(|(_, versions)| versions.len() > 1)
        .map(|(command, versions)| {
            let mut versions: Vec<(String, Sums)> = versions
                .into_iter()
                .map(|(version, sums)| (version.to_owned(), sums))
                .collect();
            versions.sort_by(|a, b| newest_first(&a.0).cmp(&newest_first(&b.0)));

            CommandVersions {
                command: command.to_owned(),
                versions,
            }
        })
        .collect();
    commands.sort_by_key(|command| {
        Reverse(
            command
                .versions
                .iter()
                .fold(0_u64, |runs, (_, sums)| runs.saturating_add(sums.runs)),
        )
    });
    let mut refusals: Vec<VersionRefusals> = refusals
        .into_iter()
        .map(|(version, codes)| VersionRefusals {
            version: version.to_owned(),
            codes,
        })
        .collect();
    refusals.sort_by(|a, b| newest_first(&a.version).cmp(&newest_first(&b.version)));

    Versions { commands, refusals }
}
