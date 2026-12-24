//! How much of the decisions of one context has to be reviewed: all of them, or a sample.

use std::collections::{BTreeMap, BTreeSet};

use hexcore::chain::sha256hex;
use serde_json::Value;

use crate::gap::{confirmer, is_person_confirmer};

/// The premise that loosens the rigor while a person keeps it confirmed.
pub const RIGOR_PREMISE: &str = "premises.decision-review-rigor-loosened";

/// Below this count the sample is every decision.
const SAMPLE_FLOOR: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rigor {
    Full,
    Sample,
}

/// `premise` is the current record of `RIGOR_PREMISE` and its position; a source that failed
/// in a review recorded after it brings the full review back.
pub fn rigor(premise: Option<(&Value, u64)>, latest_failure: Option<u64>) -> Rigor {
    let Some((data, seq)) = premise else {
        return Rigor::Full;
    };
    let loosened = data.get("status").and_then(Value::as_str) == Some("confirmed")
        && confirmer(data).is_some_and(is_person_confirmer);
    match loosened && latest_failure.is_none_or(|failed_at| failed_at < seq) {
        true => Rigor::Sample,
        false => Rigor::Full,
    }
}

/// One decision that may be sampled; no area means that it cites no file.
pub struct Candidate<'a> {
    pub id: &'a str,
    pub first_record_id: String,
    pub author: String,
    pub areas: BTreeSet<String>,
}

/// The first two folder levels of a relative path; a file of the root gives `.`.
pub fn area(path: &str) -> String {
    let parts: Vec<&str> = path
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let folders: Vec<&str> = parts
        .iter()
        .take(parts.len().saturating_sub(1))
        .take(2)
        .copied()
        .collect();

    match folders.is_empty() {
        true => ".".to_owned(),
        false => folders.join("/"),
    }
}

/// The ids to review: each author and each area once, then filled up to 60 percent.
pub fn sample<'a>(candidates: &[Candidate<'a>]) -> BTreeSet<&'a str> {
    if candidates.len() < SAMPLE_FLOOR {
        return candidates.iter().map(|candidate| candidate.id).collect();
    }
    let ordered: BTreeMap<String, &Candidate<'a>> = candidates
        .iter()
        .map(|candidate| {
            let key = sha256hex(&candidate.first_record_id);
            (key.as_str().to_owned(), candidate)
        })
        .collect();

    let mut authors = BTreeSet::new();
    let mut areas = BTreeSet::new();
    let mut chosen = BTreeSet::new();
    for candidate in ordered.values() {
        let new_author = authors.insert(candidate.author.as_str());
        let own: Vec<Option<&str>> = match candidate.areas.is_empty() {
            true => vec![None],
            false => candidate
                .areas
                .iter()
                .map(|area| Some(area.as_str()))
                .collect(),
        };
        let mut new_area = false;
        for area in own {
            new_area |= areas.insert(area);
        }
        if new_author || new_area {
            chosen.insert(candidate.id);
        }
    }

    let target = (candidates.len() * 3).div_ceil(5);
    for candidate in ordered.values() {
        if chosen.len() >= target {
            break;
        }
        chosen.insert(candidate.id);
    }

    chosen
}

#[cfg(test)]
mod tests;
