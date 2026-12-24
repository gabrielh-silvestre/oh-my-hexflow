use hexcore::{
    Catalog, Detail, ErrorCode, HexcoreError, NodeHistory, Policy, RelationHistory, Version,
};
use std::collections::BTreeSet;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

#[cfg(feature = "test-catalog")]
mod test_catalog;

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

/// One catalog entry: how the rule of a type may change, its version and the rule itself.
#[derive(Deserialize)]
struct Declared {
    policy: Policy,
    version: Version,
    #[serde(flatten)]
    definition: Map<String, Value>,
}

fn histories() -> Result<(Vec<NodeHistory>, Vec<RelationHistory>), HexcoreError> {
    let mut types = Vec::new();
    let mut relations = Vec::new();
    for source in SOURCES {
        let mut file: Value =
            serde_json::from_str(source).map_err(|error| invalid_schema(&error))?;
        for (policy, version, definition) in section(&mut file, "types")? {
            types.push(NodeHistory {
                policy,
                versions: vec![(version, definition)],
            });
        }
        for (policy, version, definition) in section(&mut file, "relations")? {
            relations.push(RelationHistory {
                policy,
                versions: vec![(version, definition)],
            });
        }
    }

    Ok((types, relations))
}

fn section<D: DeserializeOwned>(
    file: &mut Value,
    key: &str,
) -> Result<Vec<(Policy, Version, D)>, HexcoreError> {
    let entries = serde_json::from_value::<Vec<Declared>>(take_section(file, key))
        .map_err(|error| invalid_schema(&error))?;
    entries
        .into_iter()
        .map(|entry| {
            let definition = serde_json::from_value(Value::Object(entry.definition))
                .map_err(|error| invalid_schema(&error))?;
            Ok((entry.policy, entry.version, definition))
        })
        .collect()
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
    let (types, relations) = histories()?;
    #[cfg(feature = "test-catalog")]
    let types = test_catalog::with_next_version(types)?;

    Catalog::with_history(types, relations)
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
