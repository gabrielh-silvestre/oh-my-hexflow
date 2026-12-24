use std::collections::BTreeMap;

use hexcore::{Lineage, NodeView, RelationQuery, RelationTypeName, SemanticId};
use hexlog::decision::has_discarded;
use hexlog::review_state::{
    Review, ReviewState, cited_facts, counting_review, is_taken_to_owner, review_state,
};
use serde_json::{Value, json};

use super::engine::Engine;
use super::error::AppError;
use super::read::{all_nodes, nodes_matching};
use super::report::work_item_filter;

const MISSING: &str = "decision-review-missing";
const STALE: &str = "decision-review-stale";
const UNSUPPORTED: &str = "decision-review-unsupported";

const MISSING_HINT: &str = "ask omhl:verifier or a person to record a decision-review for it";
const STALE_HINT: &str =
    "the decision or a fact it cites changed after the review; ask for a new decision-review";
const UNSUPPORTED_HINT: &str = "correct the decision and ask for a new decision-review, retire it, or take it to the owner and record the confirmed premise that supports or contradicts it";

const OWNER_RELATIONS: [&str; 2] = ["supports", "contradicts"];

impl Engine<'_> {
    /// The warnings of the decisions of one work item; they hold nothing.
    pub(super) fn review_warnings(
        &mut self,
        work_item: &SemanticId,
    ) -> Result<Vec<Value>, AppError> {
        let filter = work_item_filter(work_item.as_str())?;
        let decisions: Vec<NodeView> =
            nodes_matching(&mut self.omhl, &self.tenant, "decision", filter)?
                .into_iter()
                .filter(|decision| has_discarded(&decision.data))
                .collect();
        if decisions.is_empty() {
            return Ok(Vec::new());
        }

        let reviews = all_nodes(&mut self.omhl, &self.tenant, "decision-review")?;
        let mut by_decision: BTreeMap<&str, Vec<Review<'_>>> = BTreeMap::new();
        for node in &reviews {
            if let Some(decision) = node.data.get("decision").and_then(Value::as_str) {
                by_decision.entry(decision).or_default().push(Review {
                    id: node.id.as_str(),
                    seq: node.seq,
                    data: &node.data,
                });
            }
        }

        let mut warnings = Vec::new();
        for decision in &decisions {
            let id = decision.id.as_str();
            let review = by_decision
                .get(id)
                .and_then(|reviews| counting_review(reviews));
            let changed_at = match review {
                Some(_) => self.cited_changed_at(&decision.data)?,
                None => None,
            };
            let warning = match review_state(decision.record_id.as_str(), review, changed_at) {
                ReviewState::Supported => continue,
                ReviewState::Missing => {
                    json!({"code": MISSING, "decision": id, "hint": MISSING_HINT})
                }
                ReviewState::Stale => json!({"code": STALE, "decision": id, "hint": STALE_HINT}),
                ReviewState::Unsupported {
                    review: review_id,
                    failed,
                } => {
                    let negative_at = review.map_or(0, |review| review.seq);
                    if self.taken_to_owner(&decision.id, negative_at)? {
                        continue;
                    }
                    json!({
                        "code": UNSUPPORTED,
                        "decision": id,
                        "review": review_id,
                        "failed": failed,
                        "hint": UNSUPPORTED_HINT,
                    })
                }
            };
            warnings.push(warning);
        }

        Ok(warnings)
    }

    fn cited_changed_at(&mut self, decision: &Value) -> Result<Option<u64>, AppError> {
        let mut latest = None;
        for source in cited_facts(decision) {
            let Ok(id) = SemanticId::parse(source) else {
                continue;
            };
            let records = self
                .omhl
                .lineage_records(&self.tenant, &Lineage::Node(id))?;
            latest = latest.max(records.iter().map(|record| record.seq).max());
        }

        Ok(latest)
    }

    fn taken_to_owner(&mut self, decision: &SemanticId, review_seq: u64) -> Result<bool, AppError> {
        for name in OWNER_RELATIONS {
            let query = RelationQuery {
                relation_type: Some(RelationTypeName::parse(name)?),
                from: None,
                to: Some(decision.clone()),
                include_retired: false,
            };
            for relation in self.omhl.relations(&self.tenant, &query)? {
                let Some(source) = self.omhl.get(&self.tenant, &relation.from)? else {
                    continue;
                };
                if source.type_name.as_str() == "premise"
                    && is_taken_to_owner(&source.data, source.seq, review_seq)
                {
                    return Ok(true);
                }
            }
        }

        Ok(false)
    }
}

/// One line for the hook: how many decisions of the work item have each warning.
pub(super) fn notice(work_item: &SemanticId, warnings: &[Value]) -> Option<String> {
    if warnings.is_empty() {
        return None;
    }
    let counts: Vec<String> = [MISSING, STALE, UNSUPPORTED]
        .iter()
        .filter_map(|code| {
            let count = warnings
                .iter()
                .filter(|warning| warning["code"] == *code)
                .count();
            (count > 0).then(|| format!("{code}: {count}"))
        })
        .collect();
    let work_item = work_item.as_str();

    Some(format!(
        "{work_item} has decision review warnings ({}); the branch creation goes on; see omhl report decision-reviews --work-item {work_item}",
        counts.join(", ")
    ))
}
