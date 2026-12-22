use serde_json::Value;

use super::base::{Entry, Profile, Region, Shape, Specialization};
use super::doc::{Join, Line, Marker, items, text};
use super::error;
use super::vocab::plural;

pub static PROFILE: Profile = Profile {
    label: "report codes",
    nodes: None,
    success: &[
        Entry::new(Region::Data, "group", Shape::Closed).under("groups"),
        Entry::new(Region::Data, "code", Shape::Closed).under("codes"),
        Entry::new(Region::Data, "reason", Shape::Closed).under("codes"),
    ],
    failure: &error::ENTRIES,
};

pub struct Codes;

impl Specialization for Codes {
    fn profile(&self) -> &'static Profile {
        &PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        vec![plural(all_codes(value).count(), "code")]
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        let width = all_codes(value)
            .map(|entry| text(entry, "code").len())
            .max()
            .unwrap_or_default();

        items(value, "groups")
            .flat_map(|group| {
                let header = Line::Item {
                    depth: 0,
                    marker: Marker::None,
                    parts: vec![
                        text(group, "group"),
                        plural(items(group, "codes").count(), "code"),
                    ],
                    join: Join::Dot,
                };
                let codes = items(group, "codes").map(move |entry| Line::Raw {
                    depth: 1,
                    text: format!("{:width$} {}", text(entry, "code"), text(entry, "reason")),
                });

                std::iter::once(header).chain(codes)
            })
            .collect()
    }
}

fn all_codes(value: &Value) -> impl Iterator<Item = &Value> {
    items(value, "groups").flat_map(|group| items(group, "codes"))
}
