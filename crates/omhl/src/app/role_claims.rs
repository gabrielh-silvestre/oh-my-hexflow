//! O papel perdido no caminho: o hook anota o comando e a gravação que chega sem papel confere a anotação.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::error::AppError;
use crate::error::{OmhlError, RuleCode};
use crate::ports::claims::{self, Claim};
use crate::project::Env;
use crate::project::paths::data_root;

const CLAIM_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const SEPARATORS: [char; 4] = [';', '&', '|', '\n'];

fn claims_root(env: &Env<'_>) -> Option<PathBuf> {
    data_root(env).map(|root| root.join("omhl").join("role-claims"))
}

/// Chamado pelo hook com o evento de um comando que ele reescreveu; só o que pode gravar é anotado.
pub fn record_role_claim(env: &Env<'_>, input: &Value) {
    let (Some(command), Some(session)) = (
        input["tool_input"]["command"].as_str(),
        input["session_id"].as_str(),
    ) else {
        return;
    };
    if !command.contains("append") {
        return;
    }
    if let Some(root) = claims_root(env) {
        claims::record(&root, session.as_bytes(), command, CLAIM_TTL);
    }
}

pub fn refuse_lost_role(env: &Env<'_>, request: &[u8]) -> Result<(), AppError> {
    if env.claude_code && env.role.is_none() && !matching_claims(env, request).is_empty() {
        return Err(OmhlError::rule(RuleCode::RoleLost, "").into());
    }

    Ok(())
}

/// Depois de gravar com papel, a anotação deste pedido não serve mais.
pub fn forget_role_claims(env: &Env<'_>, request: &[u8]) {
    if env.role.is_some() {
        matching_claims(env, request)
            .iter()
            .for_each(claims::forget);
    }
}

fn matching_claims(env: &Env<'_>, request: &[u8]) -> Vec<Claim> {
    let (Some(root), Some(session)) = (claims_root(env), env.session.as_deref()) else {
        return Vec::new();
    };
    let mut found = claims::live(&root, session.as_encoded_bytes(), CLAIM_TTL);
    if found.is_empty() {
        return found;
    }
    let request = String::from_utf8_lossy(request);
    let request = request.trim();
    let lines: Vec<String> = claims::ancestor_command_lines(env.parent_pid, env.claude.pid)
        .iter()
        .map(|line| unquoted(line))
        .collect();
    found.retain(|claim| {
        (!request.is_empty() && claim.command.contains(request))
            || runs_in(&unquoted(&claim.command), &lines)
    });

    found
}

/// Cada pedaço do comando está na mesma linha de um processo pai: a reescrita que só acrescenta palavras não engana.
fn runs_in(command: &str, lines: &[String]) -> bool {
    let pieces: Vec<&str> = command
        .split(SEPARATORS)
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
        .collect();

    !pieces.is_empty()
        && lines
            .iter()
            .any(|line| pieces.iter().all(|piece| line.contains(piece)))
}

/// O shell pai traz o comando dentro de aspas e escapes próprios.
fn unquoted(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\'' | '"' | '\\'))
        .collect()
}
