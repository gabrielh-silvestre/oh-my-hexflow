use serde_json::Value;

use crate::refusal::{Reason, Refusal};

const DISCARDED: &str = "discarded";

/// What an entry of the evidence points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cited {
    File,
    MissingFact,
    Other,
}

pub fn has_discarded(data: &Value) -> bool {
    data.get(DISCARDED).is_some()
}

/// A new decision, or a revision of one that already names what it discarded.
pub fn is_bound(current: Option<&Value>) -> bool {
    current.is_none_or(has_discarded)
}

/// The rules of a bound decision; `cited` has one entry for each one of the evidence.
pub fn validate_decision(data: &Value, cited: &[Cited]) -> Result<(), Refusal> {
    if !has_discarded(data) {
        return Err(Refusal::new(
            Reason::DiscardedOptionRequired,
            "body/data/discarded",
        ));
    }
    for (index, entry) in cited.iter().enumerate() {
        let reason = match entry {
            Cited::File => Reason::FileSourceInEvidence,
            Cited::MissingFact => Reason::CitedFactMissing,
            Cited::Other => continue,
        };
        let pointer = format!("body/data/evidence/{index}/source");
        return Err(Refusal::new(reason, pointer));
    }

    Ok(())
}

/// The sources of the evidence, in order.
pub fn evidence_sources(data: &Value) -> Vec<Option<&str>> {
    data.get("evidence")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|entry| entry.get("source").and_then(Value::as_str))
        .collect()
}
