use std::collections::HashMap;

use hexlog::SemanticId;
use serde_json::{Map, Value};

use crate::workflow::gap::{
    CRITIC_CONFIRMATION, SOLO_CONFIRMATION, confirmer, is_confirmed_premise, is_person_confirmer,
};

/// O papel gravado em `OMHL_ROLE` e no `agent` dos records é `omhl:<papel>`.
pub const ROLE_PREFIX: &str = "omhl:";
pub const ROLE_VARIABLE: &str = "OMHL_ROLE";
pub(crate) const CLAUDE: &str = "claude";
pub(super) const USER: &str = "user";
pub(super) const CRITIC: &str = "omhl:critic";
pub(crate) const SOLO: &str = "omhl:solo";
const ANALYST: &str = "omhl:analyst";
const VERIFIER: &str = "omhl:verifier";

pub(super) struct Matrix {
    role: &'static str,
    nodes: &'static [&'static str],
    pub(super) relations: &'static [&'static str],
    pub(super) retire: &'static [&'static str],
}

const MATRICES: [Matrix; 8] = [
    Matrix {
        role: ANALYST,
        nodes: &["premise", "gap"],
        relations: &[],
        retire: &[],
    },
    Matrix {
        role: "omhl:planner",
        nodes: &[],
        relations: &[],
        retire: &[],
    },
    Matrix {
        role: "omhl:architect",
        nodes: &["decision"],
        relations: &["rests-on"],
        retire: &[],
    },
    Matrix {
        role: CRITIC,
        nodes: &["decision", "premise"],
        relations: &["supports", "contradicts", "answers", "rests-on"],
        retire: &[],
    },
    Matrix {
        role: "omhl:code-reviewer",
        nodes: &["divergence", "decision"],
        relations: &["contradicts", "rests-on"],
        retire: &[],
    },
    Matrix {
        role: "omhl:security-reviewer",
        nodes: &["divergence", "decision"],
        relations: &["contradicts", "rests-on"],
        retire: &[],
    },
    Matrix {
        role: VERIFIER,
        nodes: &["divergence"],
        relations: &[],
        retire: &["contradicts"],
    },
    Matrix {
        role: SOLO,
        nodes: &["premise", "gap", "decision", "divergence"],
        relations: &["rests-on", "answers"],
        retire: &[],
    },
];

macro_rules! commands {
    ($($own:literal),*) => {
        &[
            $($own,)*
            "list", "get", "tree", "render", "verify", "byproduct",
            "report answers", "report recurrences", "report retro", "help",
        ]
    };
}

/// Só para os testes (paridade com o `omhl-allow` dos agentes).
#[doc(hidden)]
pub const ROLE_REFERENCE_COMMANDS: [(&str, &[&str]); 7] = [
    (ANALYST, commands!["append"]),
    ("omhl:planner", commands!["spec init", "spec validate"]),
    ("omhl:architect", commands!["append"]),
    (CRITIC, commands!["append", "spec validate"]),
    ("omhl:code-reviewer", commands!["append"]),
    ("omhl:security-reviewer", commands!["append"]),
    (VERIFIER, commands!["append", "spec validate"]),
];

pub(crate) fn known_role(value: &str) -> Option<&'static str> {
    MATRICES
        .iter()
        .map(|matrix| matrix.role)
        .find(|role| *role == value)
}

pub(crate) fn known_agent_role(value: &str) -> Option<&'static str> {
    known_role(value).filter(|&role| role != SOLO)
}

fn matrix_of(role: &str) -> Option<&'static Matrix> {
    MATRICES.iter().find(|matrix| matrix.role == role)
}

type RoleMatrixRow = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
);

/// Lida de `MATRICES`, a mesma fonte da guarda; só para os testes (paridade com a doc).
#[doc(hidden)]
pub const ROLE_REFERENCE_MATRIX: [RoleMatrixRow; MATRICES.len()] = {
    let mut table: [RoleMatrixRow; MATRICES.len()] = [("", &[], &[], &[]); MATRICES.len()];
    let mut index = 0;
    while index < MATRICES.len() {
        let matrix = &MATRICES[index];
        table[index] = (matrix.role, matrix.nodes, matrix.relations, matrix.retire);
        index += 1;
    }

    table
};

pub(super) fn matrix_lists(
    role: &str,
    pick: fn(&Matrix) -> &'static [&'static str],
    name: &str,
) -> bool {
    matrix_of(role).is_some_and(|matrix| pick(matrix).contains(&name))
}

pub(super) fn node_allowed(role: &str, type_name: &str, data: &Value) -> bool {
    let listed = matrix_lists(role, |matrix| matrix.nodes, type_name);
    let content_ok = match (role, type_name) {
        (ANALYST, "premise") => is_assumed_and_late_when_business(data),
        (ANALYST, "gap") => data.get("kind").is_some(),
        // O `kind: technical` fica com a guarda da confirmação, que responde `confirmation-invalid`.
        (CRITIC, "premise") => confirmed_by_critic(data),
        (SOLO, "premise" | "gap") => data.get("kind").is_some(),
        _ => true,
    };

    listed && content_ok
}

fn is_assumed_and_late_when_business(data: &Value) -> bool {
    let late = data.get("origin").and_then(Value::as_str) == Some("late");
    let business = data.get("kind").and_then(Value::as_str) == Some("business");

    data.get("status").and_then(Value::as_str) == Some("assumed") && (late || !business)
}

pub(super) fn creation_allowed(role: &str, type_name: &str, data: &Value) -> bool {
    if type_name != "divergence" {
        return true;
    }
    match resolution_of(data) {
        Some("open") => true,
        Some("no-amendment-needed") => role == SOLO && is_notice_answer(type_name, data),
        _ => false,
    }
}

fn is_notice_answer(type_name: &str, data: &Value) -> bool {
    type_name == "divergence"
        && data
            .get("source_ref")
            .and_then(Value::as_str)
            .is_some_and(|raw| raw.starts_with("divergences.") && SemanticId::parse(raw).is_ok())
}

fn confirmed_by_critic(data: &Value) -> bool {
    is_confirmed_premise(data) && confirmer(data) == Some(CRITIC_CONFIRMATION)
}

pub(super) fn premise_confirmer(type_name: &str, data: &Value) -> Option<String> {
    if type_name != "premise" || !is_confirmed_premise(data) {
        return None;
    }

    confirmer(data).map(str::to_owned)
}

fn confirmed_by_solo(data: &Value) -> bool {
    is_confirmed_premise(data) && confirmer(data) == Some(SOLO_CONFIRMATION)
}

fn confirmed_by_person(data: &Value) -> bool {
    is_confirmed_premise(data) && confirmer(data).is_some_and(is_person_confirmer)
}

pub(super) struct Revision<'a> {
    pub(super) role: &'a str,
    pub(super) type_name: &'a str,
    pub(super) current_author: &'a str,
    pub(super) current: &'a Value,
    pub(super) revised: &'a Value,
}

pub(super) fn revision_allowed(revision: &Revision<'_>) -> bool {
    if solo_revises_notice_answer(revision) {
        return true;
    }
    if changes_kind_or_origin(revision)
        || leaves_open_outside_verifier_close(revision)
        || is_settled(revision)
    {
        return false;
    }
    // Editing and confirming in one revision would hide the edit, even from its own author.
    if revision.role == SOLO
        && revision.type_name == "premise"
        && revision.current.get("kind").and_then(Value::as_str) == Some("technical")
        && confirmed_by_solo(revision.revised)
    {
        return solo_confirms_premise(revision);
    }

    revision.current_author == revision.role
        || verifier_closes_divergence(revision)
        || critic_confirms_premise(revision)
        || solo_confirms_premise(revision)
}

fn changes_kind_or_origin(revision: &Revision<'_>) -> bool {
    let kind_changed = revision.current.get("kind") != revision.revised.get("kind");
    let origin_changed = revision.type_name == "premise"
        && revision.current.get("origin") != revision.revised.get("origin");

    matches!(revision.type_name, "premise" | "gap") && (kind_changed || origin_changed)
}

fn is_settled(revision: &Revision<'_>) -> bool {
    match revision.type_name {
        "premise" => is_confirmed_premise(revision.current),
        "divergence" => resolution_of(revision.current) != Some("open"),
        _ => false,
    }
}

fn resolution_of(data: &Value) -> Option<&str> {
    data.get("resolution").and_then(Value::as_str)
}

fn solo_revises_notice_answer(revision: &Revision<'_>) -> bool {
    let transition_ok = matches!(
        (
            resolution_of(revision.current),
            resolution_of(revision.revised)
        ),
        (Some("open"), Some("no-amendment-needed"))
            | (
                Some("no-amendment-needed"),
                Some("open" | "no-amendment-needed")
            )
    );

    revision.role == SOLO
        && revision.current_author == SOLO
        && is_notice_answer(revision.type_name, revision.current)
        && transition_ok
        && revision.current.get("work_item") == revision.revised.get("work_item")
        && revision.current.get("source_ref") == revision.revised.get("source_ref")
}

fn leaves_open_outside_verifier_close(revision: &Revision<'_>) -> bool {
    revision.type_name == "divergence"
        && resolution_of(revision.revised) != Some("open")
        && !verifier_closes_divergence(revision)
}

fn verifier_closes_divergence(revision: &Revision<'_>) -> bool {
    let (Some(current), Some(revised)) =
        (revision.current.as_object(), revision.revised.as_object())
    else {
        return false;
    };

    revision.role == VERIFIER
        && revision.type_name == "divergence"
        && resolution_of(revision.revised) == Some("code-fixed")
        && evidence_of(revised).starts_with(evidence_of(current))
        && evidence_of(revised).len() > evidence_of(current).len()
        && fields_except(current, &["resolution", "evidence"])
            == fields_except(revised, &["resolution", "evidence"])
}

fn critic_confirms_premise(revision: &Revision<'_>) -> bool {
    let (Some(current), Some(revised)) =
        (revision.current.as_object(), revision.revised.as_object())
    else {
        return false;
    };
    let confirmation_fields = ["status", "confirmed_by"];

    revision.role == CRITIC
        && revision.type_name == "premise"
        && current.get("kind").and_then(Value::as_str) == Some("technical")
        && confirmed_by_critic(revision.revised)
        && fields_except(current, &confirmation_fields)
            == fields_except(revised, &confirmation_fields)
}

fn solo_confirms_premise(revision: &Revision<'_>) -> bool {
    let (Some(current), Some(revised)) =
        (revision.current.as_object(), revision.revised.as_object())
    else {
        return false;
    };
    let confirmation_fields = ["status", "confirmed_by"];
    let kind = current.get("kind").and_then(Value::as_str);
    let confirmation_ok = match kind {
        Some("technical") => {
            confirmed_by_solo(revision.revised) || confirmed_by_person(revision.revised)
        }
        Some("business") => confirmed_by_person(revision.revised),
        _ => false,
    };

    revision.role == SOLO
        && revision.type_name == "premise"
        && current.get("status").and_then(Value::as_str) == Some("assumed")
        && confirmation_ok
        && fields_except(current, &confirmation_fields)
            == fields_except(revised, &confirmation_fields)
}

fn evidence_of(data: &Map<String, Value>) -> &[Value] {
    data.get("evidence")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Os campos que o papel não pode mexer: tudo menos os de `ignored`.
fn fields_except<'a>(
    data: &'a Map<String, Value>,
    ignored: &[&str],
) -> HashMap<&'a String, &'a Value> {
    data.iter()
        .filter(|(key, _)| !ignored.contains(&key.as_str()))
        .collect()
}

pub(super) fn contradicts_retirement_allowed(agent: &str, relation_author: Option<&str>) -> bool {
    match agent {
        CLAUDE => false,
        VERIFIER | USER => relation_author != Some(agent),
        _ => true,
    }
}

#[cfg(test)]
mod tests;
