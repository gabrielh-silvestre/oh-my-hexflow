mod adjustments;
mod agent_role;
mod attest;
mod byproduct_prune;
mod byproduct_tail;
mod check_fix;
mod check_retire;
mod check_run;
mod context;
mod edge_hooks;
mod engine;
mod filled_fields;
mod gate_worktree;
mod git_version;
mod guideline_retire;
mod hooks;
mod language;
mod load;
mod merge;
mod outcome;
mod read;
mod report;
mod report_codes;
mod report_decision_reviews;
mod report_sessions;
mod report_usage;
mod review_warnings;
mod role_claims;
mod setup;
mod solo_author;
mod spec;
mod spec_facts;
mod telemetry;
mod test_rules;
mod tidy;
mod tree;
mod wire;
mod work_item;
mod worktree_exclude;

pub mod action;
pub mod error;
pub mod input;
pub mod list_filter;
pub mod output;
pub mod retry;
pub mod runtime;
mod shown;

pub use crate::byproduct::read_command as byproduct_read_command;
pub use crate::extensions::model::ExtensionKind;
pub use crate::mechanical::{EVENTS, INSTRUCTION_EVENT, RUNNABLE_EVENTS};
pub use crate::workflow::config::INVALID_WORKFLOW_CONFIG;
pub use crate::workflow::lock::{EditInput, Replacement, Tool, Verdict};
pub use crate::workflow::omhl_leaf::Group;

pub use self::agent_role::{AgentRoleEnv, RoleVerdict, agent_role};
pub use self::attest::ATTEST_OUTCOMES;
pub use self::byproduct_tail::{TAIL_DEFAULT, TAIL_MAX};
pub use self::edge_hooks::{
    BashEvent, GuardOutcome, MergeToolEvent, PUSH_WARNING_TIMEOUT, ProviderAccess, WriteToolEvent,
    branch_birth, command_guard, created_branches, merge_tool_guard, write_tool_warning,
};
pub use self::engine::{ChildRequirement, NOTE_TEXT_MAX, ParentEligibility, page_max};
pub const DEFAULT_PAGE_LIMIT: u32 = read::PAGE_LIMIT;
pub use self::language::{
    LanguageRungs, language_line, resolve_language, settings_language, user_settings_language,
};
pub use self::list_filter::ID_PREFIX_MAX;
pub use self::merge::MERGE_CODES;
pub use self::outcome::{RunOutcome, Target};
pub use self::report_codes::{CodeGroup, USAGE_ERROR, code_has_group};
pub use self::role_claims::{
    forget_role_claims, record_main_call, record_role_claim, refuse_lost_role,
};
pub use self::shown::warning_counts;
pub use self::spec::{
    SpecLockEvent, SpecLockOutcome, branch_created, heal_branch_marks, spec_lock,
};
pub use self::telemetry::{Invocation, RunClock, record_run};
pub use self::test_rules::{TEST_ROLE_NAMES, test_rule_parts};
pub use crate::guard::{WHERE_EQ_PAIRS_MAX, WHERE_EQ_TEXT_MAX};
pub use crate::ports::process::ProcessRunner;
pub use crate::provider::Strategy;
pub use hexcore::SemanticId;

use std::path::{Path, PathBuf};
use std::time::Duration;

use hexcore::{Config, ErrorCode, TenantId};
use serde_json::Value;

use self::action::{Action, Caller};
use self::engine::{Engine, Exec};
use self::error::AppError;
use self::retry::{RetryPolicy, with_retry};
use crate::byproduct::{ByproductRetention, ByproductStore};
use crate::error::{OmhlError, RuleCode};
use crate::facade::{Omhl, OmhlDeps};
use crate::ports::meter;
use crate::probe::{CommitMark, NativeResolver};
use crate::runner::CommandRunner;
use crate::workflow::matrix::PremiseFact;

pub struct App<'d> {
    engine: Engine<'d>,
    retry: RetryPolicy,
}

impl<'d> App<'d> {
    pub fn open(
        db_path: &Path,
        tenant: &TenantId,
        deps: OmhlDeps<'d>,
        retry: &RetryPolicy,
    ) -> Result<App<'d>, AppError> {
        let config = Config {
            busy_timeout: retry.busy_timeout,
            ..Config::new(db_path.to_path_buf())
        };
        let mut omhl = with_retry(retry, || Ok(Omhl::open(&config, deps)?))?;
        with_retry(retry, || ensure_tenant(&mut omhl, tenant))?;

        Ok(App {
            engine: Engine {
                omhl,
                tenant: tenant.clone(),
                probe: deps.probe,
                project_root: None,
                exec: None,
                retention: None,
                mark: None,
                native: None,
                retry: retry.clone(),
                retry_after_run: RetryPolicy::after_run(),
                hooks_dir: None,
                provider_runner: None,
            },
            retry: retry.clone(),
        })
    }

    pub fn with_project_root(mut self, root: impl Into<PathBuf>) -> App<'d> {
        let root = root.into();
        self.engine.omhl.set_project_root(root.clone());
        self.engine.project_root = Some(root);
        self
    }

    pub fn with_exec(
        mut self,
        runner: &'d dyn CommandRunner,
        byproducts: &'d dyn ByproductStore,
    ) -> App<'d> {
        self.engine.exec = Some(Exec { runner, byproducts });
        self
    }

    /// Só o `Runtime` a liga: sem ela o `check run` não poda e não cria o carimbo.
    pub fn with_retention(mut self, retention: &'d dyn ByproductRetention) -> App<'d> {
        self.engine.retention = Some(retention);
        self
    }

    pub fn with_commit_mark(mut self, mark: &'d dyn CommitMark) -> App<'d> {
        self.engine.mark = Some(mark);
        self
    }

    pub fn with_native_resolver(mut self, native: &'d dyn NativeResolver) -> App<'d> {
        self.engine.native = Some(native);
        self
    }

    /// Para o teste injetar pausas curtas na gravação depois do comando.
    pub fn with_retry_after_run(mut self, policy: RetryPolicy) -> App<'d> {
        self.engine.retry_after_run = policy;
        self
    }

    /// Pasta de usuário dos hooks do git.
    pub fn with_hooks_dir(mut self, dir: Option<PathBuf>) -> App<'d> {
        self.engine.hooks_dir = dir;
        self
    }

    /// O `gh` só é montado depois de o `[provider]` ser lido, dentro do `omhl merge`.
    pub fn with_provider_runner(
        mut self,
        runner: &'d dyn CommandRunner,
        timeout: Duration,
    ) -> App<'d> {
        self.engine.provider_runner = Some((runner, timeout));
        self
    }

    pub fn work_item_refusal(&mut self, id: &SemanticId) -> Result<Option<RuleCode>, AppError> {
        work_item::work_item_refusal(&mut self.engine, id)
    }

    pub fn git_hooks_notice(&self) -> Option<String> {
        self.engine.git_hooks_notice()
    }

    pub fn work_item_type(&mut self, id: &SemanticId) -> Result<Option<String>, AppError> {
        work_item::work_item_type(&mut self.engine, id)
    }

    pub(super) fn review_warnings(
        &mut self,
        work_item: &SemanticId,
    ) -> Result<Vec<serde_json::Value>, AppError> {
        let App { engine, retry } = self;

        with_retry(retry, || engine.review_warnings(work_item))
    }

    pub fn premise_facts(&mut self, work_item: &SemanticId) -> Result<Vec<PremiseFact>, AppError> {
        let App { engine, retry } = self;

        with_retry(retry, || engine.premise_facts(work_item))
    }

    pub fn premise_facts_with_nesting(
        &mut self,
        work_item: &SemanticId,
        nesting: &crate::workflow::division::Nesting,
    ) -> Result<Vec<PremiseFact>, AppError> {
        let App { engine, retry } = self;

        with_retry(retry, || {
            engine.premise_facts_with_nesting(work_item, nesting)
        })
    }

    pub fn spec_is_valid(&mut self, work_item: &SemanticId) -> Result<bool, AppError> {
        let App { engine, retry } = self;

        with_retry(retry, || engine.spec_is_valid(work_item))
    }

    pub fn spec_is_valid_with_nesting(
        &mut self,
        work_item: &SemanticId,
        nesting: &crate::workflow::division::Nesting,
    ) -> Result<bool, AppError> {
        let App { engine, retry } = self;

        with_retry(retry, || {
            engine.spec_is_valid_with_nesting(work_item, nesting)
        })
    }

    pub fn nesting(&mut self) -> Result<crate::workflow::division::Nesting, AppError> {
        let App { engine, retry } = self;
        let tenant = engine.tenant.clone();

        with_retry(retry, || Ok(engine.omhl.nesting(&tenant)?))
    }

    pub fn parent_eligibility(
        &mut self,
        nesting: &crate::workflow::division::Nesting,
        work_item: &SemanticId,
    ) -> Result<Option<ParentEligibility>, AppError> {
        let App { engine, retry } = self;

        with_retry(retry, || engine.parent_eligibility(nesting, work_item))
    }

    pub fn child_requirements(
        &mut self,
        nesting: &crate::workflow::division::Nesting,
        work_item: &SemanticId,
        effective_type: &str,
    ) -> Result<Vec<ChildRequirement>, AppError> {
        let App { engine, retry } = self;

        with_retry(retry, || {
            engine.child_requirements(nesting, work_item, effective_type)
        })
    }

    /// O `check run` e o `merge` cuidam das próprias tentativas: repeti-los inteiros rodaria os comandos de novo.
    pub fn dispatch(&mut self, caller: &Caller, action: &Action) -> Result<Value, AppError> {
        let App { engine, retry } = self;

        match action {
            Action::CheckRun { .. } | Action::Merge { .. } => engine.run(caller, action),
            _ => with_retry(retry, || engine.run(caller, action)),
        }
    }
}

fn ensure_tenant(omhl: &mut Omhl<'_>, tenant: &TenantId) -> Result<(), AppError> {
    match omhl.chain_head(tenant) {
        Ok(head) => {
            meter::records(head.seq.saturating_sub(omhl.type_definition_count(tenant)?));
            Ok(())
        }
        Err(OmhlError::Hexcore(error)) if error.code == ErrorCode::TenantNotFound => {
            omhl.ensure_tenant(tenant)?;
            meter::records(0);
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}
