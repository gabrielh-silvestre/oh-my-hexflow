use serde_json::Value;

use crate::CallerTerms;
use crate::decision::{evidence_sources, has_discarded};
use crate::refusal::{Reason, Refusal};

/// `target` is the current data of the decision, absent when there is none or it is retired.
pub fn validate_target(target: Option<&Value>, terms: &CallerTerms) -> Result<(), Refusal> {
    let reason = match target {
        Some(data) if !has_discarded(data) => Reason::ReviewTargetInvalid,
        Some(data) if data.get(terms.context_field).is_none() => Reason::ReviewTargetWithoutContext,
        Some(_) => return Ok(()),
        None => Reason::ReviewTargetInvalid,
    };

    Err(Refusal::new(reason, "body/data/decision"))
}

pub fn validate_author(reviewer: &str, authors: &[&str]) -> Result<(), Refusal> {
    if authors.contains(&reviewer) {
        return Err(Refusal::new(
            Reason::ReviewAuthorForbidden,
            "body/data/decision",
        ));
    }

    Ok(())
}

/// The failed sources are entries of the evidence, and there is one exactly when unsupported.
pub fn validate_failed(data: &Value, target: &Value) -> Result<(), Refusal> {
    let verdict = data.get("verdict").and_then(Value::as_str);
    let Some(failed) = data.get("failed").and_then(Value::as_array) else {
        return Ok(());
    };
    let coherent = match verdict {
        Some("supported") => failed.is_empty(),
        Some("unsupported") => !failed.is_empty(),
        _ => return Ok(()),
    };
    let sources = evidence_sources(target);
    let known = failed.iter().all(|entry| {
        entry
            .as_str()
            .is_some_and(|raw| sources.contains(&Some(raw)))
    });
    if coherent && known {
        return Ok(());
    }

    Err(Refusal::new(
        Reason::ReviewFailedSourcesInvalid,
        "body/data/failed",
    ))
}
