//! The rule of each type, as the chain of a tenant holds it.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Deserialize;
use serde_json::Value;

use super::evolution::{erased_property, is_addition};
use super::{DecideCtx, Subject, Validated, build_record, next_link};
use crate::engine::chain::sha256hex;
use crate::engine::model::{
    AppendItem, AppendRequest, ChainHead, DEFINITION_TYPE, DefinitionData, ItemBody, Lineage,
    LineageRef, PendingMove, Policy, Version, invalid_body, read_body,
};
use crate::engine::ports::{
    DeclaredDefinition, Definitions, LatestRow, LineageKind, NewRecord, StoredRule, WriteReads,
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
pub(crate) struct Rules {
    stored: HashMap<String, Vec<Stored>>,
    unusable: HashMap<String, &'static str>,
}

/// What a write stores before its items, and the refusal of the first dishonest version.
pub(crate) struct Plan<'d> {
    pub(crate) missing: Vec<&'d DeclaredDefinition>,
    pub(crate) refusal: Option<HexcoreError>,
}

/// The oldest and the current declared version of each type the program knows.
fn declared_types(
    defs: &dyn Definitions,
) -> impl Iterator<Item = (&DeclaredDefinition, &DeclaredDefinition)> {
    defs.declared()
        .chunk_by(|a, b| a.kind == b.kind && a.name == b.name)
        .filter_map(|versions| Some((versions.first()?, versions.last()?)))
}

impl Rules {
    pub(crate) fn read(
        defs: &dyn Definitions,
        tenant: &TenantId,
        reads: &mut dyn WriteReads,
    ) -> Result<Rules, HexcoreError> {
        let mut stored: HashMap<String, Vec<Stored>> = HashMap::new();
        for row in reads.definition_records(tenant)? {
            let body = read_body(&row.body)?;
            let Some(data) = body.data else { continue };
            let data =
                DefinitionData::deserialize(data.into_owned()).map_err(|_| invalid_body())?;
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

    fn latest(&self, id: &str) -> Option<&Stored> {
        self.stored.get(id)?.last()
    }

    /// Decided on the envelope alone, so a definition this program cannot read still counts.
    pub(super) fn refuse_newer_program(
        &self,
        defs: &dyn Definitions,
        req: &AppendRequest,
        reads: &mut dyn WriteReads,
    ) -> Result<(), HexcoreError> {
        let newer: BTreeMap<&str, Version> = declared_types(defs)
            .filter(|(_, current)| current.kind == LineageKind::Node)
            .filter_map(|(_, current)| {
                let found = &self
                    .latest(&current.kind.definition_id(&current.name))?
                    .data;
                (found.policy == Policy::MovesTogether
                    && found.version.major > current.version.major)
                    .then_some((current.name.as_str(), found.version))
            })
            .collect();
        let Some((name, version)) = newer.first_key_value() else {
            return Ok(());
        };
        for (index, item) in req.items.iter().enumerate() {
            if let ItemBody::Retirement {
                lineage: Lineage::Node(id),
            } = &item.body
                && reads
                    .latest_record(&req.tenant, LineageRef::Node(id))?
                    .is_some_and(|latest| newer.contains_key(latest.type_name.as_str()))
            {
                continue;
            }
            return Err(HexcoreError::refused(
                ErrorCode::InvalidRecord,
                "newer-program-required",
                &format!(
                    "type {name} is stored in version {version}, newer than this program; only \
                     its records can be retired; update the program"
                ),
            )
            .at_item(index, "body"));
        }
        Ok(())
    }

    /// A stored definition that cannot be read leaves retirement as the way out; one that differs
    /// for the same number leaves none.
    pub(super) fn refuse_unusable(
        &self,
        req: &AppendRequest,
        reads: &mut dyn WriteReads,
    ) -> Result<(), HexcoreError> {
        if self.unusable.is_empty() {
            return Ok(());
        }
        for (index, item) in req.items.iter().enumerate() {
            let (kind, type_name, field) = match &item.body {
                ItemBody::Node { type_name, .. } => (
                    LineageKind::Node,
                    type_name.as_str().to_owned(),
                    "body/type",
                ),
                ItemBody::Relation { relation_type, .. } => (
                    LineageKind::Relation,
                    relation_type.as_str().to_owned(),
                    "body/type",
                ),
                ItemBody::Retirement {
                    lineage: Lineage::Relation { relation_type, .. },
                } => (
                    LineageKind::Relation,
                    relation_type.as_str().to_owned(),
                    "body/lineage",
                ),
                ItemBody::Retirement {
                    lineage: Lineage::Node(id),
                } => match reads.latest_record(&req.tenant, LineageRef::Node(id))? {
                    Some(latest) => (
                        LineageKind::Node,
                        latest.type_name.as_str().to_owned(),
                        "body/lineage",
                    ),
                    None => continue,
                },
            };
            let Some(&code) = self.unusable.get(&kind.definition_id(&type_name)) else {
                continue;
            };
            let reason = if code == UNREADABLE {
                if matches!(item.body, ItemBody::Retirement { .. }) {
                    continue;
                }
                "cannot be read by this program"
            } else {
                "differs from the one of this program for the same version"
            };
            return Err(HexcoreError::refused(
                ErrorCode::InvalidSchema,
                code,
                &format!("the stored definition of type {type_name} {reason}; update the program"),
            )
            .at_item(index, field));
        }
        Ok(())
    }

    /// Types whose next major version still waits for their records in force to move.
    pub(crate) fn pending_moves(
        &self,
        defs: &dyn Definitions,
        tenant: &TenantId,
        reads: &mut dyn WriteReads,
    ) -> Result<Vec<PendingMove>, HexcoreError> {
        let mut pending = Vec::new();
        for (oldest, current) in declared_types(defs) {
            if current.policy != Policy::MovesTogether {
                continue;
            }
            let id = current.kind.definition_id(&current.name);
            let latest = self.latest(&id).map(|found| &found.data);
            // Uma política que não muda não vira move: o plano recusa a versão que tenta mudá-la.
            if latest.is_some_and(|data| data.policy == Policy::GrowsForever) {
                continue;
            }
            let held = latest.map_or(oldest.version, |data| data.version);
            if held.major >= current.version.major {
                continue;
            }
            let records = reads
                .live_lineages(tenant, current.kind, &current.name)?
                .iter()
                .map(|key| SemanticId::parse(key))
                .collect::<Result<Vec<_>, _>>()?;
            if !records.is_empty() {
                pending.push(PendingMove {
                    type_name: TypeName::parse(&current.name)?,
                    version: current.version,
                    records,
                });
            }
        }
        Ok(pending)
    }

    /// Versions this write stores, in order: the ones after the latest stored version of each type.
    /// `moved` holds the types whose records in force this write moves.
    pub(crate) fn plan<'d>(
        &self,
        defs: &'d dyn Definitions,
        tenant: &TenantId,
        reads: &mut dyn WriteReads,
        moved: &HashSet<String>,
    ) -> Result<Plan<'d>, HexcoreError> {
        let mut missing: Vec<&DeclaredDefinition> = Vec::new();
        let mut refusal = None;
        let mut stopped: Option<String> = None;
        for declared in defs.declared() {
            let id = declared.kind.definition_id(&declared.name);
            if self.unusable.contains_key(&id) || stopped.as_ref() == Some(&id) {
                continue;
            }
            let pending = missing
                .last()
                .filter(|found| found.kind == declared.kind && found.name == declared.name)
                .map(|found| (found.version, found.policy, &found.definition));
            let before = pending.or_else(|| {
                let latest = &self.latest(&id)?.data;
                Some((latest.version, latest.policy, &latest.definition))
            });
            let Some((version, policy, definition)) = before else {
                missing.push(declared);
                continue;
            };
            if declared.version <= version {
                continue;
            }
            if let Some(found) = dishonest(declared, (version, policy, definition)) {
                refusal.get_or_insert(found);
                stopped = Some(id);
                continue;
            }
            // Uma versão maior com records vigentes só entra junto com a troca deles.
            if declared.version.major > version.major
                && !moved.contains(&declared.name)
                && !reads
                    .live_lineages(tenant, declared.kind, &declared.name)?
                    .is_empty()
            {
                stopped = Some(id);
                continue;
            }
            missing.push(declared);
        }
        Ok(Plan { missing, refusal })
    }

    /// The rules in force, once `missing` is stored, that are not the program's current ones.
    pub(crate) fn replacements<'a>(
        &'a self,
        defs: &'a dyn Definitions,
        missing: &[&'a DeclaredDefinition],
    ) -> Vec<StoredRule<'a>> {
        declared_types(defs)
            .filter_map(|(_, current)| {
                let id = current.kind.definition_id(&current.name);
                if self.unusable.contains_key(&id) {
                    return None;
                }
                let planned = missing
                    .iter()
                    .rev()
                    .find(|found| found.kind == current.kind && found.name == current.name)
                    .map(|found| (&found.definition, &found.def_hash));
                let (definition, def_hash) = planned.or_else(|| {
                    let latest = self.latest(&id)?;
                    Some((&latest.data.definition, &latest.def_hash))
                })?;
                (*def_hash != current.def_hash).then_some(StoredRule {
                    kind: current.kind,
                    name: &current.name,
                    definition,
                    def_hash,
                })
            })
            .collect()
    }

    /// A stored schema that does not compile counts as a definition that cannot be read.
    pub(super) fn mark_unreadable(&mut self, ids: Vec<String>) {
        self.unusable
            .extend(ids.into_iter().map(|id| (id, UNREADABLE)));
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
            .or_else(|| Some(&self.latest(&kind.definition_id(type_name))?.def_hash))
    }

    /// A revision keeps every property that only the stored rule knows.
    pub(super) fn refuse_erasure(
        &self,
        defs: &dyn Definitions,
        missing: &[&DeclaredDefinition],
        req: &AppendRequest,
        validated: &[Validated],
        reads: &mut dyn WriteReads,
    ) -> Result<(), HexcoreError> {
        let replaced = self.replacements(defs, missing);
        if replaced.is_empty() {
            return Ok(());
        }
        for (index, (item, found)) in req.items.iter().zip(validated).enumerate() {
            let ItemBody::Node {
                type_name, data, ..
            } = &item.body
            else {
                continue;
            };
            let Some(latest) = found.latest.as_ref().filter(|latest| !latest.retired) else {
                continue;
            };
            let of_type = |kind: LineageKind, name: &str| {
                kind == LineageKind::Node && name == type_name.as_str()
            };
            let Some(stored) = replaced.iter().find(|rule| of_type(rule.kind, rule.name)) else {
                continue;
            };
            let Some((_, current)) =
                declared_types(defs).find(|(_, current)| of_type(current.kind, &current.name))
            else {
                continue;
            };
            let (Some(stored_schema), Some(own_schema)) = (
                stored.definition.get("schema"),
                current.definition.get("schema"),
            ) else {
                continue;
            };
            let row = reads
                .record_by_id(&req.tenant, &latest.record_id)?
                .ok_or_else(|| HexcoreError::internal("latest record is missing"))?;
            let body = read_body(&row.body)?;
            let before: &Value = body.data.as_deref().ok_or_else(invalid_body)?;
            if let Some(pointer) = erased_property(stored_schema, own_schema, before, data) {
                return Err(HexcoreError::refused(
                    ErrorCode::InvalidRecord,
                    "revision-erases-unknown-field",
                    &format!(
                        "the stored definition of type {type_name} declares a property this \
                         program does not know; keep the field or update the program",
                        type_name = type_name.as_str()
                    ),
                )
                .at_item(index, &format!("body/data{pointer}")));
            }
        }
        Ok(())
    }
}

/// Why `next` cannot follow the version before it.
fn dishonest(
    next: &DeclaredDefinition,
    (version, policy, definition): (Version, Policy, &Value),
) -> Option<HexcoreError> {
    let (code, reason) = if policy == Policy::GrowsForever && next.policy != policy {
        (
            "policy-cannot-change",
            "changes a policy that cannot change",
        )
    } else if next.version.major > version.major {
        if next.policy == Policy::MovesTogether {
            return None;
        }
        (
            "breaking-version-not-allowed",
            "breaks its rule and the type does not allow it",
        )
    } else if is_addition(next.kind, definition, &next.definition) {
        return None;
    } else {
        (
            "version-not-an-addition",
            "is not an addition to the one before it",
        )
    };
    let collection = match next.kind {
        LineageKind::Node => "types",
        LineageKind::Relation => "relations",
    };
    Some(
        HexcoreError::refused(
            ErrorCode::InvalidSchema,
            code,
            &format!(
                "version {} of type {} {reason}; update the program",
                next.version, next.name
            ),
        )
        .at(&format!("/{collection}/{}", next.name)),
    )
}

const UNREADABLE: &str = "version-unreadable";
const CONTENT_DIFFERS: &str = "version-content-differs";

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
        // O documento igual ao do programa é legível, e comparar custa menos que ler o tipo.
        let readable = versions.iter().all(|found| {
            found.data.definition == declared.definition
                || defs.is_readable(declared.kind, &found.data.definition)
        });
        if !readable {
            unusable.insert(id, UNREADABLE);
            continue;
        }
        let differs = versions.iter().any(|found| {
            found.data.version == declared.version && found.def_hash != declared.def_hash
        });
        if differs {
            unusable.entry(id).or_insert(CONTENT_DIFFERS);
        }
    }
    // A política é a do histórico inteiro, então só a versão atual do programa a afirma.
    for (_, current) in declared_types(defs) {
        let id = current.kind.definition_id(&current.name);
        let differs = stored.get(&id).is_some_and(|versions| {
            versions.iter().any(|found| {
                found.data.version == current.version && found.data.policy != current.policy
            })
        });
        if differs {
            unusable.entry(id).or_insert(CONTENT_DIFFERS);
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
            let latest = rules.latest(&id)?;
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
