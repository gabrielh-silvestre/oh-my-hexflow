use std::iter::once;

use hexcore::{
    AppendItem, AppendRequest, Author, FieldName, ItemBody, ListFilter, NodeView, RelationTypeName,
    Scalar, SemanticId, Snapshot, TenantId, TypeName,
};
use serde_json::{Value, json};

use crate::close_adjustments::{ClosingTransposition, transposition_items};
use crate::gate::{
    GateQuestion, GateReport, Predicate, Question, QuestionClass, QuestionReport, TargetCheck,
    TargetFact,
};
use crate::git_snapshot::SnapshotKind;
use crate::guard::Origin;
use crate::mechanical::{RUNNABLE_EVENTS, is_mechanical, snapshot_for, spec_digest};
use crate::native::{
    AGGREGATE_VERIFICATION_ID, CI_GREEN_ID, CONFIG_LOOSENING_REVIEW_ID, NativeBase, NativeCheck,
};
use crate::workflow::config::{NativeConfig, RequireAtom, native_run_digest};
use crate::workflow::gap::{is_confirmed_guideline, is_confirmed_premise};
use crate::workflow::retro::{FailedQuestion, GateOverride};

pub const GATE_NAME: &str = "delivery";
const ABANDONED_GATE_NAME: &str = "abandoned";
pub const REQUIRED_EVENTS: [&str; 3] = RUNNABLE_EVENTS;
pub const NATIVE_SNAPSHOT: SnapshotKind = SnapshotKind::GitCommit;

const NO_OPEN_CONTRADICTION_LABEL: &str = "no-open-contradiction";
const DECISIONS_ANCHORED_LABEL: &str = "decisions-anchored";
const ANCHORS_CONFIRMED_LABEL: &str = "anchors-confirmed";
const RESTS_ON: &str = "rests-on";
const SPEC_DIGEST_LABEL: &str = "spec-digest-match";

pub struct GateSnapshots {
    pub head_commit: Snapshot,
    pub head_tree: Snapshot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredCheck {
    pub id: SemanticId,
    pub kind: SnapshotKind,
    pub digests: Vec<(Origin, String)>,
}

impl RequiredCheck {
    fn instruction(id: SemanticId) -> Self {
        Self {
            id,
            kind: NATIVE_SNAPSHOT,
            digests: Vec::new(),
        }
    }
}

pub fn required_checks(
    native: &[NativeCheck],
    enabled: &NativeConfig,
    evaluated: &NativeConfig,
    tenant_checks: &[NodeView],
    review_required: bool,
) -> Vec<RequiredCheck> {
    let is_on = |id: &str| enabled.checks.contains(id) || evaluated.checks.contains(id);
    let natives = native
        .iter()
        .filter(|check| {
            ![CONFIG_LOOSENING_REVIEW_ID, AGGREGATE_VERIFICATION_ID].contains(&check.id)
        })
        .filter(|check| is_on(check.id))
        .filter(|check| check.blocking && REQUIRED_EVENTS.contains(&check.event))
        .filter_map(|check| SemanticId::parse(check.id).ok());
    let review = review_required
        .then(|| is_on(CONFIG_LOOSENING_REVIEW_ID))
        .filter(|on| *on)
        .and_then(|_| SemanticId::parse(CONFIG_LOOSENING_REVIEW_ID).ok());
    let mut required: Vec<RequiredCheck> = natives
        .chain(review)
        .flat_map(|id| native_entries(id, enabled, evaluated))
        .collect();
    let projects = tenant_checks
        .iter()
        .filter(|node| is_required_project_check(node));
    for node in projects {
        if required.iter().all(|existing| existing.id != node.id) {
            required.push(RequiredCheck {
                id: node.id.clone(),
                kind: snapshot_for(&node.data),
                digests: Vec::new(),
            });
        }
    }

    required
}

// Um comando só em uma das declarações mantém também a instrução, que a outra ainda exige.
fn native_entries(
    id: SemanticId,
    enabled: &NativeConfig,
    evaluated: &NativeConfig,
) -> Vec<RequiredCheck> {
    let in_force = enabled.run.get(id.as_str()).map(native_run_digest);
    let on_head = evaluated
        .run
        .get(id.as_str())
        .map(native_run_digest)
        .or_else(|| evaluated.invalid_run.get(id.as_str()).cloned());
    let forced = enabled.checks.contains(id.as_str());
    let digests = match (in_force, on_head) {
        // Declaração avaliada só soma exigência quando traz o comando.
        (None, None) if !forced => return Vec::new(),
        (None, None) => return vec![RequiredCheck::instruction(id)],
        (Some(d1), Some(d2)) if d1 == d2 => vec![(Origin::InForce, d1)],
        (Some(d1), Some(d2)) => vec![(Origin::InForce, d1), (Origin::Evaluated, d2)],
        (Some(d1), None) => vec![(Origin::InForce, d1)],
        (None, Some(d2)) => vec![(Origin::Evaluated, d2)],
    };
    let lacks_command_but_enabled = [enabled, evaluated].iter().any(|config| {
        config.checks.contains(id.as_str())
            && !config.run.contains_key(id.as_str())
            && !config.invalid_run.contains_key(id.as_str())
    });
    let command = RequiredCheck {
        id: id.clone(),
        kind: SnapshotKind::GitTree,
        digests,
    };

    if lacks_command_but_enabled {
        vec![command, RequiredCheck::instruction(id)]
    } else {
        vec![command]
    }
}

fn is_required_project_check(node: &NodeView) -> bool {
    let covered_event = node.data["when"]["event"]
        .as_str()
        .is_some_and(|event| REQUIRED_EVENTS.contains(&event));

    !node.shadowed && node.data["blocking"] == true && covered_event
}

pub fn spec_digests(tenant_checks: &[NodeView]) -> Vec<(SemanticId, String)> {
    tenant_checks
        .iter()
        .filter(|node| !node.shadowed && is_mechanical(&node.data))
        .map(|node| (node.id.clone(), spec_digest(&node.data)))
        .collect()
}

pub fn delivery_gate_questions(
    required: &[RequiredCheck],
    work_item: &SemanticId,
    snapshots: &GateSnapshots,
    digests: &[(SemanticId, String)],
) -> Vec<GateQuestion> {
    required
        .iter()
        .flat_map(|entry| {
            let check = &entry.id;
            let snapshot = match entry.kind {
                SnapshotKind::GitTree => &snapshots.head_tree,
                SnapshotKind::GitCommit => &snapshots.head_commit,
            };
            let project_digest = digests.iter().find(|(id, _)| id == check);
            let sealed: Vec<GateQuestion> = if entry.digests.is_empty() {
                project_digest
                    .map(|(_, digest)| {
                        sealed_question(
                            &format!("{SPEC_DIGEST_LABEL}:{}", check.as_str()),
                            check,
                            work_item,
                            snapshot,
                            digest,
                        )
                    })
                    .into_iter()
                    .collect()
            } else {
                entry
                    .digests
                    .iter()
                    .map(|(origin, digest)| {
                        let label = origin_label(
                            format!("{SPEC_DIGEST_LABEL}:{}", check.as_str()),
                            *origin,
                        );
                        sealed_question(&label, check, work_item, snapshot, digest)
                    })
                    .collect()
            };
            let head_only = !entry.digests.is_empty()
                && entry
                    .digests
                    .iter()
                    .all(|(origin, _)| *origin == Origin::Evaluated);
            let plain_label = if head_only {
                origin_label(check.as_str().to_owned(), Origin::Evaluated)
            } else {
                check.as_str().to_owned()
            };
            let plain = GateQuestion {
                next_step: native_text(check),
                ..GateQuestion::new(
                    plain_label,
                    occurred(check, work_item, snapshot, None),
                    plain_check_class(check, !sealed.is_empty()),
                )
            };

            once(plain).chain(sealed)
        })
        .chain(once(contradiction_question(work_item)))
        .collect()
}

fn origin_label(label: String, origin: Origin) -> String {
    match origin {
        Origin::InForce => label,
        Origin::Evaluated => format!("{label}@head"),
    }
}

fn sealed_question(
    label: &str,
    check: &SemanticId,
    work_item: &SemanticId,
    snapshot: &Snapshot,
    digest: &str,
) -> GateQuestion {
    GateQuestion {
        next_step: native_text(check),
        ..GateQuestion::new(
            label,
            occurred(check, work_item, snapshot, Some(digest)),
            QuestionClass::Refuse,
        )
    }
}

fn native_text(check: &SemanticId) -> Option<&'static str> {
    NativeBase.find(check.as_str()).map(|native| native.how)
}

// Um check mecânico ou o CI verde do merge recusa sem `--force`; os demais são aviso.
fn plain_check_class(check: &SemanticId, mechanical: bool) -> QuestionClass {
    if mechanical || matches!(check.as_str(), CI_GREEN_ID | CONFIG_LOOSENING_REVIEW_ID) {
        QuestionClass::Refuse
    } else {
        QuestionClass::Warn
    }
}

fn occurred(
    check: &SemanticId,
    work_item: &SemanticId,
    snapshot: &Snapshot,
    digest: Option<&str>,
) -> Question {
    Question::Occurred {
        select: attestation_filter(check, work_item, snapshot, digest),
        min: 1,
    }
}

pub(crate) fn attestation_filter(
    check: &SemanticId,
    work_item: &SemanticId,
    snapshot: &Snapshot,
    digest: Option<&str>,
) -> ListFilter {
    let mut where_eq = vec![
        pair("check", Scalar::Str(check.as_str().to_owned())),
        pair("work_item", Scalar::Str(work_item.as_str().to_owned())),
        pair("ok", Scalar::Bool(true)),
    ];
    if let Some(digest) = digest {
        where_eq.push(pair("spec_digest", Scalar::Str(digest.to_owned())));
    }

    ListFilter {
        type_name: Some(type_name("attestation")),
        id_prefix: None,
        snapshot: Some(snapshot.clone()),
        where_eq,
    }
}

fn contradiction_question(work_item: &SemanticId) -> GateQuestion {
    GateQuestion::new(
        NO_OPEN_CONTRADICTION_LABEL,
        Question::NoOpenContradiction {
            of: Some(decisions_filter(work_item)),
        },
        QuestionClass::Warn,
    )
}

fn decisions_filter(work_item: &SemanticId) -> ListFilter {
    ListFilter {
        type_name: Some(type_name("decision")),
        id_prefix: None,
        snapshot: None,
        where_eq: vec![pair(
            "work_item",
            Scalar::Str(work_item.as_str().to_owned()),
        )],
    }
}

/// Um `requires:<átomo>` por átomo do tipo; o Engine já leu a satisfação de cada um.
pub fn requirement_questions(atoms: &[(RequireAtom, bool)]) -> Vec<GateQuestion> {
    atoms
        .iter()
        .map(|(atom, holds)| GateQuestion {
            next_step: Some(requirement_next_step(*atom)),
            ..GateQuestion::new(
                format!("requires:{}", atom.as_str()),
                Question::Requirement { holds: *holds },
                QuestionClass::Refuse,
            )
        })
        .collect()
}

fn requirement_next_step(atom: RequireAtom) -> &'static str {
    match atom {
        RequireAtom::BusinessPremise => {
            "record a business premise and ask the human to confirm it (premise: status confirmed with confirmed_by), before the work item closes"
        }
        RequireAtom::TechnicalPremiseConfirmed => {
            "record the technical premise of the choice and have it confirmed"
        }
        RequireAtom::AgentPremise => "record the agent premise of the technical choice",
        RequireAtom::Spec => "make the spec valid with omhl spec validate",
    }
}

pub fn anchor_questions(work_item: &SemanticId) -> Vec<GateQuestion> {
    let anchored = |target| Question::Anchored {
        select: decisions_filter(work_item),
        by: RelationTypeName::parse(RESTS_ON)
            .expect("the gate relation type names are valid constants"),
        target,
    };
    let confirmed = TargetCheck {
        scope: ["premise", "guideline"]
            .map(|name| ListFilter {
                type_name: Some(type_name(name)),
                id_prefix: None,
                snapshot: None,
                where_eq: Vec::new(),
            })
            .to_vec(),
        confirmed: Predicate(is_anchor_confirmed),
    };

    vec![
        GateQuestion {
            next_step: Some(
                "if a confirmed guideline or premise genuinely supports the decision, record a rests-on to it; otherwise leave this warning open and report it to the owner",
            ),
            ..GateQuestion::new(
                DECISIONS_ANCHORED_LABEL,
                anchored(None),
                QuestionClass::Warn,
            )
        },
        GateQuestion {
            next_step: Some(
                "if the target genuinely supports the decision, ask the human to confirm it (premise: set status confirmed with confirmed_by) or rest the decision on another confirmed anchor that does; otherwise leave this warning open and report it to the owner",
            ),
            ..GateQuestion::new(
                ANCHORS_CONFIRMED_LABEL,
                anchored(Some(confirmed)),
                QuestionClass::Warn,
            )
        },
    ]
}

fn is_anchor_confirmed(target: &TargetFact<'_>) -> bool {
    if target.native {
        return is_confirmed_guideline(true, false, target.data);
    }

    match target.type_name {
        Some("premise") => is_confirmed_premise(target.data),
        Some("guideline") => is_confirmed_guideline(false, target.loader_guideline, target.data),
        _ => false,
    }
}

pub(crate) fn project_checks_filter() -> ListFilter {
    ListFilter {
        type_name: Some(type_name("check")),
        id_prefix: Some("checks".to_owned()),
        snapshot: None,
        where_eq: Vec::new(),
    }
}

/// Nem `--force` contorna o `refuse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseRefusal {
    Refused(Vec<QuestionReport>),
    Warnings(Vec<QuestionReport>),
    DeliveryUnneeded { only_warn: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptBranch {
    pub name: String,
    pub commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbandonConfirmation<'a> {
    pub by: &'a str,
    pub question: &'a str,
    pub answer: &'a str,
}

pub struct Abandonment<'a> {
    pub reason: &'a str,
    pub note: &'a str,
    pub branch: Option<KeptBranch>,
    pub confirmed_by: Option<AbandonConfirmation<'a>>,
}

#[derive(Debug, Clone)]
pub struct AbandonDescendant {
    pub view: NodeView,
    pub branch: Option<KeptBranch>,
}

pub struct Integration {
    pub reference: String,
    pub commit: String,
}

pub struct FailedDelivery<'a> {
    pub author: &'a Author,
    pub note: &'a str,
    pub integration: &'a Integration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Forcing {
    Discarded,
    Forced(GateOverride),
}

/// Um `--force` só contorna perguntas `warn`; uma pergunta sem classe conta como `refuse`.
pub fn close_verdict(
    report: &GateReport,
    note: Option<&str>,
) -> Result<Option<Forcing>, CloseRefusal> {
    let failing: Vec<QuestionReport> = report
        .questions
        .iter()
        .filter(|question| !question.passed)
        .cloned()
        .collect();
    if failing.is_empty() {
        return Ok(note.map(|_| Forcing::Discarded));
    }
    if failing
        .iter()
        .any(|question| question.class != Some(QuestionClass::Warn))
    {
        return Err(CloseRefusal::Refused(report.questions.clone()));
    }
    let Some(note) = note else {
        return Err(CloseRefusal::Warnings(report.questions.clone()));
    };

    Ok(Some(Forcing::Forced(GateOverride {
        note: note.to_owned(),
        overridden: failing.into_iter().map(|question| question.label).collect(),
    })))
}

/// Todas as perguntas reprovadas entram, as `warn` também; sem nenhuma `refuse` o modo não serve.
pub fn delivery_verdict(report: &GateReport) -> Result<Vec<FailedQuestion>, CloseRefusal> {
    let failed: Vec<FailedQuestion> = report
        .questions
        .iter()
        .filter(|question| !question.passed)
        .map(|question| FailedQuestion {
            label: question.label.clone(),
            class: question.class.unwrap_or(QuestionClass::Refuse),
        })
        .collect();
    if failed
        .iter()
        .all(|question| question.class == QuestionClass::Warn)
    {
        return Err(CloseRefusal::DeliveryUnneeded {
            only_warn: !failed.is_empty(),
        });
    }

    Ok(failed)
}

/// O nó `pull-request` que o `omhl merge` grava junto do fechamento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestRecord {
    pub id: SemanticId,
    pub provider: &'static str,
    pub repo: String,
    pub number: u64,
    pub branch: String,
    /// Só quando esta execução chamou o merge; na retomada a estratégia não é conhecida.
    pub strategy: Option<&'static str>,
    pub merge_commit: Option<String>,
}

/// Fechamento e nó do PR na mesma requisição: entram os dois ou nenhum.
#[allow(clippy::too_many_arguments)]
pub(crate) fn closing_request(
    tenant: &TenantId,
    author: &Author,
    current: NodeView,
    report: &GateReport,
    snapshot: &Snapshot,
    forcing: Option<&Forcing>,
    transpositions: &[ClosingTransposition],
    pull_request: Option<&PullRequestRecord>,
) -> AppendRequest {
    let mut gate = gate_json(report, snapshot);
    if let Some(Forcing::Forced(gate_override)) = forcing {
        gate["forced"] = json!(true);
        gate["overridden"] = json!(gate_override.overridden);
        gate["note"] = json!(gate_override.note);
    }
    let pull_record = pull_request.map(|record| pull_request_item(record, &current, &gate));
    let mut request = closed_request(tenant, author, current, gate, None);
    if let Some(record) = pull_record {
        request.items.push(record);
    }
    request.items.extend(transposition_items(transpositions));
    request
}

fn pull_request_item(record: &PullRequestRecord, work_item: &NodeView, gate: &Value) -> AppendItem {
    let mut data = json!({
        "title": work_item.data["title"],
        "status": "closed",
        "gate": gate,
        "provider": record.provider,
        "repo": record.repo,
        "number": record.number,
        "branch": record.branch,
        "work_item": work_item.id,
    });
    if let Some(strategy) = record.strategy {
        data["strategy"] = json!(strategy);
    }
    if let Some(kind) = work_item.data.get("type") {
        data["type"] = kind.clone();
    }
    if let Some(commit) = &record.merge_commit {
        data["merge_commit"] = json!(commit);
    }

    AppendItem {
        body: ItemBody::Node {
            id: record.id.clone(),
            type_name: type_name("pull-request"),
            data,
        },
        base: None,
        snapshot: None,
        external_id: None,
    }
}

fn gate_json(report: &GateReport, snapshot: &Snapshot) -> Value {
    json!({
        "name": GATE_NAME,
        "passed": report.passed,
        "chain_head_seq": report.chain_head.seq,
        "snapshot": snapshot,
    })
}

/// O `gate` fica como foi avaliado, sem `forced`: quem fechou foi a nota do dono em `delivery_failure`.
pub(crate) fn failed_delivery_request(
    tenant: &TenantId,
    current: NodeView,
    report: &GateReport,
    snapshot: &Snapshot,
    failed: &[FailedQuestion],
    delivery: &FailedDelivery<'_>,
    transpositions: &[ClosingTransposition],
) -> AppendRequest {
    let recorded = json!({
        "note": delivery.note,
        "failed": failed
            .iter()
            .map(|question| json!({ "label": question.label, "class": question.class.as_str() }))
            .collect::<Vec<_>>(),
        "integration": {
            "ref": delivery.integration.reference,
            "commit": delivery.integration.commit,
        },
    });

    let mut request = closed_request(
        tenant,
        delivery.author,
        current,
        gate_json(report, snapshot),
        Some(("delivery_failure", recorded)),
    );
    request.items.extend(transposition_items(transpositions));
    request
}

pub(crate) fn branch_json(branch: &KeptBranch) -> Value {
    let mut value = json!({ "name": branch.name });
    if let Some(commit) = &branch.commit {
        value["commit"] = json!(commit);
    }
    value
}

/// O abandono não avalia o gate: o `gate` tem nome próprio e nunca passa.
pub(crate) fn abandonment_request(
    tenant: &TenantId,
    author: &Author,
    current: NodeView,
    descendants: Vec<AbandonDescendant>,
    chain_head_seq: u64,
    snapshot: &Snapshot,
    abandonment: &Abandonment<'_>,
) -> AppendRequest {
    let gate = json!({
        "name": ABANDONED_GATE_NAME,
        "passed": false,
        "chain_head_seq": chain_head_seq,
        "snapshot": snapshot,
    });
    let parent_id = current.id.as_str().to_owned();
    let mut parent_recorded = json!({ "reason": abandonment.reason, "note": abandonment.note });
    if !descendants.is_empty() {
        let descendant_ids: Vec<&str> = descendants.iter().map(|d| d.view.id.as_str()).collect();
        parent_recorded["descendants"] = json!(descendant_ids);
        if let Some(confirmed_by) = &abandonment.confirmed_by {
            parent_recorded["confirmed_by"] = json!({
                "by": confirmed_by.by,
                "question": confirmed_by.question,
                "answer": confirmed_by.answer,
            });
        }
    }
    if let Some(branch) = &abandonment.branch {
        parent_recorded["branch"] = branch_json(branch);
    }

    let mut items = Vec::with_capacity(1 + descendants.len());
    items.push(closed_item(
        current,
        gate.clone(),
        Some(("abandonment", parent_recorded)),
    ));
    for descendant in descendants {
        let mut recorded = json!({
            "reason": abandonment.reason,
            "note": abandonment.note,
            "parent": parent_id,
        });
        if let Some(branch) = &descendant.branch {
            recorded["branch"] = branch_json(branch);
        }
        items.push(closed_item(
            descendant.view,
            gate.clone(),
            Some(("abandonment", recorded)),
        ));
    }

    AppendRequest {
        tenant: tenant.clone(),
        author: author.clone(),
        key: None,
        items,
    }
}

fn closed_item(current: NodeView, gate: Value, extra: Option<(&str, Value)>) -> AppendItem {
    let mut data = current.data;
    data["status"] = json!("closed");
    data["gate"] = gate;
    if let Some((field, value)) = extra {
        data[field] = value;
    }
    AppendItem {
        body: ItemBody::Node {
            id: current.id,
            type_name: current.type_name,
            data,
        },
        base: Some(current.record_id),
        snapshot: None,
        external_id: None,
    }
}

fn closed_request(
    tenant: &TenantId,
    author: &Author,
    current: NodeView,
    gate: Value,
    extra: Option<(&str, Value)>,
) -> AppendRequest {
    AppendRequest {
        tenant: tenant.clone(),
        author: author.clone(),
        key: None,
        items: vec![closed_item(current, gate, extra)],
    }
}

fn type_name(name: &str) -> TypeName {
    TypeName::parse(name).expect("the gate type names are valid constants")
}

pub(crate) fn pair(name: &str, value: Scalar) -> (FieldName, Scalar) {
    let field = FieldName::parse(name).expect("the gate field names are valid constants");

    (field, value)
}

#[cfg(test)]
mod tests;
