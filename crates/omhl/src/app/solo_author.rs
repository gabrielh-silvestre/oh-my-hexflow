use std::collections::HashMap;

use hexcore::{AppendItem, AppendRequest, ItemBody, Lineage, NodeView, RecordId, SemanticId};
use serde_json::Value;

use super::action::Caller;
use super::engine::Engine;
use super::error::AppError;
use crate::error::{OmhlError, RuleCode};
use crate::graphs::WORK_ITEM_TYPES;
use crate::guard::{CLAUDE, SOLO};

impl Engine<'_> {
    pub(super) fn resolve_solo_author(
        &mut self,
        caller: &Caller,
        parsed: &mut AppendRequest,
    ) -> Result<(), AppError> {
        if caller.client != "cli" || caller.agent != CLAUDE || caller.owner_override {
            return Ok(());
        }
        if parsed.items.is_empty() {
            return Ok(());
        }

        let mut batch_nodes: HashMap<SemanticId, Option<String>> = HashMap::new();
        let mut flow_cache: HashMap<String, bool> = HashMap::new();
        let mut authors = Vec::with_capacity(parsed.items.len());

        for item in &parsed.items {
            let (work_item, owner_exception) = self.item_scope(item, &mut batch_nodes)?;
            let is_solo = match work_item {
                Some(wi) if !owner_exception => self.is_solo_work_item(&wi, &mut flow_cache)?,
                _ => false,
            };
            authors.push(if is_solo { SOLO } else { CLAUDE });
        }

        parsed.author.agent = batch_author(&authors)?.to_owned();

        Ok(())
    }

    fn item_scope(
        &mut self,
        item: &AppendItem,
        batch_nodes: &mut HashMap<SemanticId, Option<String>>,
    ) -> Result<(Option<String>, bool), AppError> {
        match &item.body {
            ItemBody::Node {
                id,
                type_name,
                data,
            } => {
                if !is_planning_type(type_name.as_str()) {
                    batch_nodes.insert(id.clone(), None);
                    return Ok((None, false));
                }
                if let Some(base) = &item.base {
                    let stored = self.omhl.get(&self.tenant, id)?;
                    let work_item = stored
                        .as_ref()
                        .filter(|view| is_planning_type(view.type_name.as_str()))
                        .and_then(|view| work_item_of(&view.data));
                    let effective_work_item = work_item_of(data).or_else(|| work_item.clone());
                    batch_nodes.insert(id.clone(), effective_work_item);
                    let exception = type_name.as_str() == "divergence"
                        && stored
                            .as_ref()
                            .is_some_and(|view| is_owner_divergence_outcome(view, base, data));
                    return Ok((work_item, exception));
                }
                let work_item = work_item_of(data);
                batch_nodes.insert(id.clone(), work_item.clone());
                Ok((work_item, false))
            }
            ItemBody::Retirement {
                lineage: Lineage::Node(id),
            } => {
                let stored = self.omhl.get(&self.tenant, id)?;
                let work_item = stored
                    .as_ref()
                    .filter(|view| is_planning_type(view.type_name.as_str()))
                    .and_then(|view| work_item_of(&view.data));
                Ok((work_item, false))
            }
            ItemBody::Relation { from, .. }
            | ItemBody::Retirement {
                lineage: Lineage::Relation { from, .. },
            } => {
                let work_item = if let Some(in_batch) = batch_nodes.get(from) {
                    in_batch.clone()
                } else {
                    self.omhl
                        .get(&self.tenant, from)?
                        .filter(|view| is_planning_type(view.type_name.as_str()))
                        .and_then(|view| work_item_of(&view.data))
                };
                Ok((work_item, false))
            }
        }
    }

    fn is_solo_work_item(
        &mut self,
        work_item: &str,
        cache: &mut HashMap<String, bool>,
    ) -> Result<bool, AppError> {
        if let Some(&solo) = cache.get(work_item) {
            return Ok(solo);
        }
        let solo = match SemanticId::parse(work_item) {
            Ok(id) => self
                .omhl
                .get(&self.tenant, &id)?
                .filter(|view| WORK_ITEM_TYPES.contains(&view.type_name.as_str()))
                .is_some_and(|view| view.data.get("flow").and_then(Value::as_str) == Some("solo")),
            Err(_) => false,
        };
        cache.insert(work_item.to_owned(), solo);

        Ok(solo)
    }
}

fn batch_author(authors: &[&'static str]) -> Result<&'static str, OmhlError> {
    let first = authors[0];
    if let Some(index) = authors.iter().position(|&author| author != first) {
        return Err(OmhlError::rule(
            RuleCode::MixedAuthors,
            &format!("/items/{index}/body"),
        ));
    }

    Ok(first)
}

fn is_planning_type(type_name: &str) -> bool {
    matches!(
        type_name,
        "premise" | "gap" | "decision" | "divergence" | "fact"
    )
}

fn work_item_of(data: &Value) -> Option<String> {
    data.get("work_item")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn is_owner_divergence_outcome(current: &NodeView, base: &RecordId, revised: &Value) -> bool {
    let resolution = revised.get("resolution").and_then(Value::as_str);
    let current_evidence = evidence_slice(&current.data);
    let revised_evidence = evidence_slice(revised);

    current.type_name.as_str() == "divergence"
        && matches!(resolution, Some("accepted" | "spec-stale"))
        && current.record_id == *base
        && current.data.get("resolution").and_then(Value::as_str) == Some("open")
        && ["work_item", "source_ref", "kind", "text"]
            .iter()
            .all(|field| current.data.get(field) == revised.get(field))
        && revised_evidence.starts_with(current_evidence)
}

fn evidence_slice(data: &Value) -> &[Value] {
    data.get("evidence")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}
