use hexcore::{Catalog, Detail, ErrorCode, HexcoreError, RelationTypeDef, TypeDef};
use std::collections::BTreeSet;

use serde_json::Value;

pub const WORK_ITEM_TYPE: &str = "work-item";
pub const WORK_ITEM_TYPES: [&str; 2] = [WORK_ITEM_TYPE, "pull-request"];
pub const ATTESTATION_TYPE: &str = "attestation";
pub const AFTER_RELATION: &str = "after";
pub const RESTS_ON_RELATION: &str = "rests-on";

pub const PREMISE_NAMESPACE: &str = "premises";
pub const GUIDELINE_NAMESPACE: &str = "guidelines";
pub const GAP_NAMESPACE: &str = "gaps";
pub const DIVERGENCE_NAMESPACE: &str = "divergences";

/// Namespace que o id de um node deve ter, por tipo.
pub fn namespace_of(type_name: &str) -> Option<&'static str> {
    match type_name {
        "check" => Some("checks"),
        "guideline" => Some(GUIDELINE_NAMESPACE),
        "premise" => Some(PREMISE_NAMESPACE),
        "decision" => Some("decisions"),
        "gap" => Some(GAP_NAMESPACE),
        "divergence" => Some(DIVERGENCE_NAMESPACE),
        "interview-answer" => Some("interview-answers"),
        "answer-release" => Some("answer-releases"),
        "harness-adjustment" => Some("harness-adjustments"),
        "attestation" => Some("attestations"),
        "work-item" | "pull-request" => Some("work-items"),
        _ => None,
    }
}

const SOURCES: [&str; 3] = [
    include_str!("decisions/catalog.json"),
    include_str!("checks/catalog.json"),
    include_str!("work_items/catalog.json"),
];

fn definitions() -> Result<(Vec<TypeDef>, Vec<RelationTypeDef>), HexcoreError> {
    let mut types = Vec::new();
    let mut relations = Vec::new();
    for source in SOURCES {
        let mut file: Value =
            serde_json::from_str(source).map_err(|error| invalid_schema(&error))?;
        let listed_types = serde_json::from_value::<Vec<TypeDef>>(take_section(&mut file, "types"));
        types.extend(listed_types.map_err(|error| invalid_schema(&error))?);
        let listed_relations =
            serde_json::from_value::<Vec<RelationTypeDef>>(take_section(&mut file, "relations"));
        relations.extend(listed_relations.map_err(|error| invalid_schema(&error))?);
    }

    Ok((types, relations))
}

/// Every property the built-in schemas declare, at any depth.
pub(crate) fn property_names() -> BTreeSet<String> {
    fn collect(value: &Value, names: &mut BTreeSet<String>) {
        match value {
            Value::Object(map) => {
                if let Some(Value::Object(properties)) = map.get("properties") {
                    names.extend(properties.keys().cloned());
                }
                map.values().for_each(|inner| collect(inner, names));
            }
            Value::Array(items) => items.iter().for_each(|inner| collect(inner, names)),
            _ => {}
        }
    }
    let mut names = BTreeSet::new();
    for source in SOURCES {
        if let Ok(file) = serde_json::from_str(source) {
            collect(&file, &mut names);
        }
    }

    names
}

pub fn catalog() -> Result<Catalog, HexcoreError> {
    let (types, relations) = definitions()?;

    Catalog::new(types, relations)
}

fn take_section(file: &mut Value, key: &str) -> Value {
    file.get_mut(key).map_or(Value::Null, Value::take)
}

fn invalid_schema(error: &serde_json::Error) -> HexcoreError {
    let message = error.to_string();
    HexcoreError {
        code: ErrorCode::InvalidSchema,
        details: vec![Detail {
            path: String::new(),
            code: "invalid-catalog-json".to_owned(),
            message: message.clone(),
            current: None,
            retired: None,
        }],
        message,
    }
}

#[cfg(test)]
mod tests;
