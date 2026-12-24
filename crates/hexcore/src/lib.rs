#![cfg_attr(not(test), deny(clippy::non_ascii_literal))]

mod catalog;
mod engine;
mod error;
mod facade;
mod ids;
mod store;
#[cfg(test)]
mod test_support;

pub use crate::catalog::{
    Catalog, NodeHistory, RelationHistory, RelationTypeDef, TypeDef, read_histories,
};
#[doc(hidden)]
pub use crate::catalog::{CompiledSchema, compile_schema};
pub use crate::engine::CHECKED_FIELDS;
pub use crate::engine::limits::Limits;
pub use crate::engine::model::{
    AppendItem, AppendOutcome, AppendRequest, AppendedRecord, Author, BreakReason, ChainBreak,
    ChainHead, ChainReport, DEFINITION_TYPE, FieldName, ItemBody, Lineage, ListFilter, Origin,
    PageRequest, PendingMove, Policy, RelationQuery, Scalar, Version,
};
pub use crate::engine::ports::{
    Clock, DataViolation, IdGenerator, NativeNode, NativeNodes, StoreTimings,
};
pub use crate::engine::scan::ScannedRecord;
pub use crate::engine::snapshot::Snapshot;
pub use crate::error::{Detail, ErrorCode, HexcoreError, pointer_segment};
pub use crate::facade::{
    Config, Deps, EndpointStatus, Hexcore, NodeView, Page, RelationView, RevisionView, TenantInfo,
    VerifyPolicy,
};
pub use crate::ids::{
    ExternalId, Hash, IdempotencyKey, Name, RecordId, RelationTypeName, SemanticId, SessionLabel,
    TenantId, TypeName,
};

pub mod chain {
    pub use crate::engine::chain::{
        anchor, anchor_doc, canonical, fingerprint, hash_record, sha256hex,
    };
}
