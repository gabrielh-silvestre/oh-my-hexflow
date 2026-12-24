//! The rule of each type, as the chain of a tenant holds it.

use std::collections::HashMap;

use serde::Deserialize;

use super::{DecideCtx, Subject, Validated, build_record, next_link};
use crate::engine::chain::sha256hex;
use crate::engine::model::{
    AppendItem, AppendRequest, ChainHead, DEFINITION_TYPE, DefinitionData, ItemBody, LineageRef,
    invalid_body, read_body,
};
use crate::engine::ports::{
    DeclaredDefinition, Definitions, LatestRow, LineageKind, NewRecord, WriteReads,
};
use crate::error::{ErrorCode, HexcoreError};
use crate::ids::{Hash, Name, RecordId, SemanticId, TenantId, TypeName};

/// The definition record type has no version, so its records state a fixed fingerprint.
fn definition_record_hash() -> Hash {
    sha256hex(DEFINITION_TYPE)
}

struct Stored {
    record_id: RecordId,
    data: DefinitionData,
    def_hash: Hash,
}

/// Stored definitions by lineage id, and the types this program must not write.
pub(super) struct Rules {
    stored: HashMap<String, Vec<Stored>>,
    unusable: HashMap<String, &'static str>,
}

impl Rules {
    pub(super) fn read(
        defs: &dyn Definitions,
        tenant: &TenantId,
        reads: &mut dyn WriteReads,
    ) -> Result<Rules, HexcoreError> {
        let mut stored: HashMap<String, Vec<Stored>> = HashMap::new();
        for row in reads.definition_records(tenant)? {
            let body = read_body(&row.body)?;
            let Some(data) = &body.data else { continue };
            let data = DefinitionData::deserialize(data.as_ref()).map_err(|_| invalid_body())?;
            let def_hash = Hash::parse(&data.def_hash).map_err(|_| invalid_body())?;
            stored
                .entry(row.columns.lineage_key)
                .or_default()
                .push(Stored {
                    record_id: row.id,
                    data,
                    def_hash,
                });
        }
        let unusable = unusable_types(defs, &stored);
        Ok(Rules { stored, unusable })
    }

    /// A retirement is always accepted: it is the way out when the rule cannot be used.
    pub(super) fn refuse_unusable(&self, req: &AppendRequest) -> Result<(), HexcoreError> {
        for (index, item) in req.items.iter().enumerate() {
            let (kind, type_name) = match &item.body {
                ItemBody::Node { type_name, .. } => (LineageKind::Node, type_name.as_str()),
                ItemBody::Relation { relation_type, .. } => {
                    (LineageKind::Relation, relation_type.as_str())
                }
                ItemBody::Retirement { .. } => continue,
            };
            let Some(&code) = self.unusable.get(&kind.definition_id(type_name)) else {
                continue;
            };
            let reason = if code == UNREADABLE {
                "cannot be read by this program"
            } else {
                "differs from the one of this program for the same version"
            };
            return Err(HexcoreError::refused(
                ErrorCode::InvalidSchema,
                code,
                &format!("the stored definition of type {type_name} {reason}; update the program"),
            )
            .at_item(index, "body/type"));
        }
        Ok(())
    }

    /// Versions this write stores, in order: the ones after the latest stored version of each type.
    pub(super) fn missing<'d>(
        &self,
        defs: &'d dyn Definitions,
        tenant: &TenantId,
        reads: &mut dyn WriteReads,
    ) -> Result<Vec<&'d DeclaredDefinition>, HexcoreError> {
        let mut missing: Vec<&DeclaredDefinition> = Vec::new();
        let mut held: Option<String> = None;
        for declared in defs.declared() {
            let id = declared.kind.definition_id(&declared.name);
            if self.unusable.contains_key(&id) || held.as_ref() == Some(&id) {
                continue;
            }
            let pending = missing
                .last()
                .filter(|found| found.kind == declared.kind && found.name == declared.name)
                .map(|found| found.version);
            let before = pending.or_else(|| {
                let latest = self.stored.get(&id)?.last()?;
                Some(latest.data.version)
            });
            if before.is_some_and(|version| declared.version <= version) {
                continue;
            }
            let breaks = before.is_some_and(|version| declared.version.major > version.major);
            // Uma versão maior com records vigentes só entra junto com a troca deles.
            if breaks && reads.has_live_records(tenant, declared.kind, &declared.name)? {
                held = Some(id);
                continue;
            }
            missing.push(declared);
        }
        Ok(missing)
    }

    /// The rule in force once `missing` is stored, if the tenant has one for the type.
    pub(super) fn in_force<'a>(
        &'a self,
        lineage: LineageRef<'_>,
        type_name: &str,
        missing: &[&'a DeclaredDefinition],
    ) -> Option<&'a Hash> {
        let kind = match lineage {
            LineageRef::Node(_) => LineageKind::Node,
            LineageRef::Relation { .. } => LineageKind::Relation,
        };
        missing
            .iter()
            .rev()
            .find(|found| found.kind == kind && found.name == type_name)
            .map(|found| &found.def_hash)
            .or_else(|| {
                let latest = self.stored.get(&kind.definition_id(type_name))?.last()?;
                Some(&latest.def_hash)
            })
    }
}

const UNREADABLE: &str = "version-unreadable";

fn unusable_types(
    defs: &dyn Definitions,
    stored: &HashMap<String, Vec<Stored>>,
) -> HashMap<String, &'static str> {
    let mut unusable = HashMap::new();
    for declared in defs.declared() {
        let id = declared.kind.definition_id(&declared.name);
        let Some(versions) = stored.get(&id) else {
            continue;
        };
        let readable = versions
            .iter()
            .all(|found| defs.is_readable(declared.kind, &found.data.definition));
        if !readable {
            unusable.insert(id, UNREADABLE);
            continue;
        }
        let differs = versions.iter().any(|found| {
            found.data.version == declared.version
                && (found.def_hash != declared.def_hash || found.data.policy != declared.policy)
        });
        if differs {
            unusable.entry(id).or_insert("version-content-differs");
        }
    }
    unusable
}

/// The definition records that go in the chain before the items of the caller.
pub(super) fn definition_records(
    ctx: &DecideCtx<'_>,
    req: &AppendRequest,
    head: &ChainHead,
    rules: &Rules,
    missing: &[&DeclaredDefinition],
) -> Result<Vec<NewRecord>, HexcoreError> {
    let def_hash = definition_record_hash();
    let type_name = TypeName::parse(DEFINITION_TYPE)?;
    let mut records: Vec<NewRecord> = Vec::with_capacity(missing.len());
    let mut written: HashMap<String, RecordId> = HashMap::new();
    for declared in missing {
        let id = declared.kind.definition_id(&declared.name);
        let previous = written.get(&id).cloned().or_else(|| {
            let latest = rules.stored.get(&id)?.last()?;
            Some(latest.record_id.clone())
        });
        let data = serde_json::to_value(DefinitionData {
            name: declared.name.clone(),
            kind: declared.kind.as_str().to_owned(),
            version: declared.version,
            policy: declared.policy,
            definition: declared.definition.clone(),
            def_hash: declared.def_hash.as_str().to_owned(),
        })
        .map_err(|_| HexcoreError::internal("definition cannot be serialized"))?;
        let lineage_id = SemanticId::parse(&id)?;
        let item = AppendItem {
            body: ItemBody::Node {
                id: lineage_id.clone(),
                type_name: type_name.clone(),
                data: data.clone(),
            },
            base: previous.clone(),
            snapshot: None,
            external_id: None,
        };
        let subject = Subject {
            lineage: LineageRef::Node(&lineage_id),
            type_name: Name::parse(DEFINITION_TYPE)?,
            def_hash: &def_hash,
            data: Some(&data),
            retirement: false,
        };
        let validated = Validated {
            latest: previous.map(|record_id| LatestRow {
                record_id,
                retired: false,
                type_name: subject.type_name.clone(),
                def_hash: def_hash.clone(),
            }),
            ends: None,
        };
        let link = next_link(head, &records);
        let record = build_record(ctx, req, (&item, subject), &validated, link, None)?;
        written.insert(id, record.id.clone());
        records.push(record);
    }
    Ok(records)
}
