mod source;

use std::collections::{HashMap, HashSet};

use hexcore::{
    ChainHead, EndpointStatus, ListFilter, NodeView, Origin, RelationTypeName, RelationView,
    SemanticId, TenantId,
};
use serde_json::Value;

pub use self::source::HexcoreSource;
use crate::error::{OmhlError, RuleCode};

pub const SUPPORTS: &str = "supports";
pub const CONTRADICTS: &str = "contradicts";
pub const EVIDENCE_CAP: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    Approved {
        of: ListFilter,
    },
    Occurred {
        select: ListFilter,
        min: u32,
    },
    NoPending {
        pending: ListFilter,
        resolved_by: RelationTypeName,
    },
    NoOpenContradiction {
        of: Option<ListFilter>,
    },
    Anchored {
        select: ListFilter,
        by: RelationTypeName,
        target: Option<TargetCheck>,
    },
    /// Um átomo do tipo do work item: a leitura das premissas e da spec já foi feita pelo Engine.
    Requirement {
        holds: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetCheck {
    pub scope: Vec<ListFilter>,
    pub confirmed: Predicate,
}

#[derive(Debug, Clone, Copy)]
pub struct TargetFact<'a> {
    pub type_name: Option<&'a str>,
    pub native: bool,
    pub loader_guideline: bool,
    pub author_client: &'a str,
    pub data: &'a Value,
}

#[derive(Debug, Clone, Copy)]
pub struct Predicate(pub fn(&TargetFact<'_>) -> bool);

// A derivação por ponteiro de função dispara `unpredictable_function_pointer_comparisons`.
impl PartialEq for Predicate {
    fn eq(&self, other: &Predicate) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionClass {
    Refuse,
    Warn,
}

impl QuestionClass {
    pub fn as_str(self) -> &'static str {
        match self {
            QuestionClass::Refuse => "refuse",
            QuestionClass::Warn => "warn",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GateQuestion {
    pub label: String,
    pub question: Question,
    pub class: QuestionClass,
    pub next_step: Option<&'static str>,
}

impl GateQuestion {
    pub fn new(label: impl Into<String>, question: Question, class: QuestionClass) -> GateQuestion {
        GateQuestion {
            label: label.into(),
            question,
            class,
            next_step: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionKind {
    Approved,
    Occurred,
    NoPending,
    NoOpenContradiction,
    Anchored,
    Requirement,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionReport {
    pub label: String,
    pub kind: QuestionKind,
    pub passed: bool,
    pub matched: usize,
    pub failing: Vec<SemanticId>,
    pub omitted: usize,
    pub next_step: Option<String>,
    pub class: Option<QuestionClass>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateReport {
    pub gate: String,
    pub passed: bool,
    pub questions: Vec<QuestionReport>,
    pub chain_head: ChainHead,
}

impl GateReport {
    pub fn assemble(
        gate: &str,
        chain_head: ChainHead,
        questions: Vec<QuestionReport>,
    ) -> GateReport {
        GateReport {
            gate: gate.to_owned(),
            passed: !questions.is_empty() && questions.iter().all(|report| report.passed),
            questions,
            chain_head,
        }
    }
}

pub trait GateSource {
    fn chain_head(&mut self, tenant: &TenantId) -> Result<ChainHead, OmhlError>;
    fn nodes(&mut self, tenant: &TenantId, filter: &ListFilter)
    -> Result<Vec<NodeView>, OmhlError>;
    fn relations(
        &mut self,
        tenant: &TenantId,
        relation_type: &RelationTypeName,
    ) -> Result<Vec<RelationView>, OmhlError>;
    fn loader_guideline(
        &mut self,
        tenant: &TenantId,
        id: &SemanticId,
        data: &Value,
    ) -> Result<bool, OmhlError> {
        let _ = (tenant, id, data);
        Ok(false)
    }
}

pub fn evaluate<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    questions: &[GateQuestion],
) -> Result<Vec<QuestionReport>, OmhlError> {
    questions
        .iter()
        .map(|entry| evaluate_question(source, tenant, entry))
        .collect()
}

pub fn read_consistent<S: GateSource, T>(
    source: &mut S,
    tenant: &TenantId,
    body: impl FnOnce(&mut S) -> Result<T, OmhlError>,
) -> Result<(ChainHead, T), OmhlError> {
    let opening = source.chain_head(tenant)?;
    let value = body(source)?;
    let closing = source.chain_head(tenant)?;
    if opening != closing {
        return Err(OmhlError::rule(RuleCode::GateInconsistent, ""));
    }

    Ok((opening, value))
}

fn evaluate_question<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    entry: &GateQuestion,
) -> Result<QuestionReport, OmhlError> {
    let label = entry.label.as_str();
    let report = match &entry.question {
        Question::Approved { of } => approved(source, tenant, label, of),
        Question::Occurred { select, min } => occurred(source, tenant, label, select, *min),
        Question::NoPending {
            pending,
            resolved_by,
        } => no_pending(source, tenant, label, pending, resolved_by),
        Question::NoOpenContradiction { of } => {
            no_open_contradiction(source, tenant, label, of.as_ref())
        }
        Question::Anchored { select, by, target } => {
            anchored(source, tenant, label, select, by, target.as_ref())
        }
        Question::Requirement { holds } => Ok(report(
            label,
            QuestionKind::Requirement,
            *holds,
            1,
            Vec::new(),
        )),
    }?;

    Ok(with_failure_fields(report, entry))
}

fn with_failure_fields(report: QuestionReport, entry: &GateQuestion) -> QuestionReport {
    if report.passed {
        return report;
    }

    QuestionReport {
        next_step: entry.next_step.map(str::to_owned),
        class: Some(entry.class),
        ..report
    }
}

fn approved<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    label: &str,
    of: &ListFilter,
) -> Result<QuestionReport, OmhlError> {
    let matches = source.nodes(tenant, of)?;
    let supports = named_relations(source, tenant, SUPPORTS)?;
    let contradicts = named_relations(source, tenant, CONTRADICTS)?;
    let supported = current_targets(&supports);
    let contradicted = current_targets(&contradicts);
    let matched = matches.len();
    let failing = ids_where(matches, |id| {
        !supported.contains(id) || contradicted.contains(id)
    });
    let passed = matched > 0 && failing.is_empty();

    Ok(report(
        label,
        QuestionKind::Approved,
        passed,
        matched,
        failing,
    ))
}

fn occurred<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    label: &str,
    select: &ListFilter,
    min: u32,
) -> Result<QuestionReport, OmhlError> {
    let matched = source.nodes(tenant, select)?.len();
    let passed = matched >= usize::try_from(min).unwrap_or(usize::MAX);

    Ok(report(
        label,
        QuestionKind::Occurred,
        passed,
        matched,
        Vec::new(),
    ))
}

fn no_pending<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    label: &str,
    pending: &ListFilter,
    resolved_by: &RelationTypeName,
) -> Result<QuestionReport, OmhlError> {
    let pending = source.nodes(tenant, pending)?;
    let resolutions = source.relations(tenant, resolved_by)?;
    let resolved = current_targets(&resolutions);
    let matched = pending.len();
    let failing = ids_where(pending, |id| !resolved.contains(id));

    Ok(report(
        label,
        QuestionKind::NoPending,
        failing.is_empty(),
        matched,
        failing,
    ))
}

fn no_open_contradiction<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    label: &str,
    of: Option<&ListFilter>,
) -> Result<QuestionReport, OmhlError> {
    let everything;
    let filter = match of {
        Some(filter) => filter,
        None => {
            everything = ListFilter {
                type_name: None,
                id_prefix: None,
                snapshot: None,
                where_eq: Vec::new(),
            };
            &everything
        }
    };
    let scope = source.nodes(tenant, filter)?;
    let contradicts = named_relations(source, tenant, CONTRADICTS)?;
    let contradicted = current_targets(&contradicts);
    let matched = scope.len();
    let failing = ids_where(scope, |id| contradicted.contains(id));

    Ok(report(
        label,
        QuestionKind::NoOpenContradiction,
        failing.is_empty(),
        matched,
        failing,
    ))
}

fn anchored<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    label: &str,
    select: &ListFilter,
    by: &RelationTypeName,
    target: Option<&TargetCheck>,
) -> Result<QuestionReport, OmhlError> {
    let nodes = source.nodes(tenant, select)?;
    let relations = source.relations(tenant, by)?;
    let current: Vec<&RelationView> = relations.iter().filter(|r| is_current(r)).collect();
    let matched = nodes.len();
    let failing = match target {
        None => ids_where(nodes, |id| current.iter().all(|r| r.from != *id)),
        Some(check) => {
            let scope = scope_nodes(source, tenant, &check.scope)?;
            let mut failing = Vec::new();
            for node in nodes {
                let bad = current.iter().filter(|r| r.from == node.id).any(|r| {
                    !target_confirmed(source, tenant, r, &scope, &check.confirmed).unwrap_or(true)
                });
                if bad {
                    failing.push(node.id);
                }
            }
            failing
        }
    };

    Ok(report(
        label,
        QuestionKind::Anchored,
        failing.is_empty(),
        matched,
        failing,
    ))
}

fn is_current(relation: &RelationView) -> bool {
    !relation.retired
        && relation.from_status == EndpointStatus::Current
        && relation.to_status == EndpointStatus::Current
}

fn scope_nodes<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    scope: &[ListFilter],
) -> Result<HashMap<SemanticId, NodeView>, OmhlError> {
    let mut nodes = HashMap::new();
    for filter in scope {
        for node in source.nodes(tenant, filter)? {
            nodes.insert(node.id.clone(), node);
        }
    }

    Ok(nodes)
}

fn target_confirmed<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    relation: &RelationView,
    scope: &HashMap<SemanticId, NodeView>,
    confirmed: &Predicate,
) -> Result<bool, OmhlError> {
    if relation.to_origin == Origin::Native {
        return Ok((confirmed.0)(&TargetFact {
            type_name: None,
            native: true,
            loader_guideline: false,
            author_client: "",
            data: &Value::Null,
        }));
    }

    let Some(node) = scope.get(&relation.to) else {
        return Ok(false);
    };
    let loader_guideline = source.loader_guideline(tenant, &node.id, &node.data)?;
    Ok((confirmed.0)(&TargetFact {
        type_name: Some(node.type_name.as_str()),
        native: false,
        loader_guideline,
        author_client: &node.author.client,
        data: &node.data,
    }))
}

fn named_relations<S: GateSource>(
    source: &mut S,
    tenant: &TenantId,
    name: &str,
) -> Result<Vec<RelationView>, OmhlError> {
    let relation_type =
        RelationTypeName::parse(name).expect("the gate relation type names are valid constants");

    source.relations(tenant, &relation_type)
}

fn current_targets(relations: &[RelationView]) -> HashSet<&SemanticId> {
    relations
        .iter()
        .filter(|relation| !relation.retired && relation.from_status == EndpointStatus::Current)
        .map(|relation| &relation.to)
        .collect()
}

fn ids_where(nodes: Vec<NodeView>, keep: impl Fn(&SemanticId) -> bool) -> Vec<SemanticId> {
    nodes
        .into_iter()
        .map(|node| node.id)
        .filter(|id| keep(id))
        .collect()
}

fn report(
    label: &str,
    kind: QuestionKind,
    passed: bool,
    matched: usize,
    mut failing: Vec<SemanticId>,
) -> QuestionReport {
    let omitted = failing.len().saturating_sub(EVIDENCE_CAP);
    failing.truncate(EVIDENCE_CAP);

    QuestionReport {
        label: label.to_owned(),
        kind,
        passed,
        matched,
        failing,
        omitted,
        next_step: None,
        class: None,
    }
}

#[cfg(test)]
mod tests;
