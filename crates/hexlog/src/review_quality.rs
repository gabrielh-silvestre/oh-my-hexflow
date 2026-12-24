//! What the recorded reviews say about the decisions and about the reviewers.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::decision::evidence_sources;
use crate::review_state::{Review, counting_review};

/// How many of the latest complete contexts have to be clean before the rigor can loosen.
const CLEAN_CONTEXTS: usize = 10;
const BLIND_SOURCES: usize = 10;
/// At most one failed source in each 50 judged.
const SOURCES_PER_FAILURE: usize = 50;
const REVIEWED_CONTEXTS: usize = 10;
const WARNED_DECISIONS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handled {
    Corrected,
    Retired,
    TakenToOwner,
}

fn is_blind(review: &Review<'_>) -> bool {
    review.data.get("blind").and_then(Value::as_bool) == Some(true)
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

/// The position of the latest review that counts and failed a source.
pub fn latest_failure(reviews: &[Review<'_>]) -> Option<u64> {
    reviews
        .iter()
        .filter(|review| !is_blind(review) && !failed_of(review.data).is_empty())
        .map(|review| review.seq)
        .max()
}

pub fn judged<'a>(review: &Review<'a>) -> Option<&'a str> {
    text(review.data, "judged")
}

/// The first review that counts; it is the one that measures the sources.
pub fn first_review<'r, 'a>(reviews: &'r [Review<'a>]) -> Option<&'r Review<'a>> {
    reviews
        .iter()
        .filter(|review| !is_blind(review))
        .min_by_key(|review| review.seq)
}

/// The latest negative review that counts; with one, the decision is a warned decision.
pub fn latest_negative<'r, 'a>(reviews: &'r [Review<'a>]) -> Option<&'r Review<'a>> {
    reviews
        .iter()
        .filter(|review| !is_blind(review) && text(review.data, "verdict") == Some("unsupported"))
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

/// The review a blind one is compared with: the first that counts over the same record.
pub fn blind_reference<'r, 'a>(
    blind: &Review<'_>,
    reviews: &'r [Review<'a>],
) -> Option<&'r Review<'a>> {
    reviews
        .iter()
        .filter(|review| !is_blind(review) && judged(review) == judged(blind))
        .min_by_key(|review| review.seq)
}

pub fn blind_reviews<'r, 'a>(reviews: &'r [Review<'a>]) -> impl Iterator<Item = &'r Review<'a>> {
    reviews.iter().filter(|review| is_blind(review))
}

pub fn disagrees(blind: &Review<'_>, reference: &Review<'_>) -> bool {
    text(blind.data, "verdict") != text(reference.data, "verdict")
        || failed_of(blind.data) != failed_of(reference.data)
}

/// The quality of one context whose reviewable decisions all have a review.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompleteContext {
    pub first_review_seq: u64,
    pub judged_sources: usize,
    pub failed_sources: usize,
    pub blind_sources: usize,
    pub blind_disagreements: usize,
}

pub fn can_loosen(complete: &[CompleteContext]) -> bool {
    let mut latest = complete.to_vec();
    latest.sort_by_key(|context| std::cmp::Reverse(context.first_review_seq));
    let Some(latest) = latest.get(..CLEAN_CONTEXTS) else {
        return false;
    };

    latest.iter().all(|context| {
        context.failed_sources * SOURCES_PER_FAILURE <= context.judged_sources
            && context.blind_disagreements == 0
    }) && latest
        .iter()
        .map(|context| context.blind_sources)
        .sum::<usize>()
        >= BLIND_SOURCES
}

/// Below 8 in 10 handled, once there is enough to judge it.
pub fn handling_below_target(reviewed_contexts: usize, warned: usize, handled: usize) -> bool {
    reviewed_contexts >= REVIEWED_CONTEXTS
        && warned >= WARNED_DECISIONS
        && handled * 10 < warned * 8
}

#[cfg(test)]
mod tests;
