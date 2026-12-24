use serde_json::Value;

use crate::FACT_NAMESPACE;
use crate::decision::evidence_sources;
use crate::gap::{confirmer, is_person_confirmer};

/// A recorded review of one decision.
pub struct Review<'a> {
    pub id: &'a str,
    pub seq: u64,
    pub data: &'a Value,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReviewState<'a> {
    Missing,
    Stale,
    Supported,
    Unsupported {
        review: &'a str,
        failed: Vec<&'a str>,
    },
}

/// Blind reviews only measure the reviewer, so they never count.
pub fn counting_review<'r, 'a>(reviews: &'r [Review<'a>]) -> Option<&'r Review<'a>> {
    reviews
        .iter()
        .filter(|review| review.data.get("blind").and_then(Value::as_bool) != Some(true))
        .max_by_key(|review| review.seq)
}

/// `cited_changed_at` is the position of the latest record of the facts the decision cites.
pub fn review_state<'a>(
    record_id: &str,
    review: Option<&Review<'a>>,
    cited_changed_at: Option<u64>,
) -> ReviewState<'a> {
    let Some(review) = review else {
        return ReviewState::Missing;
    };
    let data = review.data;
    let judged = data.get("judged").and_then(Value::as_str);
    if judged != Some(record_id) || cited_changed_at.is_some_and(|at| at > review.seq) {
        return ReviewState::Stale;
    }
    if data.get("verdict").and_then(Value::as_str) == Some("supported") {
        return ReviewState::Supported;
    }
    let failed = data
        .get("failed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();

    ReviewState::Unsupported {
        review: review.id,
        failed,
    }
}

/// The fact ids among the evidence sources.
pub fn cited_facts(data: &Value) -> Vec<&str> {
    evidence_sources(data)
        .into_iter()
        .flatten()
        .filter(|source| {
            source
                .strip_prefix(FACT_NAMESPACE)
                .is_some_and(|rest| rest.starts_with('.'))
        })
        .collect()
}

/// A premise a person confirmed after the negative review shows the owner has seen it.
pub fn is_taken_to_owner(premise: &Value, premise_seq: u64, review_seq: u64) -> bool {
    premise.get("status").and_then(Value::as_str) == Some("confirmed")
        && confirmer(premise).is_some_and(is_person_confirmer)
        && premise_seq > review_seq
}
