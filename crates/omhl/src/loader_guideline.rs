use hexcore::{Hexcore, SemanticId, TenantId};
use hexlog::guideline::decisive_revision_index;
use serde_json::Value;

use crate::error::OmhlError;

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
