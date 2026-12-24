//! Os hooks de borda do Claude Code: marca de nascimento, portão de criação e avisos de push.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hexcore::SemanticId;
use serde_json::{Value, json};

use super::error::AppError;
use super::gate_worktree::{self, Decision, REFUSAL_CODES};
use super::heal_branch_marks;
use super::review_warnings;
use super::runtime::Runtime;
use super::shown::warning_counts;
use crate::error::RuleCode;
use crate::ports::git::GitProbe;
use crate::ports::provider::build_unattended;
use crate::ports::workflow::read_workflow;
use crate::probe::ProbeError;
use crate::project::Env;
use crate::project::marker::find_marker;
use crate::provider::{RepoRef, repo_from_origin_url, targets_other_repo};
use crate::runner::CommandRunner;
use crate::workflow::config::ProviderConfig;
use crate::workflow::shell::git_command::{
    BranchName, GitCommand, MergeArgs, PushTarget, recognize,
};

/// Abaixo do timeout de 10 s da entrada do `hooks.json`.
pub const PUSH_WARNING_TIMEOUT: Duration = Duration::from_secs(5);

/// Prazo somado dos avisos de push de uma linha, abaixo do timeout de 10 s do `hooks.json`.
pub const PUSH_WARNING_BUDGET: Duration = Duration::from_secs(6);

const PROTECTED: &str = "main";
const PUSH_CODE: &str = "protected-branch-push";
const GATE_UNAVAILABLE: &str = "creation-gate-unavailable";
/// The failed read keeps no cause of its own; the line shown to the agent is the push warning.
const UNREAD_CODE: &str = RuleCode::ProbeFailed.as_str();
const GATE_REFUSED: &str = "worktree-gate-refused";
pub(super) const MERGE_DENIAL_CODE: &str = "merge-through-omhl";
const MERGE_DENIAL: &str = "with the provider integration on, the agent merges only through omhl merge <work-item> [--squash|--rebase], which checks the CI and the delivery gate before the merge and closes the work item; the owner can still merge on GitHub";
const TARGET_FORMS: &str = "the merge target does not read as -R/--repo [HOST/]OWNER/REPO or https://HOST/OWNER/REPO/pull/N, so it counts as this project";
const ORIGIN_UNREAD: &str = "this project's repository could not be read from origin, so the merge target counts as this project";
const TOOL_WRITE: &str = "; this write does not go through the git hooks, and only the branch protection configured on GitHub blocks it";
const HOOKS_BLOCK: &str = ", and only the installed git hooks block a direct push";

pub struct BashEvent {
    pub cwd: PathBuf,
    pub command: String,
}

pub struct WriteToolEvent {
    pub cwd: PathBuf,
    pub owner: Option<String>,
    pub repo: Option<String>,
    pub branch: Option<String>,
}

pub struct MergeToolEvent {
    pub cwd: PathBuf,
    pub owner: Option<String>,
    pub repo: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuardOutcome {
    pub deny: Option<String>,
    pub context: Vec<String>,
    /// The code of the denial, or of the failure that left the guard undecided; a plain warning has none.
    pub code: Option<String>,
    /// The review warnings the context tells about, counted by code.
    pub warnings: BTreeMap<String, u64>,
}

impl GuardOutcome {
    fn refuse(&mut self, code: &str, reason: String) {
        self.deny = Some(reason);
        self.code = Some(code.to_owned());
    }

    fn undecided(&mut self, code: &str, line: String) {
        self.context.push(line);
        self.code.get_or_insert_with(|| code.to_owned());
    }
}

pub struct ProviderAccess<'a> {
    pub runner: &'a dyn CommandRunner,
    pub timeout: Duration,
}

/// Roda depois do comando: a marca vem da lista das branches, não do nome escrito.
/// The literal names of the branches a Bash command creates.
pub fn created_branches(command: &str) -> Vec<String> {
    recognize(command)
        .into_iter()
        .filter_map(|recognized| match recognized {
            GitCommand::CreateBranch(BranchName::Literal(name)) => Some(name),
            _ => None,
        })
        .collect()
}

pub fn branch_birth(event: &BashEvent) -> Result<Value, AppError> {
    let creates = recognize(&event.command)
        .iter()
        .any(|command| matches!(command, GitCommand::CreateBranch(_)));
    if creates {
        heal_branch_marks(&event.cwd)?;
    }

    Ok(json!({}))
}

pub fn command_guard(
    event: &BashEvent,
    gh: &ProviderAccess<'_>,
    env: &Env<'_>,
) -> Result<GuardOutcome, AppError> {
    let mut outcome = GuardOutcome::default();
    let commands = recognize(&event.command);
    for command in &commands {
        match command {
            GitCommand::CreateBranch(BranchName::Literal(name)) if outcome.deny.is_none() => {
                creation_gate(&event.cwd, name, env, &mut outcome);
            }
            GitCommand::CreateBranch(BranchName::Unknown) => match gate_enabled(&event.cwd) {
                Ok(false) => {}
                Ok(true) => outcome.undecided(GATE_UNAVAILABLE, format!(
                    "{GATE_UNAVAILABLE}: the creation gate cannot read a branch name that only the shell knows; the command goes on, and gate-delivery and close still check the work item"
                )),
                Err(error) => outcome.undecided(error.code(), format!(
                    "{GATE_UNAVAILABLE}: the creation gate could not decide on a branch name that only the shell knows ({}); the command goes on, and gate-delivery and close still check the work item",
                    error.code()
                )),
            },
            GitCommand::ProviderMerge(merge) if outcome.deny.is_none() && !merge.help => {
                match integration_on(&event.cwd) {
                    Ok(true) => {
                        if let Some(reason) = gh_merge_denial(&event.cwd, merge, env) {
                            outcome.refuse(MERGE_DENIAL_CODE, reason);
                        }
                    }
                    Ok(false) => {}
                    Err(error) => outcome.refuse(error.code(), format!(
                        "{}: {}; the integration could not be read, so gh pr merge stays denied; {}",
                        error.code(),
                        error.message(),
                        merge_denial()
                    )),
                }
            }
            _ => {}
        }
    }
    // Uma negação já decidida não espera pelo gh: o comando não roda.
    if outcome.deny.is_some() {
        return Ok(outcome);
    }
    let deadline = Instant::now() + PUSH_WARNING_BUDGET;
    for command in &commands {
        if let GitCommand::Push(targets) = command {
            match push_warning(&event.cwd, targets, gh, deadline) {
                Ok(line) => outcome.context.extend(line),
                Err(()) => outcome.undecided(UNREAD_CODE, unread_line(HOOKS_BLOCK)),
            }
        }
    }

    Ok(outcome)
}

pub fn write_tool_warning(
    event: &WriteToolEvent,
    gh: &ProviderAccess<'_>,
) -> Result<GuardOutcome, AppError> {
    let deadline = Instant::now() + PUSH_WARNING_BUDGET;
    let (provider, origin) = match provider_and_origin(&event.cwd, deadline) {
        Ok(Some(found)) => found,
        Ok(None) => return Ok(GuardOutcome::default()),
        Err(()) => return Ok(unread_write()),
    };
    let Some(branch) = event.branch.as_deref() else {
        return Ok(warning(format!(
            "{PUSH_CODE}: the call names no branch, so it may write to the default branch of the repository; {PROTECTED} and the default branch receive the delivery through a pull request{TOOL_WRITE}"
        )));
    };
    if branch == PROTECTED {
        return Ok(warning(protected_line(PROTECTED, TOOL_WRITE)));
    }
    let same_repo = matches!(
        (&event.owner, &event.repo, &origin),
        (Some(owner), Some(repo), Ok(Some(origin)))
            if origin.path[0].eq_ignore_ascii_case(owner) && origin.path[1].eq_ignore_ascii_case(repo)
    );
    if origin.is_err() {
        return Ok(unread_write());
    }
    if !same_repo {
        return Ok(GuardOutcome::default());
    }

    Ok(match read_default_branch(&provider, origin, gh, deadline) {
        Ok(default) if default == branch => warning(protected_line(&default, TOOL_WRITE)),
        Ok(_) => GuardOutcome::default(),
        Err(()) => unread_write(),
    })
}

/// Lê só a declaração da integração, nunca o banco: um banco travado não segura a decisão.
pub fn merge_tool_guard(event: &MergeToolEvent) -> Result<GuardOutcome, AppError> {
    if !integration_on(&event.cwd)? {
        return Ok(GuardOutcome::default());
    }
    // Uma barra dentro do dono ou do repo mudaria o host lido do alvo.
    let deny = match (&event.owner, &event.repo) {
        (Some(owner), Some(repo)) if !owner.contains('/') && !repo.contains('/') => {
            target_denial(&event.cwd, &[format!("{owner}/{repo}")])
        }
        _ => Some(malformed_target_denial()),
    };
    let mut outcome = GuardOutcome::default();
    if let Some(reason) = deny {
        outcome.refuse(MERGE_DENIAL_CODE, reason);
    }

    Ok(outcome)
}

fn merge_denial() -> String {
    format!("{MERGE_DENIAL_CODE}: {MERGE_DENIAL}")
}

fn malformed_target_denial() -> String {
    format!("{MERGE_DENIAL_CODE}: {TARGET_FORMS}; {MERGE_DENIAL}")
}

/// Sem flag nem URL, o alvo vem do `GH_REPO`; sem nenhum, é este projeto.
fn gh_merge_denial(cwd: &Path, merge: &MergeArgs, env: &Env<'_>) -> Option<String> {
    if !merge.targets.is_empty() {
        return target_denial(cwd, &merge.targets);
    }
    match merge.gh_repo.as_ref().or(env.gh_repo.as_ref()) {
        Some(gh_repo) => target_denial(cwd, std::slice::from_ref(gh_repo)),
        None => Some(merge_denial()),
    }
}

/// Passa só quando todo alvo lê no formato estrito e é outro repositório.
fn target_denial(cwd: &Path, targets: &[String]) -> Option<String> {
    let deadline = Instant::now() + PUSH_WARNING_BUDGET;
    let Ok(Some((_, Ok(Some(origin))))) = provider_and_origin(cwd, deadline) else {
        return Some(format!(
            "{MERGE_DENIAL_CODE}: {ORIGIN_UNREAD}; {MERGE_DENIAL}"
        ));
    };
    targets
        .iter()
        .find_map(|target| match targets_other_repo(target, &origin) {
            Some(true) => None,
            Some(false) => Some(merge_denial()),
            None => Some(malformed_target_denial()),
        })
}

/// Sem marcador ou fora de um repositório git, não há integração a ler.
fn integration_on(cwd: &Path) -> Result<bool, AppError> {
    let Some(located) = find_marker(cwd)? else {
        return Ok(false);
    };
    // Só fora de um repositório não há integração; outra falha do git nega (falha fechada).
    let main_dir = match GitProbe::new(&located.root).main_dir() {
        Ok(main_dir) => main_dir,
        Err(error) if outside_repository(&error) => return Ok(false),
        Err(error) => return Err(AppError::probe_failed(&error.message)),
    };

    Ok(read_workflow(&main_dir)
        .map_err(AppError::invalid_workflow)?
        .provider
        .is_some())
}

/// O git roda com LC_ALL=C, então a mensagem é estável.
fn outside_repository(error: &ProbeError) -> bool {
    error.message.contains("not a git repository")
}

fn warning(line: String) -> GuardOutcome {
    GuardOutcome {
        context: vec![line],
        ..GuardOutcome::default()
    }
}

fn unread_write() -> GuardOutcome {
    let mut outcome = GuardOutcome::default();
    outcome.undecided(UNREAD_CODE, unread_line(TOOL_WRITE));

    outcome
}

fn creation_gate(cwd: &Path, branch: &str, env: &Env<'_>, outcome: &mut GuardOutcome) {
    match gate_verdict(cwd, branch, env) {
        Ok(Some((work_item, warnings))) => {
            let notice = review_warnings::notice(&work_item, &warnings);
            outcome.context.extend(notice);
            // One command line may create more than one branch.
            for (code, count) in warning_counts(&warnings) {
                *outcome.warnings.entry(code).or_default() += count;
            }
        }
        Ok(None) => {}
        Err(error) if REFUSAL_CODES.contains(&error.code()) => {
            outcome.refuse(error.code(), refusal_reason(branch, &error));
        }
        Err(error) => outcome.undecided(error.code(), format!(
            "{GATE_UNAVAILABLE}: the creation gate could not decide on {branch} ({}); the command goes on, and gate-delivery and close still check the work item",
            error.code()
        )),
    }
}

/// O banco só abre aqui, com o portão ligado e um nome literal.
fn gate_enabled(cwd: &Path) -> Result<bool, AppError> {
    let Some(located) = find_marker(cwd)? else {
        return Ok(false);
    };
    let main_dir = GitProbe::new(&located.root)
        .main_dir()
        .map_err(|error| AppError::probe_failed(&error.message))?;

    Ok(read_workflow(&main_dir)?.creation_gate.enabled)
}

/// An allowed branch may carry the review warnings of its work item.
fn gate_verdict(
    cwd: &Path,
    branch: &str,
    env: &Env<'_>,
) -> Result<Option<(SemanticId, Vec<Value>)>, AppError> {
    if !gate_enabled(cwd)? {
        return Ok(None);
    }
    let Decision::NeedsDatabase(pending) = gate_worktree::decide(cwd, branch)? else {
        return Ok(None);
    };
    let runtime = Runtime::discover(cwd, None, env)?;
    let mut app = runtime.app()?;
    let work_item = pending.work_item().clone();
    gate_worktree::finish(&mut app, pending)?;
    // A failed read of the warnings must not change what the gate answered.
    let warnings = app.review_warnings(&work_item).unwrap_or_default();

    Ok(Some((work_item, warnings)))
}

fn refusal_reason(branch: &str, error: &AppError) -> String {
    let refusal = error.to_json();
    let context = &refusal["error"]["details"][0]["context"];
    let missing: Vec<&str> = context["missing"]
        .as_array()
        .map(|atoms| atoms.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let blockers: Vec<String> = context["blockers"]
        .as_array()
        .map(|items| items.iter().filter_map(format_blocker).collect())
        .unwrap_or_default();

    let mut parts = Vec::new();
    if !missing.is_empty() {
        parts.push(format!("missing {}", missing.join(", ")));
    }
    if !blockers.is_empty() {
        parts.push(format!("blockers: {}", blockers.join("; ")));
    }
    let cause = if parts.is_empty() {
        format!("{}: {}", error.code(), error.message())
    } else {
        parts.join("; ")
    };

    format!(
        "{GATE_REFUSED}: the branch {branch} cannot be created yet ({cause}); record what is missing for the work item (premise or spec), as omhl gate-worktree --branch {branch} lists, and run the command again"
    )
}

fn format_blocker(blocker: &Value) -> Option<String> {
    let reason = blocker.get("reason").and_then(Value::as_str)?;
    let next_step = blocker.get("next_step").and_then(Value::as_str)?;
    match blocker.get("expected").and_then(Value::as_str) {
        Some(expected) => Some(format!("{reason} (expected {expected}): {next_step}")),
        None => Some(format!("{reason}: {next_step}")),
    }
}

/// `Err` é a leitura falha; quem chama avisa que não leu.
fn push_warning(
    cwd: &Path,
    targets: &[PushTarget],
    gh: &ProviderAccess<'_>,
    deadline: Instant,
) -> Result<Option<String>, ()> {
    // Fora de um projeto omhl com provedor nenhuma leitura avisa.
    let Some((config, origin)) = provider_and_origin(cwd, deadline)? else {
        return Ok(None);
    };
    if Instant::now() >= deadline {
        return Err(());
    }
    let probe = GitProbe::new(cwd).with_deadline(deadline);
    let current = match targets.contains(&PushTarget::Current) {
        true => probe.current_branch().map_err(|_| ())?,
        false => None,
    };
    let reaches = |branch: &str| {
        targets.iter().any(|target| target.hits(branch)) || current.as_deref() == Some(branch)
    };
    if reaches(PROTECTED) {
        return Ok(Some(protected_line(PROTECTED, HOOKS_BLOCK)));
    }
    let default = read_default_branch(&config, origin, gh, deadline)?;

    Ok(reaches(&default).then(|| protected_line(&default, HOOKS_BLOCK)))
}

type ProviderAndOrigin = (ProviderConfig, Result<Option<RepoRef>, ()>);

/// `Err` vira o aviso de leitura falha; `Ok(None)` não avisa.
fn provider_and_origin(cwd: &Path, deadline: Instant) -> Result<Option<ProviderAndOrigin>, ()> {
    let main_dir = match GitProbe::new(cwd).with_deadline(deadline).main_dir() {
        Ok(main_dir) => main_dir,
        Err(error) if outside_repository(&error) => return Ok(None),
        Err(_) => return Err(()),
    };
    if find_marker(&main_dir).map_err(|_| ())?.is_none() {
        return Ok(None);
    }
    let Some(provider) = read_workflow(&main_dir).map_err(|_| ())?.provider else {
        return Ok(None);
    };
    let origin = origin_repo(&main_dir, &provider, deadline);

    Ok(Some((provider, origin)))
}

fn origin_repo(
    main_dir: &Path,
    provider: &ProviderConfig,
    deadline: Instant,
) -> Result<Option<RepoRef>, ()> {
    let url = GitProbe::new(main_dir)
        .with_deadline(deadline)
        .origin_url()
        .map_err(|_| ())?;
    Ok(url.and_then(|url| repo_from_origin_url(&url, &provider.host)))
}

/// Toda falha, inclusive sem origin ou com o prazo vencido, é `Err`, e quem chama avisa que não leu.
fn read_default_branch(
    config: &ProviderConfig,
    origin: Result<Option<RepoRef>, ()>,
    gh: &ProviderAccess<'_>,
    deadline: Instant,
) -> Result<String, ()> {
    let repo = origin?.ok_or(())?;
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(());
    }
    build_unattended(config, gh.runner, gh.timeout.min(remaining))
        .default_branch(&repo)
        .map_err(|_| ())
}

fn protected_line(branch: &str, blocker: &str) -> String {
    let also_main = if branch == PROTECTED {
        ""
    } else {
        " (the default branch of the provider)"
    };
    format!(
        "{PUSH_CODE}: this push reaches {branch}{also_main}; {branch} receives the delivery through a pull request{blocker}"
    )
}

fn unread_line(blocker: &str) -> String {
    format!(
        "{PUSH_CODE}: the default branch could not be read, so this warning covers only {PROTECTED}; {PROTECTED} receives the delivery through a pull request{blocker}"
    )
}

#[cfg(test)]
mod tests;
