use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hexcore::SemanticId;
use serde_json::{Value, json};

use super::App;
use super::engine::Engine;
use super::error::AppError;
use crate::error::{OmhlError, RuleCode};
use crate::mechanical::branch::{BranchKind, classify};
use crate::ports::git::GitProbe;
use crate::ports::workflow::read_workflow;
use crate::project::marker::find_marker;
use crate::workflow::branch_policy::{BranchConfig, BranchFormat};
use crate::workflow::config::RequireAtom;
use crate::workflow::matrix::unsatisfied_atoms;
use crate::workflow::work_type::effective_type;

const BRANCH_POINTER: &str = "/branch";

/// Códigos em que o portão decidiu; qualquer outro erro é falha de infraestrutura.
pub(super) const REFUSAL_CODES: [&str; 5] = [
    "worktree-gate-refused",
    "prefix-not-allowed",
    "work-item-type-unknown",
    "work-item-not-found",
    "work-item-closed",
];

pub(super) enum Decision {
    Final(Value),
    NeedsDatabase(Box<PendingLookup>),
}

pub(super) struct PendingLookup {
    branch: String,
    prefix: Option<String>,
    work_item: SemanticId,
    prefixes: BTreeMap<String, Vec<RequireAtom>>,
    format: BranchFormat,
    branch_config: BranchConfig,
    main_dir: PathBuf,
}

impl PendingLookup {
    pub(super) fn work_item(&self) -> &SemanticId {
        &self.work_item
    }
}

pub(super) fn decide(start: &Path, branch: &str) -> Result<Decision, AppError> {
    let located = find_marker(start)?.ok_or_else(AppError::no_marker)?;
    let probe = GitProbe::new(&located.root);
    let main_dir = probe.main_dir().map_err(|_| AppError::main_dir_unknown())?;
    let config = read_workflow(&main_dir)?;
    let has_worktree = || {
        probe
            .worktree_branches()
            .map(|names| names.iter().any(|name| name == branch))
            .map_err(|error| AppError::probe_failed(&error.message))
    };
    let (work_item, prefix) = match classify(&config.branch, branch) {
        BranchKind::Main | BranchKind::Exception(_) => {
            return Ok(Decision::Final(allowed(branch, "exempt-branch")));
        }
        BranchKind::WorkItem { id, kind } => (id, kind),
        BranchKind::Other if has_worktree()? => {
            return Ok(Decision::Final(allowed(branch, "worktree-exists")));
        }
        BranchKind::Other => {
            return Err(AppError::prefix_not_allowed(
                BRANCH_POINTER,
                &config.branch.format,
            ));
        }
    };
    if has_worktree()? {
        return Ok(Decision::Final(allowed(branch, "worktree-exists")));
    }

    Ok(Decision::NeedsDatabase(Box::new(PendingLookup {
        branch: branch.to_owned(),
        prefix,
        work_item,
        prefixes: config.prefixes,
        format: config.branch.format.clone(),
        branch_config: config.branch,
        main_dir,
    })))
}

pub(super) fn finish(app: &mut App<'_>, pending: Box<PendingLookup>) -> Result<Value, AppError> {
    let PendingLookup {
        branch,
        prefix,
        work_item,
        prefixes,
        format,
        branch_config,
        main_dir,
    } = *pending;
    if let Some(code) = app.work_item_refusal(&work_item)? {
        return Err(OmhlError::rule(code, BRANCH_POINTER).into());
    }
    let recorded = app.work_item_type(&work_item)?;
    let branch_prefixes: Vec<&str> = prefix.as_deref().into_iter().collect();
    let Some(name) = effective_type(recorded.as_deref(), &branch_prefixes, &prefixes) else {
        if recorded.is_none() && prefix.is_some() {
            return Err(AppError::prefix_not_allowed(BRANCH_POINTER, &format));
        }
        return Err(OmhlError::rule(RuleCode::WorkItemTypeUnknown, BRANCH_POINTER).into());
    };
    let required = &prefixes[&name];
    let nesting = app.nesting()?;
    let mut blockers = Vec::new();
    let mut parent_spec_valid = None;
    if let Some(division) = nesting.division(work_item.as_str()) {
        if branch != division.branch {
            blockers.push(json!({
                "reason": "division-branch-mismatch",
                "expected": division.branch,
                "next_step": format!("create or pass the recorded branch {}", division.branch),
            }));
        }
        if !division.approved {
            blockers.push(json!({
                "reason": "division-not-approved",
                "next_step": format!("record division.confirmed_by on {}", work_item.as_str()),
            }));
        }
        match app.spec_is_valid_with_nesting(&work_item, &nesting) {
            Ok(true) => parent_spec_valid = Some(true),
            Ok(false) => {
                parent_spec_valid = Some(false);
                blockers.push(json!({
                    "reason": "parent-spec-invalid",
                    "next_step": format!("fix omhl spec validate {}", work_item.as_str()),
                }));
            }
            Err(_) => {
                parent_spec_valid = Some(false);
                blockers.push(json!({
                    "reason": "parent-spec-unreadable",
                    "next_step": format!("fix the unreadable spec folder or workflow for {}", work_item.as_str()),
                }));
            }
        }
    }

    for requirement in app.child_requirements(&nesting, &work_item, &name)? {
        if requirement.holds {
            continue;
        }
        let mut blocker = json!({
            "reason": requirement.label,
            "next_step": requirement.next_step,
        });
        if let Some((count, minimum)) = requirement.answers {
            blocker["count"] = json!(count);
            blocker["minimum"] = json!(minimum);
        }
        blockers.push(blocker);
    }

    let premises = app.premise_facts_with_nesting(&work_item, &nesting)?;
    let spec_valid = match parent_spec_valid {
        Some(valid) => valid,
        None => {
            !required.contains(&RequireAtom::Spec)
                || app.spec_is_valid_with_nesting(&work_item, &nesting)?
        }
    };
    let missing = unsatisfied_atoms(required, &premises, spec_valid);
    if missing.is_empty() && blockers.is_empty() {
        let mut out = allowed(&branch, "matrix-satisfied");
        if let Some(target) = Engine::resolve_target(&nesting, &work_item, &branch_config) {
            out["base"] = json!(target);
        }
        return Ok(out);
    }

    let mut context = json!({
        "kind": "worktree-gate-refused",
        "branch": branch,
        "prefix": name,
        "work_item": work_item,
        "missing": missing.iter().map(|atom| atom.as_str()).collect::<Vec<_>>(),
        "main_dir": main_dir.to_string_lossy(),
    });
    if !blockers.is_empty() {
        context["blockers"] = Value::Array(blockers);
    }

    Err(AppError::worktree_gate_refused(BRANCH_POINTER, context))
}

fn allowed(branch: &str, reason: &str) -> Value {
    json!({ "allowed": true, "branch": branch, "reason": reason })
}
