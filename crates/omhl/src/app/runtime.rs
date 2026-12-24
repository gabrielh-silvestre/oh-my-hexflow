use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use hexcore::{Clock, Config, TenantId};
use serde_json::{Value, json};

use super::App;
use super::action::{Action, Caller};
use super::engine::add_warnings;
use super::error::AppError;
use super::gate_worktree::{self, Decision};
use super::git_version;
use super::report_codes::report_codes;
use super::report_usage::report_usage;
use super::retry::{RetryPolicy, with_retry};
use super::setup;
use super::shown::shown_counts;
use crate::facade::{Omhl, OmhlDeps, SessionSource};
use crate::ports::blob::BlobStore;
use crate::ports::clock::SystemClock;
use crate::ports::git::GitProbe;
use crate::ports::hooks::own_hooks_dir;
use crate::ports::ids::V7Ids;
use crate::ports::paths::resolve_physical;
use crate::ports::process::{
    ProcessRunner, SweepReport, SweptProcess, sweep_project_strays, sweep_strays,
};
use crate::ports::provider::MERGE_PROVIDER_TIMEOUT;
use crate::project::marker::find_marker;
use crate::project::paths::{data_root, default_db_path, prepare_db_file};
use crate::project::{Env, ProjectError};

const SWEEP_LOG: &str = "sweep.jsonl";
const SWEEP_LOG_ROTATED: &str = "sweep.jsonl.1";
/// Acima disto o log gira para `sweep.jsonl.1` antes da próxima linha.
const SWEEP_LOG_MAX_BYTES: u64 = 1024 * 1024;

pub struct Runtime {
    tenant: TenantId,
    db_path: PathBuf,
    clock: SystemClock,
    ids: V7Ids,
    probe: GitProbe,
    session: SessionSource,
    root: PathBuf,
    retry: RetryPolicy,
    runner: ProcessRunner,
    byproducts: BlobStore,
    /// Diretório do processo, não o `--project-dir`: é contra ele que o git resolve um `GIT_INDEX_FILE` relativo.
    cwd: PathBuf,
    data_root: Option<PathBuf>,
}

impl Runtime {
    pub fn discover(start: &Path, db: Option<&Path>, env: &Env<'_>) -> Result<Runtime, AppError> {
        let located = find_marker(start)?.ok_or_else(AppError::no_marker)?;
        let db_path = match db {
            Some(path) => path.to_path_buf(),
            None => default_db_path(env)?,
        };
        if is_inside(&db_path, &located.root)? {
            return Err(AppError::db_inside_project());
        }
        prepare_db_file(&db_path)?;

        Runtime::at(located.root, located.marker.tenant, db_path, env)
    }

    /// Sem procurar o marcador nem preparar o arquivo do banco, o que fica a cargo de quem chama.
    pub(super) fn at(
        root: PathBuf,
        tenant: TenantId,
        db_path: PathBuf,
        env: &Env<'_>,
    ) -> Result<Runtime, AppError> {
        let cwd = std::env::current_dir().map_err(|_| AppError::invalid_project_dir())?;
        let byproducts = BlobStore::new(&db_path, &tenant);

        Ok(Runtime {
            tenant,
            byproducts,
            db_path,
            clock: SystemClock,
            ids: V7Ids,
            probe: GitProbe::new(&root).with_index_file(env.git_index_file.map(Path::new), &cwd),
            session: env.session.clone().into(),
            root,
            retry: RetryPolicy::default(),
            runner: ProcessRunner::bound_to_parent(env.parent_pid),
            cwd,
            data_root: data_root(env),
        })
    }

    pub fn app(&self) -> Result<App<'_>, AppError> {
        let deps = self.deps();
        let hooks_dir = hooks_dir_under(self.data_root.as_deref());

        Ok(App::open(&self.db_path, &self.tenant, deps, &self.retry)?
            .with_project_root(&self.root)
            .with_exec(&self.runner, &self.byproducts)
            .with_retention(&self.byproducts)
            .with_commit_mark(&self.probe)
            .with_native_resolver(&self.probe)
            .with_hooks_dir(hooks_dir)
            .with_provider_runner(&self.runner, MERGE_PROVIDER_TIMEOUT))
    }

    fn deps(&self) -> OmhlDeps<'_> {
        OmhlDeps {
            clock: &self.clock,
            ids: &self.ids,
            probe: &self.probe,
            session: &self.session,
        }
    }

    /// Lê o tenant sem criá-lo: o `app` o cria ao abrir.
    pub(super) fn tenant_exists(&self) -> Result<bool, AppError> {
        let config = Config {
            busy_timeout: self.retry.busy_timeout,
            ..Config::new(self.db_path.clone())
        };

        with_retry(&self.retry, || {
            Ok(Omhl::open(&config, self.deps())?.tenant_exists(&self.tenant)?)
        })
    }

    pub fn git_notice(&self) -> Option<String> {
        git_version::notice(&self.probe.version())
    }

    fn check_sweep(&self) -> Result<Value, AppError> {
        let report = sweep_strays().map_err(|_| AppError::process_table_unreadable())?;
        self.append_sweep_log(&report);

        Ok(json!({
            "scan_timed_out": report.scan_timed_out,
            "swept": swept_json(&report.swept),
            "unreadable": report.unreadable,
        }))
    }

    fn sweep_quietly(&self) {
        if let Ok(report) = sweep_project_strays(&self.root) {
            self.append_sweep_log(&report);
        }
    }

    fn append_sweep_log(&self, report: &SweepReport) {
        let Some(data_root) = &self.data_root else {
            return;
        };
        if report.swept.is_empty() {
            return;
        }
        let dir = data_root.join("omhl");
        let line = json!({
            "cwd": self.cwd.to_string_lossy(),
            "pid": std::process::id(),
            "swept": swept_json(&report.swept),
            "ts": self.clock.now(),
        });
        let log_path = dir.join(SWEEP_LOG);
        let _ = std::fs::create_dir_all(&dir).and_then(|()| {
            // Uma só geração antiga: duas rotações simultâneas podem perder uma geração (aceito).
            if std::fs::metadata(&log_path).is_ok_and(|meta| meta.len() > SWEEP_LOG_MAX_BYTES) {
                std::fs::rename(&log_path, dir.join(SWEEP_LOG_ROTATED))?;
            }
            let mut log = OpenOptions::new()
                .append(true)
                .create(true)
                .open(&log_path)?;
            writeln!(log, "{line}")
        });
    }
}

/// A pasta de ganchos do usuário: a do binário instalado à parte, ou a da pasta de dados.
pub(super) fn user_hooks_dir(env: &Env<'_>) -> Option<PathBuf> {
    hooks_dir_under(data_root(env).as_deref())
}

fn hooks_dir_under(data_root: Option<&Path>) -> Option<PathBuf> {
    own_hooks_dir().or_else(|| data_root.map(|dir| dir.join("omhl").join("hooks")))
}

fn unresolved_db_path() -> ProjectError {
    ProjectError {
        code: "database-file",
        message: "the database path cannot be resolved".to_owned(),
    }
}

/// Resolve os links do caminho inteiro e da raiz (o `..` e o link para dentro do projeto também contam).
/// O `absolute` vem antes porque `resolve_physical` perde o `..` inicial de um caminho relativo.
pub(super) fn is_inside(path: &Path, root: &Path) -> Result<bool, ProjectError> {
    let absolute = std::path::absolute(path).map_err(|_| unresolved_db_path())?;
    let physical = resolve_physical(&absolute).map_err(|_| unresolved_db_path())?;
    let root = resolve_physical(root).map_err(|_| unresolved_db_path())?;

    Ok(physical.starts_with(root))
}

fn swept_json(swept: &[SweptProcess]) -> Value {
    swept
        .iter()
        .map(|process| {
            json!({ "comm": process.comm, "owner_pid": process.owner_pid, "pid": process.pid })
        })
        .collect()
}

/// O veredito sem premissa a consultar não pode criar o arquivo do banco, que o `discover` prepara.
fn run_gate_worktree(
    start: &Path,
    db: Option<&Path>,
    env: &Env<'_>,
    branch: &str,
) -> Result<Value, AppError> {
    match gate_worktree::decide(start, branch)? {
        Decision::Final(verdict) => Ok(verdict),
        Decision::NeedsDatabase(pending) => {
            let runtime = Runtime::discover(start, db, env)?;
            let mut app = runtime.app()?;
            let work_item = pending.work_item().clone();
            let mut verdict = gate_worktree::finish(&mut app, pending)?;
            add_warnings(&mut verdict, app.review_warnings(&work_item)?);
            Ok(verdict)
        }
    }
}

pub fn run_action(
    start: &Path,
    db: Option<&Path>,
    env: &Env<'_>,
    caller: &Caller,
    action: &Action,
) -> Result<Value, AppError> {
    if matches!(std::fs::metadata(start), Err(error) if error.kind() == ErrorKind::NotFound) {
        return Err(AppError::project_dir_missing());
    }
    if let Action::GateWorktree { branch } = action {
        return run_gate_worktree(start, db, env, branch);
    }
    // The setup runs on a folder that may not be a project yet, so it looks for no marker.
    if let Action::Setup {
        folder,
        check,
        input,
    } = action
    {
        return setup::run(start, db, env, caller, folder, check.as_deref(), input);
    }
    // The table is compiled in: the listing needs neither a project nor a database.
    if matches!(action, Action::ReportCodes) {
        return Ok(report_codes());
    }
    // It reads only the telemetry file, so it opens no database.
    if let Action::ReportUsage {
        all_projects,
        commands,
    } = action
    {
        return report_usage(start, env, *all_projects, commands);
    }
    let runtime = Runtime::discover(start, db, env)?;

    match action {
        // The times shown come from the telemetry file, which the engine never reads.
        Action::ReportDecisionReviews { .. } => {
            let mut report = runtime.app()?.dispatch(caller, action)?;
            report["totals"]["shown"] = shown_counts(start, env);
            Ok(report)
        }
        Action::CheckSweep => runtime.check_sweep(),
        Action::CheckRun { .. } => {
            runtime.sweep_quietly();
            runtime.app()?.dispatch(caller, action)
        }
        _ => runtime.app()?.dispatch(caller, action),
    }
}
