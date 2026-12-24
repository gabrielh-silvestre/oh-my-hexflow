use serde_json::Value;

use super::append::{GUIDELINE_RETIRE_CLIENT, Guard, NodeItem, status_of};
use crate::close_adjustments::is_lowercase_hex;
use crate::error::{OmhlError, RuleCode};
use crate::guideline_axes::{
    FORCE_IN_FORCE, FORCE_RETIRED, TRANSPOSITION_FULL, TRANSPOSITION_NOT, TRANSPOSITION_PARTIAL,
    force_of, transposition_of,
};
use crate::loader_guideline::{is_loader_guideline, only_axis_fields_changed};
use crate::workflow::gap::is_person_confirmer;

const TRANSPOSITION: &str = "body/data/transposition";
const TRANSPOSITION_CONFIRMED_BY: &str = "body/data/transposition_confirmed_by";
const RETIREMENT_REASON: &str = "body/data/retirement_reason";

pub(super) fn skips_guideline_confirmation(guard: &mut Guard<'_, '_>, node: &NodeItem<'_>) -> bool {
    if node.base.is_none() {
        return false;
    }
    let Ok(Some(current)) = guard.hexcore.get(guard.tenant, node.id) else {
        return false;
    };
    is_loader_guideline(guard.hexcore, guard.tenant, node.id, &current.data).unwrap_or(false)
        && only_axis_fields_changed(node.data, &current.data)
        && force_of(&current.data) == FORCE_IN_FORCE
        && force_of(node.data) == FORCE_IN_FORCE
        && matches!(
            (transposition_of(&current.data), transposition_of(node.data)),
            (TRANSPOSITION_PARTIAL, TRANSPOSITION_FULL)
                | (TRANSPOSITION_FULL, TRANSPOSITION_PARTIAL)
        )
}

pub(super) fn check_guideline_axes(
    guard: &mut Guard<'_, '_>,
    node: &NodeItem<'_>,
) -> Result<(), OmhlError> {
    if node.base.is_none() {
        return check_guideline_creation(node);
    }
    let Some(current) = guard.hexcore.get(guard.tenant, node.id)? else {
        return Ok(());
    };
    check_force_change(guard, node, &current.data)?;
    check_spurious_revocation(node, &current.data)?;
    check_transposition_change(node, &current.data)?;
    check_retirement_reason(guard, node, &current.data)
}

pub(super) fn check_transposes_target(
    guard: &mut Guard<'_, '_>,
    index: usize,
    to: &hexcore::SemanticId,
) -> Result<(), OmhlError> {
    check_guideline_target_in_force(guard, index, to)
}

pub(super) fn check_rests_on_target_retired(
    guard: &mut Guard<'_, '_>,
    index: usize,
    to: &hexcore::SemanticId,
) -> Result<(), OmhlError> {
    check_guideline_target_in_force(guard, index, to)
}

fn check_guideline_target_in_force(
    guard: &mut Guard<'_, '_>,
    index: usize,
    to: &hexcore::SemanticId,
) -> Result<(), OmhlError> {
    let Some(endpoint) = guard.endpoint_of(to)? else {
        return Ok(());
    };
    if endpoint.type_name != "guideline" {
        return Ok(());
    }
    let force = endpoint.force.as_deref().unwrap_or(FORCE_IN_FORCE);
    if force == FORCE_RETIRED {
        return Err(OmhlError::rule(
            RuleCode::GuidelineRetired,
            &format!("/items/{index}/body/to"),
        ));
    }
    Ok(())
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

fn check_guideline_creation(node: &NodeItem<'_>) -> Result<(), OmhlError> {
    if force_of(node.data) == FORCE_RETIRED {
        return Err(node.error(RuleCode::GuidelineRetireByCommand, "body/data/force"));
    }
    if node.has_field("retirement_reason") {
        return Err(node.error(RuleCode::GuidelineRetireByCommand, RETIREMENT_REASON));
    }
    if transposition_of(node.data) != TRANSPOSITION_NOT {
        return Err(node.error(RuleCode::TranspositionTransitionInvalid, TRANSPOSITION));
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

fn check_spurious_revocation(node: &NodeItem<'_>, current: &Value) -> Result<(), OmhlError> {
    if transposition_of(current) == TRANSPOSITION_FULL {
        return Ok(());
    }
    if transposition_of(node.data) != TRANSPOSITION_PARTIAL {
        return Ok(());
    }
    let Some(new_conf) = node.data.get("transposition_confirmed_by") else {
        return Ok(());
    };
    let changed = match current.get("transposition_confirmed_by") {
        None => true,
        Some(stored) => stored != new_conf,
    };
    if changed {
        Err(node.error(RuleCode::TranspositionTransitionInvalid, TRANSPOSITION))
    } else {
        Ok(())
    }
}

fn check_force_change(
    guard: &Guard<'_, '_>,
    node: &NodeItem<'_>,
    current: &Value,
) -> Result<(), OmhlError> {
    let before = force_of(current);
    let after = force_of(node.data);
    if before == after {
        return Ok(());
    }
    if after == FORCE_IN_FORCE && before == FORCE_RETIRED {
        return Err(node.error(RuleCode::ReactivationUnsupported, "base"));
    }
    if guard.author.client != GUIDELINE_RETIRE_CLIENT {
        return Err(node.error(RuleCode::GuidelineRetireByCommand, "base"));
    }
    Ok(())
}

fn check_retirement_reason(
    guard: &Guard<'_, '_>,
    node: &NodeItem<'_>,
    current: &Value,
) -> Result<(), OmhlError> {
    let retiring = guard.author.client == GUIDELINE_RETIRE_CLIENT
        && force_of(current) == FORCE_IN_FORCE
        && force_of(node.data) == FORCE_RETIRED;
    if retiring || node.data.get("retirement_reason") == current.get("retirement_reason") {
        return Ok(());
    }
    Err(node.error(RuleCode::GuidelineRetireByCommand, RETIREMENT_REASON))
}

fn check_transposition_change(node: &NodeItem<'_>, current: &Value) -> Result<(), OmhlError> {
    let before = transposition_of(current);
    let after = transposition_of(node.data);
    if before == after {
        return Ok(());
    }
    if force_of(current) == FORCE_RETIRED || force_of(node.data) == FORCE_RETIRED {
        return Err(node.error(RuleCode::GuidelineRetired, TRANSPOSITION));
    }
    match (before, after) {
        (TRANSPOSITION_PARTIAL, TRANSPOSITION_FULL)
        | (TRANSPOSITION_FULL, TRANSPOSITION_PARTIAL) => {
            require_transposition_confirmation(node, current)
        }
        _ => Err(node.error(RuleCode::TranspositionTransitionInvalid, TRANSPOSITION)),
    }
}

fn require_transposition_confirmation(
    node: &NodeItem<'_>,
    current: &Value,
) -> Result<(), OmhlError> {
    let Some(confirmation) = node.data.get("transposition_confirmed_by") else {
        return Err(node.error(
            RuleCode::TranspositionConfirmationRequired,
            TRANSPOSITION_CONFIRMED_BY,
        ));
    };
    let by_ok = confirmation
        .get("by")
        .and_then(Value::as_str)
        .is_some_and(is_person_confirmer);
    if !by_ok {
        return Err(node.error(
            RuleCode::TranspositionConfirmationRequired,
            &format!("{TRANSPOSITION_CONFIRMED_BY}/by"),
        ));
    }
    let missing = ["question", "answer"].iter().find(|key| {
        !confirmation
            .get(**key)
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
    });
    if let Some(missing) = missing {
        return Err(node.error(
            RuleCode::TranspositionConfirmationRequired,
            &format!("{TRANSPOSITION_CONFIRMED_BY}/{missing}"),
        ));
    }
    if let Some(stored) = current.get("transposition_confirmed_by")
        && stored.get("answer") == confirmation.get("answer")
    {
        return Err(node.error(
            RuleCode::TranspositionConfirmationReused,
            TRANSPOSITION_CONFIRMED_BY,
        ));
    }
    Ok(())
}
