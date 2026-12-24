use crate::support::{Harness, TICKET, append, assert_invalid_record, node, stored_data};
use serde_json::{Value, json};

fn with(mut data: Value, key: &str, value: &str) -> Value {
    data[key] = json!(value);

    data
}

fn typed_data() -> [(&'static str, &'static str, Value); 3] {
    [
        (
            "premises.p",
            "premise",
            json!({"text": "t", "status": "assumed"}),
        ),
        (
            "decisions.d",
            "decision",
            json!({"text": "t", "evidence": [{"source": "docs", "summary": "s"}]}),
        ),
        ("gaps.g", "gap", json!({"question": "q?", "context": "c"})),
    ]
}

#[test]
fn it_should_return_the_caller_context_exactly_as_written() {
    let harness = Harness::new();
    let mut hexcore = harness.open(&TICKET, &[]);

    for (id, type_name, data) in typed_data() {
        let written = with(data, "ticket", "  Tickets/ABC-12 é  ");

        append(&mut hexcore, vec![node(id, type_name, written.clone())])
            .expect("the record is appended");

        assert_eq!(stored_data(&mut hexcore, id), written);
    }
}

#[test]
fn it_should_refuse_the_context_field_of_another_caller() {
    let harness = Harness::new();
    let mut hexcore = harness.open(&TICKET, &[]);

    for (id, type_name, data) in typed_data() {
        let foreign = with(data, "work_item", "work-items.w1");

        assert_invalid_record(append(&mut hexcore, vec![node(id, type_name, foreign)]));
    }
}

#[test]
fn it_should_refuse_a_context_outside_1_to_200_characters() {
    let harness = Harness::new();
    let mut hexcore = harness.open(&TICKET, &[]);

    for (id, type_name, data) in typed_data() {
        for context in [String::new(), "a".repeat(201)] {
            let written = with(data.clone(), "ticket", &context);

            assert_invalid_record(append(&mut hexcore, vec![node(id, type_name, written)]));
        }
    }
}

#[test]
fn it_should_refuse_a_guideline_with_the_context_field() {
    let harness = Harness::new();
    let mut hexcore = harness.open(&TICKET, &[]);
    let data = with(json!({"text": "t"}), "ticket", "ABC-12");

    assert_invalid_record(append(
        &mut hexcore,
        vec![node("guidelines.g", "guideline", data)],
    ));
}
