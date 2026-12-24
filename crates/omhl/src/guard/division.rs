use std::collections::{HashMap, HashSet};

use hexcore::{AppendRequest, ItemBody, ListFilter, Name, PageRequest, SemanticId, TypeName};
use serde_json::Value;

use super::append::{Guard, NodeItem};
use super::confirmation::check_person_confirmation;
use crate::error::{OmhlError, RuleCode};
use crate::workflow::division::{DivisionChild, decode_division};
use crate::workflow::names::WORK_ITEM_ID_PREFIX;
use crate::workflow::spec::is_amendment_id;

const DIVISION_CHILDREN: &str = "body/data/division/children";
const DIVISION_CONFIRMED_BY: &str = "body/data/division/confirmed_by";
const DIVISION_CONFIRMED_BY_AUTHOR: &str = "body/data/division/confirmed_by/by";
const DIVISION_AMENDMENT: &str = "body/data/division/amendment";
const WORK_ITEM_PAGE_LIMIT: u32 = 200;

pub(super) fn check_batch_collisions(req: &AppendRequest) -> Result<(), OmhlError> {
    let mut opening_work_item_ids = HashSet::new();
    for item in &req.items {
        if item.base.is_none()
            && let ItemBody::Node { id, .. } = &item.body
            && id.as_str().starts_with(WORK_ITEM_ID_PREFIX)
        {
            opening_work_item_ids.insert(id.as_str());
        }
    }

    let mut reserved_ids = HashSet::new();
    for (index, item) in req.items.iter().enumerate() {
        let ItemBody::Node {
            type_name, data, ..
        } = &item.body
        else {
            continue;
        };
        if type_name.as_str() != "work-item" {
            continue;
        }
        let Some(division) = decode_division(data) else {
            continue;
        };
        for child in &division.children {
            if opening_work_item_ids.contains(child.id.as_str())
                || !reserved_ids.insert(child.id.clone())
            {
                return Err(OmhlError::rule_with_id(
                    RuleCode::DivisionInvalid,
                    &format!("/items/{index}/{DIVISION_CHILDREN}"),
                    &child.id,
                ));
            }
        }
    }

    Ok(())
}

pub(super) fn check_reserved_not_pull_request(
    guard: &mut Guard<'_, '_>,
    node: &NodeItem<'_>,
) -> Result<(), OmhlError> {
    let reserved = load_other_reserved_ids(guard, node.id)?;
    if reserved.contains(node.id.as_str()) {
        return Err(node.error_with_id(RuleCode::DivisionInvalid, "body/id", node.id.as_str()));
    }

    Ok(())
}

pub(super) fn check_work_item_division(
    guard: &mut Guard<'_, '_>,
    node: &NodeItem<'_>,
) -> Result<(), OmhlError> {
    let Some(raw_div) = node.data.get("division") else {
        return Ok(());
    };
    if let Some(raw_amendment) = raw_div.get("amendment")
        && !raw_amendment.as_str().is_some_and(is_amendment_id)
    {
        return Err(node.error(RuleCode::DivisionInvalid, DIVISION_AMENDMENT));
    }
    let Some(incoming) = decode_division(node.data) else {
        return Err(node.error_with_id(
            RuleCode::DivisionInvalid,
            DIVISION_CHILDREN,
            node.id.as_str(),
        ));
    };

    check_children_structure(node, &incoming.children)?;

    let current = match node.base {
        Some(_) => guard.hexcore.get(guard.tenant, node.id)?,
        None => None,
    };
    let stored_div = current.as_ref().and_then(|v| decode_division(&v.data));
    if stored_div.is_none() && incoming.amendment.is_some() {
        return Err(node.error(RuleCode::DivisionAmendmentReserved, DIVISION_AMENDMENT));
    }
    let stored_child_ids: HashSet<&str> = stored_div
        .as_ref()
        .map(|div| div.children.iter().map(|c| c.id.as_str()).collect())
        .unwrap_or_default();

    let reserved_by_other = load_other_reserved_ids(guard, node.id)?;
    for child in &incoming.children {
        if reserved_by_other.contains(&child.id) {
            return Err(node.error_with_id(
                RuleCode::DivisionInvalid,
                DIVISION_CHILDREN,
                &child.id,
            ));
        }
        if !stored_child_ids.contains(child.id.as_str())
            && let Ok(child_id) = SemanticId::parse(&child.id)
            && guard.hexcore.get(guard.tenant, &child_id)?.is_some()
        {
            return Err(node.error_with_id(
                RuleCode::DivisionInvalid,
                DIVISION_CHILDREN,
                &child.id,
            ));
        }
    }

    check_approval_transition(
        node,
        raw_div.get("confirmed_by"),
        current
            .as_ref()
            .and_then(|v| v.data.get("division"))
            .and_then(|d| d.get("confirmed_by")),
        stored_div.as_ref(),
        &incoming.branch,
        &incoming.children,
        incoming.amendment.as_deref(),
    )
}

fn check_children_structure(
    node: &NodeItem<'_>,
    children: &[DivisionChild],
) -> Result<(), OmhlError> {
    let mut seen = HashSet::with_capacity(children.len());
    for child in children {
        let valid_name = child
            .id
            .strip_prefix(WORK_ITEM_ID_PREFIX)
            .is_some_and(|name| Name::parse(name).is_ok());
        if !valid_name || child.id == node.id.as_str() || !seen.insert(child.id.as_str()) {
            return Err(node.error_with_id(
                RuleCode::DivisionInvalid,
                DIVISION_CHILDREN,
                &child.id,
            ));
        }
    }

    for child in children {
        for dep in &child.depends_on {
            if dep == &child.id || !seen.contains(dep.as_str()) {
                return Err(node.error_with_id(RuleCode::DivisionInvalid, DIVISION_CHILDREN, dep));
            }
        }
    }

    if let Some(cycle_id) = find_dependency_cycle(children) {
        return Err(node.error_with_id(RuleCode::DivisionInvalid, DIVISION_CHILDREN, cycle_id));
    }

    Ok(())
}

fn find_dependency_cycle(children: &[DivisionChild]) -> Option<&str> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Visiting,
        Visited,
    }

    fn visit<'a>(
        id: &'a str,
        deps: &HashMap<&'a str, &'a [String]>,
        states: &mut HashMap<&'a str, State>,
    ) -> Option<&'a str> {
        match states.get(id) {
            Some(State::Visiting) => return Some(id),
            Some(State::Visited) => return None,
            None => {}
        }
        states.insert(id, State::Visiting);
        if let Some(child_deps) = deps.get(id) {
            for dep in *child_deps {
                if let Some(cycle_id) = visit(dep.as_str(), deps, states) {
                    return Some(cycle_id);
                }
            }
        }
        states.insert(id, State::Visited);
        None
    }

    let deps: HashMap<&str, &[String]> = children
        .iter()
        .map(|c| (c.id.as_str(), c.depends_on.as_slice()))
        .collect();
    let mut states = HashMap::with_capacity(children.len());
    children
        .iter()
        .find_map(|c| visit(c.id.as_str(), &deps, &mut states))
}

fn check_approval_transition(
    node: &NodeItem<'_>,
    incoming_cb: Option<&Value>,
    stored_cb: Option<&Value>,
    stored_div: Option<&crate::workflow::division::Division>,
    incoming_branch: &str,
    incoming_children: &[DivisionChild],
    incoming_amendment: Option<&str>,
) -> Result<(), OmhlError> {
    if let Some(cb) = incoming_cb {
        check_person_confirmation(node, cb, DIVISION_CONFIRMED_BY_AUTHOR)?;
    }

    let same_plan = stored_div
        .is_some_and(|div| div.branch == incoming_branch && div.children == incoming_children);
    if same_plan {
        if let Some(prev_cb) = stored_cb
            && incoming_cb != Some(prev_cb)
        {
            return Err(node.error(RuleCode::DivisionApprovalImmutable, DIVISION_CONFIRMED_BY));
        }
        if stored_div.is_some_and(|div| div.amendment.as_deref() != incoming_amendment) {
            return Err(node.error(RuleCode::DivisionApprovalImmutable, DIVISION_AMENDMENT));
        }
        return Ok(());
    }

    if let (Some(new_cb), Some(prev_cb)) = (incoming_cb, stored_cb)
        && confirmation_pair(new_cb) == confirmation_pair(prev_cb)
    {
        return Err(node.error(RuleCode::DivisionConfirmationReused, DIVISION_CONFIRMED_BY));
    }

    Ok(())
}

fn confirmation_pair(confirmation: &Value) -> (Option<&str>, Option<&str>) {
    (
        confirmation.get("question").and_then(Value::as_str),
        confirmation.get("answer").and_then(Value::as_str),
    )
}

fn load_other_reserved_ids(
    guard: &mut Guard<'_, '_>,
    current_id: &SemanticId,
) -> Result<HashSet<String>, OmhlError> {
    let filter = ListFilter {
        type_name: Some(TypeName::parse("work-item")?),
        id_prefix: None,
        snapshot: None,
        where_eq: Vec::new(),
    };
    let mut reserved = HashSet::new();
    let mut after_seq = None;
    loop {
        let page = guard.hexcore.list(
            guard.tenant,
            &filter,
            &PageRequest {
                limit: WORK_ITEM_PAGE_LIMIT,
                after_seq,
            },
        )?;
        for view in page.items {
            if &view.id == current_id {
                continue;
            }
            if let Some(div) = decode_division(&view.data) {
                for child in div.children {
                    reserved.insert(child.id);
                }
            }
        }
        match page.next_after_seq {
            Some(next) => after_seq = Some(next),
            None => return Ok(reserved),
        }
    }
}
