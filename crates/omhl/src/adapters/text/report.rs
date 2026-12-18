use serde_json::Value;

use super::base::{Entry, Profile, Region, Shape, Specialization};
use super::doc::{Closing, Fact, Line, dash, field, items, joined, one_line, opt_text, text};
use super::error;
use super::vocab::{NONE, counted};

pub static ANSWERS_PROFILE: Profile = Profile {
    label: "report answers",
    nodes: None,
    success: &[
        Entry::new(Region::Data, "id", Shape::Literal)
            .under("gaps")
            .optional(),
        Entry::new(Region::Data, "state", Shape::Closed)
            .under("gaps")
            .optional(),
        Entry::new(Region::Data, "work_item", Shape::Literal)
            .under("gaps")
            .optional(),
        Entry::new(Region::Data, "answered_by", Shape::Literal)
            .under("gaps")
            .optional(),
        Entry::new(Region::Data, "answerer", Shape::Closed)
            .under("gaps")
            .optional(),
        Entry::new(Region::Data, "no_criterion", Shape::Derived)
            .under("gaps")
            .optional(),
        Entry::new(Region::Data, "fact", Shape::Closed)
            .under("gaps")
            .optional(),
        Entry::new(Region::Data, "count", Shape::Literal)
            .under("gap_limit")
            .optional(),
        Entry::new(Region::Data, "max_gaps", Shape::Literal)
            .under("gap_limit")
            .optional(),
        Entry::new(Region::Data, "enabled", Shape::Derived)
            .under("gap_limit")
            .optional(),
        Entry::new(Region::Data, "exceeded", Shape::Derived)
            .under("gap_limit")
            .optional(),
        Entry::new(Region::Data, "count", Shape::Literal)
            .under("owner_answers")
            .optional(),
        Entry::new(Region::Data, "min_owner_answers", Shape::Literal)
            .under("owner_answers")
            .optional(),
        Entry::new(Region::Data, "enabled", Shape::Derived)
            .under("owner_answers")
            .optional(),
        Entry::new(Region::Data, "release", Shape::Literal)
            .under("owner_answers")
            .optional(),
        Entry::new(Region::Data, "id", Shape::Literal)
            .under("release")
            .optional(),
        Entry::new(Region::Data, "by", Shape::Literal)
            .under("release")
            .optional(),
        Entry::new(Region::Data, "phrase", Shape::Literal)
            .under("release")
            .optional(),
        Entry::new(Region::Data, "reason", Shape::Literal)
            .under("release")
            .optional(),
        Entry::new(Region::Data, "answers", Shape::Literal)
            .under("release")
            .optional(),
        Entry::new(Region::Data, "min_owner_answers", Shape::Literal)
            .under("release")
            .optional(),
        Entry::new(Region::Data, "ambiguity", Shape::Literal)
            .under("release")
            .optional(),
        Entry::new(Region::Data, "ambiguity_limit", Shape::Literal)
            .under("release")
            .optional(),
        // Quem gravou a resposta não muda a decisão de quem lê o relatório.
        Entry::new(Region::Data, "agent", Shape::Noise)
            .under("author")
            .optional(),
        Entry::new(Region::Data, "client", Shape::Noise)
            .under("author")
            .optional(),
        Entry::new(Region::Data, "model", Shape::Noise)
            .under("author")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub static RECURRENCES_PROFILE: Profile = Profile {
    label: "report recurrences",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "min", Shape::Literal),
        Entry::new(Region::Data, "kind", Shape::Closed)
            .under("recurrences")
            .optional(),
        Entry::new(Region::Data, "text", Shape::Literal)
            .under("recurrences")
            .optional(),
        Entry::new(Region::Data, "work_items", Shape::Literal)
            .under("recurrences")
            .optional(),
        Entry::new(Region::Data, "premises", Shape::Literal)
            .under("recurrences")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub static RETRO_PROFILE: Profile = Profile {
    label: "report retro",
    nodes: None,
    success: &[
        Entry::new(Region::Data, "note", Shape::Literal)
            .under("gate_override")
            .optional(),
        Entry::new(Region::Data, "overridden", Shape::Literal)
            .under("gate_override")
            .optional(),
        Entry::new(Region::Data, "kind", Shape::Closed)
            .under("divergences")
            .optional(),
        Entry::new(Region::Data, "resolution", Shape::Closed)
            .under("divergences")
            .optional(),
        Entry::new(Region::Data, "ids", Shape::Literal)
            .under("divergences")
            .optional(),
        Entry::new(Region::Data, "name", Shape::Literal)
            .under("approved")
            .optional(),
        Entry::new(Region::Data, "divergence", Shape::Literal)
            .under("approved")
            .optional(),
        Entry::new(Region::Data, "pending", Shape::Literal)
            .under("amendments")
            .optional(),
        Entry::new(Region::Data, "gap", Shape::Literal)
            .under("no_criterion")
            .optional(),
        Entry::new(Region::Data, "answered_by", Shape::Literal)
            .under("no_criterion")
            .optional(),
        Entry::new(Region::Data, "gap", Shape::Literal)
            .under("technical_facts")
            .optional(),
        Entry::new(Region::Data, "answered_by", Shape::Literal)
            .under("technical_facts")
            .optional(),
        Entry::new(Region::Data, "fact", Shape::Closed)
            .under("technical_facts")
            .optional(),
        Entry::new(Region::Data, "note", Shape::Literal)
            .under("delivery_failure")
            .optional(),
        Entry::new(Region::Data, "label", Shape::Literal)
            .under("failed")
            .optional(),
        Entry::new(Region::Data, "class", Shape::Closed)
            .under("failed")
            .optional(),
        Entry::new(Region::Data, "reason", Shape::Literal)
            .under("abandonment")
            .optional(),
        Entry::new(Region::Data, "note", Shape::Literal)
            .under("abandonment")
            .optional(),
        Entry::new(Region::Data, "gap", Shape::Literal)
            .under("open_gaps")
            .optional(),
        Entry::new(Region::Data, "state", Shape::Closed)
            .under("open_gaps")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub struct Answers;

impl Specialization for Answers {
    fn profile(&self) -> &'static Profile {
        &ANSWERS_PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        vec![counted(items(value, "gaps").count(), "gap")]
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        let mut lines = Vec::new();
        if let (Some(gap_limit), Some(owner_answers)) = (
            value.get("gap_limit").filter(|v| v.is_object()),
            value.get("owner_answers").filter(|v| v.is_object()),
        ) {
            lines.push(Line::Raw {
                depth: 0,
                text: format_gap_limit_line(gap_limit),
            });
            lines.push(Line::Raw {
                depth: 0,
                text: format_owner_answers_line(owner_answers),
            });
        }
        lines.extend(items(value, "gaps").map(|gap| Line::Node {
            depth: 0,
            id: text(gap, "id"),
            facts: gap_facts(gap),
        }));
        lines
    }
}

fn format_gap_limit_line(gap_limit: &Value) -> String {
    let count = gap_limit["count"].as_u64().unwrap_or_default();
    let max_gaps = gap_limit["max_gaps"].as_u64().unwrap_or_default();
    let enabled = gap_limit["enabled"].as_bool().unwrap_or(false);
    let exceeded = gap_limit["exceeded"].as_bool().unwrap_or(false);
    if !enabled {
        format!("{count} gaps, limit off")
    } else if exceeded {
        format!("{count} gaps, over the limit of {max_gaps}")
    } else {
        format!("{count} of {max_gaps} gaps")
    }
}

fn format_owner_answers_line(owner_answers: &Value) -> String {
    let count = owner_answers["count"].as_u64().unwrap_or_default();
    let min_owner_answers = owner_answers["min_owner_answers"]
        .as_u64()
        .unwrap_or_default();
    let enabled = owner_answers["enabled"].as_bool().unwrap_or(false);
    let release = owner_answers.get("release").filter(|v| v.is_object());
    if let Some(rel) = release {
        let answers = rel["answers"].as_u64().unwrap_or_default();
        let rel_min = rel["min_owner_answers"].as_u64().unwrap_or_default();
        let ambiguity = rel["ambiguity"].as_u64().unwrap_or_default();
        let ambiguity_limit = rel["ambiguity_limit"].as_u64().unwrap_or_default();
        let mut line = format!(
            "{answers} of {rel_min}, released by the owner, ambiguity {ambiguity}% (limit {ambiguity_limit}%)"
        );
        if !enabled {
            line.push_str(" \u{b7} current minimum off");
        }
        line
    } else if enabled {
        format!("{count} owner answers (minimum per child: {min_owner_answers})")
    } else {
        format!("{count} owner answers, minimum off")
    }
}

fn gap_facts(gap: &Value) -> Vec<Fact> {
    let mut facts = vec![Fact::same("state", text(gap, "state"))];
    facts.extend(optional_fact(
        gap,
        "answered_by",
        "answered by",
        |premise| format!("by {premise}"),
    ));
    facts.extend(optional_fact(gap, "answerer", "answerer", |answerer| {
        format!("{answerer} answer")
    }));
    if let Some(fact) = opt_text(gap, "fact") {
        let label = format!("technical fact ({fact})");
        facts.push(Fact {
            label: "criterion",
            agent: label.clone(),
            human: label,
        });
    } else if let Some(no_criterion) = gap["no_criterion"].as_bool() {
        facts.push(Fact {
            label: "criterion",
            agent: match no_criterion {
                true => "no criterion".to_owned(),
                false => "criterion found".to_owned(),
            },
            human: match no_criterion {
                true => NONE.to_owned(),
                false => "found".to_owned(),
            },
        });
    }
    facts.extend(optional_fact(gap, "work_item", "work item", |work_item| {
        format!("of {work_item}")
    }));

    facts
}

fn optional_fact(
    node: &Value,
    key: &str,
    label: &'static str,
    agent: impl FnOnce(&str) -> String,
) -> Option<Fact> {
    opt_text(node, key).map(|human| Fact {
        label,
        agent: agent(&human),
        human,
    })
}

pub struct Recurrences;

impl Specialization for Recurrences {
    fn profile(&self) -> &'static Profile {
        &RECURRENCES_PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        vec![
            format!("min {}", value["min"]),
            counted(items(value, "recurrences").count(), "group"),
        ]
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        items(value, "recurrences")
            .flat_map(|group| {
                [
                    dash(vec![text(group, "kind"), text(group, "text")]),
                    field(1, "work items", joined(group, "work_items")),
                    field(1, "premises", joined(group, "premises")),
                ]
            })
            .collect()
    }
}

pub struct Retro;

impl Specialization for Retro {
    fn profile(&self) -> &'static Profile {
        &RETRO_PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let retro = &value["retro"];
        let divergences: usize = items(retro, "divergences")
            .map(|group| items(group, "ids").count())
            .sum();
        let parts: Vec<String> = [
            (divergences, "divergence"),
            (
                items(&retro["amendments"], "approved").count(),
                "approved amendment",
            ),
            (
                items(&retro["amendments"], "pending").count(),
                "pending amendment",
            ),
            (items(retro, "no_criterion").count(), "no-criterion gap"),
            (items(retro, "technical_facts").count(), "technical fact"),
            (items(retro, "open_gaps").count(), "open gap"),
            (
                usize::from(retro["gate_override"].is_object()),
                "forced close",
            ),
            (
                items(&retro["delivery_failure"], "failed").count(),
                "failed question",
            ),
            (usize::from(retro["abandonment"].is_object()), "abandonment"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, noun)| counted(count, noun))
        .collect();

        match parts.is_empty() {
            true => vec![NONE.to_owned()],
            false => parts,
        }
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        let retro = &value["retro"];
        let divergences = items(retro, "divergences").map(|group| {
            dash(vec![
                "divergence".to_owned(),
                text(group, "kind"),
                text(group, "resolution"),
                joined(group, "ids"),
            ])
        });
        let approved = items(&retro["amendments"], "approved").map(|amendment| {
            dash(vec![
                "amendment".to_owned(),
                text(amendment, "name"),
                text(amendment, "divergence"),
            ])
        });
        let pending = items(&retro["amendments"], "pending")
            .filter_map(Value::as_str)
            .map(|name| dash(vec!["pending amendment".to_owned(), one_line(name)]));
        let no_criterion = items(retro, "no_criterion").map(|answer| {
            dash(vec![
                "no criterion".to_owned(),
                text(answer, "gap"),
                format!("answered by {}", text(answer, "answered_by")),
            ])
        });
        let technical_facts = items(retro, "technical_facts").map(|answer| {
            dash(vec![
                "technical fact".to_owned(),
                text(answer, "gap"),
                format!("answered by {}", text(answer, "answered_by")),
            ])
        });
        let open_gaps = items(retro, "open_gaps").map(|gap| {
            dash(vec![
                "open gap".to_owned(),
                text(gap, "gap"),
                text(gap, "state"),
            ])
        });

        let forced = retro["gate_override"].is_object().then(|| {
            dash(vec![
                "forced".to_owned(),
                text(&retro["gate_override"], "note"),
                joined(&retro["gate_override"], "overridden"),
            ])
        });

        let failure = &retro["delivery_failure"];
        let delivery_note = failure
            .is_object()
            .then(|| dash(vec!["delivery failure".to_owned(), text(failure, "note")]));
        let failed = items(failure, "failed").map(|question| {
            dash(vec![
                "failed question".to_owned(),
                text(question, "label"),
                text(question, "class"),
            ])
        });

        let abandoned = retro["abandonment"].is_object().then(|| {
            dash(vec![
                "abandoned".to_owned(),
                text(&retro["abandonment"], "reason"),
                text(&retro["abandonment"], "note"),
            ])
        });

        divergences
            .chain(abandoned)
            .chain(delivery_note)
            .chain(failed)
            .chain(approved)
            .chain(pending)
            .chain(no_criterion)
            .chain(technical_facts)
            .chain(open_gaps)
            .chain(forced)
            .collect()
    }

    fn closing(&self, value: &Value) -> Closing {
        match value["retro"].is_null() {
            true => Closing::None,
            false => Closing::Next(
                "propose one improvement per item to the owner and change nothing without the answer"
                    .to_owned(),
            ),
        }
    }
}
