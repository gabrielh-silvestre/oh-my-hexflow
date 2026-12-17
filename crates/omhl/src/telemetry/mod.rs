//! What a telemetry line holds, as values of omhl, and the daily folding of old lines; no I/O.

mod compact;

use std::collections::BTreeMap;
use std::time::Duration;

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Total {
    pub key: TotalKey,
    pub sums: Sums,
    /// The instant of the latest rewrite; it says nothing about when the runs happened.
    pub observed_ns: u64,
}
