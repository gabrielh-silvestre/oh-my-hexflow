use hexlog::confirmation::{forbid_confirmation, has_literal_exchange, require_confirmation};
use hexlog::premise::validate_premise;
use serde_json::Value;

use crate::error::{OmhlError, RuleCode};
use crate::graphs::HEXLOG_TERMS;
use crate::workflow::gap::{CRITIC_CONFIRMATION, SOLO_CONFIRMATION, is_person_confirmer};
use crate::workflow::spec::is_amendment_id;

use super::append::NodeItem;
use super::role::{CRITIC, SOLO};

const AMENDMENT: &str = "body/data/amendment";

/// O `pattern` é proibido no catálogo, então a forma é imposta aqui.
/// Só o `omhl:critic`, numa premissa técnica, confirma por `critic` em vez de por pessoa.
pub(super) fn check_confirmation(node: &NodeItem<'_>, author: &str) -> Result<(), OmhlError> {
    match node.type_name {
        "premise" => validate_premise(
            node.data,
            HEXLOG_TERMS.context_field,
            author_confirmation(author),
        )
        .map_err(|refusal| node.refused(&refusal)),
        "guideline" | "interview-answer" | "answer-release" => {
            require_confirmation(node.data, None).map_err(|refusal| node.refused(&refusal))
        }
        "divergence" => check_divergence(node),
        _ => Ok(()),
    }
}

fn author_confirmation(author: &str) -> Option<&'static str> {
    match author {
        CRITIC => Some(CRITIC_CONFIRMATION),
        SOLO => Some(SOLO_CONFIRMATION),
        _ => None,
    }
}

fn check_divergence(node: &NodeItem<'_>) -> Result<(), OmhlError> {
    if node.field("resolution") != Some("spec-stale") {
        forbid_confirmation(node.data).map_err(|refusal| node.refused(&refusal))?;
        return if node.has_field("amendment") {
            Err(node.error(RuleCode::ConfirmationInvalid, AMENDMENT))
        } else {
            Ok(())
        };
    }
    require_confirmation(node.data, None).map_err(|refusal| node.refused(&refusal))?;
    if !node.has_field("amendment") {
        return Err(node.error(RuleCode::ConfirmationRequired, AMENDMENT));
    }
    if node.field("amendment").is_some_and(is_amendment_id) {
        Ok(())
    } else {
        Err(node.error(RuleCode::ConfirmationInvalid, AMENDMENT))
    }
}

pub(super) fn check_person_confirmation(
    node: &NodeItem<'_>,
    confirmation: &Value,
    by_pointer: &str,
) -> Result<(), OmhlError> {
    let by = confirmation.get("by").and_then(Value::as_str);
    if by.is_some_and(is_person_confirmer) && has_literal_exchange(confirmation) {
        Ok(())
    } else {
        Err(node.error(RuleCode::ConfirmationInvalid, by_pointer))
    }
}
