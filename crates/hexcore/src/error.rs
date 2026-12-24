use thiserror::Error;

use crate::ids::RecordId;

/// The list comes from the declaration itself, so a new variant cannot be left out of it.
macro_rules! listed_enum {
    ($(#[$meta:meta])* pub enum $name:ident { $($variant:ident,)+ }) => {
        $(#[$meta])*
        pub enum $name {
            $($variant,)+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant,)+];
        }
    };
}

listed_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ErrorCode {
        InvalidInput,
        InvalidRecord,
        InvalidSchema,
        TypeNotFound,
        RelationTypeNotFound,
        TenantNotFound,
        ReservedId,
        ForkRejected,
        CycleRejected,
        IdempotencyConflict,
        ChainBroken,
        Busy,
        StoreError,
        Internal,
    }
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::InvalidInput => "INVALID_INPUT",
            ErrorCode::InvalidRecord => "INVALID_RECORD",
            ErrorCode::InvalidSchema => "INVALID_SCHEMA",
            ErrorCode::TypeNotFound => "TYPE_NOT_FOUND",
            ErrorCode::RelationTypeNotFound => "RELATION_TYPE_NOT_FOUND",
            ErrorCode::TenantNotFound => "TENANT_NOT_FOUND",
            ErrorCode::ReservedId => "RESERVED_ID",
            ErrorCode::ForkRejected => "FORK_REJECTED",
            ErrorCode::CycleRejected => "CYCLE_REJECTED",
            ErrorCode::IdempotencyConflict => "IDEMPOTENCY_CONFLICT",
            ErrorCode::ChainBroken => "CHAIN_BROKEN",
            ErrorCode::Busy => "BUSY",
            ErrorCode::StoreError => "STORE_ERROR",
            ErrorCode::Internal => "INTERNAL",
        }
    }
}

pub(crate) const TOO_MANY_ERRORS: &str = "too-many-errors";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    pub path: String,
    pub code: String,
    pub message: String,
    pub current: Option<RecordId>,
    pub retired: Option<bool>,
}

impl Detail {
    /// Detalhe sem `current` nem `retired`, que só a recusa de fork preenche.
    pub(crate) fn new(path: String, code: &str, message: &str) -> Detail {
        Detail {
            path,
            code: code.to_owned(),
            message: message.to_owned(),
            current: None,
            retired: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{}: {}", .code.as_str(), .message)]
pub struct HexcoreError {
    pub code: ErrorCode,
    pub message: String,
    pub details: Vec<Detail>,
}

impl HexcoreError {
    /// `message` descreve a regra, nunca o valor.
    pub(crate) fn refused(code: ErrorCode, detail_code: &str, message: &str) -> HexcoreError {
        HexcoreError {
            code,
            message: message.to_owned(),
            details: vec![Detail::new(String::new(), detail_code, message)],
        }
    }

    pub(crate) fn internal(message: &str) -> HexcoreError {
        HexcoreError {
            code: ErrorCode::Internal,
            message: message.to_owned(),
            details: Vec::new(),
        }
    }

    /// Tenant desconhecido, sem ecoar o nome.
    pub(crate) fn tenant_not_found() -> HexcoreError {
        HexcoreError::refused(
            ErrorCode::TenantNotFound,
            "tenant-not-found",
            "unknown tenant",
        )
        .at("/tenant")
    }

    pub fn at(mut self, prefix: &str) -> HexcoreError {
        for detail in &mut self.details {
            detail.path.insert_str(0, prefix);
        }
        self
    }

    pub(crate) fn at_item(self, index: usize, field: &str) -> HexcoreError {
        self.at(&format!("/items/{index}/{field}"))
    }
}

/// Escapa um segmento de JSON Pointer (RFC 6901).
pub fn pointer_segment(segment: &str) -> String {
    let mut escaped = String::with_capacity(segment.len());
    push_pointer_segment(&mut escaped, segment);
    escaped
}

pub(crate) fn push_pointer_segment(out: &mut String, segment: &str) {
    for c in segment.chars() {
        match c {
            '~' => out.push_str("~0"),
            '/' => out.push_str("~1"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests;
