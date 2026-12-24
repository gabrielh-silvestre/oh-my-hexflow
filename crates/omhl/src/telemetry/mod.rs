//! What a telemetry line holds, as values of omhl, the folding of old lines and the sums of the report; no I/O.

pub(crate) mod chains;
mod compact;
pub(crate) mod usage;
pub(crate) mod versions;

use std::collections::BTreeMap;
use std::time::Duration;

use crate::app::USAGE_ERROR;

pub(crate) use self::compact::{Compacted, compact, is_due};

/// Detailed runs and the day of hook passes are kept for this long.
pub(crate) const RETENTION: Duration = Duration::from_secs(30 * 86_400);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    Run(Run),
    Total(Total),
    Head { at_ns: u64 },
    Cleanup { at_ns: u64, held_ms: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Who {
    ClaudeHook,
    GitHook,
    Agent,
    Unmarked,
}

impl Who {
    pub(crate) const ALL: [Who; 4] = [Who::ClaudeHook, Who::GitHook, Who::Agent, Who::Unmarked];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Who::ClaudeHook => "claude-hook",
            Who::GitHook => "git-hook",
            Who::Agent => "agent",
            Who::Unmarked => "unmarked",
        }
    }

    /// Hooks neither clean the file nor enter the chains of commands.
    pub(crate) fn is_hook(self) -> bool {
        matches!(self, Who::ClaudeHook | Who::GitHook)
    }
}

/// Times in microseconds, except the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run {
    pub version: String,
    pub at_ns: u64,
    pub duration_us: u64,
    pub lock_us: u64,
    pub disk_us: u64,
    pub child_us: BTreeMap<String, u64>,
    pub command: Option<String>,
    pub options: Vec<String>,
    pub format: Option<String>,
    pub output_bytes: u64,
    pub records: Option<u64>,
    pub target: Vec<String>,
    pub role: Option<String>,
    pub session: Option<String>,
    pub work_item: Option<String>,
    pub project: String,
    pub caller: Who,
    pub claude: bool,
    pub code: Option<String>,
    pub field: Option<String>,
    /// Times each warning code was shown.
    pub warnings: BTreeMap<String, u64>,
}

/// What old runs are added up by.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TotalKey {
    pub version: String,
    pub project: String,
    pub role: Option<String>,
    pub command: Option<String>,
    pub code: Option<String>,
    pub field: Option<String>,
    /// The UTC day, only on passes of `omhl hook` runs inside the retention.
    pub day: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Sums {
    pub runs: u64,
    pub duration_us: u64,
    pub lock_us: u64,
    pub disk_us: u64,
    pub child_us: BTreeMap<String, u64>,
    pub output_bytes: u64,
    pub records: u64,
    pub records_runs: u64,
    pub warnings: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Total {
    pub key: TotalKey,
    pub sums: Sums,
    /// The instant of the latest rewrite; it says nothing about when the runs happened.
    pub observed_ns: u64,
}

impl Run {
    /// The command of a command line that parsed; a usage error, a help or a version run has none.
    pub(crate) fn command_line(&self) -> Option<&str> {
        command_line(self.command.as_deref(), self.code.as_deref())
    }

    pub(crate) fn sums(&self) -> Sums {
        Sums {
            runs: 1,
            duration_us: self.duration_us,
            lock_us: self.lock_us,
            disk_us: self.disk_us,
            child_us: self.child_us.clone(),
            output_bytes: self.output_bytes,
            records: self.records.unwrap_or_default(),
            records_runs: u64::from(self.records.is_some()),
            warnings: self.warnings.clone(),
        }
    }
}

pub(crate) fn command_line<'a>(command: Option<&'a str>, code: Option<&str>) -> Option<&'a str> {
    command.filter(|_| code != Some(USAGE_ERROR))
}

impl Sums {
    /// Saturating: a hand-edited line must not panic the run that reads it.
    pub(crate) fn add(&mut self, more: &Sums) {
        for (into, value) in [
            (&mut self.runs, more.runs),
            (&mut self.duration_us, more.duration_us),
            (&mut self.lock_us, more.lock_us),
            (&mut self.disk_us, more.disk_us),
            (&mut self.output_bytes, more.output_bytes),
            (&mut self.records, more.records),
            (&mut self.records_runs, more.records_runs),
        ] {
            *into = into.saturating_add(value);
        }
        for (into, more) in [
            (&mut self.child_us, &more.child_us),
            (&mut self.warnings, &more.warnings),
        ] {
            for (name, value) in more {
                let into = into.entry(name.clone()).or_default();
                *into = into.saturating_add(*value);
            }
        }
    }
}
