use serde_json::Value;

use super::base::{Entry, Profile, Region, Shape, Specialization};
use super::doc::{Closing, Join, Line, Marker, items, text};
use super::error;
use super::vocab::{State, plural, seq_label};

pub static PROFILE: Profile = Profile {
    label: "verify",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "ok", Shape::Derived),
        Entry::new(Region::Root, "total_records", Shape::Derived),
        Entry::new(Region::Root, "type_definitions", Shape::Derived).optional(),
        Entry::new(Region::Root, "total_breaks", Shape::Derived),
        Entry::new(Region::Root, "chain_head", Shape::Noise),
        Entry::new(Region::Data, "reason", Shape::Closed)
            .under("breaks")
            .optional(),
        Entry::new(Region::Data, "seq", Shape::Literal)
            .under("breaks")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub struct Verify;

fn count(value: &Value, key: &str) -> usize {
    value[key].as_u64().unwrap_or_default() as usize
}

fn chain_ok(value: &Value) -> bool {
    value["ok"] == true
}

impl Specialization for Verify {
    fn profile(&self) -> &'static Profile {
        &PROFILE
    }

    fn state(&self, value: &Value) -> State {
        match chain_ok(value) {
            true => State::Ok,
            false => State::Error,
        }
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let mut records = plural(count(value, "total_records"), "record");
        let definitions = count(value, "type_definitions");
        if definitions > 0 {
            records = format!("{records} ({})", plural(definitions, "type definition"));
        }
        match chain_ok(value) {
            true => vec!["chain ok".to_owned(), records],
            false => vec![
                "chain broken".to_owned(),
                records,
                plural(count(value, "total_breaks"), "break"),
            ],
        }
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        items(value, "breaks")
            .map(|found| {
                let mut parts = vec![text(found, "reason")];
                if let Some(seq) = found["seq"].as_u64() {
                    parts.push(seq_label(seq));
                }

                Line::Item {
                    depth: 1,
                    marker: Marker::Dash,
                    parts,
                    join: Join::Dot,
                }
            })
            .collect()
    }

    fn closing(&self, value: &Value) -> Closing {
        match chain_ok(value) {
            true => Closing::None,
            false => Closing::Next(
                "write nothing to the database and trust no attestation; tell the owner the reason and seq of the first break"
                    .to_owned(),
            ),
        }
    }
}

#[cfg(test)]
mod tests;
