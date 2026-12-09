use std::collections::HashSet;
use std::path::Path;

use hexlog::{
    AppendItem, ItemBody, Limits, ListFilter, NodeView, PageRequest, RelationQuery,
    RelationTypeName, SemanticId, TenantId, TypeName,
};
use serde_json::{Value, json};

use crate::error::OmhlError;
use crate::facade::Omhl;
use crate::guideline_axes::{
    FORCE_IN_FORCE, TRANSPOSITION_NOT, TRANSPOSITION_PARTIAL, force_of, transposition_of,
};
use crate::ports::git::GitProbe;
const ADJUSTMENT_TYPE: &str = "harness-adjustment";
const COMMIT_HEX_MIN: usize = 40;
const COMMIT_HEX_MAX: usize = 64;

pub(crate) fn is_lowercase_hex(text: &str) -> bool {
    text.bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn adjustment_commit_pin_valid(commit: &str) -> bool {
    (COMMIT_HEX_MIN..=COMMIT_HEX_MAX).contains(&commit.len()) && is_lowercase_hex(commit)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAdjustmentRefusal {
    CommitMissing,
    CommitNotAncestor,
}

#[derive(Debug, Clone)]
pub(crate) struct ClosingTransposition {
    pub(crate) id: SemanticId,
    pub(crate) type_name: TypeName,
    pub(crate) data: Value,
    pub(crate) base: hexlog::RecordId,
}

pub(crate) fn plan_delivered_close_transpositions(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    work_item: &SemanticId,
    commit_reachable_from_head: &impl Fn(&str) -> Result<bool, OmhlError>,
) -> Result<Vec<ClosingTransposition>, CloseAdjustmentError> {
    let work_item_key = work_item.as_str();
    let adjustments = adjustments_for_work_item(omhl, tenant, work_item_key)
        .map_err(CloseAdjustmentError::Omhl)?;
    let guideline_ids =
        validate_adjustments(omhl, tenant, commit_reachable_from_head, &adjustments)?;
    transpositions_for_guidelines(omhl, tenant, guideline_ids).map_err(CloseAdjustmentError::Omhl)
}

#[derive(Debug)]
pub enum CloseAdjustmentError {
    Refusal(CloseAdjustmentRefusal),
    Omhl(OmhlError),
}

impl From<OmhlError> for CloseAdjustmentError {
    fn from(error: OmhlError) -> CloseAdjustmentError {
        CloseAdjustmentError::Omhl(error)
    }
}

impl From<hexlog::HexlogError> for CloseAdjustmentError {
    fn from(error: hexlog::HexlogError) -> CloseAdjustmentError {
        CloseAdjustmentError::Omhl(error.into())
    }
}

pub(crate) fn commit_reachable_from_head<'a>(
    git: &'a GitProbe,
    closing_head: &'a str,
) -> impl Fn(&str) -> Result<bool, OmhlError> + 'a {
    move |commit| {
        if !adjustment_commit_pin_valid(commit) {
            return Ok(false);
        }
        match git.is_ancestor(commit, closing_head) {
            Ok(reachable) => Ok(reachable),
            Err(_) => Ok(false),
        }
    }
}

/// Git ancestry for adjustment commits; the repository is opened only when a pin is checked.
pub(crate) fn lazy_commit_reachable_from_head<'a>(
    project_root: Option<&'a Path>,
    closing_head: &'a str,
) -> impl Fn(&str) -> Result<bool, OmhlError> + 'a {
    move |commit| {
        if !adjustment_commit_pin_valid(commit) {
            return Ok(false);
        }
        let Some(root) = project_root else {
            return Err(OmhlError::rule(
                crate::error::RuleCode::ProbeFailed,
                "/work_item",
            ));
        };
        let git = GitProbe::new(root);
        match git.is_ancestor(commit, closing_head) {
            Ok(reachable) => Ok(reachable),
            Err(_) => Ok(false),
        }
    }
}

fn adjustments_for_work_item(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    work_item: &str,
) -> Result<Vec<NodeView>, OmhlError> {
    let filter = ListFilter {
        type_name: Some(
            TypeName::parse(ADJUSTMENT_TYPE)
                .expect("close adjustment type names are valid constants"),
        ),
        id_prefix: None,
        snapshot: None,
        where_eq: Vec::new(),
    };
    let mut found = Vec::new();
    let mut after_seq = None;
    loop {
        let page = omhl.list(
            tenant,
            &filter,
            &PageRequest {
                limit: Limits::default().page_max,
                after_seq,
            },
        )?;
        for node in page.items {
            if node.data.get("work_item").and_then(Value::as_str) == Some(work_item) {
                found.push(node);
            }
        }
        match page.next_after_seq {
            Some(seq) => after_seq = Some(seq),
            None => break,
        }
    }
    found.sort_by(|left, right| left.id.as_str().cmp(right.id.as_str()));
    Ok(found)
}

fn validate_adjustments(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    commit_reachable_from_head: &impl Fn(&str) -> Result<bool, OmhlError>,
    adjustments: &[NodeView],
) -> Result<HashSet<SemanticId>, CloseAdjustmentError> {
    let relation_type = RelationTypeName::parse("transposes")?;
    let mut guideline_ids = HashSet::new();
    for adjustment in adjustments {
        let Some(commit) = adjustment
            .data
            .get("commit")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
        else {
            return Err(CloseAdjustmentError::Refusal(
                CloseAdjustmentRefusal::CommitMissing,
            ));
        };
        if !commit_reachable_from_head(commit)? {
            return Err(CloseAdjustmentError::Refusal(
                CloseAdjustmentRefusal::CommitNotAncestor,
            ));
        }
        let query = RelationQuery {
            relation_type: Some(relation_type.clone()),
            from: Some(adjustment.id.clone()),
            to: None,
            include_retired: false,
        };
        for relation in omhl.relations(tenant, &query)? {
            guideline_ids.insert(relation.to.clone());
        }
    }
    Ok(guideline_ids)
}

fn transpositions_for_guidelines(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    guideline_ids: HashSet<SemanticId>,
) -> Result<Vec<ClosingTransposition>, OmhlError> {
    let mut ids: Vec<_> = guideline_ids.into_iter().collect();
    ids.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    let mut out = Vec::new();
    for id in ids {
        let Some(view) = omhl.get(tenant, &id)? else {
            continue;
        };
        if view.type_name.as_str() != "guideline" {
            continue;
        }
        if force_of(&view.data) != FORCE_IN_FORCE {
            continue;
        }
        if transposition_of(&view.data) != TRANSPOSITION_NOT {
            continue;
        }
        let mut data = view.data.clone();
        data["transposition"] = json!(TRANSPOSITION_PARTIAL);
        out.push(ClosingTransposition {
            id: view.id,
            type_name: view.type_name,
            data,
            base: view.record_id,
        });
    }
    Ok(out)
}

pub(crate) fn transposition_items(transpositions: &[ClosingTransposition]) -> Vec<AppendItem> {
    transpositions
        .iter()
        .map(|revision| AppendItem {
            body: ItemBody::Node {
                id: revision.id.clone(),
                type_name: revision.type_name.clone(),
                data: revision.data.clone(),
            },
            base: Some(revision.base.clone()),
            snapshot: None,
            external_id: None,
        })
        .collect()
}
