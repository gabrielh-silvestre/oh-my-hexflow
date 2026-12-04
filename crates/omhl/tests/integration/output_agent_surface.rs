use crate::support;
use serde_json::{Value, json};
use support::cycle;
use support::inproc::run_inproc;

// ---------------------------------------------------------------- chaves do `load` lidas pelo hook (CA-7 iv)

// O texto das notas que o hook `session-start` monta com elas está em `tests/e2e/hook.rs` (`PENDING_NOTE`, `ORPHAN_NOTE`).

fn load_report() -> Value {
    let project = cycle::load_full();
    let run = run_inproc(&project, &["--format", "json", "load"], "");

    serde_json::from_str(run.stdout.trim_end()).expect("the load prints JSON")
}

fn keys_of(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("the value is an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();

    keys
}

#[test]
fn it_should_keep_exactly_the_ten_keys_of_the_load_report() {
    let report = load_report();

    assert_eq!(
        keys_of(&report),
        [
            "created",
            "dry_run",
            "orphan_relations",
            "orphans",
            "relations_created",
            "revised",
            "skipped",
            "tenant",
            "unchanged",
            "warnings",
        ]
    );
}

#[test]
fn it_should_keep_the_types_of_the_load_report_keys_the_session_hook_reads() {
    let report = load_report();

    let shapes = (
        report["tenant"].is_string(),
        [
            "created",
            "revised",
            "relations_created",
            "orphans",
            "warnings",
        ]
        .map(|key| {
            report[key]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        }),
    );

    assert_eq!(shapes, (true, [true; 5]));
}

#[test]
fn it_should_keep_the_ids_the_session_hook_counts_as_pending_and_orphan() {
    let report = load_report();

    assert_eq!(
        (
            &report["created"],
            &report["revised"],
            &report["relations_created"],
            &report["orphans"]
        ),
        (
            &json!(["checks.payroll-new"]),
            &json!(["checks.payroll-revise"]),
            &json!([{ "from": "checks.payroll-new", "to": "checks.payroll-keep" }]),
            &json!(["checks.payroll-orphan"]),
        )
    );
}

#[test]
fn it_should_keep_the_keys_of_each_warning_of_the_load_report() {
    let report = load_report();

    assert_eq!(keys_of(&report["warnings"][0]), ["code", "message", "path"]);
}
