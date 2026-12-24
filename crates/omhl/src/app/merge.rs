//! `omhl merge`: do PR achado pela branch até o fechamento com o nó do PR, sempre pelo `gh` da porta.

use std::path::PathBuf;

use hexcore::{PageRequest, SemanticId, Snapshot};
use serde_json::{Value, json};

use super::action::{Caller, CheckTarget};
use super::edge_hooks::MERGE_DENIAL_CODE;
use super::engine::{Engine, bounded_text, require_project_root};
use super::error::{AppError, CLOSE_REFUSED, CLOSE_WARNINGS, PULL_REQUEST_RECORD_EXISTS};
use super::tidy::{StageResult, tidy};
use crate::delivery_gate::{
    Forcing, GateSnapshots, PullRequestRecord, attestation_filter, close_verdict,
};
use crate::facade::{Closing, Delivery};
use crate::mechanical::branch::{BranchKind, classify};
use crate::native::CI_GREEN_ID;
use crate::ports::git::GitProbe;
use crate::ports::provider::build;
use crate::ports::workflow::read_workflow;
use crate::probe::ProbeError;
use crate::provider::{
    AttestResult, CI_NOT_GREEN, CI_REQUIRED_MISSING, CI_RUNNING, CheckState, CiDecision, CiVerdict,
    PrState, Provider, ProviderError, PullRequest, RedCheck, RepoRef, Strategy, ci_decision,
    ci_verdict, pull_request_id, repo_from_origin_url, required_of,
};
use crate::workflow::branch_policy::BranchConfig;
use crate::workflow::config::{NativeConfig, ProviderConfig};
use crate::workflow::division::{ChildState, Nesting};

const BEFORE_MERGE: &str = "before-merge";
const DEFAULT_HOST: &str = "github.com";
const STAYS_ON_GITHUB: &str = "the merge stays on GitHub: omhl merge merges nothing here";
const REPEAT: &str = "run omhl merge again";
const INTEGRATION_OFF: &str = "integration-off";
const HEAD_DETACHED: &str = "head-detached";
const BRANCH_NOT_WORK_ITEM: &str = "branch-not-work-item";
const ORIGIN_MISSING: &str = "origin-missing";
const ORIGIN_HOST_MISMATCH: &str = "origin-host-mismatch";
const PROVIDER_CLI_MISSING: &str = "provider-cli-missing";
const PROVIDER_NOT_AUTHENTICATED: &str = "provider-not-authenticated";
const PROVIDER_CLI_TOO_OLD: &str = "provider-cli-too-old";
const HEAD_NOT_PUSHED: &str = "head-not-pushed";
const PULL_REQUEST_BASE_MISMATCH: &str = "pull-request-base-mismatch";
const PULL_REQUEST_NOT_FOUND: &str = "pull-request-not-found";
const PULL_REQUEST_AMBIGUOUS: &str = "pull-request-ambiguous";
const FORK_UNSUPPORTED: &str = "fork-unsupported";
const MERGE_REFUSED: &str = "merge-refused";
const MERGE_PENDING: &str = "merge-pending";

/// Os códigos do `omhl merge` documentados na seção Errors da página dele; os comuns ficam em errors.md.
pub const MERGE_CODES: &[&str] = &[
    INTEGRATION_OFF,
    HEAD_DETACHED,
    BRANCH_NOT_WORK_ITEM,
    ORIGIN_MISSING,
    ORIGIN_HOST_MISMATCH,
    PROVIDER_CLI_MISSING,
    PROVIDER_NOT_AUTHENTICATED,
    PROVIDER_CLI_TOO_OLD,
    HEAD_NOT_PUSHED,
    PULL_REQUEST_BASE_MISMATCH,
    PULL_REQUEST_NOT_FOUND,
    PULL_REQUEST_AMBIGUOUS,
    FORK_UNSUPPORTED,
    MERGE_REFUSED,
    MERGE_PENDING,
    CI_NOT_GREEN,
    CI_RUNNING,
    CI_REQUIRED_MISSING,
    PULL_REQUEST_RECORD_EXISTS,
    CLOSE_REFUSED,
    CLOSE_WARNINGS,
    MERGE_DENIAL_CODE,
];

/// Os passos feitos até aqui; a recusa os leva com o passo que recusou no fim.
struct Progress {
    done: Vec<Value>,
    current: &'static str,
    resume: bool,
    /// Fatos do passo que recusou, como os checks vermelhos do `ci`.
    refusing: Value,
}

impl Progress {
    fn finish(&mut self, step: Value) {
        self.done.push(step);
    }

    fn refusal(&self, error: AppError) -> AppError {
        let next = match (self.resume, error.code()) {
            (true, CLOSE_REFUSED | CLOSE_WARNINGS) => format!(
                "the pull request is already merged: record the missing attestation and {REPEAT}, or close the work item with omhl close, as the owner authorizes"
            ),
            _ => error
                .next_step()
                .map_or_else(|| format!("fix the cause and {REPEAT}"), str::to_owned),
        };
        let mut steps = self.done.clone();
        let mut step = json!({ "step": self.current });
        if let (Some(step), Some(facts)) = (step.as_object_mut(), self.refusing.as_object()) {
            step.extend(facts.clone());
        }
        steps.push(step);

        error.with_error_context(json!({ "steps": steps, "next": next }))
    }
}

/// O que o `lookup` acha; as etapas seguintes só leem.
struct Lookup<'r> {
    git: GitProbe,
    main_dir: PathBuf,
    policy: BranchConfig,
    provider_config: ProviderConfig,
    provider: Box<dyn Provider + 'r>,
    branch: String,
    snapshots: GateSnapshots,
    repo: RepoRef,
    pr: PullRequest,
}

impl Lookup<'_> {
    fn head(&self) -> &str {
        self.snapshots.head_commit.id()
    }

    fn resume(&self) -> bool {
        self.pr.state == PrState::Merged
    }

    fn failure(&self, error: ProviderError) -> AppError {
        provider_failure(error, &self.provider_config.host)
    }
}

struct Base {
    nesting: Nesting,
    expected: String,
    declared: bool,
}

/// A leitura do CI que o `merge` ainda vai gravar como atestado.
struct PendingCi {
    result: AttestResult,
    note: Option<String>,
    forced: Vec<String>,
}

/// Sem os requisitos: o fechamento os lê de novo, depois de o atestado do CI ser gravado.
struct Gate<'n> {
    enabled: NativeConfig,
    review_required: bool,
    note: Option<&'n str>,
    overridden: Vec<String>,
}

fn refusal(code: &str, message: impl Into<String>, next_step: impl Into<String>) -> AppError {
    AppError::merge_refusal(code, message.into(), next_step.into())
}

fn probe_failed(error: &ProbeError) -> AppError {
    AppError::probe_failed(&error.message)
}

fn provider_failure(error: ProviderError, host: &str) -> AppError {
    match error {
        ProviderError::CliMissing => refusal(
            PROVIDER_CLI_MISSING,
            "the GitHub CLI gh is not on the PATH",
            format!("install the GitHub CLI (gh) and {REPEAT}"),
        ),
        ProviderError::NotAuthenticated => refusal(
            PROVIDER_NOT_AUTHENTICATED,
            format!("gh is not logged in to {host}"),
            format!("run gh auth login --hostname {host}, then {REPEAT}"),
        ),
        ProviderError::CliTooOld => refusal(
            PROVIDER_CLI_TOO_OLD,
            "omhl merge needs --match-head-commit on gh pr merge and --slurp on gh api, and this gh lacks one of them; gh 2.48.0 or newer has both",
            format!("update the GitHub CLI (gh) to 2.48.0 or newer and {REPEAT}"),
        ),
        ProviderError::HeadMoved { .. } => head_not_pushed(),
        ProviderError::Timeout => AppError::probe_failed("gh did not answer within the time limit"),
        ProviderError::Failed { stderr } => {
            AppError::probe_failed(&format!("gh failed: {}", stderr.trim()))
        }
        ProviderError::Malformed => AppError::probe_failed("gh answered with an unexpected shape"),
    }
}

fn head_not_pushed() -> AppError {
    refusal(
        HEAD_NOT_PUSHED,
        "the local HEAD is not the head commit of the pull request, so an unpushed or rewritten commit would be merged without evaluation",
        format!("push the branch (or check out the pushed tip) and {REPEAT}"),
    )
}

fn base_mismatch(state: PrState, pr_base: &str, expected: &str) -> AppError {
    let next = match state {
        PrState::Merged => format!(
            "stop and ask the owner: the pull request is already merged into {pr_base}, and the work item stays open"
        ),
        _ => format!("change the base of the pull request to {expected} on GitHub and {REPEAT}"),
    };

    refusal(
        PULL_REQUEST_BASE_MISMATCH,
        format!("the pull request targets {pr_base}, but the target branch of the work item is {expected}"),
        next,
    )
    .with_error_context(json!({ "pr_base": pr_base, "expected_base": expected }))
}

fn numbers(pull_requests: &[&PullRequest]) -> String {
    pull_requests
        .iter()
        .map(|pr| format!("#{}", pr.number))
        .collect::<Vec<_>>()
        .join(", ")
}

fn not_found() -> AppError {
    refusal(
        PULL_REQUEST_NOT_FOUND,
        "GitHub has no open pull request from this branch, and no merged one at HEAD",
        format!("open the pull request of this branch on GitHub and {REPEAT}"),
    )
}

fn fork_unsupported(what: &str, context: Value) -> AppError {
    refusal(
        FORK_UNSUPPORTED,
        format!("{what}; forks are not supported, and {STAYS_ON_GITHUB}"),
        "merge the pull request on GitHub and close the work item with omhl close",
    )
    .with_error_context(context)
}

fn ci_refusal(code: &'static str, verdict: &CiVerdict, resume: bool) -> AppError {
    let (message, next) = match code {
        CI_RUNNING => (
            "the CI of the evaluated commit is still running".to_owned(),
            format!("wait for the CI to finish and {REPEAT}"),
        ),
        CI_REQUIRED_MISSING => (
            "provider.require_ci is on and no CI was seen at the evaluated commit".to_owned(),
            format!("wait for the CI to register on the pull request and {REPEAT}"),
        ),
        _ => {
            let message = match verdict {
                CiVerdict::Red(names) => format!(
                    "CI checks of the evaluated commit are not green: {}",
                    names.join(", ")
                ),
                _ => "a CI check of the evaluated commit is not green".to_owned(),
            };
            let next = match resume {
                true => "the pull request is already merged with a red CI: tell the owner, then run omhl close, passing --base with the merge-base from before the merge if the loosening review fails; if a refuse question still fails, use omhl close --failed-delivery --note with the same --base, as the owner authorizes".to_owned(),
                false => format!(
                    "fix the red check and push; only a check the branch protection does not require passes with --force --note and the owner's authorization, then {REPEAT}"
                ),
            };
            (message, next)
        }
    };

    refusal(code, message, next)
}

fn merge_refused(reason: &str) -> AppError {
    refusal(
        MERGE_REFUSED,
        format!("GitHub did not merge the pull request: {}", reason.trim()),
        format!("read the gh message, fix its cause and {REPEAT}"),
    )
}

/// `owner/repo`, com o host na frente só fora do `github.com`.
fn recorded_repo(repo: &RepoRef) -> String {
    match repo.host == DEFAULT_HOST {
        true => repo.path.join("/"),
        false => repo.slug(),
    }
}

impl<'d> Engine<'d> {
    pub(super) fn merge(
        &mut self,
        caller: &Caller,
        work_item: &SemanticId,
        strategy: Strategy,
        force_note: Option<&str>,
        base: Option<&str>,
    ) -> Result<Value, AppError> {
        let mut progress = Progress {
            done: Vec::new(),
            current: "lookup",
            resume: false,
            refusing: Value::Null,
        };
        self.merge_steps(caller, work_item, strategy, force_note, base, &mut progress)
            .map_err(|error| progress.refusal(error))
    }

    fn merge_steps(
        &mut self,
        caller: &Caller,
        work_item: &SemanticId,
        strategy: Strategy,
        force_note: Option<&str>,
        base: Option<&str>,
        progress: &mut Progress,
    ) -> Result<Value, AppError> {
        let found = self.lookup_stage(work_item, force_note)?;
        progress.finish(json!({ "step": "lookup", "result": "done" }));

        progress.current = "head";
        head_stage(&found)?;
        progress.finish(json!({ "step": "head", "result": "done" }));

        progress.current = "base";
        let target = self.base_stage(work_item, &found)?;
        progress.finish(json!({
            "step": "base", "result": "done",
            "expected": target.expected, "actual": found.pr.base_branch,
        }));

        let resume = found.resume();
        progress.resume = resume;
        progress.current = "checks";
        let checks = self.checks_stage(&found)?;
        progress.finish(json!({ "step": "checks", "result": checks }));

        progress.current = "ci";
        let ci = self.ci_stage(work_item, &found, force_note, &mut progress.refusing)?;
        progress.finish(match &ci {
            Some(ci) => json!({ "step": "ci", "result": ci.result.as_str(), "forced": ci.forced }),
            None => json!({ "step": "ci", "result": "skipped" }),
        });
        let warnings: Vec<String> = ci.iter().filter_map(|ci| ci.note.clone()).collect();

        progress.current = "gate";
        let gate = self.gate_stage(work_item, &found, force_note, base, ci.is_some())?;
        progress.finish(json!({
            "step": "gate",
            "result": if gate.note.is_some() { "forced" } else { "passed" },
            "overridden": gate.overridden,
        }));

        progress.current = "merge";
        let merge_commit = self.merge_stage(caller, work_item, &found, &target, strategy, ci)?;
        progress.finish(json!({
            "step": "merge", "result": if resume { "skipped" } else { "done" },
        }));

        progress.current = "close";
        let record = self.close_stage(caller, work_item, &found, &gate, strategy, merge_commit)?;
        progress.finish(json!({ "step": "close", "result": "done" }));

        let (main_dir, stages) = tidy_stage(work_item, &found, &target, &record);
        progress.finish(json!({ "step": "tidy", "result": "done", "stages": stages }));

        let mut pull_request = json!({
            "id": record.id,
            "number": record.number,
            "repo": record.repo,
            "merge_commit": record.merge_commit,
        });
        if let Some(strategy) = record.strategy {
            pull_request["strategy"] = json!(strategy);
        }
        Ok(json!({
            "work_item": work_item,
            "pull_request": pull_request,
            "steps": progress.done,
            "warnings": warnings,
            "next": format!("cd {}", main_dir.display()),
        }))
    }

    fn lookup_stage(
        &mut self,
        work_item: &SemanticId,
        force_note: Option<&str>,
    ) -> Result<Lookup<'d>, AppError> {
        force_note
            .map(|note| bounded_text(note, "/note"))
            .transpose()?;
        let root = require_project_root(self.project_root.as_deref())?.to_path_buf();
        let git = GitProbe::new(&root);
        let main_dir = git.main_dir().map_err(|error| probe_failed(&error))?;
        let config = read_workflow(&main_dir).map_err(AppError::invalid_workflow)?;
        let Some(provider_config) = config.provider.clone() else {
            return Err(refusal(
                INTEGRATION_OFF,
                "the main-directory workflow.toml declares no [provider], so omhl merge has no provider to merge through",
                "merge the pull request on the provider, then close the work item with omhl close",
            ));
        };
        let host = provider_config.host.clone();
        self.omhl.ensure_open(&self.tenant, work_item)?;
        let branch = git
            .current_branch()
            .map_err(|error| probe_failed(&error))?
            .ok_or_else(|| {
                refusal(
                    HEAD_DETACHED,
                    "HEAD is detached, so no branch names the work item",
                    format!("check out the branch of the work item and {REPEAT}"),
                )
            })?;
        if !matches!(classify(&config.branch, &branch), BranchKind::WorkItem { id, .. } if id == *work_item)
        {
            return Err(refusal(
                BRANCH_NOT_WORK_ITEM,
                format!("the branch {branch} is not a branch of this work item"),
                format!("check out the branch of the work item and {REPEAT}"),
            ));
        }
        let snapshots = self.probe_gate_snapshots()?;
        let url = git
            .origin_url()
            .map_err(|error| probe_failed(&error))?
            .ok_or_else(|| {
                refusal(
                    ORIGIN_MISSING,
                    "the repository has no origin remote, so the pull request cannot be found",
                    format!("add the origin remote of the repository and {REPEAT}"),
                )
            })?;
        let repo = repo_from_origin_url(&url, &host).ok_or_else(|| {
            refusal(
                ORIGIN_HOST_MISMATCH,
                format!(
                    "the origin remote is not a repository on {host}, the declared provider host"
                ),
                format!(
                    "point origin to the repository on {host}, or fix provider.host, and {REPEAT}"
                ),
            )
        })?;
        let (runner, timeout) = self
            .provider_runner
            .ok_or_else(AppError::runner_unavailable)?;
        let provider = build(&provider_config, runner, timeout);
        let failure = |error: ProviderError| provider_failure(error, &host);
        provider.preflight().map_err(failure)?;

        let listed = provider.pull_requests(&repo, &branch).map_err(failure)?;
        let pr = self.pick_pull_request(
            provider.as_ref(),
            &repo,
            &listed,
            snapshots.head_commit.id(),
            &host,
        )?;

        Ok(Lookup {
            git,
            main_dir,
            policy: config.branch,
            provider_config,
            provider,
            branch,
            snapshots,
            repo,
            pr,
        })
    }

    fn base_stage(&mut self, work_item: &SemanticId, found: &Lookup) -> Result<Base, AppError> {
        let nesting = self.omhl.nesting(&self.tenant)?;
        let declared_target = Self::resolve_target(&nesting, work_item, &found.policy);
        let declared = declared_target.is_some();
        let expected = match declared_target {
            Some(name) => name.to_owned(),
            None => found
                .provider
                .default_branch(&found.repo)
                .map_err(|error| found.failure(error))?,
        };
        if found.pr.base_branch != expected {
            return Err(base_mismatch(
                found.pr.state,
                &found.pr.base_branch,
                &expected,
            ));
        }

        Ok(Base {
            nesting,
            expected,
            declared,
        })
    }

    fn checks_stage(&mut self, found: &Lookup) -> Result<&'static str, AppError> {
        if found.resume() {
            return Ok("skipped");
        }
        self.check_run(&CheckTarget::Event(BEFORE_MERGE.to_owned()), false, None)?;

        Ok("done")
    }

    /// `None` quando a retomada acha o atestado já gravado; `refusing` recebe os checks vermelhos.
    fn ci_stage(
        &mut self,
        work_item: &SemanticId,
        found: &Lookup,
        force_note: Option<&str>,
        refusing: &mut Value,
    ) -> Result<Option<PendingCi>, AppError> {
        let resume = found.resume();
        if resume && self.has_ci_attestation(work_item, &found.snapshots.head_commit)? {
            return Ok(None);
        }
        let failure = |error: ProviderError| found.failure(error);
        let read = found
            .provider
            .checks(&found.repo, found.pr.number)
            .map_err(failure)?;
        if read.head_commit != found.head() {
            return Err(head_not_pushed());
        }
        let verdict = ci_verdict(&read);
        let red_names: Vec<&str> = read
            .contexts
            .iter()
            .filter(|context| context.state == CheckState::NotGreen)
            .map(|context| context.name.as_str())
            .collect();
        let red = match red_names.is_empty() {
            true => Vec::new(),
            false => {
                let classified = found
                    .provider
                    .classify_red(&found.repo, found.pr.number, found.head())
                    .map_err(failure)?;
                red_names
                    .iter()
                    .map(|name| RedCheck {
                        name: (*name).to_owned(),
                        required: required_of(&classified, name),
                    })
                    .collect()
            }
        };
        let ci_force = (!resume).then_some(force_note).flatten();
        let require_ci = found.provider_config.require_ci;
        let (result, note) = match ci_decision(&verdict, &red, require_ci, ci_force) {
            CiDecision::Refuse(code) => {
                if let CiVerdict::Red(names) = &verdict {
                    *refusing = json!({ "red": names });
                }
                return Err(ci_refusal(code, &verdict, resume));
            }
            CiDecision::Attest { result, note } => (result, note),
        };
        let note = Some(note).filter(|note| !note.is_empty());
        let forced = match (&verdict, result) {
            (CiVerdict::Red(names), AttestResult::PassedWithWarning) => names.clone(),
            _ => Vec::new(),
        };

        Ok(Some(PendingCi {
            result,
            note,
            forced,
        }))
    }

    /// Avalia o gate antes de pedir o merge ao provedor: o PR já integrado não volta se o fechamento for recusado.
    fn gate_stage<'n>(
        &mut self,
        work_item: &SemanticId,
        found: &Lookup,
        force_note: Option<&'n str>,
        base: Option<&str>,
        ci_attest_pending: bool,
    ) -> Result<Gate<'n>, AppError> {
        let (enabled, _) = self.resolve_native_for_pr(base)?;
        let requirements =
            self.work_requirements(work_item, &enabled, &found.snapshots.head_commit)?;
        let (review_base, review_required) = self.review_base(work_item, base, &enabled)?;
        let delivery = Delivery {
            work_item,
            snapshots: &found.snapshots,
            enabled: &enabled,
            requirements: &requirements,
            review_required,
        };
        let report =
            self.omhl
                .evaluate_delivery_gate(&self.tenant, &delivery, ci_attest_pending)?;
        let forcing = close_verdict(&report, force_note)
            .map_err(|refused| AppError::close_refused(refused).with_review_base(&review_base))?;
        let (note, overridden) = match &forcing {
            Some(Forcing::Forced(gate_override)) => (force_note, gate_override.overridden.clone()),
            _ => (None, Vec::new()),
        };

        Ok(Gate {
            enabled,
            review_required,
            note,
            overridden,
        })
    }

    /// Devolve o commit de merge lido do provedor depois do pedido, ou já existente na retomada.
    fn merge_stage(
        &mut self,
        caller: &Caller,
        work_item: &SemanticId,
        found: &Lookup,
        target: &Base,
        strategy: Strategy,
        ci: Option<PendingCi>,
    ) -> Result<Option<String>, AppError> {
        let resume = found.resume();
        if found.pr.auto_merge && !resume {
            return Err(merge_pending());
        }
        if let Some(ci) = ci {
            self.attest_merge_ci(
                caller,
                CI_GREEN_ID,
                work_item.as_str(),
                ci.result.as_str(),
                ci.note.as_deref(),
            )?;
        }
        let head = found.head();
        let call = (!resume).then(|| {
            found
                .provider
                .merge(&found.repo, found.pr.number, head, strategy)
        });
        let call_failure = match call {
            Some(Ok(call)) if !call.success => Some(call.stderr),
            Some(Err(error)) => Some(error.to_string()),
            _ => None,
        };
        let state = found.provider.state(&found.repo, found.pr.number);
        let read = match (state, &call_failure) {
            (Ok(read), _) => read,
            // A causa está no erro do gh; a leitura falha vem depois, como consequência.
            (Err(error), Some(stderr)) => {
                let stderr = match stderr.trim() {
                    "" => "gh pr merge failed with no output",
                    text => text,
                };
                return Err(merge_refused(&format!(
                    "{stderr}; the state read that followed also failed: {}",
                    found.failure(error).message()
                )));
            }
            (Err(error), None) => return Err(found.failure(error)),
        };
        match (read.state, call_failure) {
            (PrState::Merged, _) if read.base_branch != target.expected => {
                return Err(base_mismatch(
                    PrState::Merged,
                    &read.base_branch,
                    &target.expected,
                ));
            }
            (PrState::Merged, _) if read.head_commit == head => {}
            (PrState::Merged, _) => {
                return Err(merge_refused(
                    "the pull request was merged at another commit",
                ));
            }
            (PrState::Open, None) => return Err(merge_pending()),
            (PrState::Open, Some(stderr)) => return Err(merge_refused(&stderr)),
            (PrState::Closed, stderr) => {
                return Err(merge_refused(&stderr.unwrap_or_else(|| {
                    "the pull request is closed without a merge".to_owned()
                })));
            }
        }

        Ok(read.merge_commit)
    }

    fn close_stage(
        &mut self,
        caller: &Caller,
        work_item: &SemanticId,
        found: &Lookup,
        gate: &Gate,
        strategy: Strategy,
        merge_commit: Option<String>,
    ) -> Result<PullRequestRecord, AppError> {
        let head_commit = &found.snapshots.head_commit;
        let requirements = self.work_requirements(work_item, &gate.enabled, head_commit)?;
        let provider = found.provider_config.name;
        let record = PullRequestRecord {
            id: pull_request_id(work_item, provider, found.pr.number),
            provider: provider.as_str(),
            repo: recorded_repo(&found.repo),
            number: found.pr.number,
            branch: found.branch.clone(),
            strategy: (!found.resume()).then(|| strategy.as_str()),
            merge_commit,
        };
        let author = caller.author();
        let closing = Closing {
            author: &author,
            note: gate.note,
        };
        let reachable =
            crate::close_adjustments::commit_reachable_from_head(&found.git, head_commit.id());
        let delivery = Delivery {
            work_item,
            snapshots: &found.snapshots,
            enabled: &gate.enabled,
            requirements: &requirements,
            review_required: gate.review_required,
        };
        self.omhl
            .close_work_item_with_checked(
                &self.tenant,
                &delivery,
                &closing,
                Some(&record),
                &reachable,
            )
            .map_err(AppError::from)?;

        Ok(record)
    }

    fn has_ci_attestation(
        &mut self,
        work_item: &SemanticId,
        head_commit: &Snapshot,
    ) -> Result<bool, AppError> {
        let check = SemanticId::parse(CI_GREEN_ID).expect("valid native check id");
        let filter = attestation_filter(&check, work_item, head_commit, None);
        let page = self.omhl.list(
            &self.tenant,
            &filter,
            &PageRequest {
                limit: 1,
                after_seq: None,
            },
        )?;
        Ok(!page.items.is_empty())
    }

    /// Entre os PRs do próprio repositório, o aberto ou, na retomada, o mergeado no `HEAD`.
    fn pick_pull_request(
        &self,
        provider: &dyn Provider,
        repo: &RepoRef,
        listed: &[PullRequest],
        head: &str,
        host: &str,
    ) -> Result<PullRequest, AppError> {
        let own: Vec<&PullRequest> = listed.iter().filter(|pr| !pr.cross_repository).collect();
        let candidates: Vec<&PullRequest> = own
            .iter()
            .copied()
            .filter(|pr| {
                pr.state == PrState::Open || (pr.state == PrState::Merged && pr.head_commit == head)
            })
            .collect();
        match candidates.as_slice() {
            [only] => Ok((*only).clone()),
            [] if own.is_empty() && !listed.is_empty() => {
                let forks: Vec<&PullRequest> = listed.iter().collect();
                let named: Vec<u64> = forks.iter().map(|pr| pr.number).collect();
                Err(fork_unsupported(
                    &format!(
                        "GitHub lists only fork pull requests for this branch: {}",
                        numbers(&forks)
                    ),
                    json!({ "fork_pull_requests": named }),
                ))
            }
            [] if listed.is_empty() => {
                let fork = provider
                    .fork_parent(repo)
                    .map_err(|error| provider_failure(error, host))?;
                match (fork.is_fork, fork.parent) {
                    (true, parent) => {
                        let parent = parent.unwrap_or_else(|| "its parent".to_owned());
                        Err(fork_unsupported(
                            &format!("origin is a fork of {parent} on GitHub"),
                            json!({ "parent": parent }),
                        ))
                    }
                    (false, _) => Err(not_found()),
                }
            }
            [] => Err(not_found()),
            many => Err(refusal(
                PULL_REQUEST_AMBIGUOUS,
                format!(
                    "GitHub lists more than one pull request for this branch: {}",
                    numbers(many)
                ),
                format!("close the extra pull requests on GitHub and {REPEAT}"),
            )
            .with_error_context(json!({
                "pull_requests": many.iter().map(|pr| pr.number).collect::<Vec<_>>(),
            }))),
        }
    }
}

fn head_stage(found: &Lookup) -> Result<(), AppError> {
    match found.pr.head_commit == found.head() {
        true => Ok(()),
        false => Err(head_not_pushed()),
    }
}

/// Devolve o diretório principal, para onde a saída manda voltar, e o resultado de cada passo.
fn tidy_stage(
    work_item: &SemanticId,
    found: &Lookup,
    target: &Base,
    record: &PullRequestRecord,
) -> (PathBuf, Vec<Value>) {
    let main_dir =
        std::fs::canonicalize(&found.main_dir).unwrap_or_else(|_| found.main_dir.clone());
    let pending_children: Vec<&str> = target
        .nesting
        .division(work_item.as_str())
        .map(|division| {
            division
                .children
                .iter()
                .map(|child| child.id.as_str())
                .filter(|id| {
                    matches!(
                        target.nesting.state(id),
                        ChildState::Reserved | ChildState::Open
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let stages = tidy(
        &found.git,
        &main_dir,
        &record.branch,
        &target.expected,
        target.declared,
        &pending_children,
    )
    .into_iter()
    .map(|(stage, result)| {
        let (result, reason) = match result {
            StageResult::Done => ("done", None),
            StageResult::Skipped(reason) => ("skipped", Some(reason)),
            StageResult::NotNeeded => ("not-needed", None),
            StageResult::Failed(reason) => ("failed", Some(reason)),
        };
        json!({ "stage": stage.as_str(), "result": result, "reason": reason })
    })
    .collect();

    (main_dir, stages)
}

fn merge_pending() -> AppError {
    refusal(
        MERGE_PENDING,
        "the merge is pending on GitHub (merge queue or auto-merge), so the work item stays open",
        format!("wait for the merge and {REPEAT} to resume and close the work item"),
    )
    .with_error_context(json!({ "state": "open" }))
}
