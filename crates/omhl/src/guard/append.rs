use std::collections::{HashMap, HashSet};
use std::path::Path;

use hexcore::{
    AppendItem, AppendRequest, Author, Hexcore, ItemBody, Lineage, NodeView, RecordId, SemanticId,
    Snapshot, TenantId,
};
use hexlog::Refusal;
use hexlog::guideline::{only_axis_fields_changed, validate_kind};
use hexlog::rests_on::{Target, validate_rests_on, validate_target_in_force};
use serde_json::Value;

use super::confirmation::check_confirmation;
use super::role::premise_confirmer;
use super::sources::{AppendNotes, Explanation};
use crate::error::{OmhlError, RuleCode};
use crate::extensions::loosening::check_loosens;
use crate::graphs::{WORK_ITEM_TYPES, namespace_of};
use crate::guideline_axes::{FORCE_RETIRED, force_of};
use crate::mechanical::is_mechanical;
use crate::probe::{ProbeError, ProbeOutcome, SnapshotProbe, TreeSource};

/// Quem pediu a escrita: só o chamador em processo escolhe, nunca o corpo do pedido.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteOrigin {
    Default,
    OwnerOverride,
    MergeCi,
}

pub(crate) const LOADER_CLIENT: &str = "loader";

pub(crate) const GUIDELINE_RETIRE_CLIENT: &str = "guideline-retire";

pub(super) struct NodeItem<'i> {
    index: usize,
    pub(super) id: &'i SemanticId,
    pub(super) type_name: &'i str,
    pub(super) data: &'i Value,
    pub(super) base: Option<&'i RecordId>,
    pub(super) snapshot: Option<&'i Snapshot>,
}

impl<'i> NodeItem<'i> {
    fn from_item(index: usize, item: &'i AppendItem) -> Option<NodeItem<'i>> {
        let ItemBody::Node {
            id,
            type_name,
            data,
        } = &item.body
        else {
            return None;
        };

        Some(NodeItem {
            index,
            id,
            type_name: type_name.as_str(),
            data,
            base: item.base.as_ref(),
            snapshot: item.snapshot.as_ref(),
        })
    }

    pub(super) fn error(&self, code: RuleCode, suffix: &str) -> OmhlError {
        OmhlError::rule(code, &format!("/items/{}/{suffix}", self.index))
    }

    pub(super) fn error_with_id(&self, code: RuleCode, suffix: &str, id: &str) -> OmhlError {
        OmhlError::rule_with_id(code, &format!("/items/{}/{suffix}", self.index), id)
    }

    pub(super) fn refused(&self, refusal: &Refusal) -> OmhlError {
        self.error(refusal.reason.into(), &refusal.pointer)
    }

    pub(super) fn field(&self, key: &str) -> Option<&'i str> {
        self.data.get(key).and_then(Value::as_str)
    }

    pub(super) fn has_field(&self, key: &str) -> bool {
        self.data.get(key).is_some()
    }
}

#[derive(Clone)]
pub(super) struct Endpoint {
    pub(super) type_name: String,
    pub(super) kind: Option<String>,
    pub(super) work_item: Option<String>,
    pub(super) force: Option<String>,
    pub(super) confirmer: Option<String>,
}

impl Endpoint {
    fn as_target(&self) -> Target<'_> {
        Target {
            type_name: &self.type_name,
            kind: self.kind.as_deref(),
            force: self.force.as_deref(),
        }
    }
}

pub(super) struct Guard<'a, 'd> {
    pub(super) hexcore: &'a mut Hexcore<'d>,
    pub(super) tenant: &'a TenantId,
    pub(super) author: &'a Author,
    probe: &'a dyn SnapshotProbe,
    origin: WriteOrigin,
    probed: Option<Result<ProbeOutcome, ProbeError>>,
    probed_index_tree: Option<Result<ProbeOutcome, ProbeError>>,
    pub(super) batch: HashMap<SemanticId, Endpoint>,
    pub(super) batch_decision_work_items: HashSet<String>,
    pub(super) project_root: Option<&'a Path>,
    pub(super) decisions_in_request: HashSet<SemanticId>,
    pub(super) retired: HashSet<SemanticId>,
    pub(super) notes: &'a mut AppendNotes,
}

pub(crate) fn check_append(
    hexcore: &mut Hexcore<'_>,
    probe: &dyn SnapshotProbe,
    project_root: Option<&Path>,
    req: &AppendRequest,
    origin: WriteOrigin,
    notes: &mut AppendNotes,
) -> Result<(), OmhlError> {
    super::division::check_batch_collisions(req)?;
    let mut guard = Guard {
        hexcore,
        tenant: &req.tenant,
        author: &req.author,
        probe,
        origin,
        probed: None,
        probed_index_tree: None,
        batch: HashMap::new(),
        batch_decision_work_items: HashSet::new(),
        project_root,
        decisions_in_request: decisions_in(req),
        retired: HashSet::new(),
        notes,
    };
    for (index, item) in req.items.iter().enumerate() {
        // O motor recusa o item com o motivo próprio; nenhuma regra daqui pode responder antes.
        if uses_definition_id(&item.body) {
            continue;
        }
        guard.check_role(index, item)?;
        if let Some(node) = NodeItem::from_item(index, item) {
            guard.check_node(&node)?;
        } else if let ItemBody::Retirement {
            lineage: Lineage::Node(id),
        } = &item.body
        {
            guard.check_retirement(index, id)?;
            guard.retired.insert(id.clone());
        } else if let ItemBody::Relation {
            relation_type,
            from,
            to,
        } = &item.body
        {
            match relation_type.as_str() {
                "rests-on" => guard.check_rests_on(index, from, to)?,
                "transposes" => guard.check_transposes(index, from, to)?,
                _ => {}
            }
        }
    }

    Ok(())
}

fn decisions_in(req: &AppendRequest) -> HashSet<SemanticId> {
    req.items
        .iter()
        .filter_map(|item| NodeItem::from_item(0, item))
        .filter(|node| node.type_name == "decision")
        .map(|node| node.id.clone())
        .collect()
}

fn uses_definition_id(body: &ItemBody) -> bool {
    let reserved = |id: &SemanticId| {
        ["type-definitions.", "relation-definitions."]
            .iter()
            .any(|namespace| id.as_str().starts_with(namespace))
    };
    match body {
        ItemBody::Node { id, .. }
        | ItemBody::Retirement {
            lineage: Lineage::Node(id),
        } => reserved(id),
        ItemBody::Relation { from, to, .. }
        | ItemBody::Retirement {
            lineage: Lineage::Relation { from, to, .. },
        } => reserved(from) || reserved(to),
    }
}

pub(crate) fn status_of(data: &Value) -> Option<&str> {
    data.get("status").and_then(Value::as_str)
}

fn check_namespace(node: &NodeItem<'_>) -> Result<(), OmhlError> {
    let inside = namespace_of(node.type_name).is_none_or(|namespace| {
        node.id
            .as_str()
            .strip_prefix(namespace)
            .is_some_and(|rest| rest.starts_with('.'))
    });

    if inside {
        Ok(())
    } else {
        Err(node.error(RuleCode::IdNamespace, "body/id"))
    }
}

fn check_check_labels(node: &NodeItem<'_>) -> Result<(), OmhlError> {
    for key in ["concern", "variant"] {
        let valid = node.field(key).is_none_or(|label| {
            label
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        });
        if !valid {
            return Err(node.error(RuleCode::CheckLabelInvalid, &format!("body/data/{key}")));
        }
    }

    Ok(())
}

impl Guard<'_, '_> {
    fn check_node(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        check_namespace(node)?;
        self.batch.insert(
            node.id.clone(),
            Endpoint {
                type_name: node.type_name.to_owned(),
                kind: node.field("kind").map(str::to_owned),
                work_item: node.field("work_item").map(str::to_owned),
                force: (node.type_name == "guideline").then(|| force_of(node.data).to_owned()),
                confirmer: premise_confirmer(node.type_name, node.data),
            },
        );
        if node.type_name == "decision"
            && let Some(work_item) = node.field("work_item")
        {
            self.batch_decision_work_items.insert(work_item.to_owned());
        }
        match node.type_name {
            name if WORK_ITEM_TYPES.contains(&name) => {
                self.check_work_item_status(node)?;
                self.check_reactivation(node)?;
                match node.type_name {
                    "work-item" => super::division::check_work_item_division(self, node),
                    "pull-request" if node.base.is_none() => {
                        super::division::check_reserved_not_pull_request(self, node)
                    }
                    _ => Ok(()),
                }
            }
            "premise" => {
                self.check_work_item(node)?;
                self.check_reactivation(node)?;
                self.check_human_confirmation(node)?;
                self.check_origin(node)
            }
            "decision" => {
                self.check_work_item(node)?;
                self.check_reactivation(node)?;
                self.check_human_confirmation(node)?;
                self.check_decision(node)
            }
            "gap" | "divergence" => {
                self.check_work_item(node)?;
                self.check_reactivation(node)?;
                self.check_human_confirmation(node)
            }
            "fact" => {
                self.check_work_item(node)?;
                self.check_reactivation(node)?;
                self.check_fact(node)
            }
            "decision-review" => {
                self.check_review(node)?;
                self.check_work_item(node)?;
                self.check_reactivation(node)
            }
            "interview-answer" | "answer-release" => {
                self.check_work_item(node)?;
                self.check_work_item_immutable(node)?;
                self.check_reactivation(node)?;
                self.check_human_confirmation(node)
            }
            "guideline" => {
                let retire_revision = self.guideline_retire_axis_only_revision(node);
                if !retire_revision {
                    validate_kind(node.data).map_err(|refusal| node.refused(&refusal))?;
                }
                self.check_reactivation(node)?;
                super::transposition::check_guideline_axes(self, node)?;
                if retire_revision {
                    Ok(())
                } else {
                    self.check_human_confirmation(node)
                }
            }
            "harness-adjustment" => {
                super::transposition::check_harness_adjustment(self, node)?;
                self.check_reactivation(node)
            }
            "check" => {
                check_check_labels(node)?;
                self.check_reactivation(node)?;
                self.check_run_author(node)
            }
            "attestation" => {
                self.check_reactivation(node)?;
                self.check_attestation(node)
            }
            _ => Ok(()),
        }
    }

    fn guideline_retire_axis_only_revision(&mut self, node: &NodeItem<'_>) -> bool {
        if self.author.client != GUIDELINE_RETIRE_CLIENT || node.base.is_none() {
            return false;
        }
        let Ok(Some(current)) = self.hexcore.get(self.tenant, node.id) else {
            return false;
        };
        force_of(node.data) == FORCE_RETIRED && only_axis_fields_changed(node.data, &current.data)
    }

    fn check_work_item(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        let needs_open = node.base.is_none()
            && matches!(
                node.type_name,
                "premise" | "gap" | "divergence" | "interview-answer" | "answer-release"
            );
        if needs_open {
            self.find_open_work_item(node)?;
        } else {
            self.find_work_item(node)?;
        }

        Ok(())
    }

    fn check_work_item_immutable(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        if node.base.is_none() {
            return Ok(());
        }
        let Some(current) = self.hexcore.get(self.tenant, node.id)? else {
            return Ok(());
        };
        if current.data.get("work_item") != node.data.get("work_item") {
            return Err(node.error(RuleCode::WorkItemImmutable, "body/data/work_item"));
        }

        Ok(())
    }

    /// Só a diretiva de extension, que o `loader` grava, vale sem `confirmed_by`; a premissa do `loader` o exige.
    fn check_human_confirmation(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        if self.author.client == LOADER_CLIENT && node.type_name == "guideline" {
            return Ok(());
        }
        if node.type_name == "guideline"
            && super::transposition::skips_guideline_confirmation(self, node)
        {
            return Ok(());
        }

        check_confirmation(node, &self.author.agent)
    }

    fn check_work_item_status(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        if node.field("status") == Some("closed") {
            return Err(node.error(RuleCode::UseCloseWorkItem, "body/data/status"));
        }
        // O `close` copia os dados atuais para o registro fechado: um campo solto sobreviveria a ele.
        if let Some(field) = ["abandonment", "delivery_failure"]
            .into_iter()
            .find(|field| node.has_field(field))
        {
            return Err(node.error(RuleCode::UseCloseWorkItem, &format!("body/data/{field}")));
        }
        if node.base.is_none() {
            return Ok(());
        }
        let current = self.hexcore.get(self.tenant, node.id)?;
        match current {
            Some(view) if status_of(&view.data) == Some("closed") => {
                Err(node.error(RuleCode::InvalidTransition, "body/data/status"))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn find_work_item(
        &mut self,
        node: &NodeItem<'_>,
    ) -> Result<Option<NodeView>, OmhlError> {
        let Some(raw) = node.field("work_item") else {
            return Ok(None);
        };
        let found = match SemanticId::parse(raw) {
            Ok(id) => self.hexcore.get(self.tenant, &id)?,
            Err(_) => None,
        };

        match found {
            Some(view) if WORK_ITEM_TYPES.contains(&view.type_name.as_str()) => Ok(Some(view)),
            _ => Err(node.error(RuleCode::WorkItemNotFound, "body/data/work_item")),
        }
    }

    fn check_run_author(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        if self.author.client == LOADER_CLIENT {
            return Ok(());
        }
        if is_mechanical(node.data) {
            return Err(node.error(RuleCode::CheckRunAuthor, "body/data/run"));
        }
        if node.base.is_none() {
            return Ok(());
        }
        let Some(current) = self.current_check(node.id)? else {
            return Ok(());
        };
        if is_mechanical(&current.data) {
            return Err(node.error(RuleCode::CheckRunAuthor, "base"));
        }
        if !self.owner_override() && check_loosens(&current.data, node.data) {
            return Err(node.error(RuleCode::CheckLooseningRefused, "base"));
        }

        Ok(())
    }

    fn check_rests_on(
        &mut self,
        index: usize,
        from: &SemanticId,
        to: &SemanticId,
    ) -> Result<(), OmhlError> {
        let (Some(source), Some(target)) = (self.endpoint_of(from)?, self.endpoint_of(to)?) else {
            return Ok(());
        };

        validate_rests_on(&source.type_name, target.as_target())
            .map_err(|reason| OmhlError::rule(reason.into(), &format!("/items/{index}/body/to")))
    }

    fn check_transposes(
        &mut self,
        index: usize,
        from: &SemanticId,
        to: &SemanticId,
    ) -> Result<(), OmhlError> {
        if let Some(target) = self.endpoint_of(to)? {
            validate_target_in_force(target.as_target()).map_err(|reason| {
                OmhlError::rule(reason.into(), &format!("/items/{index}/body/to"))
            })?;
        }
        super::transposition::check_adjustment_work_item_open(self, index, from)
    }

    /// Keeps the text of a refusal that names what was read, beside its code.
    pub(super) fn explain(
        &mut self,
        error: OmhlError,
        cause: String,
        next_step: String,
    ) -> OmhlError {
        self.notes.explanation = Some(Explanation { cause, next_step });

        error
    }

    pub(super) fn owner_override(&self) -> bool {
        self.origin == WriteOrigin::OwnerOverride
    }

    pub(super) fn is_merge_ci(&self) -> bool {
        self.origin == WriteOrigin::MergeCi
    }

    pub(super) fn endpoint_of(&mut self, id: &SemanticId) -> Result<Option<Endpoint>, OmhlError> {
        if let Some(node) = self.batch.get(id) {
            return Ok(Some(node.clone()));
        }
        let Some(view) = self.hexcore.get(self.tenant, id)? else {
            return Ok(None);
        };

        Ok(Some(Endpoint {
            type_name: view.type_name.as_str().to_owned(),
            kind: view
                .data
                .get("kind")
                .and_then(Value::as_str)
                .map(str::to_owned),
            work_item: view
                .data
                .get("work_item")
                .and_then(Value::as_str)
                .map(str::to_owned),
            force: (view.type_name.as_str() == "guideline")
                .then(|| force_of(&view.data).to_owned()),
            confirmer: premise_confirmer(view.type_name.as_str(), &view.data),
        }))
    }

    fn check_retirement(&mut self, index: usize, id: &SemanticId) -> Result<(), OmhlError> {
        let Some(current) = self.hexcore.get(self.tenant, id)? else {
            return Ok(());
        };
        let pointer = format!("/items/{index}/base");
        if current.type_name.as_str() == "guideline"
            && self.author.client != GUIDELINE_RETIRE_CLIENT
        {
            return Err(OmhlError::rule(
                RuleCode::GuidelineRetireByCommand,
                &pointer,
            ));
        }
        if current.type_name.as_str() == "decision-review" {
            return Err(OmhlError::rule(RuleCode::ReviewImmutable, &pointer));
        }
        if self.author.client != LOADER_CLIENT
            && !self.owner_override()
            && current.type_name.as_str() == "check"
        {
            return Err(OmhlError::rule(RuleCode::CheckLooseningRefused, &pointer));
        }

        Ok(())
    }

    fn current_check(&mut self, id: &SemanticId) -> Result<Option<NodeView>, OmhlError> {
        let current = self.hexcore.get(self.tenant, id)?;

        Ok(current.filter(|view| view.type_name.as_str() == "check"))
    }

    /// Revision de um node retirado seria reativação, que o `hexcore` ainda não suporta.
    fn check_reactivation(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        if node.base.is_none() || self.hexcore.get(self.tenant, node.id)?.is_some() {
            return Ok(());
        }
        let lineage = Lineage::Node(node.id.clone());
        let revisions = self.hexcore.lineage_records(self.tenant, &lineage)?;

        match revisions.last() {
            Some(last) if last.retired => {
                Err(node.error(RuleCode::ReactivationUnsupported, "base"))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn probe_once(&mut self) -> &Result<ProbeOutcome, ProbeError> {
        let probe = self.probe;

        self.probed.get_or_insert_with(|| probe.probe())
    }

    pub(super) fn probe_index_tree_once(&mut self) -> &Result<ProbeOutcome, ProbeError> {
        let probe = self.probe;

        self.probed_index_tree
            .get_or_insert_with(|| probe.probe_tree(TreeSource::Index))
    }
}
