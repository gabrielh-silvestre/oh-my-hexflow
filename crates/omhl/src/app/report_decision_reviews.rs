//! `report decision-reviews`: the reviews of the decisions, per work item and in total; read-only.

use std::collections::{BTreeMap, BTreeSet};

use hexcore::{NodeView, SemanticId};
use hexlog::decision::has_discarded;
use hexlog::review_quality::{
    CompleteContext, Handled, blind_reference, blind_reviews, can_loosen, disagrees, first_review,
    handled, handling_below_target, is_corrected, judged, latest_negative, source_counts,
};
use hexlog::review_state::{Review, ReviewState, counting_review, review_state};
use hexlog::rigor::Rigor;
use serde_json::{Value, json};

use super::engine::{Engine, parse_at};
use super::error::AppError;
use super::read::all_nodes;
use super::review_warnings::reviews_by_decision;

const CAN_LOOSEN: &str = "review-rigor-can-loosen";
const BELOW_TARGET: &str = "review-handling-below-target";
const CAN_LOOSEN_HINT: &str = "the latest reviewed work items are clean; the owner may loosen the rigor to a sample by confirming premises.decision-review-rigor-loosened";
const BELOW_TARGET_HINT: &str = "less than 8 in 10 warned decisions were handled; the owner decides whether a negative review starts to hold the work";

/// The counts of one work item, and their sum for the project.
#[derive(Default)]
struct Counts {
    decisions: usize,
    supported: usize,
    unsupported: usize,
    stale: usize,
    missing: usize,
    not_reviewable: usize,
    judged_sources: usize,
    failed_sources: usize,
}

impl Counts {
    fn add(&mut self, more: &Counts) {
        self.decisions += more.decisions;
        self.supported += more.supported;
        self.unsupported += more.unsupported;
        self.stale += more.stale;
        self.missing += more.missing;
        self.not_reviewable += more.not_reviewable;
        self.judged_sources += more.judged_sources;
        self.failed_sources += more.failed_sources;
    }

    fn to_json(&self) -> Value {
        json!({
            "decisions": self.decisions,
            "supported": self.supported,
            "unsupported": self.unsupported,
            "stale": self.stale,
            "missing": self.missing,
            "not_reviewable": self.not_reviewable,
            "judged_sources": self.judged_sources,
            "failed_sources": self.failed_sources,
        })
    }
}

#[derive(Default)]
struct WorkItem {
    counts: Counts,
    to_review: Vec<String>,
    reviewable: Vec<NodeView>,
    /// Position of the earliest review that counts; `None` when nothing was reviewed.
    first_review: Option<u64>,
    blind_sources: usize,
    blind_disagreements: usize,
}

#[derive(Default)]
struct Warned {
    decisions: usize,
    corrected: usize,
    retired: usize,
    taken_to_owner: usize,
}

fn work_item_of(data: &Value) -> Option<String> {
    data.get("work_item")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

impl Engine<'_> {
    pub(super) fn report_decision_reviews(
        &mut self,
        work_item: Option<&str>,
    ) -> Result<Value, AppError> {
        let only = match work_item {
            Some(raw) => {
                let id = parse_at(SemanticId::parse, raw, "/work_item")?;
                self.omhl.find_work_item(&self.tenant, &id)?;
                Some(id.as_str().to_owned())
            }
            None => None,
        };
        let current: BTreeMap<String, NodeView> =
            all_nodes(&mut self.omhl, &self.tenant, "decision")?
                .into_iter()
                .map(|node| (node.id.as_str().to_owned(), node))
                .collect();
        let review_nodes = all_nodes(&mut self.omhl, &self.tenant, "decision-review")?;
        let by_decision = reviews_by_decision(&review_nodes);
        let facts = all_nodes(&mut self.omhl, &self.tenant, "fact")?.len();

        let mut work_items: BTreeMap<String, WorkItem> = BTreeMap::new();
        let mut warned = Warned::default();
        let ids: BTreeSet<&str> = current
            .keys()
            .map(String::as_str)
            .chain(by_decision.keys().copied())
            .collect();
        for id in ids {
            let reviews = by_decision.get(id).map_or(&[][..], Vec::as_slice);
            self.tally_decision(id, current.get(id), reviews, &mut work_items, &mut warned)?;
        }

        let rigor = self.review_rigor(&by_decision)?;
        for work in work_items.values_mut() {
            let required = self.required_decisions(rigor, &work.reviewable)?;
            for decision in &work.reviewable {
                let id = decision.id.as_str();
                let reviews = by_decision.get(id).map_or(&[][..], Vec::as_slice);
                let state = self.state_of(decision, reviews)?;
                if required.contains(id)
                    && matches!(state, ReviewState::Missing | ReviewState::Stale)
                {
                    work.to_review.push(id.to_owned());
                }
            }
        }

        Ok(report_json(
            rigor,
            &work_items,
            &warned,
            facts,
            only.as_deref(),
        ))
    }

    fn state_of<'a>(
        &mut self,
        decision: &NodeView,
        reviews: &[Review<'a>],
    ) -> Result<ReviewState<'a>, AppError> {
        let review = counting_review(reviews);
        let changed_at = match review {
            Some(_) => self.cited_changes(&decision.data)?.into_iter().max(),
            None => None,
        };

        Ok(review_state(
            decision.record_id.as_str(),
            review,
            changed_at,
        ))
    }

    /// Adds one decision, current or retired, to its work item and to the warned decisions.
    fn tally_decision(
        &mut self,
        id: &str,
        current: Option<&NodeView>,
        reviews: &[Review<'_>],
        work_items: &mut BTreeMap<String, WorkItem>,
        warned: &mut Warned,
    ) -> Result<(), AppError> {
        let id = SemanticId::parse(id)?;
        // A retired decision has no current view, and its reviews still measure the sources.
        let records = match reviews.is_empty() {
            true => Vec::new(),
            false => self.node_records(&id)?,
        };
        let data = current
            .map(|node| &node.data)
            .or_else(|| records.iter().rev().find_map(|record| record.data.as_ref()));
        let Some(work_item) = data.and_then(work_item_of) else {
            return Ok(());
        };
        let work = work_items.entry(work_item).or_default();
        let data_of = |record_id: Option<&str>| {
            records
                .iter()
                .find(|record| Some(record.record_id.as_str()) == record_id)
                .and_then(|record| record.data.as_ref())
        };

        if let Some(node) = current {
            work.counts.decisions += 1;
            if has_discarded(&node.data) {
                match self.state_of(node, reviews)? {
                    ReviewState::Supported => work.counts.supported += 1,
                    ReviewState::Unsupported { .. } => work.counts.unsupported += 1,
                    ReviewState::Stale => work.counts.stale += 1,
                    ReviewState::Missing => work.counts.missing += 1,
                }
                work.reviewable.push(node.clone());
            } else {
                work.counts.not_reviewable += 1;
            }
        }

        if let Some(first) = first_review(reviews) {
            work.first_review = Some(
                work.first_review
                    .map_or(first.seq, |seq| seq.min(first.seq)),
            );
            if let Some(judged_data) = data_of(judged(first)) {
                let (judged_sources, failed_sources) = source_counts(first, judged_data);
                work.counts.judged_sources += judged_sources;
                work.counts.failed_sources += failed_sources;
            }
        }

        let mut read_blind = BTreeSet::new();
        for blind in blind_reviews(reviews) {
            let Some(reference) = blind_reference(blind, reviews) else {
                continue;
            };
            if disagrees(blind, reference) {
                work.blind_disagreements += 1;
            }
            // Two blind readings of one record cover its sources once.
            if let Some(judged_data) = data_of(judged(blind))
                && read_blind.insert(judged(blind))
            {
                work.blind_sources += source_counts(blind, judged_data).0;
            }
        }

        if let Some(negative) = latest_negative(reviews) {
            let changes = match data_of(judged(negative)) {
                Some(judged_data) => self.cited_changes(judged_data)?,
                None => Vec::new(),
            };
            let corrected = is_corrected(negative, reviews, &changes);
            let taken_to_owner = current.is_some() && self.taken_to_owner(&id, negative.seq)?;
            warned.decisions += 1;
            match handled(corrected, current.is_none(), taken_to_owner) {
                Some(Handled::Corrected) => warned.corrected += 1,
                Some(Handled::Retired) => warned.retired += 1,
                Some(Handled::TakenToOwner) => warned.taken_to_owner += 1,
                None => {}
            }
        }

        Ok(())
    }
}

fn report_json(
    rigor: Rigor,
    work_items: &BTreeMap<String, WorkItem>,
    warned: &Warned,
    facts: usize,
    only: Option<&str>,
) -> Value {
    let mut totals = Counts::default();
    let mut blind_sources = 0;
    let mut blind_disagreements = 0;
    let mut reviewed = 0;
    let mut complete = Vec::new();
    for work in work_items.values() {
        totals.add(&work.counts);
        blind_sources += work.blind_sources;
        blind_disagreements += work.blind_disagreements;
        let Some(first_review_seq) = work.first_review else {
            continue;
        };
        reviewed += 1;
        if work.counts.missing == 0 {
            complete.push(CompleteContext {
                first_review_seq,
                judged_sources: work.counts.judged_sources,
                failed_sources: work.counts.failed_sources,
                blind_sources: work.blind_sources,
                blind_disagreements: work.blind_disagreements,
            });
        }
    }

    let handled = warned.corrected + warned.retired + warned.taken_to_owner;
    let mut notices = Vec::new();
    if rigor == Rigor::Full && can_loosen(&complete) {
        notices.push(json!({"code": CAN_LOOSEN, "hint": CAN_LOOSEN_HINT}));
    }
    if handling_below_target(reviewed, warned.decisions, handled) {
        notices.push(json!({"code": BELOW_TARGET, "hint": BELOW_TARGET_HINT}));
    }

    let entry = |id: &str, work: Option<&WorkItem>| {
        let empty = WorkItem::default();
        let work = work.unwrap_or(&empty);
        let mut entry = work.counts.to_json();
        entry["work_item"] = json!(id);
        entry["to_review"] = json!(work.to_review);
        entry
    };
    // A work item asked by name is shown even with no decision.
    let entries: Vec<Value> = match only {
        Some(id) => vec![entry(id, work_items.get(id))],
        None => work_items
            .iter()
            .map(|(id, work)| entry(id, Some(work)))
            .collect(),
    };

    let mut sums = totals.to_json();
    sums["facts"] = json!(facts);
    sums["warnings"] = json!(warned.decisions);
    sums["handled"] = json!({
        "corrected": warned.corrected,
        "retired": warned.retired,
        "taken_to_owner": warned.taken_to_owner,
    });
    sums["blind_sources"] = json!(blind_sources);
    sums["blind_disagreements"] = json!(blind_disagreements);

    json!({
        "rigor": match rigor {
            Rigor::Full => "full",
            Rigor::Sample => "sample",
        },
        "work_items": entries,
        "totals": sums,
        "notices": notices,
    })
}
