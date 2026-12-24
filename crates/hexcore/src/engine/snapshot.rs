use serde::Serialize;

use crate::error::{ErrorCode, HexcoreError};
use crate::ids::is_lower_hex;

const KIND_MAX: usize = 63;
const ID_MAX: usize = 256;
/// Um tipo feito só de tantos dígitos hex é um UUID ou um hash, que não diz o que identifica.
const OPAQUE_HEX_MIN: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    kind: String,
    id: String,
}

impl Snapshot {
    /// O motor confere só o formato , nunca a existência.
    pub fn new(kind: &str, id: &str) -> Result<Snapshot, HexcoreError> {
        if is_kind(kind) && is_id(id) {
            return Ok(Snapshot {
                kind: kind.to_owned(),
                id: id.to_owned(),
            });
        }
        Err(HexcoreError::refused(
            ErrorCode::InvalidRecord,
            "snapshot-format",
            "invalid snapshot",
        ))
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

fn is_kind(text: &str) -> bool {
    text.len() <= KIND_MAX
        && text.starts_with(|first: char| first.is_ascii_lowercase())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !is_opaque(text)
}

fn is_opaque(text: &str) -> bool {
    let digits = text.replace('-', "");
    digits.len() >= OPAQUE_HEX_MIN && is_lower_hex(&digits)
}

fn is_id(text: &str) -> bool {
    (1..=ID_MAX).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}
