use std::collections::HashSet;

use hexcore::{Hexcore, RevisionView, SemanticId, TenantId};
use serde_json::Value;

use crate::error::OmhlError;

const AXIS_KEYS: [&str; 4] = [
    "force",
    "transposition",
    "transposition_confirmed_by",
    "retirement_reason",
];

pub fn is_axis_only_change(older: Option<&Value>, newer: Option<&Value>) -> bool {
    match (older, newer) {
        (Some(older), Some(newer)) => only_axis_fields_changed(older, newer),
        _ => false,
    }
}

pub fn decisive_revision_index(revisions: &[RevisionView]) -> Option<usize> {
    if revisions.is_empty() {
        return None;
    }
    let mut idx = revisions.len() - 1;
    while idx > 0
        && is_axis_only_change(
            revisions[idx - 1].data.as_ref(),
            revisions[idx].data.as_ref(),
        )
    {
        idx -= 1;
    }
    Some(idx)
}

pub fn is_loader_guideline(
    hexcore: &mut Hexcore<'_>,
    tenant: &TenantId,
    id: &SemanticId,
    current_data: &Value,
) -> Result<bool, OmhlError> {
    if current_data.get("confirmed_by").is_some() {
        return Ok(false);
    }
    let revisions = hexcore.lineage_records(tenant, &hexcore::Lineage::Node(id.clone()))?;
    let Some(idx) = decisive_revision_index(&revisions) else {
        return Ok(false);
    };
    Ok(revisions[idx].author.client == "loader")
}

pub fn only_axis_fields_changed(node_data: &Value, current: &Value) -> bool {
    let keys: HashSet<_> = node_data
        .as_object()
        .into_iter()
        .chain(current.as_object())
        .flat_map(|map| map.keys())
        .collect();
    for key in keys {
        if AXIS_KEYS.contains(&key.as_str()) {
            continue;
        }
        if node_data.get(key) != current.get(key) {
            return false;
        }
    }
    true
}
