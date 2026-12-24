//! One line of the file in the OTLP JSON of logs; the types of the library do not leave this module.

use std::collections::BTreeMap;

use opentelemetry_proto::tonic::common::v1::{AnyValue, ArrayValue, KeyValue, any_value::Value};
use opentelemetry_proto::tonic::logs::v1::{LogRecord, LogsData, ResourceLogs, ScopeLogs};
use opentelemetry_proto::tonic::resource::v1::Resource;

use crate::telemetry::{Event, Run, Sums, Total, TotalKey, Who};

const SERVICE: &str = "omhl";
const SERVICE_NAME: &str = "service.name";
const SERVICE_VERSION: &str = "service.version";

const RUN: &str = "omhl.run";
const TOTAL: &str = "omhl.total";
const HEAD: &str = "omhl.head";
const CLEANUP: &str = "omhl.cleanup";

const DURATION: &str = "omhl.duration_us";
const LOCK: &str = "omhl.lock_us";
const DISK: &str = "omhl.disk_us";
const CHILD_PREFIX: &str = "omhl.child_us.";
const WARNING_PREFIX: &str = "omhl.warning.";
const COMMAND: &str = "omhl.command";
const OPTIONS: &str = "omhl.options";
const FORMAT: &str = "omhl.format";
const OUTPUT_BYTES: &str = "omhl.output_bytes";
const RECORDS: &str = "omhl.records";
const RECORDS_RUNS: &str = "omhl.records_runs";
const TARGET: &str = "omhl.target";
const ROLE: &str = "omhl.role";
const SESSION: &str = "session.id";
const WORK_ITEM: &str = "omhl.work_item";
const PROJECT: &str = "omhl.project";
const CALLER: &str = "omhl.caller";
const CLAUDE: &str = "omhl.claude_code";
const CODE: &str = "error.type";
const FIELD: &str = "omhl.field";
const RUNS: &str = "omhl.runs";
const DAY: &str = "omhl.day";
const HELD: &str = "omhl.held_ms";

/// The line of an event, with its newline.
pub(super) fn encode(event: &Event) -> Option<Vec<u8>> {
    let mut line = serde_json::to_vec(&logs_data(event)?).ok()?;
    line.push(b'\n');

    Some(line)
}

/// The event of a line omhl understands entirely; anything else is `None` and stays as written.
pub(super) fn decode(line: &[u8]) -> Option<Event> {
    let original: serde_json::Value = serde_json::from_slice(line).ok()?;
    let data: LogsData = serde_json::from_slice(line).ok()?;
    // Os tipos descartam em silêncio um campo que não conhecem: regravar e comparar o revela.
    if without_empty(original) != without_empty(serde_json::to_value(&data).ok()?) {
        return None;
    }

    event_of(&data, Unknown::Refused)
}

/// The event of a line with its known values; an attribute a newer omhl added is ignored.
pub(super) fn decode_known(line: &[u8]) -> Option<Event> {
    event_of(&serde_json::from_slice(line).ok()?, Unknown::Ignored)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unknown {
    Refused,
    Ignored,
}

fn event_of(data: &LogsData, unknown: Unknown) -> Option<Event> {
    let [resource_logs] = data.resource_logs.as_slice() else {
        return None;
    };
    let [scope_logs] = resource_logs.scope_logs.as_slice() else {
        return None;
    };
    let [record] = scope_logs.log_records.as_slice() else {
        return None;
    };
    let resource = resource_logs.resource.as_ref()?;
    let unused_is_empty = resource_logs.schema_url.is_empty()
        && scope_logs.schema_url.is_empty()
        && scope_logs.scope.is_none()
        && resource.dropped_attributes_count == 0
        && resource.entity_refs.is_empty()
        && record.body.is_none()
        && record.severity_number == 0
        && record.severity_text.is_empty()
        && record.dropped_attributes_count == 0
        && record.flags == 0
        && record.trace_id.is_empty()
        && record.span_id.is_empty();
    if !unused_is_empty {
        return None;
    }
    let mut resource = Attributes::of(&resource.attributes)?;
    if resource.text(SERVICE_NAME)? != SERVICE {
        return None;
    }
    let version = resource.text(SERVICE_VERSION)?;
    resource.finish(unknown)?;

    let (at_ns, observed_ns) = (record.time_unix_nano, record.observed_time_unix_nano);
    let mut attributes = Attributes::of(&record.attributes)?;
    let event = match record.event_name.as_str() {
        RUN if observed_ns == 0 => Event::Run(run(&mut attributes, version, at_ns)?),
        TOTAL if at_ns == 0 => Event::Total(total(&mut attributes, version, observed_ns)?),
        HEAD if observed_ns == 0 => Event::Head { at_ns },
        CLEANUP if observed_ns == 0 => Event::Cleanup {
            at_ns,
            held_ms: attributes.int(HELD)?,
        },
        _ => return None,
    };
    attributes.finish(unknown)?;

    Some(event)
}

fn without_empty(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value as Json;
    let empty = |value: &Json| match value {
        Json::Null => true,
        Json::Bool(flag) => !flag,
        Json::Number(number) => number.as_u64() == Some(0),
        Json::String(text) => text.is_empty() || text == "0",
        Json::Array(items) => items.is_empty(),
        Json::Object(map) => map.is_empty(),
    };
    match value {
        Json::Array(items) => Json::Array(items.into_iter().map(without_empty).collect()),
        Json::Object(map) => Json::Object(
            map.into_iter()
                .map(|(key, value)| (key, without_empty(value)))
                .filter(|(_, value)| !empty(value))
                .collect(),
        ),
        scalar => scalar,
    }
}

fn logs_data(event: &Event) -> Option<LogsData> {
    let mut attributes = Vec::new();
    let current = env!("CARGO_PKG_VERSION");
    let (name, version, at_ns, observed_ns) = match event {
        Event::Run(run) => {
            write_run(&mut attributes, run)?;
            (RUN, run.version.as_str(), run.at_ns, 0)
        }
        Event::Total(total) => {
            write_total(&mut attributes, total)?;
            (TOTAL, total.key.version.as_str(), 0, total.observed_ns)
        }
        Event::Head { at_ns } => (HEAD, current, *at_ns, 0),
        Event::Cleanup { at_ns, held_ms } => {
            attributes.push(int(HELD, *held_ms)?);
            (CLEANUP, current, *at_ns, 0)
        }
    };

    Some(LogsData {
        resource_logs: vec![ResourceLogs {
            resource: Some(Resource {
                attributes: vec![text(SERVICE_NAME, SERVICE), text(SERVICE_VERSION, version)],
                ..Resource::default()
            }),
            scope_logs: vec![ScopeLogs {
                log_records: vec![LogRecord {
                    time_unix_nano: at_ns,
                    observed_time_unix_nano: observed_ns,
                    event_name: name.to_owned(),
                    attributes,
                    ..LogRecord::default()
                }],
                ..ScopeLogs::default()
            }],
            ..ResourceLogs::default()
        }],
    })
}

fn write_run(into: &mut Vec<KeyValue>, run: &Run) -> Option<()> {
    into.push(int(DURATION, run.duration_us)?);
    into.push(int(LOCK, run.lock_us)?);
    into.push(int(DISK, run.disk_us)?);
    write_counts(into, CHILD_PREFIX, &run.child_us)?;
    write_counts(into, WARNING_PREFIX, &run.warnings)?;
    push_text(into, COMMAND, run.command.as_deref());
    push_list(into, OPTIONS, &run.options);
    push_text(into, FORMAT, run.format.as_deref());
    into.push(int(OUTPUT_BYTES, run.output_bytes)?);
    if let Some(records) = run.records {
        into.push(int(RECORDS, records)?);
    }
    push_list(into, TARGET, &run.target);
    push_text(into, ROLE, run.role.as_deref());
    push_text(into, SESSION, run.session.as_deref());
    push_text(into, WORK_ITEM, run.work_item.as_deref());
    into.push(text(PROJECT, &run.project));
    into.push(text(CALLER, run.caller.as_str()));
    into.push(attribute(CLAUDE, Value::BoolValue(run.claude)));
    push_text(into, CODE, run.code.as_deref());
    push_text(into, FIELD, run.field.as_deref());

    Some(())
}

fn run(from: &mut Attributes<'_>, version: String, at_ns: u64) -> Option<Run> {
    let caller = from.text(CALLER)?;

    Some(Run {
        version,
        at_ns,
        duration_us: from.int(DURATION)?,
        lock_us: from.int(LOCK)?,
        disk_us: from.int(DISK)?,
        child_us: from.counts(CHILD_PREFIX)?,
        command: from.optional(COMMAND, Attributes::text)?,
        options: from
            .optional(OPTIONS, Attributes::list)?
            .unwrap_or_default(),
        format: from.optional(FORMAT, Attributes::text)?,
        output_bytes: from.int(OUTPUT_BYTES)?,
        records: from.optional(RECORDS, Attributes::int)?,
        target: from.optional(TARGET, Attributes::list)?.unwrap_or_default(),
        role: from.optional(ROLE, Attributes::text)?,
        session: from.optional(SESSION, Attributes::text)?,
        work_item: from.optional(WORK_ITEM, Attributes::text)?,
        project: from.text(PROJECT)?,
        caller: Who::ALL.into_iter().find(|who| who.as_str() == caller)?,
        claude: from.boolean(CLAUDE)?,
        code: from.optional(CODE, Attributes::text)?,
        field: from.optional(FIELD, Attributes::text)?,
        warnings: from.counts(WARNING_PREFIX)?,
    })
}

fn write_total(into: &mut Vec<KeyValue>, total: &Total) -> Option<()> {
    let Total { key, sums, .. } = total;
    into.push(text(PROJECT, &key.project));
    push_text(into, ROLE, key.role.as_deref());
    push_text(into, COMMAND, key.command.as_deref());
    push_text(into, CODE, key.code.as_deref());
    push_text(into, FIELD, key.field.as_deref());
    into.push(int(RUNS, sums.runs)?);
    into.push(int(DURATION, sums.duration_us)?);
    into.push(int(LOCK, sums.lock_us)?);
    into.push(int(DISK, sums.disk_us)?);
    write_counts(into, CHILD_PREFIX, &sums.child_us)?;
    write_counts(into, WARNING_PREFIX, &sums.warnings)?;
    into.push(int(OUTPUT_BYTES, sums.output_bytes)?);
    into.push(int(RECORDS, sums.records)?);
    into.push(int(RECORDS_RUNS, sums.records_runs)?);
    push_text(into, DAY, key.day.as_deref());

    Some(())
}

fn total(from: &mut Attributes<'_>, version: String, observed_ns: u64) -> Option<Total> {
    Some(Total {
        key: TotalKey {
            version,
            project: from.text(PROJECT)?,
            role: from.optional(ROLE, Attributes::text)?,
            command: from.optional(COMMAND, Attributes::text)?,
            code: from.optional(CODE, Attributes::text)?,
            field: from.optional(FIELD, Attributes::text)?,
            day: from.optional(DAY, Attributes::text)?,
        },
        sums: Sums {
            runs: from.int(RUNS)?,
            duration_us: from.int(DURATION)?,
            lock_us: from.int(LOCK)?,
            disk_us: from.int(DISK)?,
            child_us: from.counts(CHILD_PREFIX)?,
            output_bytes: from.int(OUTPUT_BYTES)?,
            records: from.int(RECORDS)?,
            records_runs: from.int(RECORDS_RUNS)?,
            warnings: from.counts(WARNING_PREFIX)?,
        },
        observed_ns,
    })
}

/// One attribute for each name, under the prefix of its map.
fn write_counts(
    into: &mut Vec<KeyValue>,
    prefix: &str,
    counts: &BTreeMap<String, u64>,
) -> Option<()> {
    for (name, value) in counts {
        into.push(int(&format!("{prefix}{name}"), *value)?);
    }

    Some(())
}

fn attribute(key: &str, value: Value) -> KeyValue {
    KeyValue {
        key: key.to_owned(),
        value: Some(AnyValue { value: Some(value) }),
        ..KeyValue::default()
    }
}

fn text(key: &str, value: &str) -> KeyValue {
    attribute(key, Value::StringValue(value.to_owned()))
}

fn int(key: &str, value: u64) -> Option<KeyValue> {
    Some(attribute(key, Value::IntValue(i64::try_from(value).ok()?)))
}

fn push_text(into: &mut Vec<KeyValue>, key: &str, value: Option<&str>) {
    into.extend(value.map(|value| text(key, value)));
}

fn push_list(into: &mut Vec<KeyValue>, key: &str, values: &[String]) {
    if values.is_empty() {
        return;
    }
    let values = values
        .iter()
        .map(|value| AnyValue {
            value: Some(Value::StringValue(value.clone())),
        })
        .collect();
    into.push(attribute(key, Value::ArrayValue(ArrayValue { values })));
}

/// The attributes of a line, taken one by one: what is left over was not understood.
struct Attributes<'a>(BTreeMap<&'a str, &'a Value>);

impl<'a> Attributes<'a> {
    /// `None` on a repeated key or a key without value.
    fn of(list: &'a [KeyValue]) -> Option<Attributes<'a>> {
        let mut map = BTreeMap::new();
        for pair in list {
            let value = pair.value.as_ref()?.value.as_ref()?;
            if map.insert(pair.key.as_str(), value).is_some() {
                return None;
            }
        }

        Some(Attributes(map))
    }

    fn finish(self, unknown: Unknown) -> Option<()> {
        (unknown == Unknown::Ignored || self.0.is_empty()).then_some(())
    }

    /// An absent key is `Some(None)`; a key of the wrong type fails the line.
    fn optional<T>(
        &mut self,
        key: &str,
        take: fn(&mut Attributes<'a>, &str) -> Option<T>,
    ) -> Option<Option<T>> {
        match self.0.contains_key(key) {
            true => take(self, key).map(Some),
            false => Some(None),
        }
    }

    fn text(&mut self, key: &str) -> Option<String> {
        match self.0.remove(key)? {
            Value::StringValue(text) => Some(text.clone()),
            _ => None,
        }
    }

    fn int(&mut self, key: &str) -> Option<u64> {
        match self.0.remove(key)? {
            Value::IntValue(value) => u64::try_from(*value).ok(),
            _ => None,
        }
    }

    fn boolean(&mut self, key: &str) -> Option<bool> {
        match self.0.remove(key)? {
            Value::BoolValue(value) => Some(*value),
            _ => None,
        }
    }

    fn list(&mut self, key: &str) -> Option<Vec<String>> {
        let Value::ArrayValue(array) = self.0.remove(key)? else {
            return None;
        };
        array
            .values
            .iter()
            .map(|item| match item.value.as_ref()? {
                Value::StringValue(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn counts(&mut self, prefix: &str) -> Option<BTreeMap<String, u64>> {
        let keys: Vec<&str> = self
            .0
            .keys()
            .copied()
            .filter(|key| key.starts_with(prefix))
            .collect();
        keys.into_iter()
            .map(|key| Some((key[prefix.len()..].to_owned(), self.int(key)?)))
            .collect()
    }
}
