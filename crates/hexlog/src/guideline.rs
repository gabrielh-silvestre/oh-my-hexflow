use std::collections::HashSet;

use hexcore::RevisionView;
use serde_json::Value;

use crate::confirmation::missing_exchange_part;
use crate::gap::is_person_confirmer;
use crate::guideline_axes::{
    FORCE_IN_FORCE, FORCE_RETIRED, TRANSPOSITION_FULL, TRANSPOSITION_NOT, TRANSPOSITION_PARTIAL,
    force_of, transposition_of,
};
use crate::refusal::{Reason, Refusal};

pub const GUIDELINE_KINDS: [&str; 2] = ["business", "architecture"];

const KIND: &str = "body/data/kind";
const FORCE: &str = "body/data/force";
const TRANSPOSITION: &str = "body/data/transposition";
const TRANSPOSITION_CONFIRMED_BY: &str = "body/data/transposition_confirmed_by";
const RETIREMENT_REASON: &str = "body/data/retirement_reason";

const AXIS_KEYS: [&str; 4] = [
    "force",
    "transposition",
    "transposition_confirmed_by",
    "retirement_reason",
];

pub fn validate_kind(data: &Value) -> Result<(), Refusal> {
    match data.get("kind") {
        None => Err(Refusal::new(Reason::KindMissing, KIND)),
        Some(kind) if kind.as_str().is_some_and(|k| GUIDELINE_KINDS.contains(&k)) => Ok(()),
        Some(_) => Err(Refusal::new(Reason::KindInvalid, KIND)),
    }
}

pub fn validate_creation(data: &Value) -> Result<(), Refusal> {
    if force_of(data) == FORCE_RETIRED {
        return Err(Refusal::new(Reason::RetirementByCommandOnly, FORCE));
    }
    if data.get("retirement_reason").is_some() {
        return Err(Refusal::new(
            Reason::RetirementByCommandOnly,
            RETIREMENT_REASON,
        ));
    }
    if transposition_of(data) != TRANSPOSITION_NOT {
        return Err(Refusal::new(
            Reason::TranspositionTransitionInvalid,
            TRANSPOSITION,
        ));
    }

    Ok(())
}

pub fn validate_revision(
    data: &Value,
    current: &Value,
    by_retirement_command: bool,
) -> Result<(), Refusal> {
    validate_force_change(data, current, by_retirement_command)?;
    validate_spurious_revocation(data, current)?;
    validate_transposition_change(data, current)?;
    validate_retirement_reason(data, current, by_retirement_command)
}

/// Revisão que só alterna entre transposição parcial e completa de uma diretiva vigente.
pub fn is_transposition_toggle(data: &Value, current: &Value) -> bool {
    only_axis_fields_changed(data, current)
        && force_of(current) == FORCE_IN_FORCE
        && force_of(data) == FORCE_IN_FORCE
        && matches!(
            (transposition_of(current), transposition_of(data)),
            (TRANSPOSITION_PARTIAL, TRANSPOSITION_FULL)
                | (TRANSPOSITION_FULL, TRANSPOSITION_PARTIAL)
        )
}

/// Índice da última revisão que mudou mais do que os eixos da diretiva.
pub fn decisive_revision_index(revisions: &[RevisionView]) -> Option<usize> {
    if revisions.is_empty() {
        return None;
    }
    let mut idx = revisions.len() - 1;
    while idx > 0
        && is_axis_only_change(
            revisions[idx - 1].data.as_ref(),
            revisions[idx].data.as_ref(),
        )
    {
        idx -= 1;
    }
    Some(idx)
}

pub fn only_axis_fields_changed(node_data: &Value, current: &Value) -> bool {
    let keys: HashSet<_> = node_data
        .as_object()
        .into_iter()
        .chain(current.as_object())
        .flat_map(|map| map.keys())
        .collect();
    for key in keys {
        if AXIS_KEYS.contains(&key.as_str()) {
            continue;
        }
        if node_data.get(key) != current.get(key) {
            return false;
        }
    }
    true
}

fn is_axis_only_change(older: Option<&Value>, newer: Option<&Value>) -> bool {
    match (older, newer) {
        (Some(older), Some(newer)) => only_axis_fields_changed(older, newer),
        _ => false,
    }
}

fn validate_force_change(
    data: &Value,
    current: &Value,
    by_retirement_command: bool,
) -> Result<(), Refusal> {
    let before = force_of(current);
    let after = force_of(data);
    if before == after {
        return Ok(());
    }
    if after == FORCE_IN_FORCE && before == FORCE_RETIRED {
        return Err(Refusal::new(Reason::ReactivationUnsupported, "base"));
    }
    if !by_retirement_command {
        return Err(Refusal::new(Reason::RetirementByCommandOnly, "base"));
    }

    Ok(())
}

fn validate_spurious_revocation(data: &Value, current: &Value) -> Result<(), Refusal> {
    if transposition_of(current) == TRANSPOSITION_FULL
        || transposition_of(data) != TRANSPOSITION_PARTIAL
    {
        return Ok(());
    }
    let confirmation = data.get("transposition_confirmed_by");
    if confirmation.is_some() && confirmation != current.get("transposition_confirmed_by") {
        return Err(Refusal::new(
            Reason::TranspositionTransitionInvalid,
            TRANSPOSITION,
        ));
    }

    Ok(())
}

fn validate_transposition_change(data: &Value, current: &Value) -> Result<(), Refusal> {
    let before = transposition_of(current);
    let after = transposition_of(data);
    if before == after {
        return Ok(());
    }
    if force_of(current) == FORCE_RETIRED || force_of(data) == FORCE_RETIRED {
        return Err(Refusal::new(Reason::GuidelineRetired, TRANSPOSITION));
    }
    match (before, after) {
        (TRANSPOSITION_PARTIAL, TRANSPOSITION_FULL)
        | (TRANSPOSITION_FULL, TRANSPOSITION_PARTIAL) => {
            require_transposition_confirmation(data, current)
        }
        _ => Err(Refusal::new(
            Reason::TranspositionTransitionInvalid,
            TRANSPOSITION,
        )),
    }
}

fn validate_retirement_reason(
    data: &Value,
    current: &Value,
    by_retirement_command: bool,
) -> Result<(), Refusal> {
    let retiring = by_retirement_command
        && force_of(current) == FORCE_IN_FORCE
        && force_of(data) == FORCE_RETIRED;
    if retiring || data.get("retirement_reason") == current.get("retirement_reason") {
        return Ok(());
    }

    Err(Refusal::new(
        Reason::RetirementByCommandOnly,
        RETIREMENT_REASON,
    ))
}

fn require_transposition_confirmation(data: &Value, current: &Value) -> Result<(), Refusal> {
    let required =
        |pointer: String| Refusal::new(Reason::TranspositionConfirmationRequired, pointer);
    let Some(confirmation) = data.get("transposition_confirmed_by") else {
        return Err(required(TRANSPOSITION_CONFIRMED_BY.to_owned()));
    };
    let by_person = confirmation
        .get("by")
        .and_then(Value::as_str)
        .is_some_and(is_person_confirmer);
    if !by_person {
        return Err(required(format!("{TRANSPOSITION_CONFIRMED_BY}/by")));
    }
    if let Some(missing) = missing_exchange_part(confirmation) {
        return Err(required(format!("{TRANSPOSITION_CONFIRMED_BY}/{missing}")));
    }
    if let Some(stored) = current.get("transposition_confirmed_by")
        && stored.get("answer") == confirmation.get("answer")
    {
        return Err(Refusal::new(
            Reason::TranspositionConfirmationReused,
            TRANSPOSITION_CONFIRMED_BY,
        ));
    }

    Ok(())
}
