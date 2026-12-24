use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::history::{NodeHistory, RelationHistory};
use crate::engine::model::{Policy, Version};
use crate::error::{Detail, ErrorCode, HexcoreError};

/// One catalog entry: how the rule of a type may change, its version and the rule itself.
#[derive(Deserialize)]
struct Declared {
    policy: Policy,
    version: Version,
    #[serde(flatten)]
    definition: Map<String, Value>,
}

/// Reads the `types` and `relations` of a catalog file, each entry with its policy and version.
pub fn read_histories(
    source: &str,
) -> Result<(Vec<NodeHistory>, Vec<RelationHistory>), HexcoreError> {
    let mut file: Value = serde_json::from_str(source).map_err(|error| invalid_schema(&error))?;
    let types = section(&mut file, "types")?
        .into_iter()
        .map(|(policy, version, definition)| NodeHistory {
            policy,
            versions: vec![(version, definition)],
        })
        .collect();
    let relations = section(&mut file, "relations")?
        .into_iter()
        .map(|(policy, version, definition)| RelationHistory {
            policy,
            versions: vec![(version, definition)],
        })
        .collect();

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
