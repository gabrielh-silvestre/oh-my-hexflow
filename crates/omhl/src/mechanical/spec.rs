use std::ops::RangeInclusive;

use crate::git_snapshot::SnapshotKind;
use hexcore::chain::{canonical, sha256hex};
use regex::{Regex, RegexBuilder};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    PassedWithWarning,
    Failed,
}

#[derive(Debug, Clone)]
pub enum StreamPattern {
    Stdout(Regex),
    Stderr(Regex),
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub exit: i32,
    pub pattern: Option<StreamPattern>,
    pub outcome: Outcome,
}

#[derive(Debug, Clone)]
pub struct CheckSpec {
    pub run: Vec<String>,
    pub fix: Option<Vec<String>>,
    pub timeout_secs: u32,
    pub expect: Vec<Rule>,
}

/// Nunca ecoa o conteúdo recusado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecError {
    pub path: String,
    pub code: &'static str,
}

pub const CHECK_DATA_MAX_UNITS: usize = 15_000;
pub const RUN_MAX_UNITS: usize = 6_000;
pub const EVENTS: [&str; 4] = [
    "before-commit",
    "before-push",
    "before-merge",
    "before-publishing-review-comments",
];
pub const RUNNABLE_EVENTS: [&str; 3] = [EVENTS[0], EVENTS[1], EVENTS[2]];
pub const INSTRUCTION_EVENT: &str = EVENTS[3];

const REGEX_SIZE_LIMIT: usize = 1 << 20;
const RUN_MAX_ITEMS: usize = 64;
const RUN_ITEM_MAX_CHARS: usize = 1_000;
const TIMEOUT_SECS_RANGE: RangeInclusive<u32> = 1..=7_200;
const EXPECT_MAX_RULES: usize = 16;

#[derive(Clone, Copy)]
struct ArgvCodes {
    too_large: &'static str,
    empty: &'static str,
    too_many_items: &'static str,
    item_too_long: &'static str,
}

const RUN_ARGV_CODES: ArgvCodes = ArgvCodes {
    too_large: "run-too-large",
    empty: "run-empty",
    too_many_items: "run-too-many-items",
    item_too_long: "run-item-too-long",
};

const FIX_ARGV_CODES: ArgvCodes = ArgvCodes {
    too_large: "fix-too-large",
    empty: "fix-empty",
    too_many_items: "fix-too-many-items",
    item_too_long: "fix-item-too-long",
};

impl CheckSpec {
    pub fn from_data(data: &Value) -> Result<Option<CheckSpec>, SpecError> {
        if !is_mechanical(data) {
            if data.get("fix").is_some() {
                return Err(spec_error("/fix", "fix-without-run"));
            }
            return Ok(None);
        }
        let run = &data["run"];
        check_event(data)?;
        check_fix_event(data)?;
        check_size(data, "", CHECK_DATA_MAX_UNITS, "data-too-large")?;

        Ok(Some(CheckSpec {
            run: decode_argv(run, "/run", RUN_ARGV_CODES)?,
            fix: data
                .get("fix")
                .map(|fix| decode_argv(fix, "/fix", FIX_ARGV_CODES))
                .transpose()?,
            timeout_secs: decode_timeout(data.get("timeout_secs"))?,
            expect: decode_expect(data.get("expect"))?,
        }))
    }
}

fn spec_error(path: impl Into<String>, code: &'static str) -> SpecError {
    SpecError {
        path: path.into(),
        code,
    }
}

fn check_event(data: &Value) -> Result<(), SpecError> {
    let event = data.pointer("/when/event").and_then(Value::as_str);
    if event.is_some_and(|event| RUNNABLE_EVENTS.contains(&event)) {
        Ok(())
    } else {
        Err(spec_error("/when/event", "event-unsupported"))
    }
}

fn check_fix_event(data: &Value) -> Result<(), SpecError> {
    if data.get("fix").is_none() {
        return Ok(());
    }
    if data.pointer("/when/event").and_then(Value::as_str) == Some(EVENTS[0]) {
        Ok(())
    } else {
        Err(spec_error("/fix", "fix-event-unsupported"))
    }
}

/// A mesma régua do hexcore.
fn check_size(
    value: &Value,
    path: &str,
    max_units: usize,
    code: &'static str,
) -> Result<(), SpecError> {
    let canonical = canonical(value).map_err(|_| spec_error(path, "shape-invalid"))?;
    if canonical.encode_utf16().count() > max_units {
        Err(spec_error(path, code))
    } else {
        Ok(())
    }
}

fn decode_argv(value: &Value, pointer: &str, codes: ArgvCodes) -> Result<Vec<String>, SpecError> {
    check_size(value, pointer, RUN_MAX_UNITS, codes.too_large)?;
    let items = value
        .as_array()
        .ok_or_else(|| spec_error(pointer, "shape-invalid"))?;
    let argv = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| spec_error(format!("{pointer}/{index}"), "shape-invalid"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if argv.is_empty() {
        return Err(spec_error(pointer, codes.empty));
    }
    if argv.len() > RUN_MAX_ITEMS {
        return Err(spec_error(pointer, codes.too_many_items));
    }
    if let Some(index) = argv
        .iter()
        .position(|item| item.chars().count() > RUN_ITEM_MAX_CHARS)
    {
        return Err(spec_error(
            format!("{pointer}/{index}"),
            codes.item_too_long,
        ));
    }

    Ok(argv)
}

fn decode_timeout(timeout: Option<&Value>) -> Result<u32, SpecError> {
    const PATH: &str = "/timeout_secs";
    let timeout = timeout.ok_or_else(|| spec_error(PATH, "timeout-missing"))?;
    if !timeout.is_i64() && !timeout.is_u64() {
        return Err(spec_error(PATH, "shape-invalid"));
    }

    timeout
        .as_u64()
        .and_then(|secs| u32::try_from(secs).ok())
        .filter(|secs| TIMEOUT_SECS_RANGE.contains(secs))
        .ok_or_else(|| spec_error(PATH, "timeout-out-of-range"))
}

fn decode_expect(expect: Option<&Value>) -> Result<Vec<Rule>, SpecError> {
    const PATH: &str = "/expect";
    let rules = expect
        .ok_or_else(|| spec_error(PATH, "expect-missing"))?
        .as_array()
        .ok_or_else(|| spec_error(PATH, "shape-invalid"))?;
    if rules.is_empty() {
        return Err(spec_error(PATH, "expect-empty"));
    }
    if rules.len() > EXPECT_MAX_RULES {
        return Err(spec_error(PATH, "expect-too-many-rules"));
    }

    rules
        .iter()
        .enumerate()
        .map(|(index, rule)| decode_rule(rule, &format!("{PATH}/{index}")))
        .collect()
}

fn decode_rule(rule: &Value, rule_path: &str) -> Result<Rule, SpecError> {
    let fields = rule
        .as_object()
        .ok_or_else(|| spec_error(rule_path, "shape-invalid"))?;
    let exit = fields
        .get("exit")
        .ok_or_else(|| spec_error(format!("{rule_path}/exit"), "exit-missing"))?
        .as_i64()
        .and_then(|code| i32::try_from(code).ok())
        .ok_or_else(|| spec_error(format!("{rule_path}/exit"), "shape-invalid"))?;
    let outcome = fields
        .get("outcome")
        .and_then(Value::as_str)
        .and_then(parse_outcome)
        .ok_or_else(|| spec_error(format!("{rule_path}/outcome"), "shape-invalid"))?;

    Ok(Rule {
        exit,
        pattern: decode_pattern(fields, rule_path)?,
        outcome,
    })
}

fn parse_outcome(text: &str) -> Option<Outcome> {
    match text {
        "passed" => Some(Outcome::Passed),
        "passed_with_warning" => Some(Outcome::PassedWithWarning),
        "failed" => Some(Outcome::Failed),
        _ => None,
    }
}

fn decode_pattern(
    fields: &Map<String, Value>,
    rule_path: &str,
) -> Result<Option<StreamPattern>, SpecError> {
    let stdout = pattern_text(fields, "stdout", rule_path)?;
    let stderr = pattern_text(fields, "stderr", rule_path)?;
    match (stdout, stderr) {
        (Some(_), Some(_)) => Err(spec_error(rule_path, "rule-two-streams")),
        (Some(pattern), None) => {
            compile(pattern, rule_path, "stdout").map(|regex| Some(StreamPattern::Stdout(regex)))
        }
        (None, Some(pattern)) => {
            compile(pattern, rule_path, "stderr").map(|regex| Some(StreamPattern::Stderr(regex)))
        }
        (None, None) => Ok(None),
    }
}

fn pattern_text<'a>(
    fields: &'a Map<String, Value>,
    stream: &str,
    rule_path: &str,
) -> Result<Option<&'a str>, SpecError> {
    fields
        .get(stream)
        .map(|pattern| {
            pattern
                .as_str()
                .ok_or_else(|| spec_error(format!("{rule_path}/{stream}"), "shape-invalid"))
        })
        .transpose()
}

/// A mensagem do `regex::Error` ecoa o padrão, por isso só o código sai daqui.
fn compile(pattern: &str, rule_path: &str, stream: &str) -> Result<Regex, SpecError> {
    RegexBuilder::new(pattern)
        .size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|error| {
            let code = match error {
                regex::Error::CompiledTooBig(_) => "regex-too-large",
                _ => "regex-invalid",
            };
            spec_error(format!("{rule_path}/{stream}"), code)
        })
}

/// Guarda, gate e `from_data` o usam para que a abertura de um deles não divirja dos outros.
pub fn is_mechanical(data: &Value) -> bool {
    data.get("run").is_some()
}

/// Não passa pelo `from_data` porque um spec inválido também tem kind.
pub fn snapshot_for(data: &Value) -> SnapshotKind {
    let before_commit =
        data.pointer("/when/event").and_then(Value::as_str) == Some("before-commit");
    if before_commit && is_mechanical(data) {
        SnapshotKind::GitTree
    } else {
        SnapshotKind::GitCommit
    }
}

pub fn spec_digest(data: &Value) -> String {
    let mut definition = Map::from_iter([
        (
            "run".to_owned(),
            data.get("run").cloned().unwrap_or(Value::Null),
        ),
        (
            "timeout_secs".to_owned(),
            data.get("timeout_secs").cloned().unwrap_or(Value::Null),
        ),
        (
            "expect".to_owned(),
            data.get("expect").cloned().unwrap_or(Value::Null),
        ),
    ]);
    if let Some(fix) = data.get("fix") {
        definition.insert("fix".to_owned(), fix.clone());
    }
    let definition = Value::Object(definition);
    // o `data` do banco já passou pela régua do hexcore, então `canonical` não falha aqui
    sha256hex(&canonical(&definition).unwrap_or_default())
        .as_str()
        .to_owned()
}

#[cfg(test)]
mod tests;
