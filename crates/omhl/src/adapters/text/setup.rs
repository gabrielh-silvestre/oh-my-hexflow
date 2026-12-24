use serde_json::Value;

use super::base::{Entry, Profile, Region, Shape, Specialization};
use super::doc::{Closing, Line, dash, field, items, joined, opt_text, text};
use super::error;
use super::vocab::{NONE, State, WARNING, without_final_period};

pub static PROFILE: Profile = Profile {
    label: "setup",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "state", Shape::Closed),
        Entry::new(Region::Root, "folder", Shape::Literal),
        Entry::new(Region::Root, "message", Shape::Closed).optional(),
        Entry::new(Region::Root, "tenant", Shape::Literal).optional(),
        Entry::new(Region::Root, "user_name", Shape::Literal).optional(),
        Entry::new(Region::Root, "gitignore", Shape::Derived).optional(),
        Entry::new(Region::Root, "hidden", Shape::Literal).optional(),
        Entry::new(Region::Root, "resumed", Shape::Derived).optional(),
        Entry::new(Region::Root, "work_item", Shape::Literal).optional(),
        Entry::new(Region::Root, "plan", Shape::Literal).optional(),
        Entry::new(Region::Root, "guidelines", Shape::Literal).optional(),
        Entry::new(Region::Root, "premises", Shape::Literal).optional(),
        Entry::new(Region::Root, "git_hooks", Shape::Derived).optional(),
        Entry::new(Region::Root, "creation_gate", Shape::Derived).optional(),
        Entry::new(Region::Root, "github", Shape::Derived).optional(),
        Entry::new(Region::Root, "untracked", Shape::Literal).optional(),
        Entry::new(Region::Data, "code", Shape::Closed)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "path", Shape::Closed)
            .under("warnings")
            .optional(),
        Entry::new(Region::Data, "hint", Shape::Closed)
            .under("warnings")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub struct Setup;

impl Specialization for Setup {
    fn profile(&self) -> &'static Profile {
        &PROFILE
    }

    fn state(&self, value: &Value) -> State {
        match items(value, "warnings").next() {
            Some(_) => State::Warning,
            None => State::Ok,
        }
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let mut parts = vec![text(value, "state")];
        if value["resumed"] == true {
            parts.push("resumed".to_owned());
        }

        parts
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        let mut lines = vec![field(1, "folder", text(value, "folder"))];
        match value["state"].as_str() {
            Some("new") => lines.extend([
                field(1, "tenant", text(value, "tenant")),
                field(1, "git user.name", text(value, "user_name")),
                field(1, ".gitignore", presence(value)),
                field(1, "hidden entries", list(value, "hidden")),
            ]),
            Some("done") => {
                lines.extend([
                    field(1, "tenant", text(value, "tenant")),
                    field(1, "work item", text(value, "work_item")),
                    field(1, "plan", text(value, "plan")),
                    field(1, "guidelines active", list(value, "guidelines")),
                    field(1, "premises active", list(value, "premises")),
                    field(1, "git hooks", switch(value, "git_hooks")),
                    field(1, "creation gate", switch(value, "creation_gate")),
                    field(1, "GitHub", switch(value, "github")),
                    field(1, "untracked", list(value, "untracked")),
                ]);
                lines.extend(items(value, "warnings").map(|warning| {
                    dash(vec![
                        WARNING.to_owned(),
                        text(warning, "code"),
                        text(warning, "path"),
                    ])
                }));
            }
            _ => lines.extend(opt_text(value, "message").map(|message| field(1, "note", message))),
        }

        lines
    }

    fn closing(&self, value: &Value) -> Closing {
        if value["state"] == "resume" {
            return Closing::Next("run omhl setup on this folder with no input".to_owned());
        }
        match items(value, "warnings").find_map(|warning| opt_text(warning, "hint")) {
            Some(hint) => Closing::Next(without_final_period(&hint)),
            None => Closing::None,
        }
    }
}

fn list(value: &Value, key: &str) -> String {
    match items(value, key).next() {
        Some(_) => joined(value, key),
        None => NONE.to_owned(),
    }
}

fn presence(value: &Value) -> String {
    match value["gitignore"] == true {
        true => "present".to_owned(),
        false => "missing".to_owned(),
    }
}

fn switch(value: &Value, key: &str) -> String {
    match value[key] == true {
        true => "on".to_owned(),
        false => "off".to_owned(),
    }
}
