use serde_json::Value;

use crate::gap::{confirmer, is_person_confirmer};
use crate::refusal::{Reason, Refusal};

const CONFIRMED_BY: &str = "body/data/confirmed_by";
const CONFIRMED_BY_AUTHOR: &str = "body/data/confirmed_by/by";

pub fn require_confirmation(data: &Value, role_confirmation: Option<&str>) -> Result<(), Refusal> {
    let Some(confirmation) = data.get("confirmed_by") else {
        return Err(Refusal::new(Reason::ConfirmationRequired, CONFIRMED_BY));
    };
    let by_person = confirmer(data).is_some_and(is_person_confirmer);
    let by_role = role_confirmation.is_some_and(|expected| {
        confirmer(data) == Some(expected) && has_literal_exchange(confirmation)
    });

    if by_person || by_role {
        Ok(())
    } else {
        Err(Refusal::new(
            Reason::ConfirmationInvalid,
            CONFIRMED_BY_AUTHOR,
        ))
    }
}

pub fn forbid_confirmation(data: &Value) -> Result<(), Refusal> {
    if data.get("confirmed_by").is_some() {
        Err(Refusal::new(Reason::ConfirmationInvalid, CONFIRMED_BY))
    } else {
        Ok(())
    }
}

pub fn has_literal_exchange(confirmation: &Value) -> bool {
    missing_exchange_part(confirmation).is_none()
}

pub(crate) fn missing_exchange_part(confirmation: &Value) -> Option<&'static str> {
    ["question", "answer"].into_iter().find(|key| {
        !confirmation
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
    })
}
