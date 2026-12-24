use hexcore::{NodeView, RelationQuery, RelationTypeName, SemanticId, TenantId};
use serde_json::{Value, json};

use super::error::AppError;
use crate::facade::Omhl;
use crate::guard::status_of;

pub(crate) fn adjustments_for_guideline(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    guideline: &SemanticId,
) -> Result<Vec<Value>, AppError> {
    let relation_type = RelationTypeName::parse("transposes")?;
    let query = RelationQuery {
        relation_type: Some(relation_type),
        from: None,
        to: Some(guideline.clone()),
        include_retired: false,
    };
    let relations = omhl.relations(tenant, &query)?;
    let mut items: Vec<(String, Value)> = Vec::new();
    for relation in relations {
        let Some(adjustment) = omhl.get(tenant, &relation.from)? else {
            continue;
        };
        if adjustment.type_name.as_str() != "harness-adjustment" {
            continue;
        }
        items.push((
            adjustment.id.as_str().to_owned(),
            adjustment_entry(omhl, tenant, &adjustment)?,
        ));
    }
    items.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(items.into_iter().map(|(_, value)| value).collect())
}

fn adjustment_entry(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    adjustment: &NodeView,
) -> Result<Value, AppError> {
    let work_item = adjustment.data["work_item"].as_str().ok_or_else(|| {
        AppError::invalid_arguments("/work_item", "missing work item on adjustment")
    })?;
    let holds = adjustment_holds(omhl, tenant, work_item)?;
    let commit = adjustment
        .data
        .get("commit")
        .and_then(Value::as_str)
        .map(Value::from)
        .unwrap_or(Value::Null);
    Ok(json!({
        "id": adjustment.id,
        "work_item": work_item,
        "commit": commit,
        "holds": holds,
    }))
}

fn adjustment_holds(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    work_item: &str,
) -> Result<bool, AppError> {
    let id = SemanticId::parse(work_item)
        .map_err(|_| AppError::invalid_arguments("/work_item", "work item id is not valid"))?;
    let Some(view) = omhl.get(tenant, &id)? else {
        return Ok(false);
    };
    if status_of(&view.data) != Some("closed") {
        return Ok(false);
    }
    Ok(!view.data.get("abandonment").is_some())
}
