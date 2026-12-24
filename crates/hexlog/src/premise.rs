use serde_json::Value;

use crate::confirmation::{forbid_confirmation, require_confirmation};
use crate::gap::confirmer;
use crate::refusal::{Reason, Refusal};

const BASIS: &str = "body/data/basis";
const ORIGIN: &str = "body/data/origin";

/// `author_confirmation` é a palavra com que o papel do autor confirma: ela só vale na premissa técnica.
pub fn validate_premise(
    data: &Value,
    context_field: &str,
    author_confirmation: Option<&str>,
) -> Result<(), Refusal> {
    if data.get("kind").is_some() && data.get(context_field).is_none() {
        return Err(Refusal::new(
            Reason::ContextMissing,
            format!("body/data/{context_field}"),
        ));
    }
    if data.get("origin").is_some() && !is_business(data) {
        return Err(Refusal::new(Reason::OriginInvalid, ORIGIN));
    }
    let confirmed = text(data, "status") == Some("confirmed");
    let role_confirmation =
        author_confirmation.filter(|_| confirmed && text(data, "kind") == Some("technical"));
    validate_basis(data, role_confirmation)?;
    // Rever se este bloqueio ainda é necessário: a instrução ao agente tem bastado para ele pedir a confirmação.
    if confirmed {
        require_confirmation(data, role_confirmation)
    } else {
        forbid_confirmation(data)
    }
}

pub fn validate_origin_unchanged(data: &Value, current: &Value) -> Result<(), Refusal> {
    if current.get("origin") == data.get("origin") {
        Ok(())
    } else {
        Err(Refusal::new(Reason::OriginImmutable, ORIGIN))
    }
}

/// Premissa de negócio que passa a existir sem a marca de tardia: não cabe depois de uma decisão do mesmo contexto.
pub fn lacks_late_mark(data: &Value, current: Option<&Value>) -> bool {
    is_business(data) && data.get("origin").is_none() && !current.is_some_and(is_business)
}

/// Confere só a forma: ninguém aqui lê o código nem a medição.
fn validate_basis(data: &Value, role_confirmation: Option<&str>) -> Result<(), Refusal> {
    if data.get("basis").is_none() {
        return Ok(());
    }
    match role_confirmation {
        Some(role) if confirmer(data) == Some(role) => Ok(()),
        _ => Err(Refusal::new(Reason::BasisNotAllowed, BASIS)),
    }
}

fn is_business(data: &Value) -> bool {
    text(data, "kind") == Some("business")
}

fn text<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    data.get(key).and_then(Value::as_str)
}
