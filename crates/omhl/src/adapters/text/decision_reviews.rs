use serde_json::Value;

use super::base::{Entry, Profile, Region, Shape, Specialization};
use super::doc::{Fact, Line, items, joined, text};
use super::error;
use super::vocab::{NONE, State, counted};

const COUNTS: [(&str, &str); 8] = [
    ("decisions", "decisions"),
    ("supported", "supported"),
    ("unsupported", "unsupported"),
    ("stale", "stale"),
    ("missing", "missing"),
    ("not_reviewable", "not reviewable"),
    ("judged_sources", "judged sources"),
    ("failed_sources", "failed sources"),
];
const TOTAL_COUNTS: [(&str, &str); 4] = [
    ("facts", "facts"),
    ("warnings", "warned decisions"),
    ("blind_sources", "blind sources"),
    ("blind_disagreements", "blind disagreements"),
];
const HANDLED: [(&str, &str); 3] = [
    ("corrected", "handled by correction"),
    ("retired", "handled by retirement"),
    ("taken_to_owner", "handled by the owner"),
];

const fn count_of(parent: &'static str, key: &'static str) -> Entry {
    Entry::new(Region::Data, key, Shape::Literal)
        .under(parent)
        .optional()
}

pub static PROFILE: Profile = Profile {
    label: "report decision-reviews",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "rigor", Shape::Closed),
        count_of("work_items", "work_item"),
        count_of("work_items", "to_review"),
        count_of("work_items", "decisions"),
        count_of("work_items", "supported"),
        count_of("work_items", "unsupported"),
        count_of("work_items", "stale"),
        count_of("work_items", "missing"),
        count_of("work_items", "not_reviewable"),
        count_of("work_items", "judged_sources"),
        count_of("work_items", "failed_sources"),
        count_of("totals", "decisions"),
        count_of("totals", "supported"),
        count_of("totals", "unsupported"),
        count_of("totals", "stale"),
        count_of("totals", "missing"),
        count_of("totals", "not_reviewable"),
        count_of("totals", "judged_sources"),
        count_of("totals", "failed_sources"),
        count_of("totals", "facts"),
        count_of("totals", "warnings"),
        count_of("totals", "blind_sources"),
        count_of("totals", "blind_disagreements"),
        count_of("totals", "shown"),
        count_of("handled", "corrected"),
        count_of("handled", "retired"),
        count_of("handled", "taken_to_owner"),
        count_of("shown", "decision-review-missing"),
        count_of("shown", "decision-review-stale"),
        count_of("shown", "decision-review-unsupported"),
        count_of("shown", "excerpt-line-differs"),
        Entry::new(Region::Data, "code", Shape::Closed)
            .under("notices")
            .optional(),
        Entry::new(Region::Data, "hint", Shape::Closed)
            .under("notices")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub struct DecisionReviews;

impl Specialization for DecisionReviews {
    fn profile(&self) -> &'static Profile {
        &PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        vec![
            format!("rigor {}", text(value, "rigor")),
            counted(items(value, "work_items").count(), "work item"),
        ]
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        let work_items = items(value, "work_items").map(|work| {
            let mut facts = count_facts(work, &COUNTS);
            facts.push(fact("to review", or_none(joined(work, "to_review"))));
            Line::Node {
                depth: 0,
                id: text(work, "work_item"),
                facts,
            }
        });
        let totals = &value["totals"];
        let mut facts = count_facts(totals, &COUNTS);
        facts.extend(count_facts(totals, &TOTAL_COUNTS));
        facts.extend(count_facts(&totals["handled"], &HANDLED));
        match totals["shown"].as_object() {
            Some(shown) => facts.extend(
                shown
                    .iter()
                    .map(|(code, times)| fact("shown", format!("{code} {times}"))),
            ),
            None => facts.push(fact("shown", text(totals, "shown"))),
        }

        work_items
            .chain([Line::Node {
                depth: 0,
                id: "totals".to_owned(),
                facts,
            }])
            .collect()
    }

    fn extras(&self, value: &Value) -> Vec<Line> {
        items(value, "notices")
            .map(|notice| Line::Note {
                state: State::Warning,
                text: format!("{}: {}", text(notice, "code"), text(notice, "hint")),
            })
            .collect()
    }
}

fn count_facts(value: &Value, keys: &[(&str, &'static str)]) -> Vec<Fact> {
    keys.iter()
        .map(|(key, label)| fact(label, value[*key].to_string()))
        .collect()
}

fn fact(label: &'static str, shown: String) -> Fact {
    Fact {
        label,
        agent: format!("{label} {shown}"),
        human: shown,
    }
}

fn or_none(joined: String) -> String {
    match joined.is_empty() {
        true => NONE.to_owned(),
        false => joined,
    }
}
