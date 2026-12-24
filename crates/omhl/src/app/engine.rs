use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hexcore::{
    AppendItem, AppendRequest, DEFINITION_TYPE, FieldName, HexcoreError, ItemBody, Limits, Lineage,
    ListFilter, NodeView, Page, PageRequest, RelationQuery, RelationTypeName, Scalar, SemanticId,
    Snapshot, TenantId,
};
use serde_json::{Value, json};

use super::action::{Action, Caller};
use super::error::{AppError, INVALID_WORKFLOW_NEXT_STEP};
use super::list_filter::validate_list_filter;
use super::read::nodes_matching;
use super::retry::RetryPolicy;
use super::wire::append_request;
use super::{adjustments, context, output, work_item};
use crate::byproduct::{ByproductRetention, ByproductStore};
use crate::delivery_gate::{
    AbandonConfirmation, AbandonDescendant, Abandonment, FailedDelivery, Forcing, GateSnapshots,
    Integration, KeptBranch, attestation_filter, branch_json,
};
use crate::error::{OmhlError, RuleCode};
use crate::facade::{Closing, Delivery, Omhl, WorkRequirements};
use crate::gate::{GateQuestion, Question, QuestionClass};
use crate::git_snapshot::SnapshotKind;
use crate::graphs::{self, WORK_ITEM_TYPES};
use crate::guideline_axes::{FORCE_RETIRED, axis_where_fields, force_of, matches_axis_where};
use crate::mechanical::branch::{BranchKind, classify, integration};
use crate::native::{
    AGGREGATE_VERIFICATION_ID, CONFIG_LOOSENING_REVIEW_ID, NativeBase, review_trigger_paths,
};
use crate::ports::git::{BlobReason, GitProbe, WorkflowSource, workflow_text};
use crate::ports::specs::SpecStore;
use crate::ports::workflow::{check_test_rule_files, read_workflow};
use crate::probe::{
    CommitMark, NativeRefusal, NativeResolver, ProbeError, ProbeOutcome, SnapshotProbe, TreeSource,
};
use crate::project::ProjectError;
use crate::project::layout::{OMHL_DIR, PROJECTION_DIR};
use crate::projection::{build::build, write::write};
use crate::runner::CommandRunner;
use crate::workflow::branch_policy::BranchConfig;
use crate::workflow::config::{
    NativeConfig, RequireAtom, parse_evaluated_workflow, parse_workflow,
};
use crate::workflow::division::{ChildState, Division, Nesting, decode_division};
use crate::workflow::gap::is_person_confirmer;
use crate::workflow::matrix::unsatisfied_atoms;
use crate::workflow::names::WORK_ITEM_ID_PREFIX;
use crate::workflow::retro::{DeliveryFailure, Retro, RetroAbandonment, retro};
use crate::workflow::spec::is_amendment_id;
use crate::workflow::work_type::{effective_type, loosens};

pub fn page_max() -> u32 {
    Limits::default().page_max
}

#[derive(Clone, Copy)]
pub(super) struct Exec<'d> {
    pub(super) runner: &'d dyn CommandRunner,
    pub(super) byproducts: &'d dyn ByproductStore,
}

pub(super) struct Engine<'d> {
    pub(super) omhl: Omhl<'d>,
    pub(super) tenant: TenantId,
    pub(super) probe: &'d dyn SnapshotProbe,
    pub(super) project_root: Option<PathBuf>,
    pub(super) exec: Option<Exec<'d>>,
    pub(super) retention: Option<&'d dyn ByproductRetention>,
    pub(super) mark: Option<&'d dyn CommitMark>,
    pub(super) native: Option<&'d dyn NativeResolver>,
    pub(super) retry: RetryPolicy,
    pub(super) retry_after_run: RetryPolicy,
    pub(super) hooks_dir: Option<PathBuf>,
    pub(super) provider_runner: Option<(&'d dyn CommandRunner, Duration)>,
}

pub(super) fn parse_at<T>(
    parse: fn(&str) -> Result<T, HexcoreError>,
    text: &str,
    pointer: &str,
) -> Result<T, AppError> {
    parse(text).map_err(|error| AppError::from(error.at(pointer)))
}

pub const NOTE_TEXT_MAX: usize = 500;

pub(super) fn bounded_text(text: &str, pointer: &str) -> Result<(), AppError> {
    match (1..=NOTE_TEXT_MAX).contains(&text.chars().count()) && !text.trim().is_empty() {
        true => Ok(()),
        false => Err(AppError::at_pointer(
            "INVALID_INPUT",
            pointer,
            "must have 1 to 500 characters and not only whitespace",
        )),
    }
}

fn reproducible(probed: Result<ProbeOutcome, ProbeError>) -> Result<Snapshot, AppError> {
    match probed {
        Ok(ProbeOutcome::Reproducible(snapshot)) => Ok(snapshot),
        Ok(ProbeOutcome::Dirty) => {
            Err(OmhlError::rule(RuleCode::SnapshotDirty, "/snapshot").into())
        }
        Err(error) => Err(AppError::probe_failed(&error.message)),
    }
}

impl Engine<'_> {
    pub(super) fn run(&mut self, caller: &Caller, action: &Action) -> Result<Value, AppError> {
        match action {
            Action::List {
                type_name,
                id_prefix,
                limit,
                after_seq,
                where_eq,
            } => self.list(
                type_name.as_deref(),
                id_prefix.as_deref(),
                *limit,
                *after_seq,
                where_eq,
            ),
            Action::Get { id } => self.get(id),
            Action::Tree { id, all } => self.tree(id.as_deref(), *all),
            Action::Append { request } => self.append(caller, request),
            Action::Attest {
                check,
                work_item,
                outcome,
                note,
            } => self.attest(caller, check, work_item, outcome, note.as_deref()),
            Action::Render => {
                let native = self.native_refusal();
                let policy = match &native {
                    Ok(config) => config.branch.clone(),
                    Err(_) => self
                        .native
                        .map(|native| native.stable_branch())
                        .unwrap_or_default(),
                };

                context::render_context(
                    &mut self.omhl,
                    &self.tenant,
                    native,
                    self.project_root.as_deref(),
                    &policy,
                )
            }
            Action::GateDelivery { work_item, base } => {
                self.gate_delivery(work_item, base.as_deref())
            }
            Action::Close {
                work_item,
                note,
                base,
            } => self.close(caller, work_item, note.as_deref(), base.as_deref()),
            Action::CloseFailedDelivery {
                work_item,
                note,
                base,
            } => self.close_failed_delivery(caller, work_item, note, base.as_deref()),
            Action::Abandon {
                work_item,
                reason,
                note,
                descendants,
                by,
                question,
                answer,
            } => self.abandon(
                caller,
                work_item,
                reason,
                note,
                descendants,
                by.as_deref(),
                question.as_deref(),
                answer.as_deref(),
            ),
            Action::Verify => {
                let report = self.omhl.verify_chain(&self.tenant, None)?;

                Ok(output::verify(&report))
            }
            Action::Load { dry_run } => self.load(*dry_run, caller.owner_override),
            Action::Project => self.project(),
            Action::CheckRun {
                target,
                pre_commit,
                pre_push,
            } => self.check_run(target, *pre_commit, pre_push.as_deref()),
            Action::CheckRetire { check } => self.check_retire(check, caller.owner_override),
            Action::GuidelineRetire { id, by, reason } => {
                self.guideline_retire(caller, id, by.as_deref(), reason.as_deref())
            }
            Action::Byproduct {
                check,
                work_item,
                tail,
            } => self.byproduct(check, work_item, *tail),
            Action::ByproductPrune => self.byproduct_prune(),
            Action::HooksInstall { force } => self.hooks_install(*force),
            Action::SpecInit { work_item, slug } => self.spec_init(work_item, slug),
            Action::SpecValidate { work_item } => self.spec_validate(work_item),
            Action::ReportAnswers { work_item } => self.report_answers(work_item.as_deref()),
            Action::ReportDecisionReviews { work_item } => {
                self.report_decision_reviews(work_item.as_deref())
            }
            Action::ReportRecurrences { min } => self.report_recurrences(*min),
            Action::ReportRetro { work_item } => self.report_retro(work_item),
            Action::ReportSessions { work_items } => self.report_sessions(work_items),
            Action::ConsumeCommitMark => work_item::consume_commit_mark(self),
            Action::Merge {
                work_item,
                strategy,
                force_note,
                base,
            } => self.merge(
                caller,
                work_item,
                *strategy,
                force_note.as_deref(),
                base.as_deref(),
            ),
            Action::CheckSweep
            | Action::GateWorktree { .. }
            | Action::ReportCodes
            | Action::Setup { .. }
            | Action::ReportUsage { .. } => Err(AppError::action_outside_engine()),
        }
    }

    fn list(
        &mut self,
        type_name: Option<&str>,
        id_prefix: Option<&str>,
        limit: Option<u32>,
        after_seq: Option<u64>,
        where_eq: &[(String, String)],
    ) -> Result<Value, AppError> {
        let page_max = page_max();
        if limit.is_some_and(|limit| limit == 0 || limit > page_max) {
            return Err(AppError::invalid_arguments(
                "/limit",
                &format!("limit must be between 1 and {page_max}"),
            ));
        }
        let mut filter = validate_list_filter(self.omhl.catalog(), type_name, id_prefix, where_eq)?;
        let axis_where = axis_where_fields(where_eq);
        filter
            .where_eq
            .retain(|(field, _)| field.as_str() != "force" && field.as_str() != "transposition");
        let want = limit.unwrap_or(super::read::PAGE_LIMIT);
        let page = if axis_where.is_empty() {
            let request = PageRequest {
                limit: want,
                after_seq,
            };
            self.omhl.list(&self.tenant, &filter, &request)?
        } else {
            list_with_axis_filter(
                &mut self.omhl,
                &self.tenant,
                &filter,
                want,
                after_seq,
                &axis_where,
            )?
        };

        Ok(output::page(&page))
    }

    fn get(&mut self, id: &str) -> Result<Value, AppError> {
        let id = parse_at(SemanticId::parse, id, "/id")?;
        let node = self.omhl.get(&self.tenant, &id)?;
        if node
            .as_ref()
            .is_some_and(|view| view.type_name.as_str() == "work-item")
        {
            let nesting = self.omhl.nesting(&self.tenant)?;
            let current = nesting.node(id.as_str());
            let mut value = json!({ "node": current.map(output::node) });
            if current.is_some()
                && (nesting.parent(id.as_str()).is_some()
                    || nesting.division(id.as_str()).is_some())
            {
                value["ancestor_chain"] = json!(nesting.ancestor_chain(id.as_str()));
            }
            state_version(&mut value, node.as_ref());
            return Ok(value);
        }

        let mut value = json!({ "node": node.as_ref().map(output::node) });
        state_version(&mut value, node.as_ref());
        if node.is_some() {
            let query = RelationQuery {
                relation_type: Some(RelationTypeName::parse(graphs::RESTS_ON_RELATION)?),
                from: Some(id.clone()),
                to: None,
                include_retired: false,
            };
            let mut relations = self.omhl.relations(&self.tenant, &query)?;
            relations.sort_by_key(|relation| relation.seq);
            if !relations.is_empty() {
                value["rests_on"] = json!(relations.iter().map(|r| &r.to).collect::<Vec<_>>());
            }
        }
        if let Some(view) = node
            .as_ref()
            .filter(|view| view.type_name.as_str() == "guideline")
        {
            if force_of(&view.data) == FORCE_RETIRED
                && let Some(latest) = self
                    .current_supersedes(None, Some(&id))?
                    .into_iter()
                    .max_by_key(|relation| relation.seq)
            {
                value["superseded_by"] = json!(latest.from);
            }
            value["adjustments"] = json!(adjustments::adjustments_for_guideline(
                &mut self.omhl,
                &self.tenant,
                &id,
            )?);
        }

        Ok(value)
    }

    fn append(&mut self, caller: &Caller, request: &Value) -> Result<Value, AppError> {
        let mut parsed = append_request(request, &self.tenant, caller)?;
        self.check_amendment_approvals(request)?;
        self.resolve_solo_author(caller, &mut parsed)?;
        self.fill_recorded_fields(&mut parsed)?;
        self.check_division_proofs(&parsed)?;
        if !caller.owner_override {
            self.check_type_changes(&parsed)?;
        }

        let appended = match caller.owner_override {
            true => self.omhl.append_owner_override(&parsed),
            false => self.omhl.append(&parsed),
        };
        let notes = self.omhl.take_append_notes();
        let outcome = appended.map_err(|error| {
            let error = AppError::from(error).guide_relation_refusal(&parsed.items);
            match notes.explanation {
                Some(explanation) => error.explained(explanation),
                None => error,
            }
        })?;

        let mut value = output::appended(&outcome);
        output::add_excerpt_warnings(&mut value, &notes.warnings);

        Ok(value)
    }

    fn gate_delivery(&mut self, work_item: &str, base: Option<&str>) -> Result<Value, AppError> {
        let work_item = parse_at(SemanticId::parse, work_item, "/work_item")?;
        let snapshots = self.probe_gate_snapshots()?;
        let (enabled, repair) = self.resolve_native_for_pr(base)?;
        let requirements = self.work_requirements(&work_item, &enabled, &snapshots.head_commit)?;
        let (mut review_base, review_required) = self.review_base(&work_item, base, &enabled)?;
        mark_repair(&mut review_base, repair);
        let delivery = Delivery {
            work_item: &work_item,
            snapshots: &snapshots,
            enabled: &enabled,
            requirements: &requirements,
            review_required,
        };
        let report = self
            .omhl
            .evaluate_delivery_gate(&self.tenant, &delivery, false)?;
        let mut value = output::gate(&report);
        if !review_base.is_null() {
            value["review_base"] = review_base;
        }
        self.add_ignored_run_warnings(&mut value, &enabled);
        add_warnings(&mut value, self.review_warnings(&work_item)?);

        Ok(value)
    }

    fn close(
        &mut self,
        caller: &Caller,
        work_item: &str,
        note: Option<&str>,
        base: Option<&str>,
    ) -> Result<Value, AppError> {
        let work_item = parse_at(SemanticId::parse, work_item, "/work_item")?;
        note.map(|note| bounded_text(note, "/note")).transpose()?;
        let snapshots = self.probe_gate_snapshots()?;
        let (enabled, repair) = self.resolve_native_for_pr(base)?;
        self.omhl.ensure_open(&self.tenant, &work_item)?;
        let requirements = self.work_requirements(&work_item, &enabled, &snapshots.head_commit)?;
        let (mut review_base, review_required) = self.review_base(&work_item, base, &enabled)?;
        mark_repair(&mut review_base, repair);
        // Lida antes de gravar: o `close` nunca devolve erro depois do record de fechamento.
        let mut facts = self.retro_facts(&work_item, false)?;
        let author = caller.author();
        let closing = Closing {
            author: &author,
            note,
        };
        let delivery = Delivery {
            work_item: &work_item,
            snapshots: &snapshots,
            enabled: &enabled,
            requirements: &requirements,
            review_required,
        };
        let closed = self
            .omhl
            .close_work_item(&self.tenant, &delivery, &closing)
            .map_err(|error| AppError::from(error).with_review_base(&review_base))?;
        // A retro mostra a nota que acabou de ser gravada, que os fatos lidos antes ainda não têm.
        if let Some(Forcing::Forced(gate_override)) = &closed.forcing {
            facts.gate_override = Some(gate_override.clone());
        }

        let mut value = output::closed(&closed, retro(&facts).as_ref());
        if !review_base.is_null() {
            value["review_base"] = review_base;
        }
        self.add_ignored_run_warnings(&mut value, &enabled);

        Ok(value)
    }

    pub(super) fn resolve_target<'a>(
        nesting: &'a Nesting,
        work_item: &SemanticId,
        policy: &'a BranchConfig,
    ) -> Option<&'a str> {
        nesting
            .delivery_target(work_item.as_str())
            .or_else(|| integration(policy))
    }

    /// Com `--base` a base é conferida mesmo com o check desligado; a revisão só é exigida com o check ligado e, havendo base, com caminho gatilho.
    pub(super) fn review_base(
        &mut self,
        work_item: &SemanticId,
        base: Option<&str>,
        enabled: &NativeConfig,
    ) -> Result<(Value, bool), AppError> {
        let on = enabled.checks.contains(CONFIG_LOOSENING_REVIEW_ID);
        let nesting = self.omhl.nesting(&self.tenant)?;
        let declared = Self::resolve_target(&nesting, work_item, &enabled.branch);
        if base.is_none() && declared.is_none() {
            return Ok((no_base_note(on, "no base was given"), on));
        }
        let root = require_project_root(self.project_root.as_deref())?;
        let git = GitProbe::new(root);
        let probe_failed = |error: ProbeError| AppError::probe_failed(&error.message);
        let head = git.ref_commit("HEAD").map_err(probe_failed)?;
        let range_from = |base: &str| -> Result<String, AppError> {
            git.merge_base(base)
                .map_err(probe_failed)?
                .filter(|found| Some(found) != head.as_ref())
                .ok_or_else(AppError::review_base_unresolved)
        };
        let (shown, merge_base, origin) = match (declared, base) {
            (None, base) => {
                let base = base.unwrap_or_default();
                (
                    base.to_owned(),
                    range_from(base)?,
                    "caller --base".to_owned(),
                )
            }
            (Some(name), base) => {
                // Só a ref local: o nome nu pode resolver para uma tag.
                let integration_ref = format!("refs/heads/{name}");
                git.ref_commit(&integration_ref)
                    .map_err(probe_failed)?
                    .ok_or_else(|| AppError::review_integration_missing(name))?;
                let merged = git
                    .is_ancestor("HEAD", &integration_ref)
                    .map_err(probe_failed)?;
                match (merged, base) {
                    (true, None) => {
                        let note = format!(
                            "integration branch {name} contains HEAD and no base was given"
                        );
                        return Ok((no_base_note(on, &note), on));
                    }
                    (true, Some(base)) => {
                        let commit = git
                            .ref_commit(base)
                            .map_err(probe_failed)?
                            .ok_or_else(AppError::review_base_unresolved)?;
                        if !git
                            .is_ancestor(&commit, &integration_ref)
                            .map_err(probe_failed)?
                        {
                            return Err(AppError::review_base_not_in_integration());
                        }
                        (
                            base.to_owned(),
                            range_from(&commit)?,
                            format!("caller --base; integration branch {name} contains HEAD"),
                        )
                    }
                    (false, base) => {
                        let merge_base = range_from(&integration_ref)?;
                        if let Some(base) = base
                            && range_from(base)? != merge_base
                        {
                            return Err(AppError::review_base_other_merge_base());
                        }
                        (
                            name.to_owned(),
                            merge_base,
                            format!("integration branch {name}"),
                        )
                    }
                }
            }
        };
        let changed = git.changed_names(&merge_base).map_err(probe_failed)?;
        let paths = review_trigger_paths(&changed);
        let required = on && !paths.is_empty();

        Ok((
            json!({
                "base": shown,
                "merge_base": merge_base,
                "paths": paths,
                "origin": origin,
            }),
            required,
        ))
    }

    fn close_failed_delivery(
        &mut self,
        caller: &Caller,
        work_item: &str,
        note: &str,
        base: Option<&str>,
    ) -> Result<Value, AppError> {
        let work_item = parse_at(SemanticId::parse, work_item, "/work_item")?;
        bounded_text(note, "/note")?;
        let snapshots = self.probe_gate_snapshots()?;
        let (enabled, _) = self.resolve_native_for_pr(base)?;
        let node = self.omhl.ensure_open(&self.tenant, &work_item)?;
        let requirements = self.work_requirements(&work_item, &enabled, &snapshots.head_commit)?;
        let integration = self.read_integration(&node, &snapshots, &enabled.branch)?;
        let (_, review_required) = self.review_base(&work_item, base, &enabled)?;
        let mut facts = self.retro_facts(&work_item, true)?;
        let author = caller.author();
        let failure = FailedDelivery {
            author: &author,
            note,
            integration: &integration,
        };
        let delivery = Delivery {
            work_item: &work_item,
            snapshots: &snapshots,
            enabled: &enabled,
            requirements: &requirements,
            review_required,
        };
        let (closed, failed) = self
            .omhl
            .close_with_failed_delivery(&self.tenant, &delivery, &failure)
            .map_err(AppError::from)?;
        facts.delivery_failure = Some(DeliveryFailure {
            note: note.to_owned(),
            failed,
        });

        Ok(output::closed(&closed, retro(&facts).as_ref()))
    }

    /// O commit avaliado só vale como entregue se o branch do item o tem dentro da integração declarada local.
    fn read_integration(
        &mut self,
        node: &NodeView,
        snapshots: &GateSnapshots,
        policy: &BranchConfig,
    ) -> Result<Integration, AppError> {
        let root = require_project_root(self.project_root.as_deref())?;
        let git = GitProbe::new(root);
        let probe_failed = |error: ProbeError| AppError::probe_failed(&error.message);
        let branch = git.current_branch().map_err(probe_failed)?;
        let on_item_branch = match (node.type_name.as_str(), &branch) {
            (_, None) => false,
            ("pull-request", Some(branch)) => node.data["branch"].as_str() == Some(branch),
            (_, Some(branch)) => matches!(
                classify(policy, branch),
                BranchKind::WorkItem { id, .. } if id == node.id
            ),
        };
        if !on_item_branch {
            return Err(AppError::delivery_not_on_work_item_branch());
        }
        let nesting = self.omhl.nesting(&self.tenant)?;
        let reference = Self::resolve_target(&nesting, &node.id, policy)
            .ok_or_else(AppError::delivery_integration_undeclared)?
            .to_owned();
        let integration_ref = format!("refs/heads/{reference}");
        let commit = git
            .ref_commit(&integration_ref)
            .map_err(probe_failed)?
            .ok_or_else(|| AppError::delivery_not_integrated(&reference))?;
        if !git
            .is_ancestor(snapshots.head_commit.id(), &commit)
            .map_err(probe_failed)?
        {
            return Err(AppError::delivery_not_integrated(&reference));
        }

        Ok(Integration { reference, commit })
    }

    #[allow(clippy::too_many_arguments)]
    fn abandon(
        &mut self,
        caller: &Caller,
        work_item: &str,
        reason: &str,
        note: &str,
        descendants: &[String],
        by: Option<&str>,
        question: Option<&str>,
        answer: Option<&str>,
    ) -> Result<Value, AppError> {
        const ABANDON_DESCENDANTS_MAX: usize = 49;

        let work_item = parse_at(SemanticId::parse, work_item, "/work_item")?;
        bounded_text(reason, "/reason")?;
        bounded_text(note, "/note")?;
        let current = self.omhl.ensure_open(&self.tenant, &work_item)?;
        let nesting = self.omhl.nesting(&self.tenant)?;
        let open_descendants = nesting.open_descendants(work_item.as_str());

        if open_descendants.len() > ABANDON_DESCENDANTS_MAX {
            return Err(AppError::abandon_list_too_long(&open_descendants));
        }
        if !exact_descendant_set(descendants, &open_descendants) {
            return Err(AppError::abandon_list_mismatch(&open_descendants));
        }
        validate_abandon_confirmation(!open_descendants.is_empty(), by, question, answer)?;

        let head = self
            .probe
            .head_facts()
            .map_err(|error| AppError::probe_failed(&error.message))?
            .head
            .and_then(|head| SnapshotKind::GitCommit.snapshot(&head).ok())
            .ok_or_else(|| AppError::probe_failed("HEAD has no commit"))?;

        let parent_branch = self.kept_branch(nesting.division(work_item.as_str()))?;
        let mut abandon_descendants = Vec::with_capacity(open_descendants.len());
        for &desc_id in &open_descendants {
            let view = nesting
                .node(desc_id)
                .cloned()
                .ok_or_else(|| OmhlError::rule(RuleCode::WorkItemNotFound, "/descendants"))?;
            let branch = self.kept_branch(nesting.division(desc_id))?;
            abandon_descendants.push(AbandonDescendant { view, branch });
        }

        let parent_view = nesting.node(work_item.as_str()).cloned().unwrap_or(current);
        let confirmed_by = match (by, question, answer) {
            (Some(by), Some(question), Some(answer)) if !open_descendants.is_empty() => {
                Some(AbandonConfirmation {
                    by,
                    question,
                    answer,
                })
            }
            _ => None,
        };
        let abandonment = Abandonment {
            reason,
            note,
            branch: parent_branch.clone(),
            confirmed_by,
        };
        let outcome = self.omhl.abandon_work_item(
            &self.tenant,
            parent_view,
            abandon_descendants,
            nesting.head.seq,
            &caller.author(),
            &head,
            &abandonment,
        )?;

        let report = Retro {
            abandonment: Some(RetroAbandonment {
                reason: reason.to_owned(),
                note: note.to_owned(),
            }),
            ..Retro::default()
        };

        let mut abandoned = json!({ "reason": reason, "note": note });
        if !open_descendants.is_empty() {
            abandoned["descendants"] = json!(open_descendants);
        }
        if let Some(branch) = &parent_branch {
            abandoned["branch"] = branch_json(branch);
        }

        Ok(json!({
            "outcome": output::appended(&outcome),
            "abandoned": abandoned,
            "retro": output::retro(Some(&report)),
        }))
    }

    fn kept_branch(&self, division: Option<&Division>) -> Result<Option<KeptBranch>, AppError> {
        let Some(division) = division else {
            return Ok(None);
        };
        let root = require_project_root(self.project_root.as_deref())?;
        let commit = GitProbe::new(root)
            .ref_commit(&format!("refs/heads/{}", division.branch))
            .map_err(|error| AppError::probe_failed(&error.message))?;

        Ok(Some(KeptBranch {
            name: division.branch.clone(),
            commit,
        }))
    }

    fn project(&mut self) -> Result<Value, AppError> {
        let root = require_project_root(self.project_root.as_deref())?;
        let state = self.omhl.read_projection_state(&self.tenant)?;
        let files = build(&state).map_err(|error| AppError::projection_failed(&error))?;
        let report = write(root, &files).map_err(|error| AppError::projection_failed(&error))?;

        Ok(json!({
            "dir": format!("{OMHL_DIR}/{PROJECTION_DIR}"),
            "written": report.written,
            "unchanged": report.unchanged,
            "removed": report.removed,
        }))
    }

    pub(super) fn probe_snapshot(&self) -> Result<Snapshot, AppError> {
        reproducible(self.probe.probe())
    }

    /// Sem resolvedor injetado não há diretório principal: nunca vale um conjunto vazio no lugar.
    pub(super) fn native_refusal(&self) -> Result<NativeConfig, NativeRefusal> {
        self.native.ok_or(NativeRefusal::MainDirUnknown)?.resolve()
    }

    fn resolve_native(&self) -> Result<NativeConfig, AppError> {
        self.native_refusal().map_err(|refusal| match refusal {
            NativeRefusal::MainDirUnknown => AppError::main_dir_unknown(),
            NativeRefusal::InvalidWorkflow(error) => AppError::invalid_workflow(error),
        })
    }

    /// Com o arquivo principal ilegível, só o PR que traz um `.omhl/workflow.toml` aceitável no `HEAD` segue, com a revisão exigida.
    pub(super) fn resolve_native_for_pr(
        &self,
        base: Option<&str>,
    ) -> Result<(NativeConfig, bool), AppError> {
        match self.native_refusal() {
            Ok(config) => Ok((config, false)),
            Err(NativeRefusal::MainDirUnknown) => Err(AppError::main_dir_unknown()),
            Err(NativeRefusal::InvalidWorkflow(error)) => base
                .and_then(|base| self.repaired_native(base))
                .map(|config| (config, true))
                .ok_or_else(|| AppError::invalid_workflow(error)),
        }
    }

    /// Tabela `[native.run.<id>]` de nativo desligado no próprio arquivo é aceita e ignorada; o aviso diz de qual arquivo.
    fn add_ignored_run_warnings(&self, value: &mut Value, main: &NativeConfig) {
        add_warnings(
            value,
            run_warnings(main, self.read_evaluated_head(), "HEAD"),
        );
    }

    pub(super) fn evaluated_native(&self) -> NativeConfig {
        self.read_evaluated_head().0.unwrap_or_default()
    }

    fn read_evaluated_head(&self) -> (Option<NativeConfig>, Option<Value>) {
        read_evaluated_native(
            self.project_root.as_deref(),
            WorkflowSource::Rev("HEAD"),
            "HEAD",
        )
    }

    fn repaired_native(&self, base: &str) -> Option<NativeConfig> {
        let project_root = self.project_root.as_deref()?;
        let git = GitProbe::new(project_root);
        let merge_base = git.merge_base(base).ok()??;
        let changed = git.changed_names(&merge_base).ok()?;
        if !review_trigger_paths(&changed).contains(&REPAIR_PATH.to_owned()) {
            return None;
        }
        let text = workflow_text(&git, WorkflowSource::Rev("HEAD")).ok()?;
        let path = project_root.join(REPAIR_PATH);
        let config = parse_workflow(&path, text.as_bytes()).ok()?;
        check_test_rule_files(project_root, &path, &config.tests).ok()?;
        let mut checks = config.native.checks;
        checks.insert(CONFIG_LOOSENING_REVIEW_ID);

        Some(NativeConfig {
            checks,
            run: Default::default(),
            invalid_run: Default::default(),
            prefixes: config.prefixes,
            // A política vem do leitor estável, nunca da cópia da branch.
            branch: self
                .native
                .map(|native| native.stable_branch())
                .unwrap_or_default(),
        })
    }

    /// Leitores que não recusam um principal ilegível: a política sai do leitor estável.
    pub(super) fn lenient_branch_policy(&self) -> BranchConfig {
        match self.native_refusal() {
            Ok(config) => config.branch,
            Err(NativeRefusal::InvalidWorkflow(_)) => self
                .native
                .map(|native| native.stable_branch())
                .unwrap_or_default(),
            Err(NativeRefusal::MainDirUnknown) => BranchConfig::default(),
        }
    }

    pub(super) fn work_requirements(
        &mut self,
        work_item: &SemanticId,
        enabled: &NativeConfig,
        evaluated_commit: &Snapshot,
    ) -> Result<WorkRequirements, AppError> {
        let evaluated = self.evaluated_native();
        let nesting = self.omhl.nesting(&self.tenant)?;
        let node = self.omhl.find_work_item(&self.tenant, work_item)?;
        let (type_name, atoms) = self.type_atoms(&node, enabled)?;
        let is_nested = nesting.parent(work_item.as_str()).is_some()
            || nesting.division(work_item.as_str()).is_some();
        let amendment_notices = self.amendment_notices(&nesting, work_item)?;
        let nesting_blocks =
            self.nesting_blocks(&nesting, work_item, &type_name, evaluated_commit)?;
        if atoms.is_empty() {
            return Ok(WorkRequirements {
                head: is_nested.then_some(nesting.head),
                atoms: Vec::new(),
                evaluated,
                amendment_notices,
                nesting_blocks,
            });
        }
        let facts = self.premise_facts_with_nesting(work_item, &nesting)?;
        let spec_valid = atoms.contains(&RequireAtom::Spec)
            && self.spec_is_valid_with_nesting(work_item, &nesting)?;
        let unsatisfied = unsatisfied_atoms(&atoms, &facts, spec_valid);

        Ok(WorkRequirements {
            head: Some(nesting.head),
            atoms: atoms
                .into_iter()
                .map(|atom| (atom, !unsatisfied.contains(&atom)))
                .collect(),
            evaluated,
            amendment_notices,
            nesting_blocks,
        })
    }

    fn amendment_notices(
        &mut self,
        nesting: &Nesting,
        work_item: &SemanticId,
    ) -> Result<Vec<GateQuestion>, AppError> {
        let Some(parent_id) = nesting.parent(work_item.as_str()) else {
            return Ok(Vec::new());
        };
        let child_revisions = self
            .omhl
            .lineage_records(&self.tenant, &Lineage::Node(work_item.clone()))?;
        let Some(child_first_seq) = child_revisions.first().map(|rev| rev.seq) else {
            return Ok(Vec::new());
        };
        let notices: Vec<_> = self
            .approved_amendments(parent_id)?
            .into_iter()
            .filter(|(_, seq)| child_first_seq < *seq)
            .collect();
        if notices.is_empty() {
            return Ok(Vec::new());
        }

        let child_divergences = nodes_matching(
            &mut self.omhl,
            &self.tenant,
            "divergence",
            vec![(
                FieldName::parse("work_item")?,
                Scalar::Str(work_item.as_str().to_owned()),
            )],
        )?;
        Ok(notices
            .into_iter()
            .map(|(parent_div_id, _)| {
                let mut answers = child_divergences
                    .iter()
                    .filter(|d| {
                        d.data.get("source_ref").and_then(Value::as_str) == Some(&parent_div_id)
                    })
                    .peekable();
                let holds = answers.peek().is_some()
                    && answers.all(|d| {
                        matches!(
                            d.data.get("resolution").and_then(Value::as_str),
                            Some("spec-stale" | "no-amendment-needed")
                        )
                    });
                GateQuestion {
                    label: format!("amendment-notice:{parent_div_id}"),
                    question: Question::Requirement { holds },
                    class: QuestionClass::Refuse,
                    next_step: Some(
                        "answer the notice with a divergence of the child whose source_ref is the parent divergence in the label: no-amendment-needed with the reason, or open until the child's own amendment makes it spec-stale; an existing answer in another resolution is revised",
                    ),
                }
            })
            .collect())
    }

    /// Os `spec-stale` com emenda do item, cada um com o `seq` da revisão atual.
    fn approved_amendments(&mut self, work_item: &str) -> Result<Vec<(String, u64)>, AppError> {
        let divergences = nodes_matching(
            &mut self.omhl,
            &self.tenant,
            "divergence",
            vec![(
                FieldName::parse("work_item")?,
                Scalar::Str(work_item.to_owned()),
            )],
        )?;

        Ok(divergences
            .into_iter()
            .filter(|node| {
                node.data.get("resolution").and_then(Value::as_str) == Some("spec-stale")
                    && node.data.get("amendment").and_then(Value::as_str).is_some()
            })
            .map(|node| (node.id.as_str().to_owned(), node.seq))
            .collect())
    }

    pub(super) fn child_requirements(
        &mut self,
        nesting: &Nesting,
        work_item: &SemanticId,
        effective_type: &str,
    ) -> Result<Vec<ChildRequirement>, AppError> {
        let Some(elig) = self.parent_eligibility(nesting, work_item)? else {
            return Ok(Vec::new());
        };
        let parent = &elig.parent;
        let mut requirements = vec![
            ChildRequirement::new(
                format!("parent-open:{parent}"),
                elig.open,
                "take it to the owner, a child of a closed parent is not delivered",
            ),
            ChildRequirement::new(
                format!("parent-division-approved:{parent}"),
                elig.approved,
                "record the owner's approval of the division",
            ),
            ChildRequirement::new(
                format!("parent-branch-exists:{parent}"),
                elig.branch_exists,
                "create or fetch the branch of the parent",
            ),
            ChildRequirement::new(
                format!("parent-spec-valid:{parent}"),
                elig.spec_valid,
                "run omhl spec validate on the parent and fix it",
            ),
        ];

        let waits = nesting.waits_for(work_item.as_str());
        let depends_on = nesting
            .division(parent)
            .and_then(|division| {
                division
                    .children
                    .iter()
                    .find(|child| child.id == work_item.as_str())
            })
            .map_or(&[][..], |child| child.depends_on.as_slice());
        requirements.extend(depends_on.iter().map(|sibling| {
            ChildRequirement::new(
                format!("dependency-delivered:{sibling}"),
                !waits.contains(&sibling.as_str()),
                "deliver that child first; if the wait is not real, remove it by an amendment",
            )
        }));

        if ANSWER_MINIMUM_TYPES.contains(&effective_type) {
            let root = require_project_root(self.project_root.as_deref())?;
            let main_dir = GitProbe::new(root)
                .main_dir()
                .map_err(|error| AppError::probe_failed(&error.message))?;
            let minimum = read_workflow(&main_dir)
                .map_err(AppError::invalid_workflow)?
                .nesting
                .min_owner_answers;
            if minimum > 0 {
                let facts = self.omhl.owner_answer_facts(&self.tenant, work_item)?;
                requirements.push(ChildRequirement {
                    answers: Some((facts.count, minimum)),
                    ..ChildRequirement::new(
                        "owner-answers-minimum".to_owned(),
                        facts.meets_minimum(minimum),
                        "record the missing answers or the owner's release; see omhl report answers",
                    )
                });
            }
        }

        Ok(requirements)
    }

    fn nesting_blocks(
        &mut self,
        nesting: &Nesting,
        work_item: &SemanticId,
        effective_type: &str,
        evaluated_commit: &Snapshot,
    ) -> Result<Vec<GateQuestion>, AppError> {
        let mut questions: Vec<GateQuestion> = self
            .child_requirements(nesting, work_item, effective_type)?
            .into_iter()
            .map(|requirement| {
                required_question(requirement.label, requirement.holds, requirement.next_step)
            })
            .collect();
        let Some(division) = nesting.division(work_item.as_str()) else {
            return Ok(questions);
        };
        questions.extend(division.children.iter().map(|child| {
            required_question(
                format!("child-delivered:{}", child.id),
                nesting.state(&child.id).fulfills_dependency(),
                "deliver this child or remove it from the division by an amendment",
            )
        }));

        let amendment_seqs: Vec<u64> = self
            .approved_amendments(work_item.as_str())?
            .into_iter()
            .map(|(_, seq)| seq)
            .collect();
        let check = parse_at(SemanticId::parse, AGGREGATE_VERIFICATION_ID, "/check")?;
        let filter = attestation_filter(&check, work_item, evaluated_commit, None);
        let mut request = PageRequest {
            limit: page_max(),
            after_seq: None,
        };
        let verified = loop {
            let page = self.omhl.list(&self.tenant, &filter, &request)?;
            if page
                .items
                .iter()
                .any(|node| amendment_seqs.iter().all(|seq| node.seq > *seq))
            {
                break true;
            }
            match page.next_after_seq {
                Some(next) => request.after_seq = Some(next),
                None => break false,
            }
        };
        let how = NativeBase
            .find(AGGREGATE_VERIFICATION_ID)
            .map_or("", |native| native.how);
        questions.push(required_question(
            AGGREGATE_VERIFICATION_ID.to_owned(),
            verified,
            how,
        ));

        Ok(questions)
    }

    /// O tipo vem do campo `type`; sem ele, do prefixo do branch do próprio item (nunca do `HEAD`).
    fn type_atoms(
        &self,
        node: &NodeView,
        enabled: &NativeConfig,
    ) -> Result<(String, Vec<RequireAtom>), AppError> {
        let recorded = node.data["type"].as_str();
        let prefixes = match recorded {
            Some(_) => Vec::new(),
            None => self.branch_prefixes(
                &enabled.branch,
                &node.id,
                node.type_name.as_str(),
                &node.data,
            )?,
        };
        let names: Vec<&str> = prefixes.iter().map(String::as_str).collect();
        let name = effective_type(recorded, &names, &enabled.prefixes).ok_or_else(|| {
            AppError::from(OmhlError::rule(RuleCode::WorkItemTypeUnknown, "/work_item"))
        })?;

        let atoms = enabled.prefixes[&name].clone();

        Ok((name, atoms))
    }

    fn branch_prefixes(
        &self,
        policy: &BranchConfig,
        id: &SemanticId,
        type_name: &str,
        data: &Value,
    ) -> Result<Vec<String>, AppError> {
        let mut prefixes: Vec<String> = if type_name == "pull-request" {
            data["branch"]
                .as_str()
                .and_then(|branch| branch_type(policy, branch))
                .map(|(_, kind)| kind)
                .into_iter()
                .collect()
        } else {
            let root = require_project_root(self.project_root.as_deref())?;
            GitProbe::new(root)
                .local_branches()
                .map_err(|error| AppError::probe_failed(&error.message))?
                .iter()
                .filter_map(|branch| branch_type(policy, branch))
                .filter(|(found, _)| found == id)
                .map(|(_, kind)| kind)
                .collect()
        };
        prefixes.sort();
        prefixes.dedup();

        Ok(prefixes)
    }

    /// A troca do tipo para um tipo que exige menos sai antes da gravação.
    fn check_type_changes(&mut self, request: &AppendRequest) -> Result<(), AppError> {
        for (index, item) in request.items.iter().enumerate() {
            let ItemBody::Node {
                id,
                type_name,
                data,
            } = &item.body
            else {
                continue;
            };
            if !WORK_ITEM_TYPES.contains(&type_name.as_str()) {
                continue;
            }
            // Um nó novo não tem revisão anterior para comparar.
            if self.omhl.get(&self.tenant, id)?.is_none() {
                continue;
            }
            let next = data["type"].as_str();
            let Some(previous) = self.previous_type(id, type_name.as_str(), data, next)? else {
                continue;
            };
            if next == Some(previous.as_str()) {
                continue;
            }
            // Com o arquivo principal ilegível a recusa é `invalid-workflow-config`, antes de qualquer comparação.
            let table = self.resolve_native()?.prefixes;
            let Some(previous_atoms) = table.get(&previous) else {
                continue;
            };
            let next_atoms = next
                .and_then(|name| table.get(name))
                .map_or(&[][..], Vec::as_slice);
            if loosens(previous_atoms, next_atoms) {
                return Err(OmhlError::rule(
                    RuleCode::TypeChangeLoosens,
                    &format!("/items/{index}/body/data/type"),
                )
                .into());
            }
        }

        Ok(())
    }

    /// O último `type` não vazio da linhagem (uma remoção não o apaga); sem nenhum, o do branch, e só se a revisão grava um tipo.
    fn previous_type(
        &mut self,
        id: &SemanticId,
        type_name: &str,
        data: &Value,
        next: Option<&str>,
    ) -> Result<Option<String>, AppError> {
        let mut revisions = self
            .omhl
            .lineage_records(&self.tenant, &Lineage::Node(id.clone()))?;
        revisions.sort_by_key(|revision| std::cmp::Reverse(revision.seq));
        let recorded = revisions
            .iter()
            .filter_map(|revision| revision.data.as_ref())
            .find_map(|data| data["type"].as_str().filter(|name| !name.is_empty()));
        if let Some(name) = recorded {
            return Ok(Some(name.to_owned()));
        }
        if next.is_none() {
            return Ok(None);
        }

        let stored = self.omhl.get(&self.tenant, id)?.map(|node| node.data);
        let policy = self.resolve_native()?.branch;
        let prefixes =
            self.branch_prefixes(&policy, id, type_name, stored.as_ref().unwrap_or(data))?;

        Ok(match prefixes.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        })
    }

    pub(super) fn probe_gate_snapshots(&self) -> Result<GateSnapshots, AppError> {
        Ok(GateSnapshots {
            head_commit: self.probe_snapshot()?,
            head_tree: reproducible(self.probe.probe_tree(TreeSource::Head))?,
        })
    }
}

const ANSWER_MINIMUM_TYPES: [&str; 3] = ["feat", "fix", "refactor"];

/// Uma condição para um filho começar e ser entregue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildRequirement {
    pub label: String,
    pub holds: bool,
    pub next_step: &'static str,
    /// Contagem e mínimo de respostas do dono.
    pub answers: Option<(usize, u32)>,
}

impl ChildRequirement {
    fn new(label: String, holds: bool, next_step: &'static str) -> Self {
        Self {
            label,
            holds,
            next_step,
            answers: None,
        }
    }
}

fn required_question(label: String, holds: bool, next_step: &'static str) -> GateQuestion {
    GateQuestion {
        label,
        question: Question::Requirement { holds },
        class: QuestionClass::Refuse,
        next_step: (!holds).then_some(next_step),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParentEligibility {
    pub parent: String,
    pub open: bool,
    pub approved: bool,
    pub branch: String,
    pub branch_exists: bool,
    pub spec_valid: bool,
}

impl ParentEligibility {
    pub fn is_eligible(&self) -> bool {
        self.open && self.approved && self.branch_exists && self.spec_valid
    }
}

impl Engine<'_> {
    pub(super) fn parent_eligibility(
        &mut self,
        nesting: &Nesting,
        work_item: &SemanticId,
    ) -> Result<Option<ParentEligibility>, AppError> {
        let Some(parent_id) = nesting.parent(work_item.as_str()) else {
            return Ok(None);
        };
        let parent_sem = parse_at(SemanticId::parse, parent_id, "/work_item")?;
        let open = nesting.state(parent_id) == ChildState::Open;
        let div = nesting
            .division(parent_id)
            .ok_or_else(|| OmhlError::rule(RuleCode::WorkItemNotFound, "/work_item"))?;
        let approved = div.approved;
        let branch = div.branch.clone();

        let root = require_project_root(self.project_root.as_deref())?.to_path_buf();
        let branches = GitProbe::new(&root)
            .local_branches()
            .map_err(|error| AppError::probe_failed(&error.message))?;
        let branch_exists = branches.iter().any(|name| name == &branch);
        let spec_valid = self.spec_is_valid_with_nesting(&parent_sem, nesting)?;

        Ok(Some(ParentEligibility {
            parent: parent_id.to_owned(),
            open,
            approved,
            branch,
            branch_exists,
            spec_valid,
        }))
    }

    pub(super) fn check_division_proofs(&mut self, parsed: &AppendRequest) -> Result<(), AppError> {
        let has_work_item = parsed.items.iter().any(|item| {
            matches!(
                &item.body,
                ItemBody::Node { type_name, .. } if type_name.as_str() == "work-item"
            )
        });
        if !has_work_item {
            return Ok(());
        }

        let nesting = self.omhl.nesting(&self.tenant)?;
        for (index, item) in parsed.items.iter().enumerate() {
            let ItemBody::Node {
                id,
                type_name,
                data,
            } = &item.body
            else {
                continue;
            };
            if type_name.as_str() != "work-item" {
                continue;
            }

            let stored_div = nesting.division(id.as_str());
            let incoming_div = decode_division(data);
            if incoming_div.is_some() || stored_div.is_some() {
                let root = require_project_root(self.project_root.as_deref())?.to_path_buf();
                let git = GitProbe::new(&root);
                let main_dir = git
                    .main_dir()
                    .map_err(|error| AppError::probe_failed(&error.message))?;
                let config = read_workflow(&main_dir).map_err(AppError::invalid_workflow)?;

                if let Some(div) = &incoming_div {
                    if let Some(amend_id) = div.amendment.as_deref()
                        && !is_amendment_id(amend_id)
                    {
                        return Err(OmhlError::rule(
                            RuleCode::DivisionInvalid,
                            &format!("/items/{index}/body/data/division/amendment"),
                        )
                        .into());
                    }
                    let matches_parent = matches!(
                        classify(&config.branch, &div.branch),
                        BranchKind::WorkItem { id: branch_id, .. } if branch_id == *id
                    );
                    if !matches_parent {
                        return Err(AppError::division_branch_mismatch(
                            &format!("/items/{index}/body/data/division/branch"),
                            config.branch.format.template(),
                        ));
                    }
                }

                let plan_changed_or_removed = match (stored_div, &incoming_div) {
                    (None, Some(_)) => true,
                    (Some(_), None) => true,
                    (Some(stored), Some(incoming)) => {
                        stored.branch != incoming.branch || stored.children != incoming.children
                    }
                    (None, None) => false,
                };
                let has_amendment = incoming_div.as_ref().is_some_and(|d| d.amendment.is_some());
                if plan_changed_or_removed || has_amendment {
                    let branches = git
                        .local_branches()
                        .map_err(|error| AppError::probe_failed(&error.message))?;
                    let has_local_branch = branches.iter().any(|branch| {
                        matches!(
                            classify(&config.branch, branch),
                            BranchKind::WorkItem { id: branch_id, .. } if branch_id == *id
                        )
                    });
                    let store = SpecStore::new(main_dir.join(&config.specs.dir));
                    let has_mark = id
                        .as_str()
                        .strip_prefix(WORK_ITEM_ID_PREFIX)
                        .is_some_and(|name| store.has_freeze_mark(name));
                    let has_recorded_child = stored_div.is_some_and(|div| {
                        div.children
                            .iter()
                            .any(|child| nesting.node(&child.id).is_some())
                    });
                    let frozen = has_local_branch || has_mark || has_recorded_child;
                    if !frozen {
                        if has_amendment {
                            return Err(OmhlError::rule(
                                RuleCode::DivisionAmendmentReserved,
                                &format!("/items/{index}/body/data/division/amendment"),
                            )
                            .into());
                        }
                    } else if plan_changed_or_removed {
                        let Some(incoming) = &incoming_div else {
                            return Err(OmhlError::rule(
                                RuleCode::DivisionFrozen,
                                &format!("/items/{index}/body/data"),
                            )
                            .into());
                        };
                        let Some(stored) = stored_div else {
                            return Err(OmhlError::rule(
                                RuleCode::DivisionFrozen,
                                &format!("/items/{index}/body/data/division"),
                            )
                            .into());
                        };
                        if stored.branch != incoming.branch {
                            return Err(OmhlError::rule(
                                RuleCode::DivisionFrozen,
                                &format!("/items/{index}/body/data/division"),
                            )
                            .into());
                        }
                        let Some(amend_id) = incoming.amendment.as_deref() else {
                            return Err(OmhlError::rule(
                                RuleCode::DivisionFrozen,
                                &format!("/items/{index}/body/data/division"),
                            )
                            .into());
                        };
                        if Some(amend_id) == stored.amendment.as_deref()
                            || !has_matching_amendment_approval(
                                &parsed.items,
                                id.as_str(),
                                amend_id,
                            )
                        {
                            return Err(OmhlError::rule(
                                RuleCode::DivisionAmendmentNotApproved,
                                &format!("/items/{index}/body/data/division/amendment"),
                            )
                            .into());
                        }
                        for child in &stored.children {
                            if !incoming.children.iter().any(|c| c.id == child.id)
                                && !matches!(
                                    nesting.state(&child.id),
                                    ChildState::Reserved | ChildState::Abandoned
                                )
                            {
                                return Err(OmhlError::rule_with_id(
                                    RuleCode::DivisionChildNotAbandoned,
                                    &format!("/items/{index}/body/data/division/children"),
                                    &child.id,
                                )
                                .into());
                            }
                        }
                    }
                }
            }

            if item.base.is_none()
                && nesting.node(id.as_str()).is_none()
                && nesting.parent(id.as_str()).is_some()
                && let Some(elig) = self.parent_eligibility(&nesting, id)?
                && !elig.is_eligible()
            {
                let mut unmet = Vec::new();
                if !elig.open {
                    unmet.push("open=false");
                }
                if !elig.approved {
                    unmet.push("approved=false");
                }
                if !elig.branch_exists {
                    unmet.push("branch_exists=false");
                }
                if !elig.spec_valid {
                    unmet.push("spec_valid=false");
                }
                return Err(AppError::parent_not_eligible(
                    &format!("/items/{index}/body/id"),
                    &unmet.join(", "),
                ));
            }
        }

        Ok(())
    }
}

pub(super) fn require_project_root(root: Option<&Path>) -> Result<&Path, AppError> {
    root.ok_or_else(AppError::no_project_root)
}

const REPAIR_PATH: &str = ".omhl/workflow.toml";
const REPAIR_WARNING: &str = "the main workflow file is not accepted; this pull request repairs it, so its HEAD version was used and the review is required";

fn no_base_note(on: bool, note: &str) -> Value {
    match on {
        true => json!({ "base": null, "note": note }),
        false => Value::Null,
    }
}

fn mark_repair(review_base: &mut Value, repair: bool) {
    if repair {
        review_base["warning"] = json!(REPAIR_WARNING);
    }
}

pub(super) fn ignored_run_warnings<'a>(
    config: &'a NativeConfig,
    from: &'a str,
) -> impl Iterator<Item = Value> + 'a {
    config
        .run
        .keys()
        .filter(|id| !config.checks.iter().any(|enabled| enabled == id))
        .map(move |id| {
            json!({
                "code": "native-run-ignored",
                "check": id,
                "from": from,
                "hint": format!("enable the native in [native] checks or delete the table [native.run.\"{id}\"]"),
            })
        })
}

/// Avisos de tabela ignorada: do principal, do arquivo avaliado em `from` e o de leitura que falhou.
pub(super) fn run_warnings(
    main: &NativeConfig,
    (evaluated, unreadable): (Option<NativeConfig>, Option<Value>),
    from: &str,
) -> Vec<Value> {
    ignored_run_warnings(main, "main-directory")
        .chain(evaluated_run_warnings(
            main,
            &evaluated.unwrap_or_default(),
            from,
        ))
        .chain(unreadable)
        .collect()
}

/// Tabela igual à do diretório principal já foi avisada por ele; repetir o aviso só duplicaria.
fn evaluated_run_warnings<'a>(
    main: &'a NativeConfig,
    evaluated: &'a NativeConfig,
    from: &'a str,
) -> impl Iterator<Item = Value> + 'a {
    ignored_run_warnings(evaluated, from).filter(|warning| {
        warning["check"]
            .as_str()
            .is_none_or(|id| evaluated.run.get(id) != main.run.get(id))
    })
}

/// Declaração avaliada de uma origem (índice ou `HEAD`) e o aviso de arquivo ilegível.
pub(super) fn read_evaluated_native(
    root: Option<&Path>,
    source: WorkflowSource<'_>,
    from: &str,
) -> (Option<NativeConfig>, Option<Value>) {
    let Some(root) = root else {
        return (None, None);
    };
    match workflow_text(&GitProbe::new(root), source) {
        Ok(text) => (
            parse_evaluated_workflow(&root.join(REPAIR_PATH), text.as_bytes())
                .ok()
                .filter(|config| {
                    check_test_rule_files(root, &root.join(REPAIR_PATH), &config.tests).is_ok()
                })
                .map(|config| config.native),
            None,
        ),
        Err(BlobReason::NotUtf8) => (
            None,
            Some(json!({
                "code": "evaluated-workflow-unreadable",
                "from": from,
                "reason": "not-utf8",
            })),
        ),
        Err(BlobReason::Unreadable(message)) => (
            None,
            Some(json!({
                "code": "evaluated-workflow-unreadable",
                "from": from,
                "reason": "git-failed",
                "message": message,
            })),
        ),
        Err(_) => (None, None),
    }
}

pub(super) fn invalid_workflow_warning(error: &ProjectError) -> Value {
    json!({
        "code": error.code,
        "message": error.message,
        "hint": INVALID_WORKFLOW_NEXT_STEP,
    })
}

pub(super) fn add_warnings(value: &mut Value, warnings: Vec<Value>) {
    if warnings.is_empty() {
        return;
    }
    match value["warnings"].as_array_mut() {
        Some(existing) => existing.extend(warnings),
        None => value["warnings"] = json!(warnings),
    }
}

fn branch_type(policy: &BranchConfig, branch: &str) -> Option<(SemanticId, String)> {
    match classify(policy, branch) {
        BranchKind::WorkItem {
            id,
            kind: Some(kind),
        } => Some((id, kind)),
        _ => None,
    }
}

fn list_with_axis_filter(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    filter: &ListFilter,
    want: u32,
    after_seq: Option<u64>,
    axis_where: &[(String, String)],
) -> Result<Page<NodeView>, AppError> {
    let mut matched = Vec::new();
    let mut db_after = after_seq;
    let mut db_exhausted = false;
    let mut stopped_early_in_page = false;

    while (matched.len() as u32) < want {
        let request = PageRequest {
            limit: want,
            after_seq: db_after,
        };
        let page = omhl.list(tenant, filter, &request)?;
        let item_count = page.items.len();
        for (idx, node) in page.items.into_iter().enumerate() {
            if axis_where
                .iter()
                .all(|(field, value)| matches_axis_where(&node.data, field, value))
            {
                matched.push(node);
                if (matched.len() as u32) >= want {
                    stopped_early_in_page = idx + 1 < item_count;
                    break;
                }
            }
        }
        if (matched.len() as u32) >= want {
            break;
        }
        match page.next_after_seq {
            Some(next) => db_after = Some(next),
            None => {
                db_exhausted = true;
                break;
            }
        }
    }

    let has_more = (matched.len() as u32) >= want && (stopped_early_in_page || !db_exhausted);
    let next_after_seq = has_more
        .then(|| matched.last().map(|node| node.seq))
        .flatten();

    Ok(Page {
        items: matched,
        next_after_seq,
    })
}

fn has_matching_amendment_approval(items: &[AppendItem], parent_id: &str, amend_id: &str) -> bool {
    items.iter().any(|item| {
        item.base.is_some()
            && matches!(
                &item.body,
                ItemBody::Node { type_name, data, .. }
                    if type_name.as_str() == "divergence"
                        && data.get("work_item").and_then(Value::as_str) == Some(parent_id)
                        && data.get("resolution").and_then(Value::as_str) == Some("spec-stale")
                        && data.get("amendment").and_then(Value::as_str) == Some(amend_id)
            )
    })
}

fn exact_descendant_set(provided: &[String], expected: &[&str]) -> bool {
    if provided.len() != expected.len() {
        return false;
    }
    let provided_set: HashSet<&str> = provided.iter().map(String::as_str).collect();
    if provided_set.len() != provided.len() {
        return false;
    }
    expected.iter().all(|id| provided_set.contains(id))
}

fn validate_abandon_confirmation(
    needs_confirmation: bool,
    by: Option<&str>,
    question: Option<&str>,
    answer: Option<&str>,
) -> Result<(), AppError> {
    if needs_confirmation && (by.is_none() || question.is_none() || answer.is_none()) {
        return Err(OmhlError::rule(RuleCode::ConfirmationRequired, "/confirmed_by").into());
    }
    if let Some(by) = by
        && !is_person_confirmer(by)
    {
        return Err(OmhlError::rule(RuleCode::ConfirmationInvalid, "/by").into());
    }
    if let Some(question) = question
        && question.trim().is_empty()
    {
        return Err(OmhlError::rule(RuleCode::ConfirmationInvalid, "/question").into());
    }
    if let Some(answer) = answer
        && answer.trim().is_empty()
    {
        return Err(OmhlError::rule(RuleCode::ConfirmationInvalid, "/answer").into());
    }
    Ok(())
}

/// Only `get` states the version, and a definition record has none of its own.
fn state_version(value: &mut Value, view: Option<&NodeView>) {
    let Some(view) = view.filter(|view| view.type_name.as_str() != DEFINITION_TYPE) else {
        return;
    };
    if !value["node"].is_null() {
        value["node"]["version"] = json!(view.version);
    }
}
