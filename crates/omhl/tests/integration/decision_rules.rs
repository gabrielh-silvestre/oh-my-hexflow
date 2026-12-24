//! A opção descartada de uma decisão e as fontes que a evidência dela aceita.

use std::process::ExitCode;

use hexcore::Lineage;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::support::forge::forge;
use crate::support::knowledge::*;
use crate::support::omhl::{discarded_option, node_item};
use crate::support::project::Project;
use crate::support::session::with_hexcore_at;
use crate::support::{FixedClock, SeqIds, agent_author, sid, tenant};

const DECISION: &str = "decisions.limit";
const DISCARDED_POINTER: &str = "/items/0/body/data/discarded";
const EVIDENCE_POINTER: &str = "/items/0/body/data/evidence/0/source";

fn refused_decision(project: &Project, data: Value) -> Refused {
    refuse(project, Who::Claude, &[node(DECISION, "decision", data)])
}

fn record_decision(project: &Project, data: Value) {
    accept(project, Who::Claude, &[node(DECISION, "decision", data)]);
}

fn revise(project: &Project, data: Value) {
    let base = record_id(project, DECISION);
    accept(
        project,
        Who::Claude,
        &[revision(DECISION, "decision", data, &base)],
    );
}

fn refused_revision(project: &Project, data: Value) -> Refused {
    let base = record_id(project, DECISION);

    refuse(
        project,
        Who::Claude,
        &[revision(DECISION, "decision", data, &base)],
    )
}

/// Decisão gravada antes de `discarded`, com um arquivo na evidência.
fn project_with_old_decision() -> Project {
    let project = ledger_project();
    forge(
        &project,
        agent_author(),
        vec![node_item(
            DECISION,
            "decision",
            legacy_decision(&[SOURCE_FILE]),
        )],
    );
    assert_eq!(stored(&project, DECISION)["data"].get("discarded"), None);

    project
}

/// O primeiro record da decisão como está no banco.
fn first_record(project: &Project) -> String {
    with_hexcore_at(
        &project.db_path(),
        &FixedClock::default(),
        &SeqIds::new(),
        |hexcore| {
            let records = hexcore
                .lineage_records(&tenant("acme"), &Lineage::Node(sid(DECISION)))
                .expect("the lineage is read");

            format!("{:?}", records.first().expect("the decision has a record"))
        },
    )
}

// ---------------------------------------------------------------- `discarded`

#[test]
fn it_should_refuse_a_new_decision_without_the_discarded_option() {
    let project = ledger_project();

    let refused = refused_decision(&project, legacy_decision(&["docs"]));

    assert_refused(&refused, "discarded-option-required", DISCARDED_POINTER);
    assert!(refused.text.contains("as a fact"), "{}", refused.text);
}

#[test]
fn it_should_refuse_a_revision_that_drops_the_discarded_option() {
    let project = ledger_project();
    record_decision(&project, decision(&["docs"]));

    let refused = refused_revision(&project, legacy_decision(&["docs"]));

    assert_refused(&refused, "discarded-option-required", DISCARDED_POINTER);
}

#[test]
fn it_should_show_the_discarded_option_in_the_text_and_json_of_a_decision() {
    let project = ledger_project();

    record_decision(&project, decision(&["docs"]));

    assert_eq!(
        stored(&project, DECISION)["data"]["discarded"],
        discarded_option()
    );
    let text = text_of(&project, DECISION);
    assert!(
        text.contains("discarded.option: the other way")
            && text.contains("discarded.reason: it costs more"),
        "{text}"
    );
}

#[test]
fn it_should_revise_an_old_decision_without_discarded_and_with_a_file_source() {
    let project = project_with_old_decision();
    let mut data = legacy_decision(&[SOURCE_FILE]);
    data["text"] = json!("Keep the limit");

    revise(&project, data);

    assert_eq!(
        stored(&project, DECISION)["data"]["text"],
        json!("Keep the limit")
    );
}

#[test]
fn it_should_bind_an_old_decision_once_a_revision_adds_the_discarded_option() {
    let project = project_with_old_decision();
    revise(&project, decision(&["docs"]));

    let without_option = refused_revision(&project, legacy_decision(&["docs"]));
    let with_file = refused_revision(&project, decision(&[SOURCE_FILE]));

    assert_refused(
        &without_option,
        "discarded-option-required",
        DISCARDED_POINTER,
    );
    assert_refused(&with_file, "file-source-in-evidence", EVIDENCE_POINTER);
}

#[test]
fn it_should_leave_stored_records_untouched_and_the_chain_valid() {
    let project = project_with_old_decision();
    let before = first_record(&project);

    revise(&project, decision(&["docs"]));

    assert_eq!(first_record(&project), before);
    let (code, stdout, stderr) = run(project.dir(), project.xdg(), Who::User, &["verify"], "");
    assert_eq!(code, ExitCode::SUCCESS, "{stdout}{stderr}");
}

// ---------------------------------------------------------------- evidência

#[test]
fn it_should_refuse_a_file_path_in_the_evidence_with_or_without_a_line() {
    let project = ledger_project();

    for source in [SOURCE_FILE, "src/ledger.rs:2", "src/ledger.rs:1-3"] {
        let refused = refused_decision(&project, decision(&[source]));

        assert_refused(&refused, "file-source-in-evidence", EVIDENCE_POINTER);
        assert!(
            refused.text.contains("excerpt") && refused.text.contains("write the program first"),
            "{}",
            refused.text
        );
    }
}

#[test]
fn it_should_refuse_a_fact_id_that_does_not_exist_in_the_evidence() {
    let project = ledger_project();

    let refused = refused_decision(&project, decision(&["facts.absent"]));

    assert_refused(&refused, "cited-fact-missing", EVIDENCE_POINTER);
}

#[test]
fn it_should_refuse_a_retired_fact_in_the_evidence() {
    let project = ledger_project();
    accept(
        &project,
        Who::Claude,
        &[node("facts.limit", "fact", limit_fact())],
    );
    let base = record_id(&project, "facts.limit");
    accept(&project, Who::User, &[retirement("facts.limit", &base)]);

    let refused = refused_decision(&project, decision(&["facts.limit"]));

    assert_refused(&refused, "cited-fact-missing", EVIDENCE_POINTER);
}

#[test]
fn it_should_accept_a_fact_recorded_earlier_in_the_same_request() {
    let project = ledger_project();

    accept(
        &project,
        Who::Claude,
        &[
            node("facts.limit", "fact", limit_fact()),
            node(DECISION, "decision", decision(&["facts.limit"])),
        ],
    );

    assert_eq!(
        stored(&project, DECISION)["data"]["evidence"][0]["source"],
        json!("facts.limit")
    );
}

#[test]
fn it_should_accept_evidence_that_is_not_a_project_file() {
    let project = ledger_project();
    let outside = TempDir::new().expect("the folder is created");
    write_source(outside.path(), "other.rs", SOURCE_TEXT);
    let outside_file = outside.path().join("other.rs").display().to_string();
    let sources = [
        "premises.paid-monthly",
        "https://example.com/limits",
        "cargo tree -p omhl",
        outside_file.as_str(),
    ];

    record_decision(&project, decision(&sources));

    let stored_sources: Vec<Value> = stored(&project, DECISION)["data"]["evidence"]
        .as_array()
        .expect("the evidence is a list")
        .iter()
        .map(|entry| entry["source"].clone())
        .collect();
    assert_eq!(json!(stored_sources), json!(sources));
}

#[test]
fn it_should_refuse_every_list_and_punctuation_form_of_a_file_source_in_the_evidence() {
    let project = ledger_project();

    let outcomes: Vec<(&str, String, String)> = LIST_AND_PUNCTUATION_FORMS
        .into_iter()
        .map(|form| {
            let items = [node(DECISION, "decision", decision(&[form]))];
            let (code, path, _) = attempt(&project, &items);

            (form, code, path)
        })
        .collect();

    let expected = LIST_AND_PUNCTUATION_FORMS.map(|form| {
        (
            form,
            "file-source-in-evidence".to_owned(),
            EVIDENCE_POINTER.to_owned(),
        )
    });
    assert_eq!(outcomes, expected);
}

#[test]
fn it_should_refuse_a_fact_id_with_anything_else_in_the_source_and_ask_for_one_id() {
    const FORMS: [&str; 11] = [
        "facts.limit,",
        "facts.limit;",
        "facts.limit.",
        "facts.limit ",
        "facts.limit:2",
        "facts.limit (see note)",
        "facts.limit see note",
        "facts.a, facts.b",
        "facts.a,facts.b",
        "facts.a; facts.b",
        "facts.a facts.b",
    ];
    let project = ledger_project();
    accept(
        &project,
        Who::Claude,
        &["facts.limit", "facts.a", "facts.b"].map(|id| node(id, "fact", limit_fact())),
    );

    let outcomes: Vec<(&str, String, String, bool)> = FORMS
        .into_iter()
        .map(|form| {
            let items = [node(DECISION, "decision", decision(&[form]))];
            let (code, path, text) = attempt(&project, &items);

            (form, code, path, text.contains("cite one id per source"))
        })
        .collect();

    let expected = FORMS.map(|form| {
        (
            form,
            "cited-fact-missing".to_owned(),
            EVIDENCE_POINTER.to_owned(),
            true,
        )
    });
    assert_eq!(outcomes, expected);
    record_decision(&project, decision(&["facts.limit"]));
}

#[test]
fn it_should_refuse_a_decorated_id_of_a_fact_recorded_earlier_in_the_same_request() {
    let project = ledger_project();

    let refused = refuse(
        &project,
        Who::Claude,
        &[
            node("facts.limit", "fact", limit_fact()),
            node(DECISION, "decision", decision(&["facts.limit,"])),
        ],
    );

    assert_refused(
        &refused,
        "cited-fact-missing",
        "/items/1/body/data/evidence/0/source",
    );
}

#[test]
fn it_should_read_a_project_file_named_like_a_fact_id_as_a_file() {
    let project = ledger_project();
    write_source(project.dir(), "facts.md", SOURCE_TEXT);

    let refused = refused_decision(&project, decision(&["facts.md,"]));

    assert_refused(&refused, "file-source-in-evidence", EVIDENCE_POINTER);
}
