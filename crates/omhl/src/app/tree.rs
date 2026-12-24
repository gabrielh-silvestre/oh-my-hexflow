use std::collections::{HashMap, HashSet};

use hexcore::{FieldName, Lineage, Scalar, SemanticId};
use serde::Serialize;
use serde_json::{Value, json};

use super::engine::Engine;
use super::error::AppError;
use super::read::nodes_matching;
use crate::guidance::Guidance;
use crate::workflow::division::{ChildState, Division, Nesting, decode_division};

const UNKNOWN_ITEM_GUIDANCE: Guidance = Guidance {
    cause: "work item not found",
    next_step: "run `omhl tree` to list sprints or `omhl list --type work-item` to list all work items",
};

#[derive(Debug, Clone, Serialize)]
struct TreeSummary {
    total: usize,
    delivered: usize,
    failed_delivery: usize,
    ready: Vec<String>,
    waiting_for: Vec<String>,
    pending: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct TreeNode {
    id: String,
    title: String,
    state: ChildState,
    waits_for: Vec<String>,
    amendment: Option<String>,
    children: Vec<TreeNode>,
}

#[derive(Debug, Clone, Serialize)]
struct RemovedChild {
    id: String,
    title: String,
    state: ChildState,
    parent: String,
    amendment: String,
    reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct SprintEntry {
    id: String,
    title: String,
    state: ChildState,
    summary: TreeSummary,
}

struct AmendmentDiff {
    added: HashMap<String, String>,
    removed: Vec<(String, String, String)>,
}

impl Engine<'_> {
    pub(super) fn tree(&mut self, id: Option<&str>, all: bool) -> Result<Value, AppError> {
        let nesting = self.omhl.nesting(&self.tenant)?;
        match id {
            Some(target_id) => self.tree_for_item(&nesting, target_id),
            None => self.tree_sprint_list(&nesting, all),
        }
    }

    fn tree_sprint_list(&self, nesting: &Nesting, all: bool) -> Result<Value, AppError> {
        let mut sprints = Vec::new();
        let mut closed = 0usize;

        for id in nesting.top_parents() {
            let state = nesting.state(id);
            let is_closed = matches!(
                state,
                ChildState::Delivered | ChildState::FailedDelivery | ChildState::Abandoned
            );
            if is_closed {
                closed += 1;
                if !all {
                    continue;
                }
            }
            let summary =
                build_summary(nesting, id).expect("top_parents only yields items with a division");
            sprints.push(SprintEntry {
                id: id.to_owned(),
                title: item_title(nesting, id),
                state,
                summary,
            });
        }

        Ok(json!({ "sprints": sprints, "closed": closed }))
    }

    fn tree_for_item(&mut self, nesting: &Nesting, id: &str) -> Result<Value, AppError> {
        if nesting.node(id).is_none() && nesting.parent(id).is_none() {
            return Err(AppError::refusal(
                "work-item-not-found",
                "/id",
                UNKNOWN_ITEM_GUIDANCE,
            ));
        }

        let mut path: Vec<String> = nesting
            .ancestor_chain(id)
            .into_iter()
            .map(str::to_owned)
            .collect();
        path.reverse();

        let summary = build_summary(nesting, id);
        let waited_by: Vec<String> = nesting
            .waited_by(id)
            .into_iter()
            .map(str::to_owned)
            .collect();

        let mut root_amendment = None;
        if let Some(parent_id) = nesting.parent(id)
            && nesting
                .division(parent_id)
                .and_then(|div| div.amendment.as_ref())
                .is_some()
        {
            let diff = self.parent_amendment_diff(nesting, parent_id)?;
            root_amendment = diff.added.get(id).cloned();
        }

        let mut removed = Vec::new();
        let item = self.build_tree_node(nesting, id, root_amendment, &mut removed)?;

        Ok(json!({
            "path": path,
            "summary": summary,
            "item": item,
            "waited_by": waited_by,
            "removed": removed,
        }))
    }

    fn build_tree_node(
        &mut self,
        nesting: &Nesting,
        id: &str,
        amendment: Option<String>,
        removed: &mut Vec<RemovedChild>,
    ) -> Result<TreeNode, AppError> {
        let mut children = Vec::new();
        if let Some(division) = nesting.division(id) {
            let added = if division.amendment.is_some() {
                let diff = self.parent_amendment_diff(nesting, id)?;
                if !diff.removed.is_empty() {
                    let reasons = self.spec_stale_reasons(id)?;
                    for (child_id, title, am) in diff.removed {
                        let reason = reasons.get(&am).cloned();
                        removed.push(RemovedChild {
                            id: child_id.clone(),
                            title,
                            state: nesting.state(&child_id),
                            parent: id.to_owned(),
                            amendment: am,
                            reason,
                        });
                    }
                }
                diff.added
            } else {
                HashMap::new()
            };

            for child in &division.children {
                let child_amendment = added.get(&child.id).cloned();
                children.push(self.build_tree_node(
                    nesting,
                    &child.id,
                    child_amendment,
                    removed,
                )?);
            }
        }

        Ok(TreeNode {
            id: id.to_owned(),
            title: item_title(nesting, id),
            state: nesting.state(id),
            waits_for: nesting
                .waits_for(id)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            amendment,
            children,
        })
    }

    fn parent_amendment_diff(
        &mut self,
        nesting: &Nesting,
        parent_id: &str,
    ) -> Result<AmendmentDiff, AppError> {
        let Ok(semantic_id) = SemanticId::parse(parent_id) else {
            return Ok(AmendmentDiff {
                added: HashMap::new(),
                removed: Vec::new(),
            });
        };
        let mut revisions = self
            .omhl
            .lineage_records(&self.tenant, &Lineage::Node(semantic_id))?;
        revisions.retain(|rev| rev.seq <= nesting.head.seq);
        revisions.sort_by_key(|rev| rev.seq);

        let current_ids: HashSet<&str> = nesting
            .division(parent_id)
            .map(|div| div.children.iter().map(|c| c.id.as_str()).collect())
            .unwrap_or_default();

        let mut added: HashMap<String, String> = HashMap::new();
        let mut removed: Vec<(String, String, String)> = Vec::new();
        let mut prev_div: Option<Division> = None;

        for rev in revisions {
            let Some(div) = rev.data.as_ref().and_then(decode_division) else {
                continue;
            };
            if let Some(prev) = &prev_div
                && let Some(am) = &div.amendment
                && prev.amendment.as_ref() != Some(am)
            {
                let prev_ids: HashSet<&str> = prev.children.iter().map(|c| c.id.as_str()).collect();
                let next_ids: HashSet<&str> = div.children.iter().map(|c| c.id.as_str()).collect();

                for child in &div.children {
                    if !prev_ids.contains(child.id.as_str()) {
                        added.insert(child.id.clone(), am.clone());
                        removed.retain(|(rid, _, _)| rid != &child.id);
                    }
                }
                for child in &prev.children {
                    if !next_ids.contains(child.id.as_str())
                        && !current_ids.contains(child.id.as_str())
                    {
                        removed.retain(|(rid, _, _)| rid != &child.id);
                        removed.push((child.id.clone(), child.title.clone(), am.clone()));
                        added.remove(&child.id);
                    }
                }
            }
            prev_div = Some(div);
        }

        Ok(AmendmentDiff { added, removed })
    }

    fn spec_stale_reasons(&mut self, parent_id: &str) -> Result<HashMap<String, String>, AppError> {
        let where_eq = vec![
            (
                FieldName::parse("work_item")?,
                Scalar::Str(parent_id.to_owned()),
            ),
            (
                FieldName::parse("resolution")?,
                Scalar::Str("spec-stale".to_owned()),
            ),
        ];
        let divergences = nodes_matching(&mut self.omhl, &self.tenant, "divergence", where_eq)?;
        let mut reasons = HashMap::new();
        for div in divergences {
            if let (Some(am), Some(text)) = (
                div.data.get("amendment").and_then(Value::as_str),
                div.data.get("text").and_then(Value::as_str),
            ) {
                reasons.insert(am.to_owned(), text.to_owned());
            }
        }
        Ok(reasons)
    }
}

fn item_title(nesting: &Nesting, id: &str) -> String {
    if let Some(node) = nesting.node(id)
        && let Some(title) = node.data.get("title").and_then(Value::as_str)
    {
        return title.to_owned();
    }
    if let Some(parent_id) = nesting.parent(id)
        && let Some(div) = nesting.division(parent_id)
        && let Some(child) = div.children.iter().find(|c| c.id == id)
    {
        return child.title.clone();
    }
    String::new()
}

fn build_summary(nesting: &Nesting, id: &str) -> Option<TreeSummary> {
    let division = nesting.division(id)?;
    let total = division.children.len();
    let mut delivered = 0usize;
    let mut failed_delivery = 0usize;
    let mut pending = Vec::new();
    let mut ready = Vec::new();

    let item_open_and_unblocked =
        nesting.state(id) == ChildState::Open && nesting.waits_for(id).is_empty();

    for child in &division.children {
        match nesting.state(&child.id) {
            ChildState::Delivered => delivered += 1,
            ChildState::FailedDelivery => failed_delivery += 1,
            ChildState::Abandoned => {}
            ChildState::Reserved | ChildState::Open => {
                pending.push(child.id.clone());
                if item_open_and_unblocked && nesting.waits_for(&child.id).is_empty() {
                    ready.push(child.id.clone());
                }
            }
        }
    }

    let waiting_for = if ready.is_empty() {
        let mut seen = HashSet::new();
        let mut waits = Vec::new();
        for dep in nesting.waits_for(id) {
            if seen.insert(dep) {
                waits.push(dep.to_owned());
            }
        }
        for child_id in &pending {
            for dep in nesting.waits_for(child_id) {
                if seen.insert(dep) {
                    waits.push(dep.to_owned());
                }
            }
        }
        waits
    } else {
        Vec::new()
    };

    Some(TreeSummary {
        total,
        delivered,
        failed_delivery,
        ready,
        waiting_for,
        pending,
    })
}
