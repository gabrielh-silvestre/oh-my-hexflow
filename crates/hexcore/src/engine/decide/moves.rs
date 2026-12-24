//! A breaking version enters only with every record of its type.

use std::collections::HashSet;

use crate::engine::model::{AppendRequest, ItemBody, Lineage, PendingMove};
use crate::engine::rules::batch_size;
use crate::error::{ErrorCode, HexcoreError};
use crate::ids::SemanticId;

/// The types this request moves, or why it cannot be accepted as it is.
pub(super) fn moved_types(
    req: &AppendRequest,
    pending: &[PendingMove],
    batch_items: usize,
) -> Result<HashSet<String>, HexcoreError> {
    let retired: HashSet<&SemanticId> = req
        .items
        .iter()
        .filter_map(|item| match &item.body {
            ItemBody::Retirement {
                lineage: Lineage::Node(id),
            } => Some(id),
            _ => None,
        })
        .collect();
    let mut moved = HashSet::new();
    let mut incomplete = None;
    let mut attempted = false;
    for pending in pending {
        let mut covered = retired.clone();
        let mut first_write = None;
        for (index, item) in req.items.iter().enumerate() {
            if let ItemBody::Node { id, type_name, .. } = &item.body
                && *type_name == pending.type_name
            {
                covered.insert(id);
                first_write.get_or_insert(index);
            }
        }
        let left: Vec<&str> = pending
            .records
            .iter()
            .filter(|id| !covered.contains(id))
            .map(SemanticId::as_str)
            .collect();
        attempted |= first_write.is_some() || left.is_empty();
        if left.is_empty() {
            moved.insert(pending.type_name.as_str().to_owned());
        } else if let Some(index) = first_write {
            incomplete.get_or_insert((index, pending, left));
        }
    }
    if req.items.len() > batch_items {
        if !attempted {
            return Err(batch_size());
        }
        if req.key.is_some() {
            return Err(HexcoreError::refused(
                ErrorCode::InvalidInput,
                "move-takes-no-key",
                "a request that moves a type cannot carry an idempotency key; send it again \
                 without the key",
            )
            .at("/key"));
        }
    }
    let Some((index, pending, left)) = incomplete else {
        return Ok(moved);
    };
    Err(HexcoreError::refused(
        ErrorCode::InvalidRecord,
        "move-incomplete",
        &format!(
            "type {} moves to version {} and these records are left out: {}; revise or retire \
             every record of the type in one request",
            pending.type_name.as_str(),
            pending.version,
            left.join(", ")
        ),
    )
    .at_item(index, "body"))
}
