use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use petgraph::algo::has_path_connecting;
use petgraph::graphmap::DiGraphMap;
use serde_json::Value;

use crate::engine::chain::{fingerprint, hash_record};
use crate::engine::decide::definitions::definition_records;
use crate::engine::decide::moves::moved_types;
use crate::engine::limits::Limits;
use crate::engine::model::{
    AppendItem, AppendOutcome, AppendRequest, AppendedRecord, BODY_VERSION, BodyAuthor, BodyBatch,
    BodyLineage, BodySnapshot, ChainHead, ItemBody, Lineage, LineageRef, Origin, RecordBody,
    invalid_body, lineage_columns, read_body,
};
use crate::engine::ports::{
    AppendPlan, BatchRow, DeclaredDefinition, Definitions, IdGenerator, LatestRow, LineageKind,
    NativeNodes, NewRecord, RecordColumns, RelationTypeInfo, WriteReads,
};
use crate::engine::rules::{
    Endpoint, endpoint_types_allowed, instant_is_well_formed, static_rules, validate_shape,
};
use crate::error::{ErrorCode, HexcoreError};
use crate::ids::{
    Hash, Name, RecordId, RelationTypeName, SemanticId, SessionLabel, TenantId, TypeName,
};

mod definitions;
mod evolution;
mod moves;

pub(crate) use definitions::Rules;

pub struct DecideCtx<'a> {
    pub defs: &'a dyn Definitions,
    pub native: &'a dyn NativeNodes,
    pub ids: &'a dyn IdGenerator,
    pub limits: &'a Limits,
    pub now: &'a str,
    pub session: Option<&'a SessionLabel>,
}

pub fn decide(
    ctx: &DecideCtx<'_>,
    req: &AppendRequest,
    reads: &mut dyn WriteReads,
) -> Result<AppendPlan, HexcoreError> {
    // A move may exceed the batch limit; whether this is one is only known from the database.
    let shape_limits = Limits {
        batch_items: ctx.limits.batch_items.max(req.items.len()),
        ..*ctx.limits
    };
    validate_shape(req, &shape_limits)?;
    if reads.tenant(&req.tenant)?.is_none() {
        return Err(HexcoreError::tenant_not_found());
    }
    let batch_fingerprint = fingerprint(&req.items);
    if let Some(replay) = find_replay(req, &batch_fingerprint, reads)? {
        return Ok(replay);
    }
    let VersionGate {
        rules,
        missing,
        in_force,
    } = pass_version_gate(ctx.defs, req, ctx.limits.batch_items, reads)?;
    let program = ctx.defs;
    let ctx = &DecideCtx {
        defs: in_force.as_deref().unwrap_or(program),
        ..*ctx
    };
    static_rules(req, ctx.defs, ctx.native, ctx.limits)?;
    // Número fora de ±2^53 já foi recusado pelo catálogo; chegar aqui com `Err` é defeito do motor.
    let batch_fingerprint = batch_fingerprint.map_err(|_| {
        HexcoreError::refused(
            ErrorCode::Internal,
            "fingerprint-unreachable",
            "batch fingerprint failed after the static rules passed",
        )
    })?;
    let head = reads.chain_head(&req.tenant)?;
    validate_tail(&req.tenant, &head, reads)?;
    let lineages: Vec<LineageRef<'_>> = req
        .items
        .iter()
        .map(|item| item_lineage(&item.body))
        .collect();
    let validated = validate_history(ctx, req, &lineages, reads)?;
    rules.refuse_erasure(program, &missing, req, reads)?;
    let batch = CallerBatch {
        lineages: &lineages,
        fingerprint: batch_fingerprint,
        validated: &validated,
    };
    assemble(ctx, req, &head, batch, (&rules, &missing))
}

/// What the version rules leave for the write that passed them.
struct VersionGate<'d> {
    rules: Rules,
    missing: Vec<&'d DeclaredDefinition>,
    in_force: Option<Box<dyn Definitions>>,
}

fn pass_version_gate<'d>(
    defs: &'d dyn Definitions,
    req: &AppendRequest,
    batch_items: usize,
    reads: &mut dyn WriteReads,
) -> Result<VersionGate<'d>, HexcoreError> {
    let mut rules = Rules::read(defs, &req.tenant, reads)?;
    rules.refuse_newer_program(defs, req, reads)?;
    let pending = rules.pending_moves(defs, &req.tenant, reads)?;
    let moved = moved_types(req, &pending, batch_items)?;
    let plan = rules.plan(defs, &req.tenant, reads, &moved)?;
    let replaced = rules.replacements(defs, &plan.missing);
    let (in_force, unreadable) = (!replaced.is_empty())
        .then(|| defs.replacing(&replaced))
        .unzip();
    drop(replaced);
    rules.mark_unreadable(unreadable.unwrap_or_default());
    rules.refuse_unusable(req, reads)?;
    if let Some(refusal) = plan.refusal {
        return Err(refusal);
    }
    Ok(VersionGate {
        rules,
        missing: plan.missing,
        in_force,
    })
}

/// The refusals a write of these items gets because of type versions, without writing.
pub(crate) fn refuse_by_version(
    defs: &dyn Definitions,
    req: &AppendRequest,
    reads: &mut dyn WriteReads,
) -> Result<(), HexcoreError> {
    // A dry run holds the whole load in one request, so the batch limit does not apply.
    let VersionGate { rules, missing, .. } = pass_version_gate(defs, req, req.items.len(), reads)?;
    rules.refuse_erasure(defs, &missing, req, reads)
}

fn find_replay(
    req: &AppendRequest,
    batch_fingerprint: &Result<Hash, HexcoreError>,
    reads: &mut dyn WriteReads,
) -> Result<Option<AppendPlan>, HexcoreError> {
    let (Some(key), Ok(batch_fingerprint)) = (&req.key, batch_fingerprint) else {
        return Ok(None);
    };
    let Some(stored) = reads.batch_by_key(&req.tenant, key)? else {
        return Ok(None);
    };
    if stored.fingerprint != *batch_fingerprint {
        return Err(HexcoreError::refused(
            ErrorCode::IdempotencyConflict,
            "key-reused",
            "idempotency key was used with different items",
        )
        .at("/key"));
    }
    let records = reads
        .batch_records(&req.tenant, stored.first_seq, stored.item_count)?
        .into_iter()
        .map(|row| AppendedRecord {
            id: row.id,
            seq: row.seq,
        })
        .collect();
    let chain_head = reads.chain_head(&req.tenant)?;
    Ok(Some(AppendPlan {
        records: Vec::new(),
        batch: None,
        outcome: AppendOutcome {
            records,
            replayed: true,
            chain_head,
        },
    }))
}

fn validate_tail(
    tenant: &TenantId,
    head: &ChainHead,
    reads: &mut dyn WriteReads,
) -> Result<(), HexcoreError> {
    if head.seq == 0 {
        return Ok(());
    }
    let tail = reads
        .batch_records(tenant, head.seq, 1)
        .map_err(tail_unreadable)?;
    let intact = tail.first().is_some_and(|row| {
        hash_record(row.prev_hash.as_str(), &row.body) == row.hash && row.hash == head.hash
    });
    if intact {
        return Ok(());
    }
    Err(HexcoreError::refused(
        ErrorCode::ChainBroken,
        "tail-hash-mismatch",
        "last record does not match its hash",
    ))
}

/// Uma coluna da cauda que os tipos recusam é adulteração, e o chamador precisa do código que a diz.
fn tail_unreadable(error: HexcoreError) -> HexcoreError {
    let corrupt_row = error.code == ErrorCode::StoreError
        && error
            .details
            .first()
            .is_some_and(|detail| detail.code == "corrupt-row");
    if !corrupt_row {
        return error;
    }
    HexcoreError::refused(
        ErrorCode::ChainBroken,
        "tail-unreadable",
        "last record is not readable",
    )
}

fn item_lineage(body: &ItemBody) -> LineageRef<'_> {
    match body {
        ItemBody::Node { id, .. } => LineageRef::Node(id),
        ItemBody::Relation {
            relation_type,
            from,
            to,
        } => LineageRef::Relation {
            relation_type,
            from,
            to,
        },
        ItemBody::Retirement { lineage } => LineageRef::from(lineage),
    }
}

/// Extremos de uma relation: a origem de cada um e a versão do catálogo nativo que a resolveu.
struct Ends {
    from: Origin,
    to: Origin,
    native_catalog: Option<String>,
}

struct Validated {
    latest: Option<LatestRow>,
    ends: Option<Ends>,
}

enum Overlay<'a> {
    Live(&'a TypeName),
    Retired,
}

/// Tipo de um extremo, vindo do catálogo nativo, do lote ou do latest gravado.
enum EndpointType<'a> {
    Native(TypeName),
    Batch(&'a TypeName),
    Stored(Name),
}

impl EndpointType<'_> {
    fn as_str(&self) -> &str {
        match self {
            EndpointType::Native(name) => name.as_str(),
            EndpointType::Batch(name) => name.as_str(),
            EndpointType::Stored(name) => name.as_str(),
        }
    }
}

struct Resolved<'a> {
    origin: Origin,
    type_name: EndpointType<'a>,
}

type PairsByType<'r> = HashMap<&'r str, Vec<(SemanticId, SemanticId)>>;

fn validate_history(
    ctx: &DecideCtx<'_>,
    req: &AppendRequest,
    lineages: &[LineageRef<'_>],
    reads: &mut dyn WriteReads,
) -> Result<Vec<Validated>, HexcoreError> {
    let pairs = load_acyclic_pairs(ctx, req, reads)?;
    let mut graphs: HashMap<&str, DiGraphMap<&str, ()>> = pairs
        .iter()
        .map(|(&name, edges)| {
            let edges = edges.iter().map(|(from, to)| (from.as_str(), to.as_str()));
            (name, DiGraphMap::from_edges(edges))
        })
        .collect();
    let mut overlay: HashMap<&str, Overlay<'_>> = HashMap::new();
    let mut seen = HashSet::with_capacity(req.items.len());
    let mut validated = Vec::with_capacity(req.items.len());
    for (index, (item, &lineage)) in req.items.iter().zip(lineages).enumerate() {
        if !seen.insert(lineage) {
            return Err(HexcoreError::refused(
                ErrorCode::ForkRejected,
                "lineage-in-batch",
                "lineage already has an item in this batch",
            )
            .at_item(index, "body"));
        }
        let latest = reads.latest_record(&req.tenant, lineage)?;
        validate_item_history(index, item, latest.as_ref())?;
        let ends = ends_of_item(
            ctx,
            reads,
            &req.tenant,
            (index, &item.body),
            latest.as_ref(),
            &mut graphs,
            &mut overlay,
        )?;
        validated.push(Validated { latest, ends });
    }
    Ok(validated)
}

fn ends_of_item<'a>(
    ctx: &DecideCtx<'_>,
    reads: &mut dyn WriteReads,
    tenant: &TenantId,
    (index, body): (usize, &'a ItemBody),
    latest: Option<&LatestRow>,
    graphs: &mut HashMap<&'a str, DiGraphMap<&'a str, ()>>,
    overlay: &mut HashMap<&'a str, Overlay<'a>>,
) -> Result<Option<Ends>, HexcoreError> {
    match body {
        ItemBody::Relation {
            relation_type,
            from,
            to,
        } => {
            let graph = graphs.get_mut(relation_type.as_str());
            let ends = validate_relation(
                ctx,
                reads,
                tenant,
                index,
                (relation_type, from, to),
                overlay,
                graph.as_deref(),
            )?;
            if let Some(graph) = graph {
                graph.add_edge(from.as_str(), to.as_str(), ());
            }
            Ok(Some(ends))
        }
        ItemBody::Retirement {
            lineage: Lineage::Relation { .. },
        } => Ok(Some(inherited_ends(reads, tenant, latest)?)),
        ItemBody::Node { id, type_name, .. } => {
            overlay.insert(id.as_str(), Overlay::Live(type_name));
            Ok(None)
        }
        ItemBody::Retirement {
            lineage: Lineage::Node(id),
        } => {
            overlay.insert(id.as_str(), Overlay::Retired);
            Ok(None)
        }
    }
}

/// Carrega antes de montar os grafos: eles emprestam deste mapa, que não pode mais crescer.
fn load_acyclic_pairs<'r>(
    ctx: &DecideCtx<'_>,
    req: &'r AppendRequest,
    reads: &mut dyn WriteReads,
) -> Result<PairsByType<'r>, HexcoreError> {
    let mut pairs = PairsByType::new();
    for item in &req.items {
        let ItemBody::Relation { relation_type, .. } = &item.body else {
            continue;
        };
        let acyclic = relation_info(ctx.defs, relation_type)?.acyclic;
        if !acyclic || pairs.contains_key(relation_type.as_str()) {
            continue;
        }
        let mut edges = reads.live_relation_pairs(&req.tenant, relation_type)?;
        edges.extend(ctx.native.native_relations(relation_type));
        pairs.insert(relation_type.as_str(), edges);
    }
    Ok(pairs)
}

fn relation_info<'d>(
    defs: &'d dyn Definitions,
    relation_type: &RelationTypeName,
) -> Result<&'d RelationTypeInfo, HexcoreError> {
    defs.relation_type(relation_type)
        .ok_or_else(|| HexcoreError::internal("relation type is missing from the catalog"))
}

fn validate_relation(
    ctx: &DecideCtx<'_>,
    reads: &mut dyn WriteReads,
    tenant: &TenantId,
    index: usize,
    (relation_type, from, to): (&RelationTypeName, &SemanticId, &SemanticId),
    overlay: &HashMap<&str, Overlay<'_>>,
    graph: Option<&DiGraphMap<&str, ()>>,
) -> Result<Ends, HexcoreError> {
    let source = resolve_endpoint(ctx, reads, tenant, from, overlay)?
        .ok_or_else(|| endpoint_not_found(index, Endpoint::From))?;
    let target = resolve_endpoint(ctx, reads, tenant, to, overlay)?
        .ok_or_else(|| endpoint_not_found(index, Endpoint::To))?;
    if source.origin == Origin::Native && target.origin == Origin::Native {
        return Err(HexcoreError::refused(
            ErrorCode::InvalidRecord,
            "native-only-relation",
            "a relation between two native nodes cannot be written",
        )
        .at_item(index, "body"));
    }
    let info = relation_info(ctx.defs, relation_type)?;
    if let Err(side) =
        endpoint_types_allowed(info, source.type_name.as_str(), target.type_name.as_str())
    {
        return Err(HexcoreError::refused(
            ErrorCode::InvalidRecord,
            "endpoint-type",
            "endpoint type is not allowed by the relation type",
        )
        .at_item(index, side.field()));
    }
    // O caminho de `to` até `from` faz a aresta nova fechar ciclo; nó fora do grafo não tem caminho.
    if graph.is_some_and(|edges| has_path_connecting(edges, to.as_str(), from.as_str(), None)) {
        return Err(HexcoreError::refused(
            ErrorCode::CycleRejected,
            "cycle",
            "relation would close a cycle",
        )
        .at_item(index, "body"));
    }
    let any_native = source.origin == Origin::Native || target.origin == Origin::Native;
    Ok(Ends {
        from: source.origin,
        to: target.origin,
        native_catalog: any_native.then(|| ctx.native.catalog_version().to_owned()),
    })
}

fn endpoint_not_found(index: usize, side: Endpoint) -> HexcoreError {
    HexcoreError::refused(
        ErrorCode::InvalidRecord,
        "endpoint-not-found",
        "relation endpoint is not a current node",
    )
    .at_item(index, side.field())
}

fn resolve_endpoint<'o>(
    ctx: &DecideCtx<'_>,
    reads: &mut dyn WriteReads,
    tenant: &TenantId,
    id: &SemanticId,
    overlay: &HashMap<&str, Overlay<'o>>,
) -> Result<Option<Resolved<'o>>, HexcoreError> {
    if let Some(node) = ctx.native.lookup(id) {
        return Ok(Some(Resolved {
            origin: Origin::Native,
            type_name: EndpointType::Native(node.type_name),
        }));
    }
    match overlay.get(id.as_str()) {
        Some(Overlay::Live(type_name)) => Ok(Some(Resolved {
            origin: Origin::Tenant,
            type_name: EndpointType::Batch(type_name),
        })),
        Some(Overlay::Retired) => Ok(None),
        None => Ok(reads
            .latest_record(tenant, LineageRef::Node(id))?
            .filter(|latest| !latest.retired)
            .map(|latest| Resolved {
                origin: Origin::Tenant,
                type_name: EndpointType::Stored(latest.type_name),
            })),
    }
}

fn inherited_ends(
    reads: &mut dyn WriteReads,
    tenant: &TenantId,
    latest: Option<&LatestRow>,
) -> Result<Ends, HexcoreError> {
    let latest = latest.ok_or_else(|| HexcoreError::internal("retirement has no latest record"))?;
    let row = reads
        .record_by_id(tenant, &latest.record_id)?
        .ok_or_else(|| HexcoreError::internal("latest record is missing"))?;
    let (Some(from), Some(to)) = (row.columns.from_origin, row.columns.to_origin) else {
        return Err(invalid_body());
    };
    Ok(Ends {
        from,
        to,
        native_catalog: read_body(&row.body)?.native_catalog.map(Cow::into_owned),
    })
}

fn validate_item_history(
    index: usize,
    item: &AppendItem,
    latest: Option<&LatestRow>,
) -> Result<(), HexcoreError> {
    let Some(latest) = latest else {
        return validate_first_record(index, item);
    };
    if item.base.as_ref() != Some(&latest.record_id) {
        return Err(not_current(index, latest));
    }
    match &item.body {
        ItemBody::Node { type_name, .. } if latest.type_name.as_str() != type_name.as_str() => {
            Err(HexcoreError::refused(
                ErrorCode::InvalidRecord,
                "type-changed",
                "a revision cannot change the type",
            )
            .at_item(index, "body/type"))
        }
        ItemBody::Retirement { .. } if latest.retired => Err(HexcoreError::refused(
            ErrorCode::InvalidRecord,
            "already-retired",
            "lineage is already retired",
        )
        .at_item(index, "body/lineage")),
        _ => Ok(()),
    }
}

fn validate_first_record(index: usize, item: &AppendItem) -> Result<(), HexcoreError> {
    match (&item.body, &item.base) {
        (ItemBody::Retirement { .. }, _) => Err(HexcoreError::refused(
            ErrorCode::InvalidRecord,
            "lineage-not-found",
            "lineage has no records to retire",
        )
        .at_item(index, "body/lineage")),
        (_, Some(_)) => Err(HexcoreError::refused(
            ErrorCode::InvalidRecord,
            "base-unknown",
            "base refers to a lineage without records",
        )
        .at_item(index, "base")),
        _ => Ok(()),
    }
}

fn not_current(index: usize, latest: &LatestRow) -> HexcoreError {
    let mut error = HexcoreError::refused(
        ErrorCode::ForkRejected,
        "not-current",
        "base is not the current record of the lineage",
    )
    .at_item(index, "base");
    error.details[0].current = Some(latest.record_id.clone());
    error.details[0].retired = Some(latest.retired);
    error
}

struct Subject<'a> {
    lineage: LineageRef<'a>,
    type_name: Name,
    def_hash: &'a Hash,
    data: Option<&'a Value>,
    retirement: bool,
}

fn subject<'a>(
    defs: &'a dyn Definitions,
    item: &'a AppendItem,
    lineage: LineageRef<'a>,
    latest: Option<&'a LatestRow>,
    (rules, missing): (&'a Rules, &[&'a DeclaredDefinition]),
) -> Result<Subject<'a>, HexcoreError> {
    match (&item.body, latest) {
        (
            ItemBody::Node {
                type_name, data, ..
            },
            _,
        ) => {
            let info = defs
                .node_type(type_name)
                .ok_or_else(|| HexcoreError::internal("node type is missing from the catalog"))?;
            Ok(Subject {
                lineage,
                type_name: Name::parse(type_name.as_str())?,
                def_hash: &info.def_hash,
                data: Some(data),
                retirement: false,
            })
        }
        (ItemBody::Relation { relation_type, .. }, _) => {
            let info = relation_info(defs, relation_type)?;
            Ok(Subject {
                lineage,
                type_name: Name::parse(relation_type.as_str())?,
                def_hash: &info.def_hash,
                data: None,
                retirement: false,
            })
        }
        (ItemBody::Retirement { .. }, Some(latest)) => Ok(Subject {
            lineage,
            type_name: latest.type_name.clone(),
            def_hash: rules
                .in_force(lineage, latest.type_name.as_str(), missing)
                .unwrap_or(&latest.def_hash),
            data: None,
            retirement: true,
        }),
        _ => Err(HexcoreError::internal("retirement has no latest record")),
    }
}

/// What `decide` worked out about the items of the caller.
struct CallerBatch<'a, 'r> {
    lineages: &'a [LineageRef<'r>],
    fingerprint: Hash,
    validated: &'a [Validated],
}

/// O gerador de ids só roda aqui, depois de todas as recusas.
fn assemble(
    ctx: &DecideCtx<'_>,
    req: &AppendRequest,
    head: &ChainHead,
    caller: CallerBatch<'_, '_>,
    (rules, missing): (&Rules, &[&DeclaredDefinition]),
) -> Result<AppendPlan, HexcoreError> {
    let CallerBatch {
        lineages,
        fingerprint: batch_fingerprint,
        validated,
    } = caller;
    if !instant_is_well_formed(ctx.now) {
        return Err(HexcoreError::refused(
            ErrorCode::Internal,
            "clock-format",
            "clock returned a malformed instant",
        ));
    }
    let count = u32::try_from(req.items.len())
        .map_err(|_| HexcoreError::internal("batch item count out of range"))?;
    let mut records = definition_records(ctx, req, head, rules, missing)?;
    let definitions = records.len();
    for (index, ((item, &lineage), found)) in
        req.items.iter().zip(lineages).zip(validated).enumerate()
    {
        let batch = (index == 0).then(|| BodyBatch {
            fingerprint: Cow::Borrowed(batch_fingerprint.as_str()),
            key: req.key.as_ref().map(|key| Cow::Borrowed(key.as_str())),
            count,
        });
        let subject = subject(
            ctx.defs,
            item,
            lineage,
            found.latest.as_ref(),
            (rules, missing),
        )?;
        let link = next_link(head, &records);
        records.push(build_record(ctx, req, (item, subject), found, link, batch)?);
    }
    let last = records
        .last()
        .ok_or_else(|| HexcoreError::internal("batch produced no record"))?;
    let chain_head = ChainHead {
        seq: last.seq,
        hash: last.hash.clone(),
    };
    let caller_records = records
        .get(definitions..)
        .ok_or_else(|| HexcoreError::internal("batch produced no record"))?;
    let first_seq = caller_records
        .first()
        .map(|record| record.seq)
        .ok_or_else(|| HexcoreError::internal("batch produced no record"))?;
    let outcome_records = caller_records
        .iter()
        .map(|record| AppendedRecord {
            id: record.id.clone(),
            seq: record.seq,
        })
        .collect();
    let batch = req.key.as_ref().map(|key| BatchRow {
        key: key.clone(),
        fingerprint: batch_fingerprint,
        first_seq,
        item_count: count,
    });
    Ok(AppendPlan {
        records,
        batch,
        outcome: AppendOutcome {
            records: outcome_records,
            replayed: false,
            chain_head,
        },
    })
}

struct Link {
    seq: u64,
    prev_hash: Hash,
}

fn next_link(head: &ChainHead, records: &[NewRecord]) -> Link {
    let (seq, prev_hash) = records
        .last()
        .map_or((head.seq, &head.hash), |last| (last.seq, &last.hash));
    Link {
        seq: seq + 1,
        prev_hash: prev_hash.clone(),
    }
}

fn build_record(
    ctx: &DecideCtx<'_>,
    req: &AppendRequest,
    (item, subject): (&AppendItem, Subject<'_>),
    validated: &Validated,
    link: Link,
    batch: Option<BodyBatch<'_>>,
) -> Result<NewRecord, HexcoreError> {
    let latest = validated.latest.as_ref();
    let id = RecordId::parse(&format!(
        "{}:{}",
        req.tenant.as_str(),
        ctx.ids.next().hyphenated()
    ))
    .map_err(|_| {
        HexcoreError::refused(
            ErrorCode::Internal,
            "id-generator",
            "id generator returned a malformed id",
        )
    })?;
    let body = RecordBody {
        v: BODY_VERSION,
        tenant: Cow::Borrowed(req.tenant.as_str()),
        seq: link.seq,
        id: Cow::Borrowed(id.as_str()),
        at: Cow::Borrowed(ctx.now),
        type_name: Cow::Borrowed(subject.type_name.as_str()),
        lineage: body_lineage(subject.lineage, validated.ends.as_ref())?,
        revises: latest.map(|found| Cow::Borrowed(found.record_id.as_str())),
        retirement: subject.retirement,
        data: subject.data.map(Cow::Borrowed),
        author: BodyAuthor {
            agent: Cow::Borrowed(&req.author.agent),
            model: req.author.model.as_deref().map(Cow::Borrowed),
            client: Cow::Borrowed(&req.author.client),
        },
        snapshot: item.snapshot.as_ref().map(|found| BodySnapshot {
            kind: Cow::Borrowed(found.kind()),
            id: Cow::Borrowed(found.id()),
        }),
        external_id: item
            .external_id
            .as_ref()
            .map(|found| Cow::Borrowed(found.as_str())),
        native_catalog: validated
            .ends
            .as_ref()
            .and_then(|ends| ends.native_catalog.as_deref())
            .map(Cow::Borrowed),
        def_hash: Cow::Borrowed(subject.def_hash.as_str()),
        batch,
        session: ctx.session.cloned(),
    };
    let text = body.canonical()?;
    let hash = hash_record(link.prev_hash.as_str(), &text);
    let columns = record_columns(ctx.now, item, &subject, validated);
    Ok(NewRecord {
        seq: link.seq,
        id,
        prev_hash: link.prev_hash,
        hash,
        body: text,
        columns,
    })
}

fn body_lineage<'a>(
    lineage: LineageRef<'a>,
    ends: Option<&Ends>,
) -> Result<BodyLineage<'a>, HexcoreError> {
    match (lineage, ends) {
        (LineageRef::Node(id), _) => Ok(BodyLineage::Node {
            id: Cow::Borrowed(id.as_str()),
        }),
        (
            LineageRef::Relation {
                relation_type,
                from,
                to,
            },
            Some(ends),
        ) => Ok(BodyLineage::Relation {
            relation_type: Cow::Borrowed(relation_type.as_str()),
            from: Cow::Borrowed(from.as_str()),
            to: Cow::Borrowed(to.as_str()),
            from_origin: Cow::Borrowed(ends.from.as_str()),
            to_origin: Cow::Borrowed(ends.to.as_str()),
        }),
        (LineageRef::Relation { .. }, None) => Err(HexcoreError::internal(
            "relation item has no resolved endpoints",
        )),
    }
}

fn record_columns(
    now: &str,
    item: &AppendItem,
    subject: &Subject<'_>,
    validated: &Validated,
) -> RecordColumns {
    let (lineage_kind, relation) = match subject.lineage {
        LineageRef::Node(_) => (LineageKind::Node, None),
        LineageRef::Relation {
            relation_type,
            from,
            to,
        } => (LineageKind::Relation, Some((relation_type, from, to))),
    };
    RecordColumns {
        at: now.to_owned(),
        type_name: subject.type_name.clone(),
        lineage_kind,
        lineage_key: lineage_columns(subject.lineage).1.into_owned(),
        retired: subject.retirement,
        revises: validated
            .latest
            .as_ref()
            .map(|found| found.record_id.clone()),
        relation_type: relation.map(|(relation_type, _, _)| relation_type.clone()),
        from_id: relation.map(|(_, from, _)| from.clone()),
        to_id: relation.map(|(_, _, to)| to.clone()),
        from_origin: validated.ends.as_ref().map(|ends| ends.from),
        to_origin: validated.ends.as_ref().map(|ends| ends.to),
        snapshot: item.snapshot.clone(),
        external_id: item.external_id.clone(),
        def_hash: subject.def_hash.clone(),
    }
}
