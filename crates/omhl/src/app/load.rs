use std::collections::HashSet;

use hexcore::chain::fingerprint;
use hexcore::{
    AppendItem, AppendRequest, Detail, ErrorCode, HexcoreError, IdempotencyKey, ItemBody, Lineage,
    NodeView, PendingMove, RecordId, RelationQuery, RelationTypeName, SemanticId, TenantId,
    TypeName,
};
use serde_json::{Value, json};

use super::action::Caller;
use super::engine::{Engine, require_project_root};
use super::error::AppError;
use super::read::all_nodes;
use crate::error::{OmhlError, RuleCode};
use crate::extensions::collect::collect;
use crate::extensions::loosening::check_loosens;
use crate::extensions::model::{Extension, ExtensionIssue, ExtensionKind};
use crate::extensions::plan::{
    ExistingNode, ExistingRelation, Plan, PlanInput, PlannedChange, plan_with_loader_guideline_ids,
};
use crate::extensions::scan::KINDS;
use crate::facade::Omhl;
use crate::graphs;
use crate::native::NativeBase;
use crate::project::layout::OMHL_DIR;

const BATCH_SIZE: usize = 50;
const KEY_PREFIX: &str = "omhl-load-";

impl Engine<'_> {
    pub(super) fn load(&mut self, dry_run: bool, owner_override: bool) -> Result<Value, AppError> {
        let Engine {
            omhl,
            tenant,
            project_root,
            ..
        } = self;
        let root = require_project_root(project_root.as_deref())?;
        let collected = collect(root);
        if !collected.errors.is_empty() {
            return Err(AppError::extensions_invalid(
                &collected.errors,
                collected.omitted_errors,
            ));
        }
        let moves = omhl.pending_moves(tenant)?;
        let reconciled = reconcile(omhl, tenant, &collected.extensions, &moves, owner_override)?;
        let report = report(tenant, dry_run, &reconciled, &collected.warnings);
        refuse_left_out(&moves, &reconciled.changes)?;
        if dry_run {
            refuse_by_version(omhl, tenant, &reconciled.changes)?;
            check_schema(omhl, tenant, &moves, &reconciled.changes)?;
        } else if moves.is_empty() {
            write_changes(omhl, tenant, reconciled.changes)?;
        } else {
            write_move(omhl, tenant, reconciled.changes)?;
        }

        Ok(report)
    }
}

fn reconcile(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    extensions: &[Extension],
    moves: &[PendingMove],
    owner_override: bool,
) -> Result<Plan, AppError> {
    let natives: Vec<String> = NativeBase
        .checks()
        .iter()
        .map(|check| check.id.to_owned())
        .collect();
    let existing_nodes = existing_nodes(omhl, tenant, extensions, &natives)?;
    let loader_guideline_ids = loader_guideline_ids(omhl, tenant, &existing_nodes)?;
    let after_relations = existing_relations(omhl, tenant, graphs::AFTER_RELATION)?;
    let rests_on_relations = existing_relations(omhl, tenant, graphs::RESTS_ON_RELATION)?;
    let input = PlanInput {
        extensions,
        existing_nodes: &existing_nodes,
        existing_relations: &after_relations,
        existing_rests_on: &rests_on_relations,
        native_check_ids: &natives,
    };

    let mut plan = plan_with_loader_guideline_ids(&input, Some(&loader_guideline_ids))
        .map_err(|issues| AppError::extensions_invalid(&issues, 0))?;
    revise_moving(&mut plan, moves, extensions, &existing_nodes);
    if !owner_override {
        refuse_loosening(&plan, &existing_nodes)?;
    }

    Ok(plan)
}

/// A move takes every record of its type, so a file with no change of its own is revised too.
fn revise_moving(
    plan: &mut Plan,
    moves: &[PendingMove],
    extensions: &[Extension],
    existing: &[ExistingNode],
) {
    let Plan {
        changes, unchanged, ..
    } = plan;
    unchanged.retain(|id| {
        let Some(extension) = extensions
            .iter()
            .find(|extension| extension.id == *id && is_moving(moves, extension.kind.type_name()))
        else {
            return true;
        };
        let Some(node) = existing.iter().find(|node| node.id == *id) else {
            return true;
        };
        changes.push(PlannedChange::ReviseNode {
            id: id.clone(),
            type_name: node.type_name.clone(),
            data: extension.data.clone(),
            base: node.record_id.clone(),
            path: extension.path.clone(),
        });
        false
    });
}

fn is_moving(moves: &[PendingMove], type_name: &str) -> bool {
    moves
        .iter()
        .any(|pending| pending.type_name.as_str() == type_name)
}

/// Refused before the engine, so the dry run and a load with no such file say the same.
fn refuse_left_out(moves: &[PendingMove], changes: &[PlannedChange]) -> Result<(), AppError> {
    for pending in moves {
        let written: HashSet<&str> = changes
            .iter()
            .filter_map(|change| match change {
                PlannedChange::CreateNode { id, type_name, .. }
                | PlannedChange::ReviseNode { id, type_name, .. }
                    if type_name == pending.type_name.as_str() =>
                {
                    Some(id.as_str())
                }
                _ => None,
            })
            .collect();
        let left: Vec<&str> = pending
            .records
            .iter()
            .map(SemanticId::as_str)
            .filter(|record| !written.contains(record))
            .collect();
        if left.is_empty() {
            continue;
        }
        let mut error = pending.incomplete(&left);
        let kind = KINDS
            .into_iter()
            .find(|kind| kind.type_name() == pending.type_name.as_str());
        if let (Some(detail), Some(kind)) = (error.details.first_mut(), kind) {
            detail.path = format!("{OMHL_DIR}/{}/", kind.dir());
        }

        return Err(AppError::from(error));
    }

    Ok(())
}

fn refuse_loosening(plan: &Plan, existing: &[ExistingNode]) -> Result<(), AppError> {
    let loosens = |change: &PlannedChange| match change {
        PlannedChange::ReviseNode {
            id,
            type_name,
            data,
            ..
        } if type_name == ExtensionKind::Check.type_name() => existing
            .iter()
            .any(|node| node.id == *id && check_loosens(&node.data, data)),
        _ => false,
    };

    match plan.changes.iter().any(loosens) {
        true => Err(OmhlError::rule(RuleCode::CheckLooseningRefused, "").into()),
        false => Ok(()),
    }
}

fn existing_nodes(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    extensions: &[Extension],
    natives: &[String],
) -> Result<Vec<ExistingNode>, AppError> {
    let mut nodes = Vec::new();
    for kind in [ExtensionKind::Check, ExtensionKind::Guideline] {
        let live = all_nodes(omhl, tenant, kind.type_name())?;
        for view in live {
            nodes.push(live_node(view));
        }
    }
    let mut ids: Vec<&str> = extensions
        .iter()
        .flat_map(|extension| {
            std::iter::once(extension.id.as_str())
                .chain(extension.after.iter().map(String::as_str))
                .chain(extension.rests_on.iter().map(String::as_str))
        })
        .filter(|id| !nodes.iter().any(|node| node.id == *id) && !natives.iter().any(|n| n == id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        nodes.extend(retired_node(omhl, tenant, id)?);
    }

    Ok(nodes)
}

fn live_node(view: NodeView) -> ExistingNode {
    ExistingNode {
        id: view.id.as_str().to_owned(),
        type_name: view.type_name.as_str().to_owned(),
        data: view.data,
        record_id: view.record_id.as_str().to_owned(),
        retired: false,
        author_client: view.author.client,
    }
}

fn loader_guideline_ids(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    nodes: &[ExistingNode],
) -> Result<HashSet<String>, AppError> {
    let mut ids = HashSet::new();
    for node in nodes {
        if node.retired || node.type_name != ExtensionKind::Guideline.type_name() {
            continue;
        }
        let id = SemanticId::parse(&node.id)?;
        if omhl.is_loader_guideline(tenant, &id, &node.data)? {
            ids.insert(node.id.clone());
        }
    }
    Ok(ids)
}

fn retired_node(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    id: &str,
) -> Result<Option<ExistingNode>, AppError> {
    let lineage = Lineage::Node(SemanticId::parse(id)?);
    let last = omhl.lineage_records(tenant, &lineage)?.pop();
    let kind = match id.starts_with(ExtensionKind::Guideline.id_prefix()) {
        true => ExtensionKind::Guideline,
        false => ExtensionKind::Check,
    };

    Ok(last
        .filter(|revision| revision.retired)
        .map(|revision| ExistingNode {
            id: id.to_owned(),
            type_name: kind.type_name().to_owned(),
            data: Value::Null,
            record_id: revision.record_id.as_str().to_owned(),
            retired: true,
            author_client: revision.author.client,
        }))
}

fn existing_relations(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    relation_type: &str,
) -> Result<Vec<ExistingRelation>, AppError> {
    let query = RelationQuery {
        relation_type: Some(RelationTypeName::parse(relation_type)?),
        from: None,
        to: None,
        include_retired: true,
    };

    Ok(omhl
        .relations(tenant, &query)?
        .into_iter()
        .map(|relation| ExistingRelation {
            from: relation.from.as_str().to_owned(),
            to: relation.to.as_str().to_owned(),
            retired: relation.retired,
            author_client: relation.author.client,
        })
        .collect())
}

fn report(tenant: &TenantId, dry_run: bool, plan: &Plan, scanned: &[ExtensionIssue]) -> Value {
    let [created, revised, relations_created] = split_changes(&plan.changes);
    let skipped: Vec<Value> = plan
        .skipped
        .iter()
        .map(|skipped| json!({ "id": skipped.id, "code": skipped.code }))
        .collect();
    let orphan_relations: Vec<Value> = plan
        .orphan_relations
        .iter()
        .chain(&plan.orphan_rests_on)
        .map(|(from, to)| json!({ "from": from, "to": to }))
        .collect();
    let mut warnings: Vec<&ExtensionIssue> = scanned.iter().chain(&plan.warnings).collect();
    warnings.sort_by_key(|issue| (&issue.path, issue.code));
    let warnings: Vec<Value> = warnings
        .iter()
        .map(|issue| json!({ "path": issue.path, "code": issue.code, "message": issue.message }))
        .collect();

    json!({
        "tenant": tenant,
        "dry_run": dry_run,
        "created": created,
        "revised": revised,
        "unchanged": plan.unchanged,
        "skipped": skipped,
        "relations_created": relations_created,
        "orphans": plan.orphans,
        "orphan_relations": orphan_relations,
        "warnings": warnings,
    })
}

fn split_changes(changes: &[PlannedChange]) -> [Vec<Value>; 3] {
    let mut split: [Vec<Value>; 3] = Default::default();
    for change in changes {
        match change {
            PlannedChange::CreateNode { id, .. } => split[0].push(json!(id)),
            PlannedChange::ReviseNode { id, .. } => split[1].push(json!(id)),
            PlannedChange::CreateRelation { from, to, .. }
            | PlannedChange::CreateRestsOn { from, to, .. } => {
                split[2].push(json!({ "from": from, "to": to }));
            }
        }
    }

    split
}

fn refuse_by_version(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    changes: &[PlannedChange],
) -> Result<(), AppError> {
    let (items, files): (Vec<AppendItem>, Vec<String>) = changes
        .iter()
        .cloned()
        .map(into_item)
        .collect::<Result<Vec<_>, AppError>>()?
        .into_iter()
        .unzip();
    let request = AppendRequest {
        tenant: tenant.clone(),
        author: Caller::loader().author(),
        key: None,
        items,
    };

    omhl.refuse_by_version(&request)
        .map_err(|error| AppError::from(error).remap_item_paths(&files))
}

/// O dry run recusa pelo mesmo schema do `append`, com o mesmo código INVALID_RECORD.
fn check_schema(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    moves: &[PendingMove],
    changes: &[PlannedChange],
) -> Result<(), AppError> {
    let in_force = omhl.rules_in_force(tenant)?;
    let mut details = Vec::new();
    let mut files = Vec::new();
    for (index, change) in changes.iter().enumerate() {
        let (type_name, data, path) = match change {
            PlannedChange::CreateNode {
                type_name,
                data,
                path,
                ..
            }
            | PlannedChange::ReviseNode {
                type_name,
                data,
                path,
                ..
            } => (type_name, data, path),
            PlannedChange::CreateRelation { path, .. }
            | PlannedChange::CreateRestsOn { path, .. } => {
                files.push(path.clone());
                continue;
            }
        };
        files.push(path.clone());
        let catalog = match is_moving(moves, type_name) {
            true => omhl.catalog(),
            false => &in_force,
        };
        let Err(violations) = catalog.validate_data(&TypeName::parse(type_name)?, data) else {
            continue;
        };
        details.extend(
            violations
                .into_iter()
                .filter(|violation| violation.code != "too-many-errors")
                .map(|violation| Detail {
                    path: format!("/items/{index}/body/data{}", violation.pointer),
                    message: violation.code.replace('-', " "),
                    code: violation.code,
                    current: None,
                    retired: None,
                }),
        );
    }
    if details.is_empty() {
        return Ok(());
    }
    let error = HexcoreError {
        code: ErrorCode::InvalidRecord,
        message: "record content is invalid".to_owned(),
        details,
    };

    Err(AppError::from(OmhlError::from(error)).remap_item_paths(&files))
}

fn write_changes(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    changes: Vec<PlannedChange>,
) -> Result<(), AppError> {
    let total = changes.len();
    let mut pending = changes
        .into_iter()
        .map(into_item)
        .collect::<Result<Vec<_>, AppError>>()?;
    let mut written = 0;
    while !pending.is_empty() {
        let batch = pending.len().min(BATCH_SIZE);
        let (items, files): (Vec<AppendItem>, Vec<String>) = pending.drain(..batch).unzip();
        let size = items.len();
        let key = format!("{KEY_PREFIX}{}", fingerprint(&items)?.as_str());
        let key = Some(IdempotencyKey::parse(&key)?);
        append_batch(omhl, tenant, key, items, &files).map_err(|error| match written {
            0 => error,
            _ => error.with_detail(
                "",
                "load-partial",
                &format!(
                    "{written} of {total} change(s) written before the failure; run omhl load again"
                ),
            ),
        })?;
        written += size;
    }

    Ok(())
}

/// The whole load in one request: a key would refuse a move above the batch limit.
fn write_move(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    changes: Vec<PlannedChange>,
) -> Result<(), AppError> {
    let (items, files): (Vec<AppendItem>, Vec<String>) = changes
        .into_iter()
        .map(into_item)
        .collect::<Result<Vec<_>, AppError>>()?
        .into_iter()
        .unzip();

    append_batch(omhl, tenant, None, items, &files)
}

fn append_batch(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    key: Option<IdempotencyKey>,
    items: Vec<AppendItem>,
    files: &[String],
) -> Result<(), AppError> {
    let request = AppendRequest {
        tenant: tenant.clone(),
        author: Caller::loader().author(),
        key,
        items,
    };
    omhl.append(&request)
        .map_err(|error| AppError::from(error).remap_item_paths(files))?;

    Ok(())
}

fn into_item(change: PlannedChange) -> Result<(AppendItem, String), AppError> {
    let (body, base, path) = match change {
        PlannedChange::CreateNode {
            id,
            type_name,
            data,
            path,
        } => (node_body(&id, &type_name, data)?, None, path),
        PlannedChange::ReviseNode {
            id,
            type_name,
            data,
            base,
            path,
        } => (
            node_body(&id, &type_name, data)?,
            Some(RecordId::parse(&base)?),
            path,
        ),
        PlannedChange::CreateRelation { from, to, path } => (
            relation_body(graphs::AFTER_RELATION, &from, &to)?,
            None,
            path,
        ),
        PlannedChange::CreateRestsOn { from, to, path } => (
            relation_body(graphs::RESTS_ON_RELATION, &from, &to)?,
            None,
            path,
        ),
    };
    let item = AppendItem {
        body,
        base,
        snapshot: None,
        external_id: None,
    };

    Ok((item, path))
}

fn relation_body(relation_type: &str, from: &str, to: &str) -> Result<ItemBody, AppError> {
    Ok(ItemBody::Relation {
        relation_type: RelationTypeName::parse(relation_type)?,
        from: SemanticId::parse(from)?,
        to: SemanticId::parse(to)?,
    })
}

fn node_body(id: &str, type_name: &str, data: Value) -> Result<ItemBody, AppError> {
    Ok(ItemBody::Node {
        id: SemanticId::parse(id)?,
        type_name: TypeName::parse(type_name)?,
        data,
    })
}
