use serde_json::Value;

use super::base::{Entry, Profile, Region, Shape, Specialization};
use super::doc::{Closing, Join, Line, Marker, items, opt_text, text};
use super::error;
use super::vocab::{State, plural};

pub static PROFILE: Profile = Profile {
    label: "tree",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "closed", Shape::Derived).optional(),
        Entry::new(Region::Root, "path", Shape::Literal).optional(),
        Entry::new(Region::Root, "waited_by", Shape::Literal).optional(),
        Entry::new(Region::Root, "summary", Shape::Derived).optional(),
        Entry::new(Region::Data, "total", Shape::Derived)
            .under("summary")
            .optional(),
        Entry::new(Region::Data, "delivered", Shape::Derived)
            .under("summary")
            .optional(),
        Entry::new(Region::Data, "failed_delivery", Shape::Derived)
            .under("summary")
            .optional(),
        Entry::new(Region::Data, "ready", Shape::Literal)
            .under("summary")
            .optional(),
        Entry::new(Region::Data, "waiting_for", Shape::Literal)
            .under("summary")
            .optional(),
        Entry::new(Region::Data, "pending", Shape::Literal)
            .under("summary")
            .optional(),
        Entry::new(Region::Data, "id", Shape::Literal)
            .under("sprints")
            .optional(),
        Entry::new(Region::Data, "title", Shape::Literal)
            .under("sprints")
            .optional(),
        Entry::new(Region::Data, "state", Shape::Closed)
            .under("sprints")
            .optional(),
        Entry::new(Region::Data, "id", Shape::Literal)
            .under("item")
            .optional(),
        Entry::new(Region::Data, "title", Shape::Literal)
            .under("item")
            .optional(),
        Entry::new(Region::Data, "state", Shape::Closed)
            .under("item")
            .optional(),
        Entry::new(Region::Data, "waits_for", Shape::Literal)
            .under("item")
            .optional(),
        Entry::new(Region::Data, "amendment", Shape::Literal)
            .under("item")
            .optional(),
        Entry::new(Region::Data, "id", Shape::Literal)
            .under("children")
            .optional(),
        Entry::new(Region::Data, "title", Shape::Literal)
            .under("children")
            .optional(),
        Entry::new(Region::Data, "state", Shape::Closed)
            .under("children")
            .optional(),
        Entry::new(Region::Data, "waits_for", Shape::Literal)
            .under("children")
            .optional(),
        Entry::new(Region::Data, "amendment", Shape::Literal)
            .under("children")
            .optional(),
        Entry::new(Region::Data, "id", Shape::Literal)
            .under("removed")
            .optional(),
        Entry::new(Region::Data, "title", Shape::Literal)
            .under("removed")
            .optional(),
        Entry::new(Region::Data, "state", Shape::Closed)
            .under("removed")
            .optional(),
        Entry::new(Region::Data, "parent", Shape::Literal)
            .under("removed")
            .optional(),
        Entry::new(Region::Data, "amendment", Shape::Literal)
            .under("removed")
            .optional(),
        Entry::new(Region::Data, "reason", Shape::Literal)
            .under("removed")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub struct Tree;

impl Specialization for Tree {
    fn profile(&self) -> &'static Profile {
        &PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        if let Some(sprints) = value.get("sprints").and_then(Value::as_array) {
            let closed = value["closed"].as_u64().unwrap_or(0);
            let head = if sprints.is_empty() {
                "no open sprints".to_owned()
            } else {
                plural(sprints.len(), "sprint")
            };
            return vec![head, format!("{closed} closed")];
        }

        let item = &value["item"];
        let id = text(item, "id");
        let state = text(item, "state");
        if value["summary"].is_object() {
            let mut parts = vec![id];
            parts.extend(summary_parts(&value["summary"]));
            return parts;
        }

        let path = string_list(&value["path"]);
        if path.len() > 1 {
            vec![id, state]
        } else {
            vec![id, state, "no parent, no children".to_owned()]
        }
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        if value.get("sprints").is_some() {
            return sprint_list_lines(value);
        }

        let mut lines = Vec::new();
        let item = &value["item"];
        let path = string_list(&value["path"]);
        let waited_by = string_list(&value["waited_by"]);

        if path.len() > 1 {
            lines.push(Line::Field {
                depth: 1,
                label: "path".to_owned(),
                value: path.join(" -> "),
            });
        }

        if value["summary"].is_object() {
            push_node_lines(item, 1, &mut lines);
            if path.len() > 1 {
                lines.push(Line::Field {
                    depth: 1,
                    label: "waited_by".to_owned(),
                    value: none_or_joined(&waited_by),
                });
            }
        } else if path.len() > 1 {
            lines.push(Line::Field {
                depth: 1,
                label: "state".to_owned(),
                value: text(item, "state"),
            });
            if let Some(title) = opt_text(item, "title").filter(|t| !t.is_empty()) {
                lines.push(Line::Field {
                    depth: 1,
                    label: "title".to_owned(),
                    value: title,
                });
            }
            let waits_for = string_list(&item["waits_for"]);
            lines.push(Line::Field {
                depth: 1,
                label: "waits_for".to_owned(),
                value: none_or_joined(&waits_for),
            });
            lines.push(Line::Field {
                depth: 1,
                label: "waited_by".to_owned(),
                value: none_or_joined(&waited_by),
            });
            if let Some(am) = opt_text(item, "amendment") {
                lines.push(Line::Field {
                    depth: 1,
                    label: "amendment".to_owned(),
                    value: am,
                });
            }
        } else {
            lines.push(Line::Field {
                depth: 1,
                label: "state".to_owned(),
                value: text(item, "state"),
            });
            if let Some(title) = opt_text(item, "title").filter(|t| !t.is_empty()) {
                lines.push(Line::Field {
                    depth: 1,
                    label: "title".to_owned(),
                    value: title,
                });
            }
            lines.push(Line::Item {
                depth: 1,
                marker: Marker::Dash,
                parts: vec!["no parent and no children".to_owned()],
                join: Join::Gap,
            });
        }

        let removed: Vec<&Value> = items(value, "removed").collect();
        if !removed.is_empty() {
            lines.push(Line::Item {
                depth: 1,
                marker: Marker::None,
                parts: vec!["removed from plan".to_owned()],
                join: Join::Gap,
            });
            for entry in removed {
                let raw_state = entry["state"].as_str().unwrap_or("abandoned");
                let state_label = match raw_state {
                    "reserved" => "removed before starting",
                    other => other,
                };
                let mut parts = vec![text(entry, "id")];
                if let Some(title) = opt_text(entry, "title").filter(|t| !t.is_empty()) {
                    parts.push(title);
                }
                parts.push(state_label.to_owned());
                parts.push(text(entry, "amendment"));
                parts.push(text(entry, "parent"));
                if let Some(reason) = opt_text(entry, "reason") {
                    parts.push(reason);
                }
                lines.push(Line::Item {
                    depth: 2,
                    marker: Marker::Dash,
                    parts,
                    join: Join::Dot,
                });
            }
        }

        lines
    }

    fn extras(&self, value: &Value) -> Vec<Line> {
        let Some(summary) = value.get("summary").filter(|s| s.is_object()) else {
            return Vec::new();
        };
        let pending = string_list(&summary["pending"]);
        let waits_for = string_list(&value["item"]["waits_for"]);
        let failed = summary["failed_delivery"].as_u64().unwrap_or(0);
        let abandoned_children: Vec<String> = if value["item"]["state"].as_str() == Some("open") {
            items(&value["item"], "children")
                .filter(|child| child["state"].as_str() == Some("abandoned"))
                .filter_map(|child| opt_text(child, "id").filter(|id| !id.is_empty()))
                .collect()
        } else {
            Vec::new()
        };

        let mut holds = Vec::new();
        if !waits_for.is_empty() {
            holds.push(format!("waits for {}", waits_for.join(", ")));
        }
        if !pending.is_empty() {
            holds.push(format!("pending children: {}", pending.join(", ")));
        }
        if failed > 0 {
            holds.push(format!("{failed} failed-delivery"));
        }
        if !abandoned_children.is_empty() {
            holds.push(format!(
                "abandoned children still in the division: {}; remove them by an approved amendment",
                abandoned_children.join(", ")
            ));
        }

        let note = if pending.is_empty() && abandoned_children.is_empty() {
            if holds.is_empty() {
                "plan no longer holds the parent; answers, notices, CI, and review are not checked; omhl gate-delivery is missing".to_owned()
            } else {
                format!(
                    "plan no longer holds the parent ({}); answers, notices, CI, and review are not checked; omhl gate-delivery is missing",
                    holds.join("; ")
                )
            }
        } else {
            format!(
                "plan holds: {}; answers, notices, CI, and review are not checked",
                holds.join("; ")
            )
        };

        vec![Line::Note {
            state: State::Warning,
            text: note,
        }]
    }

    fn closing(&self, value: &Value) -> Closing {
        if value.get("sprints").is_some() {
            return Closing::Next(
                "omhl tree <id> for details; omhl tree --all to include closed sprints".to_owned(),
            );
        }
        if value["summary"].is_object() {
            let id = text(&value["item"], "id");
            return Closing::Command(format!("omhl gate-delivery {id}"));
        }
        Closing::None
    }
}

fn sprint_list_lines(value: &Value) -> Vec<Line> {
    items(value, "sprints")
        .map(|sprint| {
            let state = sprint["state"].as_str().unwrap_or("open");
            let mut parts = vec![text(sprint, "id")];
            if let Some(title) = opt_text(sprint, "title").filter(|t| !t.is_empty()) {
                parts.push(title);
            }
            parts.push(state.to_owned());
            parts.extend(summary_parts(&sprint["summary"]));
            Line::Item {
                depth: 1,
                marker: Marker::Symbol(state_symbol(state)),
                parts,
                join: Join::Dot,
            }
        })
        .collect()
}

fn push_node_lines(node: &Value, depth: usize, lines: &mut Vec<Line>) {
    let state = node["state"].as_str().unwrap_or("open");
    let mut parts = vec![text(node, "id")];
    if let Some(title) = opt_text(node, "title").filter(|t| !t.is_empty()) {
        parts.push(title);
    }
    parts.push(state.to_owned());
    let waits_for = string_list(&node["waits_for"]);
    if !waits_for.is_empty() {
        parts.push(format!("waits for {}", waits_for.join(", ")));
    }
    if let Some(am) = opt_text(node, "amendment") {
        parts.push(am);
    }
    lines.push(Line::Item {
        depth,
        marker: Marker::Symbol(state_symbol(state)),
        parts,
        join: Join::Dot,
    });
    for child in items(node, "children") {
        push_node_lines(child, depth + 1, lines);
    }
}

fn summary_parts(summary: &Value) -> Vec<String> {
    let delivered = summary["delivered"].as_u64().unwrap_or(0);
    let total = summary["total"].as_u64().unwrap_or(0);
    let failed = summary["failed_delivery"].as_u64().unwrap_or(0);
    let ready = string_list(&summary["ready"]);
    let waiting_for = string_list(&summary["waiting_for"]);

    let mut parts = vec![format!("{delivered}/{total} delivered")];
    if failed > 0 {
        parts.push(format!("{failed} failed-delivery"));
    }
    if !ready.is_empty() {
        parts.push(format!("ready: {}", ready.join(", ")));
    } else if !waiting_for.is_empty() {
        parts.push(format!("waiting for: {}", waiting_for.join(", ")));
    }
    parts
}

fn state_symbol(state: &str) -> State {
    match state {
        "delivered" | "open" | "reserved" => State::Ok,
        "failed-delivery" | "abandoned" => State::Error,
        _ => State::Warning,
    }
}

fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn none_or_joined(items: &[String]) -> String {
    if items.is_empty() {
        "none".to_owned()
    } else {
        items.join(", ")
    }
}
