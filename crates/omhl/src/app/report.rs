use hexcore::{
    FieldName, NodeView, Origin, RelationQuery, RelationTypeName, RelationView, Scalar, SemanticId,
    TenantId,
};
use serde_json::{Value, json};

use super::engine::{Engine, parse_at};
use super::error::AppError;
use super::output;
use super::read::{all_nodes, nodes_matching};
use crate::facade::Omhl;
use crate::gate::QuestionClass;
use crate::ports::workflow::read_policy;
use crate::workflow::config::WorkflowConfig;
use crate::workflow::gap::{
    Answerer, Edge, Fact, GapFacts, GapState, Support, answered_by, gap_state,
};
use crate::workflow::recurrence::{Premise, recurrences};
use crate::workflow::retro::{
    DeliveryFailure, DivergenceFact, FailedQuestion, GapFact, GateOverride, RetroAbandonment,
    RetroFacts, retro_with_abandonment,
};

const GAP_RELATIONS: [&str; 3] = ["answers", "supports", "contradicts"];

fn gate_override(data: &Value) -> Option<GateOverride> {
    let gate = &data["gate"];
    if gate["forced"] != true {
        return None;
    }

    Some(GateOverride {
        note: gate["note"].as_str()?.to_owned(),
        overridden: gate["overridden"]
            .as_array()?
            .iter()
            .filter_map(|label| label.as_str().map(str::to_owned))
            .collect(),
    })
}

fn delivery_failure(data: &Value) -> Option<DeliveryFailure> {
    let recorded = &data["delivery_failure"];
    let failed = recorded["failed"]
        .as_array()?
        .iter()
        .map(|question| {
            let class = match question["class"].as_str()? {
                "refuse" => QuestionClass::Refuse,
                "warn" => QuestionClass::Warn,
                _ => return None,
            };

            Some(FailedQuestion {
                label: question["label"].as_str()?.to_owned(),
                class,
            })
        })
        .collect::<Option<Vec<_>>>()?;

    Some(DeliveryFailure {
        note: recorded["note"].as_str()?.to_owned(),
        failed,
    })
}

pub(super) fn abandonment(data: &Value) -> Option<RetroAbandonment> {
    let abandonment = &data["abandonment"];

    Some(RetroAbandonment {
        reason: abandonment["reason"].as_str()?.to_owned(),
        note: abandonment["note"].as_str()?.to_owned(),
    })
}

impl Engine<'_> {
    pub(super) fn report_answers(&mut self, work_item: Option<&str>) -> Result<Value, AppError> {
        let Some(raw_id) = work_item else {
            let gaps = nodes_matching(&mut self.omhl, &self.tenant, "gap", Vec::new())?;
            let (premises, facts) = self.load_gap_facts()?;
            let entries: Vec<Value> = gaps
                .iter()
                .map(|gap| gap_entry(&facts, &premises, gap))
                .collect();

            return Ok(json!({ "gaps": entries }));
        };

        let id = parse_at(SemanticId::parse, raw_id, "/work_item")?;
        self.omhl.find_work_item(&self.tenant, &id)?;
        let config = match self.project_root.as_deref() {
            Some(root) => read_policy(root)?,
            None => WorkflowConfig::default(),
        };
        let answer_facts = self.omhl.owner_answer_facts(&self.tenant, &id)?;
        let gaps = nodes_matching(
            &mut self.omhl,
            &self.tenant,
            "gap",
            work_item_filter(id.as_str())?,
        )?;
        let (premises, facts) = self.load_gap_facts()?;
        let entries: Vec<Value> = gaps
            .iter()
            .map(|gap| gap_entry(&facts, &premises, gap))
            .collect();

        let gap_count = gaps.len();
        let max_gaps = config.nesting.max_gaps;
        let gap_limit_enabled = max_gaps > 0;
        let gap_limit_exceeded = gap_limit_enabled && gap_count > max_gaps as usize;
        let min_owner_answers = config.nesting.min_owner_answers;
        let answers_enabled = min_owner_answers > 0;

        Ok(json!({
            "gaps": entries,
            "gap_limit": {
                "count": gap_count,
                "max_gaps": max_gaps,
                "enabled": gap_limit_enabled,
                "exceeded": gap_limit_exceeded,
            },
            "owner_answers": {
                "count": answer_facts.count,
                "min_owner_answers": min_owner_answers,
                "enabled": answers_enabled,
                "release": answer_facts.release,
            }
        }))
    }

    pub(super) fn report_retro(&mut self, work_item: &str) -> Result<Value, AppError> {
        let id = parse_at(SemanticId::parse, work_item, "/work_item")?;
        let facts = self.retro_facts(&id, false)?;
        let node = self.omhl.find_work_item(&self.tenant, &id)?;
        let report = retro_with_abandonment(&facts, abandonment(&node.data));

        Ok(json!({ "retro": output::retro(report.as_ref()) }))
    }

    /// Os fatos da retro não dependem do fechamento: o `close` os lê antes de gravar.
    /// `always_retro` lê também as emendas de um fechamento que sempre terá retro e ainda não gravou o motivo.
    pub(super) fn retro_facts(
        &mut self,
        work_item: &SemanticId,
        always_retro: bool,
    ) -> Result<RetroFacts, AppError> {
        let node = self.omhl.find_work_item(&self.tenant, work_item)?;
        let filter = work_item_filter(work_item.as_str())?;
        let divergences: Vec<DivergenceFact> =
            nodes_matching(&mut self.omhl, &self.tenant, "divergence", filter.clone())?
                .iter()
                .filter_map(divergence_fact)
                .collect();
        let gap_nodes = nodes_matching(&mut self.omhl, &self.tenant, "gap", filter)?;
        let (_, facts) = self.load_gap_facts()?;
        let gaps: Vec<GapFact> = gap_nodes
            .iter()
            .map(|gap| GapFact {
                id: gap.id.as_str().to_owned(),
                state: gap_state(&facts, gap.id.as_str()),
                answered_by: answered_by(&facts, gap.id.as_str()),
            })
            .collect();

        let gate_override = gate_override(&node.data);
        let delivery_failure = delivery_failure(&node.data);
        let has_retro = !divergences.is_empty()
            || gate_override.is_some()
            || delivery_failure.is_some()
            || always_retro
            || gaps.iter().any(|gap| {
                matches!(
                    gap.state,
                    GapState::Answered {
                        support: Support::None,
                        ..
                    }
                )
            });
        // Sem retro a pasta de spec e o `workflow.toml` não são lidos: o `close` não depende deles.
        let amendment_files = if has_retro {
            self.amendment_files(work_item.as_str())?
        } else {
            Vec::new()
        };

        Ok(RetroFacts {
            divergences,
            gaps,
            amendment_files,
            gate_override,
            delivery_failure,
        })
    }

    pub(super) fn report_recurrences(&mut self, min: Option<u32>) -> Result<Value, AppError> {
        let min = match min {
            Some(min) => min,
            None => self.default_promotion_min()?,
        };
        let premises: Vec<Premise> = all_nodes(&mut self.omhl, &self.tenant, "premise")?
            .iter()
            .filter_map(recurrence_premise)
            .collect();
        let directives: Vec<String> = all_nodes(&mut self.omhl, &self.tenant, "guideline")?
            .iter()
            .filter_map(|view| text_field(view, "text"))
            .collect();
        let groups: Vec<Value> = recurrences(&premises, &directives, min)
            .into_iter()
            .map(|group| {
                json!({
                    "kind": group.kind,
                    "text": group.text,
                    "work_items": group.work_items,
                    "premises": group.premises,
                })
            })
            .collect();

        Ok(json!({ "min": min, "recurrences": groups }))
    }

    fn default_promotion_min(&self) -> Result<u32, AppError> {
        let config = match self.project_root.as_deref() {
            Some(root) => read_policy(root)?,
            None => WorkflowConfig::default(),
        };

        Ok(config.promotion.min_work_items)
    }

    pub(super) fn load_gap_facts(&mut self) -> Result<(Vec<NodeView>, GapFacts), AppError> {
        let premises = all_nodes(&mut self.omhl, &self.tenant, "premise")?;
        let guidelines = all_nodes(&mut self.omhl, &self.tenant, "guideline")?;
        let mut relations = Vec::new();
        for name in GAP_RELATIONS {
            let query = RelationQuery {
                relation_type: Some(RelationTypeName::parse(name)?),
                from: None,
                to: None,
                include_retired: false,
            };
            relations.extend(self.omhl.relations(&self.tenant, &query)?);
        }
        let facts = gap_facts(
            &mut self.omhl,
            &self.tenant,
            &premises,
            &guidelines,
            &relations,
        )?;

        Ok((premises, facts))
    }
}

pub(super) fn work_item_filter(work_item: &str) -> Result<Vec<(FieldName, Scalar)>, AppError> {
    Ok(vec![(
        FieldName::parse("work_item")?,
        Scalar::Str(work_item.to_owned()),
    )])
}

fn divergence_fact(view: &NodeView) -> Option<DivergenceFact> {
    Some(DivergenceFact {
        id: view.id.as_str().to_owned(),
        kind: text_field(view, "kind")?,
        resolution: text_field(view, "resolution")?,
        amendment: text_field(view, "amendment"),
    })
}

fn gap_facts(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    premises: &[NodeView],
    guidelines: &[NodeView],
    relations: &[RelationView],
) -> Result<GapFacts, AppError> {
    let mut nodes: Vec<Fact> = Vec::new();
    for view in premises {
        nodes.push(tenant_fact(view, false));
    }
    for view in guidelines {
        let loader = omhl.is_loader_guideline(tenant, &view.id, &view.data)?;
        nodes.push(tenant_fact(view, loader));
    }
    for relation in relations {
        for (id, origin) in [
            (&relation.from, relation.from_origin),
            (&relation.to, relation.to_origin),
        ] {
            if origin == Origin::Native {
                nodes.push(Fact {
                    id: id.as_str().to_owned(),
                    type_name: "guideline".to_owned(),
                    native: true,
                    loader: false,
                    data: Value::Null,
                });
            }
        }
    }
    let edges = relations
        .iter()
        .map(|relation| Edge {
            relation: relation.relation_type.as_str().to_owned(),
            from: relation.from.as_str().to_owned(),
            to: relation.to.as_str().to_owned(),
        })
        .collect();

    Ok(GapFacts { nodes, edges })
}

fn tenant_fact(view: &NodeView, loader: bool) -> Fact {
    Fact {
        id: view.id.as_str().to_owned(),
        type_name: view.type_name.as_str().to_owned(),
        native: false,
        loader,
        data: view.data.clone(),
    }
}

fn gap_entry(facts: &GapFacts, premises: &[NodeView], gap: &NodeView) -> Value {
    let state = gap_state(facts, gap.id.as_str());
    let mut entry = json!({ "id": gap.id, "state": state_name(state) });
    if let Some(work_item) = gap.data.get("work_item") {
        entry["work_item"] = work_item.clone();
    }
    let answering = answered_by(facts, gap.id.as_str())
        .and_then(|id| premises.iter().find(|premise| premise.id.as_str() == id));
    if let Some(premise) = answering {
        entry["answered_by"] = json!(premise.id);
        entry["author"] = output::author(&premise.author);
    }
    if let GapState::Answered { by, support } = state {
        entry["answerer"] = json!(match by {
            Answerer::Human => "human",
            Answerer::Critic => "critic",
            Answerer::Solo => "solo",
            Answerer::Autonomous => "autonomous",
        });
        entry["no_criterion"] = json!(support == Support::None);
        if let Support::Fact(basis) = support {
            entry["fact"] = json!(basis.as_str());
        }
    }

    entry
}

pub(super) fn state_name(state: GapState) -> &'static str {
    match state {
        GapState::Open => "open",
        GapState::Answered { .. } => "answered",
        GapState::NeedsHuman => "needs-human",
    }
}

fn recurrence_premise(view: &NodeView) -> Option<Premise> {
    Some(Premise {
        id: view.id.as_str().to_owned(),
        kind: text_field(view, "kind")?,
        text: text_field(view, "text")?,
        work_item: text_field(view, "work_item")?,
    })
}

fn text_field(view: &NodeView, field: &str) -> Option<String> {
    view.data.get(field)?.as_str().map(str::to_owned)
}
