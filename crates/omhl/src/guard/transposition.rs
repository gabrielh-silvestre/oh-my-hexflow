use hexlog::guideline::{is_transposition_toggle, validate_creation, validate_revision};
use serde_json::Value;

use super::append::{GUIDELINE_RETIRE_CLIENT, Guard, NodeItem, status_of};
use crate::close_adjustments::is_lowercase_hex;
use crate::error::{OmhlError, RuleCode};
use crate::loader_guideline::is_loader_guideline;

pub(super) fn skips_guideline_confirmation(guard: &mut Guard<'_, '_>, node: &NodeItem<'_>) -> bool {
    if node.base.is_none() {
        return false;
    }
    let Ok(Some(current)) = guard.hexcore.get(guard.tenant, node.id) else {
        return false;
    };
    is_loader_guideline(guard.hexcore, guard.tenant, node.id, &current.data).unwrap_or(false)
        && is_transposition_toggle(node.data, &current.data)
}

pub(super) fn check_guideline_axes(
    guard: &mut Guard<'_, '_>,
    node: &NodeItem<'_>,
) -> Result<(), OmhlError> {
    if node.base.is_none() {
        return validate_creation(node.data).map_err(|refusal| node.refused(&refusal));
    }
    let Some(current) = guard.hexcore.get(guard.tenant, node.id)? else {
        return Ok(());
    };
    let by_retirement_command = guard.author.client == GUIDELINE_RETIRE_CLIENT;

    validate_revision(node.data, &current.data, by_retirement_command)
        .map_err(|refusal| node.refused(&refusal))
}

pub(super) fn check_harness_adjustment(
    guard: &mut Guard<'_, '_>,
    node: &NodeItem<'_>,
) -> Result<(), OmhlError> {
    let work_item = adjustment_work_item_id(guard, node)?;
    ensure_work_item_exists(guard, node, &work_item)?;
    if node.base.is_some()
        && let Some(current) = guard.hexcore.get(guard.tenant, node.id)?
        && let Some(stored) = stored_work_item_id(&current.data)
        && work_item_closed(guard, &stored)?
    {
        return Err(node.error(RuleCode::WorkItemClosed, "body/data/work_item"));
    }
    if work_item_closed(guard, &work_item)? {
        return Err(node.error(RuleCode::WorkItemClosed, "body/data/work_item"));
    }
    check_adjustment_commit(node)
}

pub(super) fn check_adjustment_work_item_open(
    guard: &mut Guard<'_, '_>,
    index: usize,
    from: &hexcore::SemanticId,
) -> Result<(), OmhlError> {
    let work_item = adjustment_id_work_item(guard, from)?;
    let Some(work_item) = work_item else {
        return Ok(());
    };
    if work_item_closed(guard, &work_item)? {
        return Err(OmhlError::rule(
            RuleCode::WorkItemClosed,
            &format!("/items/{index}/body/from"),
        ));
    }

    Ok(())
}

fn check_adjustment_commit(node: &NodeItem<'_>) -> Result<(), OmhlError> {
    let Some(commit) = node.field("commit") else {
        return Ok(());
    };
    if is_lowercase_hex(commit) {
        Ok(())
    } else {
        Err(node.error(RuleCode::AdjustmentCommitInvalid, "body/data/commit"))
    }
}

fn stored_work_item_id(data: &Value) -> Option<hexcore::SemanticId> {
    let raw = data.get("work_item")?.as_str()?;
    hexcore::SemanticId::parse(raw).ok()
}

fn adjustment_work_item_id(
    guard: &mut Guard<'_, '_>,
    node: &NodeItem<'_>,
) -> Result<hexcore::SemanticId, OmhlError> {
    if let Some(raw) = node.field("work_item") {
        return hexcore::SemanticId::parse(raw)
            .map_err(|_| node.error(RuleCode::WorkItemNotFound, "body/data/work_item"));
    }
    if node.base.is_some() {
        let Some(current) = guard.hexcore.get(guard.tenant, node.id)? else {
            return Err(node.error(RuleCode::WorkItemNotFound, "body/data/work_item"));
        };
        let Some(raw) = current.data.get("work_item").and_then(Value::as_str) else {
            return Err(node.error(RuleCode::WorkItemNotFound, "body/data/work_item"));
        };
        return hexcore::SemanticId::parse(raw)
            .map_err(|_| node.error(RuleCode::WorkItemNotFound, "body/data/work_item"));
    }
    Err(node.error(RuleCode::WorkItemNotFound, "body/data/work_item"))
}

fn ensure_work_item_exists(
    guard: &mut Guard<'_, '_>,
    node: &NodeItem<'_>,
    work_item: &hexcore::SemanticId,
) -> Result<(), OmhlError> {
    let Some(view) = guard.hexcore.get(guard.tenant, work_item)? else {
        return Err(node.error(RuleCode::WorkItemNotFound, "body/data/work_item"));
    };
    if !crate::graphs::WORK_ITEM_TYPES.contains(&view.type_name.as_str()) {
        return Err(node.error(RuleCode::WorkItemNotFound, "body/data/work_item"));
    }
    Ok(())
}

fn adjustment_id_work_item(
    guard: &mut Guard<'_, '_>,
    id: &hexcore::SemanticId,
) -> Result<Option<hexcore::SemanticId>, OmhlError> {
    let Some(endpoint) = guard.endpoint_of(id)? else {
        return Ok(None);
    };
    if endpoint.type_name != "harness-adjustment" {
        return Ok(None);
    }
    let Some(raw) = endpoint.work_item else {
        return Err(OmhlError::rule(RuleCode::WorkItemNotFound, ""));
    };
    Ok(Some(hexcore::SemanticId::parse(&raw)?))
}

fn work_item_closed(
    guard: &mut Guard<'_, '_>,
    id: &hexcore::SemanticId,
) -> Result<bool, OmhlError> {
    let Some(view) = guard.hexcore.get(guard.tenant, id)? else {
        return Err(OmhlError::rule(RuleCode::WorkItemNotFound, ""));
    };
    Ok(status_of(&view.data) == Some("closed"))
}
