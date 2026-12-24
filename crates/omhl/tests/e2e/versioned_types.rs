//! Two programs of different versions on one database: the normal `omhl` is the older one.

use std::fs;
use std::path::{Path, PathBuf};

use crate::support;

use serde_json::{Value, json};
use support::child::{Cmd, Output, omhl};
use support::ext::ExtTree;
use support::git::publish_origin_main;
use support::project::Project;
use support::session::with_hexcore_at;
use support::{DEFINITIONS, FixedClock, SeqIds, tenant};

const BEFORE: &str = "before_versioning.dbfix";
const BEFORE_RECORDS: u64 = 11;
const DROPPED_EVENT: &str = "before-publishing-review-comments";

/// One of the two programs on a project: `None` is the normal one.
type Program = Option<&'static str>;

const NORMAL: Program = None;
const ADDS_FIELD: Program = Some("premise-adds-field");
const DROPS_VALUE: Program = Some("premise-drops-value");
const CHECK_BREAKS: Program = Some("check-breaks");

fn newer_binary() -> PathBuf {
    let path = Path::new(env!("CARGO_BIN_EXE_omhl")).with_file_name("omhl-test-catalog");
    assert!(
        path.is_file(),
        "{} is missing: build it with `cargo build -p omhl --features test-catalog --bin omhl-test-catalog` \
         and the same --profile as the tests",
        path.display()
    );

    path
}

fn command(project: &Project, program: Program, args: &[&str]) -> Cmd {
    let command = omhl(args).cwd(project.dir()).xdg(project.xdg());
    match program {
        Some(variant) => command
            .program(&newer_binary())
            .env("OMHL_TEST_CATALOG", variant),
        None => command,
    }
}

fn run(project: &Project, program: Program, args: &[&str]) -> Output {
    command(project, program, args).run()
}

fn printed(project: &Project, program: Program, args: &[&str]) -> String {
    let output = run(project, program, args);
    assert_eq!(output.code, Some(0), "{args:?}: {}", output.stderr);

    output.stdout
}

fn printed_json(project: &Project, program: Program, args: &[&str]) -> Value {
    let args: Vec<&str> = ["--format", "json"].iter().chain(args).copied().collect();

    serde_json::from_str(&printed(project, program, &args)).expect("the output is JSON")
}

fn request(items: &[Value]) -> String {
    json!({ "items": items }).to_string()
}

fn node(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

fn premise(id: &str, text: &str) -> Value {
    node(id, "premise", &json!({ "text": text, "status": "assumed" }))
}

fn append(project: &Project, program: Program, items: &[Value]) {
    let output = command(project, program, &["append"])
        .stdin(request(items))
        .run();
    assert_eq!(output.code, Some(0), "{}", output.stderr);
}

/// A refused command run for both formats: the text and the JSON of the same database.
fn refusal(project: &Project, program: Program, args: &[&str], stdin: &str) -> (String, Value) {
    let records = total_records(project, program);
    let text = command(project, program, args).stdin(stdin).run();
    let json_args: Vec<&str> = ["--format", "json"].iter().chain(args).copied().collect();
    let json = command(project, program, &json_args).stdin(stdin).run();

    assert_eq!(
        (text.code, json.code),
        (Some(1), Some(1)),
        "{}{}",
        text.stderr,
        json.stderr
    );
    assert_eq!((text.stdout, json.stdout), (String::new(), String::new()));
    assert_eq!(
        total_records(project, program),
        records,
        "nothing is written"
    );

    (
        text.stderr,
        serde_json::from_str(&json.stderr).expect("the refusal is JSON"),
    )
}

fn refused_text(code: &str, detail: &str, message: &str, path: &str) -> String {
    format!("✘ {code} · {message}\n  - {path} · {detail}\n")
}

fn refused_json(code: &str, detail: &str, message: &str, path: &str) -> Value {
    json!({
        "error": {
            "code": code,
            "message": message,
            "details": [{ "path": path, "code": detail, "message": message }],
        }
    })
}

fn total_records(project: &Project, program: Program) -> u64 {
    printed_json(project, program, &["verify"])["total_records"]
        .as_u64()
        .expect("verify counts the records")
}

fn get(project: &Project, program: Program, id: &str) -> Value {
    printed_json(project, program, &["get", id])["node"].clone()
}

fn assert_version(project: &Project, program: Program, id: &str, version: Option<&str>) {
    let text = printed(project, program, &["get", id]);
    let line = format!("\n  version: {}\n", version.unwrap_or("before-versioning"));

    assert!(text.contains(&line), "{id}: {text}");
    assert_eq!(get(project, program, id)["version"], json!(version), "{id}");
}

#[test]
fn it_should_read_a_database_written_before_versioning_and_leave_its_records_untouched() {
    let project = Project::from_fixture(BEFORE);
    let old = [
        "premises.cents",
        "premises.earlier-fits",
        "checks.lint",
        "checks.earlier",
    ];

    let verified = printed(&project, NORMAL, &["verify"]);
    let report = printed_json(&project, NORMAL, &["verify"]);
    let listed = printed_json(&project, NORMAL, &["list", "--type", "premise"]).to_string();
    for id in old {
        assert_version(&project, NORMAL, id, None);
    }
    let head = with_hexcore_at(
        &project.db_path(),
        &FixedClock::default(),
        &SeqIds::new(),
        |hexcore| {
            hexcore
                .chain_head(&tenant("acme"))
                .expect("the head is read")
        },
    );

    assert_eq!(
        verified,
        format!("✔ verify · chain ok · {BEFORE_RECORDS} records\n")
    );
    assert_eq!(
        report,
        json!({
            "ok": true,
            "total_records": BEFORE_RECORDS,
            "total_breaks": 0,
            "breaks": [],
            "chain_head": report["chain_head"],
        })
    );
    assert_eq!(head.seq, BEFORE_RECORDS, "reads add no record");
    assert!(listed.contains("premises.cents"), "{listed}");
    assert!(!listed.contains("\"version\""), "{listed}");

    append(&project, NORMAL, &[premise("premises.new", "New")]);

    let total = BEFORE_RECORDS + DEFINITIONS + 1;
    // The head of before is still a link of a closed chain, so no earlier row changed a byte.
    let chain = with_hexcore_at(
        &project.db_path(),
        &FixedClock::default(),
        &SeqIds::new(),
        |hexcore| {
            hexcore
                .verify_chain(&tenant("acme"), Some(&head.hash))
                .expect("the chain is verified")
        },
    );
    assert_eq!((chain.ok, chain.total_records), (true, total));
    assert_eq!(get(&project, NORMAL, "premises.new")["seq"], json!(total));
    assert_eq!(
        printed(&project, NORMAL, &["verify"]),
        format!("✔ verify · chain ok · {total} records ({DEFINITIONS} type definitions)\n")
    );
    let report = printed_json(&project, NORMAL, &["verify"]);
    assert_eq!(
        (&report["total_records"], &report["type_definitions"]),
        (&json!(total), &json!(DEFINITIONS))
    );
    for id in old {
        assert_version(&project, NORMAL, id, None);
    }
    assert_version(&project, NORMAL, "premises.new", Some("1.0"));
}

#[test]
fn it_should_keep_a_field_added_by_a_newer_program_when_the_older_one_writes() {
    let project = Project::new("acme");
    let first = node(
        "premises.first",
        "premise",
        &json!({ "text": "with note", "status": "assumed", "note": "kept" }),
    );
    append(&project, ADDS_FIELD, &[first]);
    append(&project, NORMAL, &[premise("premises.second", "older")]);
    assert_version(&project, NORMAL, "premises.second", Some("1.1"));
    let mut dropping = premise("premises.first", "without note");
    dropping["base"] = get(&project, NORMAL, "premises.first")["record_id"].clone();

    let (text, error) = refusal(&project, NORMAL, &["append"], &request(&[dropping]));

    let message = "the stored definition of type premise declares a property this program does not \
                   know; keep the field or update the program";
    let refused = (
        "INVALID_RECORD",
        "revision-erases-unknown-field",
        message,
        "/items/0/body/data/note",
    );
    assert_eq!(
        text,
        refused_text(refused.0, refused.1, refused.2, refused.3)
    );
    assert_eq!(
        error,
        refused_json(refused.0, refused.1, refused.2, refused.3)
    );
    assert_eq!(
        get(&project, NORMAL, "premises.first")["data"]["note"],
        json!("kept")
    );
}

#[test]
fn it_should_refuse_a_newer_program_whose_addition_removes_a_value() {
    let project = Project::new("acme");
    append(&project, NORMAL, &[premise("premises.first", "first")]);
    let stored = get(&project, NORMAL, "type-definitions.premise");
    let verified = printed_json(&project, NORMAL, &["verify"]);
    let refused = request(&[premise("premises.second", "refused")]);

    let text = command(&project, DROPS_VALUE, &["append"])
        .stdin(refused.clone())
        .run();
    let error = command(&project, DROPS_VALUE, &["--format", "json", "append"])
        .stdin(refused)
        .run();

    let message =
        "version 1.1 of type premise is not an addition to the one before it; update the program";
    assert_eq!((text.code, error.code), (Some(1), Some(1)));
    assert_eq!(
        text.stderr,
        refused_text(
            "INVALID_SCHEMA",
            "version-not-an-addition",
            message,
            "/types/premise"
        )
    );
    assert_eq!(
        serde_json::from_str::<Value>(&error.stderr).expect("the refusal is JSON"),
        refused_json(
            "INVALID_SCHEMA",
            "version-not-an-addition",
            message,
            "/types/premise"
        )
    );
    extra_check_file(&project, "fmt", "before-commit");
    let dry_run = refusal(&project, DROPS_VALUE, &["load", "--dry-run"], "");
    let load = refusal(&project, DROPS_VALUE, &["load"], "");
    assert_eq!(dry_run, load);
    assert_eq!(
        (
            &load.1["error"]["code"],
            &load.1["error"]["details"][0]["code"]
        ),
        (&json!("INVALID_SCHEMA"), &json!("version-not-an-addition"))
    );
    assert_eq!(printed_json(&project, NORMAL, &["verify"]), verified);
    assert_eq!(get(&project, NORMAL, "type-definitions.premise"), stored);
    assert_eq!(
        get(&project, DROPS_VALUE, "premises.first")["data"]["text"],
        json!("first")
    );
}

const FIXTURE_CHECKS: [(&str, &str, &str); 4] = [
    ("lint", "run the linter", "before-commit"),
    ("fmt", "run the formatter", "before-commit"),
    ("docs", "read the docs", "before-push"),
    ("earlier", "run the old script", "before-commit"),
];
/// With the fixture ones and `review`, more checks in force than one batch takes.
const EXTRA_CHECKS: u64 = 47;
const CHECKS: u64 = FIXTURE_CHECKS.len() as u64 + EXTRA_CHECKS + 1;

fn check_file(project: &Project, slug: &str, how: &str, event: &str, blocking: bool) {
    ExtTree::at(project.dir()).check(
        slug,
        &format!("blocking = {blocking}\nhow = \"{how}\"\n\n[when]\nevent = \"{event}\"\n"),
    );
}

fn extra_check_file(project: &Project, slug: &str, event: &str) {
    check_file(project, slug, "Look at it.", event, false);
}

fn guideline_file(project: &Project, text: &str) {
    ExtTree::at(project.dir()).guideline(
        "money",
        &format!("kind = \"architecture\"\ntext = \"{text}\"\n"),
    );
}

fn remove_check_file(project: &Project, slug: &str) {
    fs::remove_file(project.dir().join(format!(".omhl/checks/{slug}.toml")))
        .expect("the check file is removed");
}

fn project_with_checks_in_force() -> Project {
    let project = Project::from_fixture(BEFORE);
    for (slug, how, event) in FIXTURE_CHECKS {
        check_file(&project, slug, how, event, true);
    }
    for index in 0..EXTRA_CHECKS {
        extra_check_file(&project, &format!("c{index:02}"), "before-commit");
    }
    extra_check_file(&project, "review", DROPPED_EVENT);
    guideline_file(&project, "first text");
    printed(&project, NORMAL, &["load"]);

    project
}

fn check_ids(project: &Project, program: Program) -> Vec<String> {
    let listed = printed_json(
        project,
        program,
        &["list", "--type", "check", "--limit", "200"],
    );

    listed["items"]
        .as_array()
        .expect("the list has items")
        .iter()
        .map(|node| node["id"].as_str().expect("a node has an id").to_owned())
        .collect()
}

fn guideline_text(project: &Project) -> Value {
    get(project, CHECK_BREAKS, "guidelines.money")["data"]["text"].clone()
}

/// The `load` of the newer program that must write nothing, in both formats.
fn refused_load(project: &Project) -> (String, Value) {
    let refused = refusal(project, CHECK_BREAKS, &["load"], "");
    assert_eq!(guideline_text(project), json!("first text"));

    refused
}

#[test]
fn it_should_move_every_check_at_once_and_leave_the_older_program_read_and_retire_only() {
    let project = project_with_checks_in_force();
    guideline_file(&project, "second text");

    // The files the older program accepts.
    let (_, older) = refused_load(&project);
    assert_eq!(older["error"]["code"], json!("INVALID_RECORD"), "{older}");

    extra_check_file(&project, "review", "before-commit");
    ExtTree::at(project.dir()).check("c00", "unknown = 1\n");
    let (_, invalid) = refused_load(&project);
    assert_eq!(
        invalid["error"]["code"],
        json!("extensions-invalid"),
        "{invalid}"
    );

    remove_check_file(&project, "c00");
    let (text, error) = refused_load(&project);
    let message = "type check moves to version 2.0 and these records are left out: checks.c00; \
                   revise or retire every record of the type in one request";
    let next_step = "run `omhl load` with a file for every record left out; retire a check that \
                     must not move with `omhl check retire`";
    let path = error["error"]["details"][0]["path"]
        .as_str()
        .expect("the detail has a path")
        .to_owned();
    assert!(path.starts_with(".omhl/checks/"), "{path}");
    assert_eq!(
        text,
        format!(
            "{}Next: {next_step}.\n",
            refused_text("INVALID_RECORD", "move-incomplete", message, &path)
        )
    );
    let mut expected = refused_json("INVALID_RECORD", "move-incomplete", message, &path);
    expected["error"]["details"][0]["next_step"] = json!(next_step);
    assert_eq!(error, expected);
    let dry_run = run(&project, CHECK_BREAKS, &["load", "--dry-run"]);
    assert_eq!((dry_run.code, dry_run.stderr), (Some(1), text));

    extra_check_file(&project, "c00", "before-commit");
    guideline_file(&project, &"x".repeat(9000));
    let (text, _) = refused_load(&project);
    assert!(
        text.contains(".omhl/guidelines/money.toml · value-too-long"),
        "{text}"
    );

    let items: Vec<Value> = check_ids(&project, CHECK_BREAKS)
        .iter()
        .map(|id| {
            let current = get(&project, CHECK_BREAKS, id);
            let mut data = current["data"].clone();
            if data["when"]["event"] == DROPPED_EVENT {
                data["when"]["event"] = json!("before-commit");
            }
            let mut item = node(id, "check", &data);
            item["base"] = current["record_id"].clone();

            item
        })
        .collect();
    assert_eq!(items.len() as u64, CHECKS);
    let keyed = json!({ "key": "move-1", "items": items }).to_string();
    let (text, error) = refusal(&project, CHECK_BREAKS, &["append"], &keyed);
    let message = "a request that moves a type cannot carry an idempotency key; send it again \
                   without the key";
    assert_eq!(
        text,
        refused_text("INVALID_INPUT", "move-takes-no-key", message, "/key")
    );
    assert_eq!(
        error,
        refused_json("INVALID_INPUT", "move-takes-no-key", message, "/key")
    );

    guideline_file(&project, "second text");
    printed(&project, CHECK_BREAKS, &["load"]);

    let moved = check_ids(&project, CHECK_BREAKS);
    assert_eq!(moved.len() as u64, CHECKS);
    for id in &moved {
        assert_eq!(
            get(&project, CHECK_BREAKS, id)["version"],
            json!("2.0"),
            "{id}"
        );
    }
    assert_eq!(guideline_text(&project), json!("second text"));

    // The older program afterwards.
    assert_version(&project, NORMAL, "checks.c01", Some("2.0"));
    assert_eq!(check_ids(&project, NORMAL), moved);
    printed(&project, NORMAL, &["verify"]);
    remove_check_file(&project, "c01");
    publish_origin_main(project.dir());
    printed(
        &project,
        NORMAL,
        &["check", "retire", "checks.c01", "--owner-override"],
    );
    assert_eq!(check_ids(&project, NORMAL).len() as u64, CHECKS - 1);

    let late = request(&[premise("premises.late", "refused")]);
    let (text, error) = refusal(&project, NORMAL, &["append"], &late);
    let message = "type check is stored in version 2.0, newer than this program; only its records \
                   can be retired; update the program";
    assert_eq!(
        text,
        refused_text(
            "INVALID_RECORD",
            "newer-program-required",
            message,
            "/items/0/body"
        )
    );
    assert_eq!(
        error,
        refused_json(
            "INVALID_RECORD",
            "newer-program-required",
            message,
            "/items/0/body"
        )
    );
    guideline_file(&project, "third text");
    let (_, error) = refusal(&project, NORMAL, &["load"], "");
    assert_eq!(
        error["error"]["details"][0]["code"],
        json!("newer-program-required"),
        "{error}"
    );
}

#[test]
fn it_should_ignore_the_test_catalog_variable_in_the_normal_program() {
    let project = Project::new("acme");

    let output = command(&project, NORMAL, &["append"])
        .env("OMHL_TEST_CATALOG", "premise-drops-value")
        .stdin(request(&[premise("premises.first", "first")]))
        .run();

    assert_eq!(output.code, Some(0), "{}", output.stderr);
    assert_version(&project, NORMAL, "premises.first", Some("1.0"));
}

#[test]
fn it_should_behave_as_the_normal_program_in_the_test_build_without_the_variable() {
    let project = Project::new("acme");

    let output = omhl(&["append"])
        .program(&newer_binary())
        .cwd(project.dir())
        .xdg(project.xdg())
        .stdin(request(&[premise("premises.first", "first")]))
        .run();

    assert_eq!(output.code, Some(0), "{}", output.stderr);
    assert_version(&project, NORMAL, "premises.first", Some("1.0"));
}
