use crate::support::{
    Harness, TICKET, TICKET_WITH_SUCCESSOR, append, assert_invalid_record, node, relation,
};
use hexcore::{AppendItem, Hexcore};
use serde_json::json;

fn write_guideline_and_note(hexcore: &mut Hexcore<'_>) {
    append(
        hexcore,
        vec![
            node("guidelines.old", "guideline", json!({"text": "t"})),
            node("notes.new", "policy-note", json!({})),
        ],
    )
    .expect("the records are appended");
}

fn supersedes() -> Vec<AppendItem> {
    vec![relation("supersedes", "notes.new", "guidelines.old")]
}

#[test]
fn it_should_accept_a_successor_named_by_the_caller_as_source_of_supersedes() {
    let harness = Harness::new();
    let mut hexcore = harness.open(&TICKET_WITH_SUCCESSOR, &["policy-note"]);
    write_guideline_and_note(&mut hexcore);

    append(&mut hexcore, supersedes()).expect("the relation is appended");
}

#[test]
fn it_should_refuse_a_source_of_supersedes_the_caller_did_not_name() {
    let harness = Harness::new();
    let mut hexcore = harness.open(&TICKET, &["policy-note"]);
    write_guideline_and_note(&mut hexcore);

    assert_invalid_record(append(&mut hexcore, supersedes()));
}
