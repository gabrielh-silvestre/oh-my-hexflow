use serde_json::Value;
use std::time::Duration;
use uuid::Uuid;

pub(crate) use crate::engine::model::LineageKind;
use crate::engine::model::{
    AppendOutcome, ChainHead, LineageRef, ListFilter, Origin, PageRequest, Policy, RelationQuery,
    Version,
};
use crate::engine::snapshot::Snapshot;
use crate::error::HexcoreError;
use crate::ids::{
    ExternalId, Hash, IdempotencyKey, Name, RecordId, RelationTypeName, SemanticId, TenantId,
    TypeName,
};

// Portas públicas: aparecem em `Deps` e o `omhl` as implementa.

pub trait Clock: Send + Sync {
    /// UTC com milissegundos, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    fn now(&self) -> String;
}

pub trait IdGenerator: Send + Sync {
    fn next(&self) -> Uuid;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeNode {
    pub type_name: TypeName,
}

pub trait NativeNodes: Send + Sync {
    fn lookup(&self, id: &SemanticId) -> Option<NativeNode>;
    fn native_relations(&self, relation_type: &RelationTypeName) -> Vec<(SemanticId, SemanticId)>;
    fn catalog_version(&self) -> &str;
}

// Portas internas

#[derive(Clone)]
pub(crate) struct NodeTypeInfo {
    pub(crate) requires_snapshot: bool,
    pub(crate) def_hash: Hash,
}

#[derive(Clone)]
pub(crate) struct RelationTypeInfo {
    pub(crate) from: Option<Vec<TypeName>>,
    pub(crate) to: Option<Vec<TypeName>>,
    pub(crate) acyclic: bool,
    pub(crate) def_hash: Hash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataViolation {
    pub pointer: String,
    pub code: String,
}

pub(crate) trait Definitions: Send + Sync {
    fn node_type(&self, name: &TypeName) -> Option<&NodeTypeInfo>;
    fn relation_type(&self, name: &RelationTypeName) -> Option<&RelationTypeInfo>;
    fn validate_data(&self, name: &TypeName, data: &Value) -> Result<(), Vec<DataViolation>>;
    /// Every version the program carries: node types first, then by name, oldest version first.
    fn declared(&self) -> &[DeclaredDefinition];
    /// Whether this program understands a stored definition document.
    fn is_readable(&self, kind: LineageKind, definition: &Value) -> bool;
    /// These definitions with the given rules in place of the program's, and the lineage ids of the
    /// rules that could not be compiled, which keep the program's.
    fn replacing(&self, rules: &[StoredRule<'_>]) -> (Box<dyn Definitions>, Vec<String>);
}

/// A rule the database holds for a type the program knows.
pub(crate) struct StoredRule<'a> {
    pub(crate) kind: LineageKind,
    pub(crate) name: &'a str,
    pub(crate) definition: &'a Value,
    pub(crate) def_hash: &'a Hash,
}

#[derive(Clone)]
pub(crate) struct DeclaredDefinition {
    pub(crate) kind: LineageKind,
    pub(crate) name: String,
    pub(crate) version: Version,
    pub(crate) policy: Policy,
    pub(crate) definition: Value,
    pub(crate) def_hash: Hash,
}

/// Accumulated time of a store: waiting for the write lock and saving to disk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoreTimings {
    pub lock_wait: Duration,
    pub commit: Duration,
}

pub(crate) struct TenantRow {
    pub(crate) anchor: Hash,
    pub(crate) created_at: String,
}

/// `type_name` guarda o tipo do node ou o relation type, por isso `Name`.
pub(crate) struct LatestRow {
    pub(crate) record_id: RecordId,
    pub(crate) retired: bool,
    pub(crate) type_name: Name,
    pub(crate) def_hash: Hash,
}

pub(crate) struct BatchRow {
    pub(crate) key: IdempotencyKey,
    pub(crate) fingerprint: Hash,
    pub(crate) first_seq: u64,
    pub(crate) item_count: u32,
}

pub(crate) struct RecordColumns {
    pub(crate) at: String,
    pub(crate) type_name: Name,
    pub(crate) lineage_kind: LineageKind,
    pub(crate) lineage_key: String,
    pub(crate) retired: bool,
    pub(crate) revises: Option<RecordId>,
    pub(crate) relation_type: Option<RelationTypeName>,
    pub(crate) from_id: Option<SemanticId>,
    pub(crate) to_id: Option<SemanticId>,
    pub(crate) from_origin: Option<Origin>,
    pub(crate) to_origin: Option<Origin>,
    pub(crate) snapshot: Option<Snapshot>,
    pub(crate) external_id: Option<ExternalId>,
    pub(crate) def_hash: Hash,
}

pub(crate) struct RecordRow {
    pub(crate) seq: u64,
    pub(crate) id: RecordId,
    pub(crate) prev_hash: Hash,
    pub(crate) hash: Hash,
    pub(crate) body: String,
    pub(crate) columns: RecordColumns,
}

pub(crate) struct NewRecord {
    pub(crate) seq: u64,
    pub(crate) id: RecordId,
    pub(crate) prev_hash: Hash,
    pub(crate) hash: Hash,
    pub(crate) body: String,
    pub(crate) columns: RecordColumns,
}

pub(crate) struct AppendPlan {
    pub(crate) records: Vec<NewRecord>,
    pub(crate) batch: Option<BatchRow>,
    pub(crate) outcome: AppendOutcome,
}

/// Portas síncronas: o `block_on` fica dentro de `store/sqlite`.
pub(crate) trait WriteReads {
    fn tenant(&mut self, tenant: &TenantId) -> Result<Option<TenantRow>, HexcoreError>;
    fn chain_head(&mut self, tenant: &TenantId) -> Result<ChainHead, HexcoreError>;
    fn latest_record(
        &mut self,
        tenant: &TenantId,
        lineage: LineageRef<'_>,
    ) -> Result<Option<LatestRow>, HexcoreError>;
    fn record_by_id(
        &mut self,
        tenant: &TenantId,
        id: &RecordId,
    ) -> Result<Option<RecordRow>, HexcoreError>;
    fn batch_by_key(
        &mut self,
        tenant: &TenantId,
        key: &IdempotencyKey,
    ) -> Result<Option<BatchRow>, HexcoreError>;
    fn batch_records(
        &mut self,
        tenant: &TenantId,
        first_seq: u64,
        count: u32,
    ) -> Result<Vec<RecordRow>, HexcoreError>;
    fn live_relation_pairs(
        &mut self,
        tenant: &TenantId,
        relation_type: &RelationTypeName,
    ) -> Result<Vec<(SemanticId, SemanticId)>, HexcoreError>;
    /// Every definition record of the tenant, in `seq` order.
    fn definition_records(&mut self, tenant: &TenantId) -> Result<Vec<RecordRow>, HexcoreError>;
    /// Lineage keys of the records of the type in force, in order.
    fn live_lineages(
        &mut self,
        tenant: &TenantId,
        kind: LineageKind,
        type_name: &str,
    ) -> Result<Vec<String>, HexcoreError>;
}

pub(crate) trait QueryReads {
    fn current_nodes(
        &mut self,
        tenant: &TenantId,
        filter: &ListFilter,
        page: &PageRequest,
    ) -> Result<Vec<RecordRow>, HexcoreError>;
    fn revisions(
        &mut self,
        tenant: &TenantId,
        lineage: LineageRef<'_>,
    ) -> Result<Vec<RecordRow>, HexcoreError>;
    fn count_definition_records(&mut self, tenant: &TenantId) -> Result<u64, HexcoreError>;
    /// Latest definition record of the lineage before `seq` that states `def_hash`.
    fn definition_before(
        &mut self,
        tenant: &TenantId,
        definition_id: &str,
        def_hash: &Hash,
        seq: u64,
    ) -> Result<Option<RecordRow>, HexcoreError>;
    fn latest_relations(
        &mut self,
        tenant: &TenantId,
        query: &RelationQuery,
    ) -> Result<Vec<RecordRow>, HexcoreError>;
}

/// Linha do tenant como está no banco: `verify_chain` compara texto e nunca interpreta.
pub(crate) struct StoredTenant {
    pub(crate) anchor: String,
    pub(crate) anchor_doc: String,
    pub(crate) created_at: String,
}

/// Linha de `records` como está no banco, sem nenhum `parse`.
pub(crate) struct StoredRow {
    pub(crate) seq: i64,
    pub(crate) id: String,
    pub(crate) prev_hash: String,
    pub(crate) hash: String,
    pub(crate) body: String,
    pub(crate) at: String,
    pub(crate) type_name: String,
    pub(crate) lineage_kind: String,
    pub(crate) lineage_key: String,
    pub(crate) retired: i64,
    pub(crate) revises: Option<String>,
    pub(crate) relation_type: Option<String>,
    pub(crate) from_id: Option<String>,
    pub(crate) to_id: Option<String>,
    pub(crate) from_origin: Option<String>,
    pub(crate) to_origin: Option<String>,
    pub(crate) snapshot_kind: Option<String>,
    pub(crate) snapshot_id: Option<String>,
    pub(crate) external_id: Option<String>,
    pub(crate) def_hash: String,
}

pub(crate) struct StoredBatch {
    pub(crate) key: String,
    pub(crate) fingerprint: String,
    pub(crate) first_seq: i64,
    pub(crate) item_count: i64,
}

/// O que `verify_chain` lê: texto cru, para que um valor adulterado vire quebra e não `corrupt-row`.
pub(crate) trait VerifyReads {
    fn stored_tenant(&mut self, tenant: &TenantId) -> Result<Option<StoredTenant>, HexcoreError>;
    /// `seq > after_seq` (`None` lê tudo), em ordem de `seq`.
    fn stored_records(
        &mut self,
        tenant: &TenantId,
        after_seq: Option<i64>,
        limit: u32,
    ) -> Result<Vec<StoredRow>, HexcoreError>;
    /// Em ordem de `first_seq`.
    fn stored_batches(&mut self, tenant: &TenantId) -> Result<Vec<StoredBatch>, HexcoreError>;
}

pub(crate) trait StoreReader: WriteReads + QueryReads + VerifyReads {}
impl<T: WriteReads + QueryReads + VerifyReads + ?Sized> StoreReader for T {}

pub(crate) trait Store: Send {
    fn ensure_tenant(
        &mut self,
        tenant: &TenantId,
        anchor_doc: &str,
        anchor: &Hash,
        created_at: &str,
    ) -> Result<(TenantRow, bool), HexcoreError>;
    fn append_with(
        &mut self,
        tenant: &TenantId,
        decide: &mut dyn FnMut(&mut dyn WriteReads) -> Result<AppendPlan, HexcoreError>,
    ) -> Result<AppendPlan, HexcoreError>;
    fn read(
        &mut self,
        f: &mut dyn FnMut(&mut dyn StoreReader) -> Result<(), HexcoreError>,
    ) -> Result<(), HexcoreError>;
}
