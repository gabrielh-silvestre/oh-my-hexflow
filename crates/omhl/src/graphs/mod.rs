use std::collections::BTreeSet;

use hexcore::{Catalog, HexcoreError, NodeHistory, RelationHistory, read_histories};
use hexlog::CallerTerms;
use serde_json::Value;

pub use hexlog::{GAP_NAMESPACE, GUIDELINE_NAMESPACE, PREMISE_NAMESPACE, RESTS_ON_RELATION};

#[cfg(feature = "test-catalog")]
mod test_catalog;

pub const WORK_ITEM_TYPE: &str = "work-item";
pub const WORK_ITEM_TYPES: [&str; 2] = [WORK_ITEM_TYPE, "pull-request"];
pub const ATTESTATION_TYPE: &str = "attestation";
pub const AFTER_RELATION: &str = "after";

pub const DIVERGENCE_NAMESPACE: &str = "divergences";

pub(crate) const HEXLOG_TERMS: CallerTerms = CallerTerms {
    context_field: "work_item",
    guideline_successors: &["check"],
};

/// Namespace que o id de um node deve ter, por tipo.
pub fn namespace_of(type_name: &str) -> Option<&'static str> {
    match type_name {
        "check" => Some("checks"),
        "divergence" => Some(DIVERGENCE_NAMESPACE),
        "interview-answer" => Some("interview-answers"),
        "answer-release" => Some("answer-releases"),
        "harness-adjustment" => Some("harness-adjustments"),
        "attestation" => Some("attestations"),
        "work-item" | "pull-request" => Some("work-items"),
        _ => hexlog::namespace_of(type_name),
    }
}

const SOURCES: [&str; 3] = [
    include_str!("decisions/catalog.json"),
    include_str!("checks/catalog.json"),
    include_str!("work_items/catalog.json"),
];

fn histories() -> Result<(Vec<NodeHistory>, Vec<RelationHistory>), HexcoreError> {
    let (mut types, mut relations) = hexlog::histories(&HEXLOG_TERMS)?;
    for source in SOURCES {
        let (more_types, more_relations) = read_histories(source)?;
        types.extend(more_types);
        relations.extend(more_relations);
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
    if let Ok((types, _)) = histories() {
        for (_, definition) in types.iter().flat_map(|history| &history.versions) {
            collect(&definition.schema, &mut names);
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

#[cfg(test)]
mod tests;
