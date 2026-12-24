//! A next version of one type, for the proof that runs two programs on one database.

use hexcore::{ErrorCode, HexcoreError, NodeHistory, Version};
use serde_json::Value;

const VARIABLE: &str = "OMHL_TEST_CATALOG";

pub(super) fn with_next_version(
    mut types: Vec<NodeHistory>,
) -> Result<Vec<NodeHistory>, HexcoreError> {
    let Some(variant) = std::env::var_os(VARIABLE) else {
        return Ok(types);
    };
    match variant.to_str() {
        Some("premise-adds-field") => add_version(&mut types, "premise", (1, 1), |schema| {
            schema["properties"]["note"] = serde_json::json!({ "type": "string" });
        }),
        Some("premise-drops-value") => add_version(&mut types, "premise", (1, 1), |schema| {
            drop_value(&mut schema["properties"]["basis"], "measurement");
        }),
        Some("check-breaks") => add_version(&mut types, "check", (2, 0), |schema| {
            let event = &mut schema["properties"]["when"]["properties"]["event"];
            drop_value(event, "before-publishing-review-comments");
        }),
        _ => return Err(unknown_variant()),
    }

    Ok(types)
}

fn add_version(
    types: &mut [NodeHistory],
    name: &str,
    (major, minor): (u32, u32),
    change: fn(&mut Value),
) {
    for history in types {
        let Some((_, current)) = history.versions.last() else {
            continue;
        };
        if current.name.as_str() != name {
            continue;
        }
        let mut next = current.clone();
        change(&mut next.schema);
        history.versions.push((Version { major, minor }, next));
    }
}

fn drop_value(property: &mut Value, dropped: &str) {
    if let Some(values) = property["enum"].as_array_mut() {
        values.retain(|value| value != dropped);
    }
}

fn unknown_variant() -> HexcoreError {
    HexcoreError {
        code: ErrorCode::InvalidSchema,
        details: Vec::new(),
        message: format!("{VARIABLE} names no test catalog"),
    }
}
