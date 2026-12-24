//! Which decisions of one context have to be reviewed: a sample of them.

use std::collections::{BTreeMap, BTreeSet};

use hexcore::chain::sha256hex;

/// Below this count the sample is every decision.
const SAMPLE_FLOOR: usize = 4;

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
