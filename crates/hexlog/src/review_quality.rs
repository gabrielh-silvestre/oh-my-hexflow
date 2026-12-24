//! What the recorded reviews say about the decisions.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::decision::evidence_sources;
use crate::review_state::{Review, counting_review};

const REVIEWED_CONTEXTS: usize = 10;
const WARNED_DECISIONS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handled {
    Corrected,
    Retired,
    TakenToOwner,
}

fn text<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    data.get(key).and_then(Value::as_str)
}

fn failed_of(data: &Value) -> BTreeSet<&str> {
    data.get("failed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

pub fn judged<'a>(review: &Review<'a>) -> Option<&'a str> {
    text(review.data, "judged")
}

/// The first review is the one that measures the sources.
pub fn first_review<'r, 'a>(reviews: &'r [Review<'a>]) -> Option<&'r Review<'a>> {
    reviews.iter().min_by_key(|review| review.seq)
}

/// The latest negative review; with one, the decision is a warned decision.
pub fn latest_negative<'r, 'a>(reviews: &'r [Review<'a>]) -> Option<&'r Review<'a>> {
    reviews
        .iter()
        .filter(|review| text(review.data, "verdict") == Some("unsupported"))
        .max_by_key(|review| review.seq)
}

/// Approved later, over another revision or after a cited fact changed.
pub fn is_corrected(negative: &Review<'_>, reviews: &[Review<'_>], cited_changes: &[u64]) -> bool {
    counting_review(reviews).is_some_and(|latest| {
        latest.seq > negative.seq
            && text(latest.data, "verdict") == Some("supported")
            && (judged(latest) != judged(negative)
                || cited_changes
                    .iter()
                    .any(|at| *at > negative.seq && *at < latest.seq))
    })
}

/// One way for each decision, so that the count never passes the warned decisions.
pub fn handled(corrected: bool, retired: bool, taken_to_owner: bool) -> Option<Handled> {
    match (corrected, retired, taken_to_owner) {
        (true, _, _) => Some(Handled::Corrected),
        (false, true, _) => Some(Handled::Retired),
        (false, false, true) => Some(Handled::TakenToOwner),
        (false, false, false) => None,
    }
}

/// The evidence entries of the judged revision and how many of them the review failed.
pub fn source_counts(review: &Review<'_>, judged_data: &Value) -> (usize, usize) {
    let failed = failed_of(review.data);
    let sources = evidence_sources(judged_data);
    let count = sources
        .iter()
        .filter(|source| source.is_some_and(|source| failed.contains(source)))
        .count();

    (sources.len(), count)
}

/// Below 8 in 10 handled, once there is enough to judge it.
pub fn handling_below_target(reviewed_contexts: usize, warned: usize, handled: usize) -> bool {
    reviewed_contexts >= REVIEWED_CONTEXTS
        && warned >= WARNED_DECISIONS
        && handled * 10 < warned * 8
}

#[cfg(test)]
mod tests;
