//! The event of one run: what may be written about it, and the cleanup that may follow.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hexcore::{SemanticId, SessionLabel};

use super::outcome::{RunOutcome, Target};
use super::report_codes::USAGE_ERROR;
use super::runtime::is_inside;
use super::wire;
use crate::graphs;
use crate::guard::known_role;
use crate::mechanical::branch::{BranchKind, classify};
use crate::ports::{meter, telemetry};
use crate::project::Env;
use crate::project::marker::find_marker;
use crate::project::paths::data_root;
use crate::telemetry::{Event, Run, Who};
use crate::workflow::branch_policy::BranchConfig;
use crate::workflow::config::{parse_workflow, telemetry_enabled};
use crate::workflow::names::{WORK_ITEM_ID_PREFIX, work_item_of_folder};

pub(super) const FILE_NAME: &str = "telemetry.jsonl";

/// Both clocks of a run: the wall clock only orders and expires, durations are monotonic.
pub struct RunClock {
    at: SystemTime,
    started: Instant,
}

impl RunClock {
    pub fn start() -> RunClock {
        RunClock {
            at: SystemTime::now(),
            started: Instant::now(),
        }
    }
}

/// What the command line of a run was, in words that come from omhl's own definition of it.
#[derive(Debug, Default)]
pub struct Invocation {
    pub command: Option<String>,
    pub options: Vec<String>,
    pub format: Option<String>,
    pub project_dir: Option<PathBuf>,
    pub custom_db: bool,
    pub hook: bool,
    pub git_hook: bool,
    pub output_bytes: u64,
}

/// Records the event of a returning run and then cleans the file; a failure changes nothing.
pub fn record_run(env: &Env<'_>, clock: &RunClock, call: Invocation, outcome: &RunOutcome) {
    let duration = clock.started.elapsed();
    let meter = meter::take();
    if call.custom_db {
        return;
    }
    let start = match &call.project_dir {
        Some(dir) => std::path::absolute(dir),
        None => std::env::current_dir(),
    };
    let Ok(Some(located)) = start.map(|start| find_marker(&start).ok().flatten()) else {
        return;
    };
    let Some(folder) = data_root(env).map(|base| base.join("omhl")) else {
        return;
    };
    // O banco é recusado dentro do projeto; a telemetria fica ao lado dele.
    if is_inside(&folder, &located.root).unwrap_or(true) {
        return;
    }
    let Ok(workflow) = telemetry::main_workflow(&located.root) else {
        return;
    };
    if !telemetry_enabled(&workflow) {
        return;
    }
    let branch = parse_workflow(Path::new("workflow.toml"), workflow.as_bytes())
        .map(|config| config.branch)
        .unwrap_or_default();

    let session = env
        .session
        .as_ref()
        .and_then(|session| session.to_str())
        .filter(|session| SessionLabel::parse(session).is_ok());
    let caller = if call.hook {
        Who::ClaudeHook
    } else if call.git_hook || env.git_index_file.is_some() {
        Who::GitHook
    } else if env.session.is_some() || env.role.is_some() || env.claude_code {
        Who::Agent
    } else {
        Who::Unmarked
    };
    let target = targets(&outcome.target, &branch);
    let field = match outcome.code.as_deref() {
        // Num erro de uso o campo é o nome do `ErrorKind` do clap, não um caminho do pedido.
        Some(USAGE_ERROR) => outcome.field.clone(),
        _ => outcome.field.as_deref().and_then(known_field),
    };
    let at_ns = nanos(clock.at);
    let event = Event::Run(Run {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        at_ns,
        duration_us: micros(duration),
        lock_us: micros(meter.lock_wait),
        disk_us: micros(meter.disk),
        child_us: meter
            .child
            .into_iter()
            .map(|(program, time)| (program, micros(time)))
            .collect(),
        command: call.command,
        options: call.options,
        format: call.format,
        output_bytes: call.output_bytes,
        records: meter.records,
        work_item: target
            .iter()
            .find(|id| id.starts_with(WORK_ITEM_ID_PREFIX))
            .cloned(),
        target,
        role: env.role.as_deref().and_then(known_role).map(str::to_owned),
        session: session.map(str::to_owned),
        project: located.marker.tenant.as_str().to_owned(),
        caller,
        claude: env.session.is_some() || call.hook,
        code: outcome.code.clone(),
        field,
        warnings: outcome.warnings.clone(),
    });

    let path = folder.join(FILE_NAME);
    if telemetry::append(&path, &event) && !caller.is_hook() {
        let _ = telemetry::clean(&path, nanos(SystemTime::now()));
    }
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

fn nanos(time: SystemTime) -> u64 {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();

    u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
}

/// Only well-formed ids; of a branch name or a spec path, only the work item id.
fn targets(written: &[Target], branch: &BranchConfig) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for target in written {
        let id = match target {
            Target::Id(id) => SemanticId::parse(id).is_ok().then(|| id.clone()),
            Target::Branch(name) => match classify(branch, name) {
                BranchKind::WorkItem { id, .. } => Some(id.as_str().to_owned()),
                _ => None,
            },
            Target::SpecPath(path) => spec_work_item(path),
        };
        ids.extend(id.filter(|id| !ids.contains(id)));
    }

    ids
}

fn spec_work_item(path: &Path) -> Option<String> {
    path.components().find_map(|component| {
        let Component::Normal(folder) = component else {
            return None;
        };
        let id = work_item_of_folder(folder.to_str()?)?;

        Some(format!("{WORK_ITEM_ID_PREFIX}{id}"))
    })
}

/// Cut before the first segment omhl does not know, because an unknown key is text somebody typed.
fn known_field(path: &str) -> Option<String> {
    let properties: BTreeSet<String> = graphs::property_names();
    let kept: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty() && !segment.bytes().all(|byte| byte.is_ascii_digit()))
        .take_while(|segment| wire::is_request_key(segment) || properties.contains(*segment))
        .collect();

    (!kept.is_empty()).then(|| kept.join("/"))
}

#[cfg(test)]
mod tests;
