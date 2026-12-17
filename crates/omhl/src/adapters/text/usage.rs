use serde_json::Value;

use super::base::{Entry, Profile, Region, Shape, Specialization, WILDCARD};
use super::doc::{Line, items, joined, one_line, text};
use super::error;
use super::vocab::{DOT, NONE, plural};

pub static PROFILE: Profile = Profile {
    label: "report usage",
    nodes: None,
    success: &[
        Entry::new(Region::Root, "all_projects", Shape::Derived),
        Entry::new(Region::Root, "project", Shape::Literal).optional(),
        Entry::new(Region::Root, "window_days", Shape::Derived),
        Entry::new(Region::Root, "data", Shape::Derived),
        Entry::new(Region::Root, "runs", Shape::Derived).optional(),
        Entry::new(Region::Root, "records", Shape::Derived).optional(),
        Entry::new(Region::Root, "oldest_detailed_event", Shape::Literal).optional(),
        Entry::new(Region::Root, "inside_claude_code", Shape::Derived).optional(),
        Entry::new(Region::Root, "outside_claude_code", Shape::Derived).optional(),
        Entry::new(Region::Root, "hooks_not_collected_outside", Shape::Derived).optional(),
        Entry::new(Region::Root, "hooks_collected", Shape::Derived).optional(),
        Entry::new(Region::Root, "never_used", Shape::Literal).optional(),
        Entry::new(Region::Root, "unreadable_lines", Shape::Derived).optional(),
        Entry::new(Region::Root, "not_observable", Shape::Closed).optional(),
        Entry::new(Region::Data, "command", Shape::Literal)
            .under("most_used")
            .optional(),
        Entry::new(Region::Data, "runs", Shape::Derived)
            .under("most_used")
            .optional(),
        Entry::new(Region::Data, "command", Shape::Literal)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "runs", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "agent", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "automatic", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "unidentified", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "total_us", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "lock_us", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "disk_us", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "other_us", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, "output_bytes", Shape::Derived)
            .under("commands")
            .optional(),
        Entry::new(Region::Data, WILDCARD, Shape::Derived)
            .under("child_us")
            .optional(),
        Entry::new(Region::Data, "paging", Shape::Derived)
            .under("chains")
            .optional(),
        Entry::new(Region::Data, "paging", Shape::Derived)
            .under("approximate_chains")
            .optional(),
        Entry::new(Region::Data, "command", Shape::Literal)
            .under("repeated")
            .optional(),
        Entry::new(Region::Data, "repeats", Shape::Derived)
            .under("repeated")
            .optional(),
        Entry::new(Region::Data, "longest", Shape::Derived)
            .under("repeated")
            .optional(),
        Entry::new(Region::Data, "first", Shape::Literal)
            .under("sequences")
            .optional(),
        Entry::new(Region::Data, "then", Shape::Literal)
            .under("sequences")
            .optional(),
        Entry::new(Region::Data, "count", Shape::Derived)
            .under("sequences")
            .optional(),
        Entry::new(Region::Data, "command", Shape::Literal)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "code", Shape::Literal)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "field", Shape::Literal)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "group", Shape::Closed)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "count", Shape::Derived)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "later_success", Shape::Derived)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "no_later_success", Shape::Derived)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "average_attempts", Shape::Derived)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "version", Shape::Literal)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "friction", Shape::Derived)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "protection", Shape::Derived)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "omhl_failure", Shape::Derived)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "no_group", Shape::Derived)
            .under("refusals")
            .optional(),
        Entry::new(Region::Data, "command", Shape::Literal)
            .under("approximate_refusals")
            .optional(),
        Entry::new(Region::Data, "code", Shape::Literal)
            .under("approximate_refusals")
            .optional(),
        Entry::new(Region::Data, "field", Shape::Literal)
            .under("approximate_refusals")
            .optional(),
        Entry::new(Region::Data, "group", Shape::Closed)
            .under("approximate_refusals")
            .optional(),
        Entry::new(Region::Data, "count", Shape::Derived)
            .under("approximate_refusals")
            .optional(),
        Entry::new(Region::Data, "later_success", Shape::Derived)
            .under("approximate_refusals")
            .optional(),
        Entry::new(Region::Data, "no_later_success", Shape::Derived)
            .under("approximate_refusals")
            .optional(),
        Entry::new(Region::Data, "average_attempts", Shape::Derived)
            .under("approximate_refusals")
            .optional(),
        Entry::new(Region::Data, "command", Shape::Literal)
            .under("counted_refusals")
            .optional(),
        Entry::new(Region::Data, "code", Shape::Literal)
            .under("counted_refusals")
            .optional(),
        Entry::new(Region::Data, "field", Shape::Literal)
            .under("counted_refusals")
            .optional(),
        Entry::new(Region::Data, "group", Shape::Closed)
            .under("counted_refusals")
            .optional(),
        Entry::new(Region::Data, "source", Shape::Derived)
            .under("counted_refusals")
            .optional(),
        Entry::new(Region::Data, "count", Shape::Derived)
            .under("counted_refusals")
            .optional(),
        Entry::new(Region::Data, "scope", Shape::Closed)
            .under("versions")
            .optional(),
        Entry::new(Region::Data, "version", Shape::Literal)
            .under("versions")
            .optional(),
        Entry::new(Region::Data, "runs", Shape::Derived)
            .under("versions")
            .optional(),
        Entry::new(Region::Data, "mean_us", Shape::Derived)
            .under("versions")
            .optional(),
        Entry::new(Region::Data, "mean_records", Shape::Derived)
            .under("versions")
            .optional(),
        Entry::new(Region::Data, "count", Shape::Derived)
            .under("cleanups")
            .optional(),
        Entry::new(Region::Data, "held_ms", Shape::Derived)
            .under("cleanups")
            .optional(),
        Entry::new(Region::Data, "events_may_be_lost", Shape::Derived)
            .under("cleanups")
            .optional(),
    ],
    failure: &error::ENTRIES,
};

pub struct Usage;

impl Specialization for Usage {
    fn profile(&self) -> &'static Profile {
        &PROFILE
    }

    fn summary(&self, value: &Value) -> Vec<String> {
        let scope = match value["all_projects"] == true {
            true => "all projects".to_owned(),
            false => format!("project {}", text(value, "project")),
        };
        if value["data"] != true {
            return vec![scope, "no data".to_owned()];
        }
        let mut parts = vec![
            scope,
            format!("last {} days", number(value, "window_days")),
            counted_runs(number(value, "runs")),
        ];
        if let Some(records) = value["records"].as_u64() {
            parts.push(format!("{records} records"));
        }

        parts
    }

    fn detail_lines(&self, value: &Value) -> Vec<Line> {
        if value["data"] != true {
            return Vec::new();
        }
        let mut lines = header_lines(value);
        lines.extend(command_lines(value));
        lines.extend(chain_lines(value));
        lines.extend(refusal_lines(value));
        lines.extend(version_lines(&value["versions"]));
        lines.extend(footer_lines(value));

        lines
    }
}

fn raw(depth: usize, text: String) -> Line {
    Line::Raw { depth, text }
}

fn number(value: &Value, key: &str) -> u64 {
    value[key].as_u64().unwrap_or_default()
}

fn counted_runs(runs: u64) -> String {
    plural(usize::try_from(runs).unwrap_or(usize::MAX), "run")
}

fn or_none(parts: &[String], separator: &str) -> String {
    match parts.is_empty() {
        true => NONE.to_owned(),
        false => parts.join(separator),
    }
}

fn header_lines(value: &Value) -> Vec<Line> {
    let oldest = match text(value, "oldest_detailed_event") {
        day if day.is_empty() => NONE.to_owned(),
        day => day,
    };
    let most_used: Vec<String> = items(value, "most_used")
        .map(|entry| format!("{} {}", text(entry, "command"), number(entry, "runs")))
        .collect();
    let never_used = match joined(value, "never_used") {
        names if names.is_empty() => NONE.to_owned(),
        names => names,
    };
    let inside = counted_runs(number(value, "inside_claude_code"));
    let outside = counted_runs(number(value, "outside_claude_code"));

    vec![
        raw(0, format!("oldest detailed event: {oldest}")),
        raw(
            0,
            format!(
                "inside Claude Code: {inside}{DOT}outside: {outside} (hook runs and hook refusals are not collected outside)"
            ),
        ),
        raw(0, format!("most used: {}", or_none(&most_used, DOT))),
        raw(0, format!("never used: {never_used}")),
    ]
}

fn seconds(microseconds: u64) -> String {
    let tenths = microseconds.saturating_add(50_000) / 100_000;

    format!("{}.{}", tenths / 10, tenths % 10)
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{} KB", (bytes + 500) / 1_000),
        _ => {
            let tenths = bytes.saturating_add(50_000) / 100_000;
            format!("{}.{} MB", tenths / 10, tenths % 10)
        }
    }
}

/// A format width has a limit, and a hand-edited file may name a command of any length.
const MAX_COLUMN: usize = 64;

fn width<'a>(entries: impl Iterator<Item = &'a Value>) -> usize {
    entries
        .map(|entry| text(entry, "command").chars().count())
        .max()
        .unwrap_or_default()
        .min(MAX_COLUMN)
}

fn command_lines(value: &Value) -> Vec<Line> {
    let names = width(items(value, "commands"));
    let title = "commands and hooks by total time";
    let title = match items(value, "commands").next() {
        Some(_) => title.to_owned(),
        None => format!("{title}: {NONE}"),
    };
    let digits = items(value, "commands")
        .map(|entry| number(entry, "runs").to_string().len())
        .max()
        .unwrap_or_default();
    let mut lines = vec![raw(0, title)];
    lines.extend(items(value, "commands").map(|entry| raw(1, command_line(entry, names, digits))));
    if value["hooks_collected"] == false {
        lines.push(raw(1, "hooks: not collected".to_owned()));
    }

    lines
}

fn command_line(entry: &Value, names: usize, digits: usize) -> String {
    let command = text(entry, "command");
    let runs = number(entry, "runs");
    let noun = if runs == 1 { "run " } else { "runs" };
    let time = |key| seconds(number(entry, key));
    let children: String = entry["child_us"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(program, spent)| {
            let spent = seconds(spent.as_u64().unwrap_or_default());
            format!("{DOT}{} {spent}", one_line(program))
        })
        .collect();
    let callers = format!(
        "agent {}{DOT}automatic {}{DOT}unidentified {}",
        number(entry, "agent"),
        number(entry, "automatic"),
        number(entry, "unidentified")
    );
    let times = format!(
        "{} s{DOT}lock {}{children}{DOT}disk {}{DOT}other {}",
        time("total_us"),
        time("lock_us"),
        time("disk_us"),
        time("other_us")
    );
    let output = size(number(entry, "output_bytes"));

    format!("{command:names$}  {runs:>digits$} {noun}{DOT}{callers}{DOT}{times}{DOT}{output}")
}

fn chain_lines(value: &Value) -> Vec<Line> {
    let exact = &value["chains"];
    let approximate = &value["approximate_chains"];
    let line = |label: &str, parts: fn(&Value) -> Vec<String>| {
        let mut line = format!("{label}: {}", or_none(&parts(exact), DOT));
        let apart = parts(approximate);
        if !apart.is_empty() {
            line = format!(
                "{line}        approximate (no session): {}",
                apart.join(DOT)
            );
        }

        raw(0, line)
    };

    vec![
        line("repeated", repeated),
        line("sequences", sequences),
        line("paging", paging),
    ]
}

fn repeated(counts: &Value) -> Vec<String> {
    items(counts, "repeated")
        .map(|entry| {
            format!(
                "{} {} (longest {})",
                text(entry, "command"),
                number(entry, "repeats"),
                number(entry, "longest")
            )
        })
        .collect()
}

fn sequences(counts: &Value) -> Vec<String> {
    items(counts, "sequences")
        .map(|entry| {
            format!(
                "{} > {} {}",
                text(entry, "first"),
                text(entry, "then"),
                number(entry, "count")
            )
        })
        .collect()
}

fn paging(counts: &Value) -> Vec<String> {
    Some(number(counts, "paging"))
        .filter(|pages| *pages > 0)
        .map(|pages| format!("list {pages}"))
        .into_iter()
        .collect()
}

fn group_line(group: &str, rest: &str) -> Line {
    let group = if group.is_empty() { "no group" } else { group };

    raw(1, format!("{group:12}  {rest}"))
}

/// The command, the code and the field of a refusal line.
fn refusal_name(entry: &Value) -> String {
    let command = match text(entry, "command") {
        command if command.is_empty() => "(no command)".to_owned(),
        command => command,
    };
    let field = match text(entry, "field") {
        field if field.is_empty() => field,
        field => format!(" {field}"),
    };

    format!("{command} {}{field}", text(entry, "code"))
}

fn followed_line(entry: &Value) -> Line {
    let mut rest = format!("{} {}", refusal_name(entry), number(entry, "count"));
    if entry["group"].is_string() {
        let average = entry["average_attempts"]
            .as_f64()
            .map(|average| format!(" ({average:.1} attempts)"))
            .unwrap_or_default();
        rest = format!(
            "{rest}{DOT}later success {}{average}{DOT}no later success {}",
            number(entry, "later_success"),
            number(entry, "no_later_success")
        );
    }

    group_line(&text(entry, "group"), &rest)
}

fn counted_entry(entry: &Value) -> String {
    let mark = match text(entry, "source").as_str() {
        "hook" => " (hook)",
        "git-hook" => " (git hook)",
        _ => "",
    };

    format!("{} {}{mark}", refusal_name(entry), number(entry, "count"))
}

fn refusal_lines(value: &Value) -> Vec<Line> {
    let exact: Vec<Line> = items(value, "refusals").map(followed_line).collect();
    let approximate: Vec<Line> = items(value, "approximate_refusals")
        .map(followed_line)
        .collect();
    let title = match exact.is_empty() && approximate.is_empty() {
        true => format!("refusals of commands: {NONE}"),
        false => "refusals of commands".to_owned(),
    };
    let mut lines = vec![raw(0, title)];
    lines.extend(exact);
    if !approximate.is_empty() {
        lines.push(raw(1, "approximate (no session)".to_owned()));
        lines.extend(approximate);
    }
    lines.extend(counted_lines(value));

    lines
}

/// The entries come ordered by group, and each group takes one line.
fn counted_lines(value: &Value) -> Vec<Line> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for entry in items(value, "counted_refusals") {
        let group = text(entry, "group");
        match groups.last_mut().filter(|(last, _)| *last == group) {
            Some((_, entries)) => entries.push(counted_entry(entry)),
            None => groups.push((group, vec![counted_entry(entry)])),
        }
    }
    let title = match groups.is_empty() {
        true => format!("counted, not followed: {NONE}"),
        false => "counted, not followed".to_owned(),
    };
    let lines = groups
        .into_iter()
        .map(|(group, entries)| group_line(&group, &entries.join(DOT)));

    std::iter::once(raw(0, title)).chain(lines).collect()
}

fn version_lines(versions: &Value) -> Vec<Line> {
    const REFUSALS: &str = "refusals";
    let names = width(items(versions, "commands")).max(REFUSALS.len());
    let mut lines = vec![raw(0, format!("versions ({})", text(versions, "scope")))];
    lines.extend(items(versions, "commands").map(|command| {
        let of: Vec<String> = items(command, "versions").map(version_times).collect();

        raw(
            1,
            format!("{:names$}  {}", text(command, "command"), of.join("    ")),
        )
    }));
    let refusals: Vec<String> = items(versions, "refusals").map(version_refusals).collect();
    lines.push(raw(
        1,
        format!("{REFUSALS:names$}  {}", or_none(&refusals, "    ")),
    ));

    lines
}

fn version_times(entry: &Value) -> String {
    let records = entry["mean_records"]
        .as_u64()
        .map(|records| format!("{DOT}{records} records"))
        .unwrap_or_default();

    format!(
        "{} {}{DOT}{} ms{records}",
        text(entry, "version"),
        counted_runs(number(entry, "runs")),
        number(entry, "mean_us").saturating_add(500) / 1_000,
    )
}

fn version_refusals(entry: &Value) -> String {
    let ungrouped = Some(number(entry, "no_group"))
        .filter(|count| *count > 0)
        .map(|count| format!("{DOT}no group {count}"))
        .unwrap_or_default();

    format!(
        "{} friction {}{DOT}protection {}{DOT}omhl-failure {}{ungrouped}",
        text(entry, "version"),
        number(entry, "friction"),
        number(entry, "protection"),
        number(entry, "omhl_failure"),
    )
}

fn footer_lines(value: &Value) -> Vec<Line> {
    let cleanups = &value["cleanups"];
    let mut line = format!("cleanups: {}", number(cleanups, "count"));
    if cleanups["events_may_be_lost"] == true {
        let held = seconds(number(cleanups, "held_ms").saturating_mul(1_000));
        line = format!("{line}, {held} s in total; events of those intervals may have been lost");
    }
    let unreadable = number(value, "unreadable_lines");

    vec![
        raw(0, format!("{line}{DOT}unreadable lines: {unreadable}")),
        raw(
            0,
            format!("not observable: {}", joined(value, "not_observable")),
        ),
    ]
}
