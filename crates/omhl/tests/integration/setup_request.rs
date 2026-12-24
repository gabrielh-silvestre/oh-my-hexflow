use std::fs;

use serde_json::{Value, json};

use crate::support::setup::{
    GUIDELINE, Machine, PRODUCT, TENANT, WORK_ITEM, error, error_code, request, write,
};

/// The request with the field of `pointer` removed.
fn without(pointer: &str) -> Value {
    let mut asked = request();
    let (parent, key) = pointer.rsplit_once('/').expect("a pointer");
    asked
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .expect("the parent is an object")
        .remove(key)
        .expect("the field exists");

    asked
}

fn with(pointer: &str, value: Value) -> Value {
    let mut asked = request();
    *asked.pointer_mut(pointer).expect("the field exists") = value;

    asked
}

fn assert_nothing_created(machine: &Machine, case: &str) {
    assert!(!machine.folder("p").exists(), "{case}");
    assert!(!machine.database().exists(), "{case}");
    assert_eq!(
        fs::read_dir(machine.tmp()).expect("read").count(),
        0,
        "{case}"
    );
}

#[test]
fn it_should_name_the_field_of_a_request_with_the_wrong_shape() {
    let missing = [
        "/tenant",
        "/confirmed_by",
        "/confirmed_by/by",
        "/confirmed_by/question",
        "/confirmed_by/answer",
        "/guidelines",
        "/guidelines/0/id",
        "/guidelines/0/kind",
        "/guidelines/0/text",
        "/premises",
        "/premises/0/id",
        "/premises/0/kind",
        "/premises/0/text",
        "/work_item",
        "/work_item/id",
        "/work_item/title",
        "/plan",
        "/gitignore",
    ];
    let mut unknown = request();
    unknown["flow"] = json!("solo");
    let wrong = [
        ("/plan", with("/plan", json!(1))),
        ("/guidelines", with("/guidelines", json!("none"))),
        ("/premises", with("/premises", json!([]))),
        ("/work_item/title", with("/work_item/title", json!(null))),
        ("/flow", unknown),
    ];
    let cases = missing
        .iter()
        .map(|pointer| (*pointer, without(pointer)))
        .chain(wrong);
    let machine = Machine::new();

    for (field, asked) in cases {
        let output = machine.setup(&machine.folder("p"), &asked.to_string());

        let refusal = error(&output);
        assert_eq!(refusal["code"], "setup-request-invalid", "{field}");
        assert_eq!(refusal["details"][0]["path"], field);
        assert_nothing_created(&machine, field);
    }
}

#[test]
fn it_should_refuse_what_the_records_would_refuse_and_name_the_item() {
    let twice = json!([
        request()["premises"][0],
        { "id": PRODUCT, "kind": "technical", "text": "Another." },
    ]);
    let cases = [
        (
            "bad premise id",
            with("/premises/0/id", json!("premises.Bad Name")),
            "premises.Bad Name",
        ),
        (
            "bad premise kind",
            with("/premises/0/kind", json!("wish")),
            PRODUCT,
        ),
        (
            "bad guideline kind",
            with("/guidelines/0/kind", json!("technical")),
            GUIDELINE,
        ),
        (
            "empty guideline text",
            with("/guidelines/0/text", json!("")),
            GUIDELINE,
        ),
        (
            "bad work item id",
            with("/work_item/id", json!("work-items.a/b")),
            "work-items.a/b",
        ),
        (
            "empty title",
            with("/work_item/title", json!("")),
            WORK_ITEM,
        ),
        ("repeated id", with("/premises", twice), PRODUCT),
    ];
    let machine = Machine::new();

    for (case, asked, id) in cases {
        let output = machine.setup(&machine.folder("p"), &asked.to_string());

        let refusal = error(&output);
        assert_eq!(refusal["code"], "setup-request-invalid", "{case}");
        assert_eq!(refusal["context"]["id"], id, "{case}");
        assert!(refusal["context"]["refused"].is_string(), "{case}");
        assert_nothing_created(&machine, case);
    }
}

#[test]
fn it_should_refuse_input_that_is_absent_or_not_a_json_text() {
    let cases: [(&[u8], &str); 4] = [
        (b"", "setup-request-missing"),
        (b" \n\n", "setup-request-missing"),
        (b"{not json", "input-invalid-json"),
        (b"\xff\xfe", "input-not-utf8"),
    ];
    let machine = Machine::new();
    let folder = machine.folder("p");

    for (input, code) in cases {
        let output = machine
            .omhl(&["--format", "json", "setup", folder.to_str().expect("utf-8")])
            .stdin(input)
            .run();

        assert_eq!(error_code(&output), code);
        assert_nothing_created(&machine, code);
    }
}

#[test]
fn it_should_record_every_request_it_accepts_and_leave_the_temporary_folder_empty() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    write(&folder, ".gitignore", "mine/\n");
    let mut asked = with("/guidelines", json!([]));
    asked["premises"][0]["text"] = json!("Acentuação, \"aspas\", emoji 🚀 e\nduas linhas.");
    asked["gitignore"] = json!("ignored because the folder has one\n");

    let done = machine.set_up(&folder, &asked);

    assert_eq!(done["tenant"], TENANT);
    assert_eq!(done["guidelines"], json!([]));
    assert_eq!(
        machine.record_ids(&folder),
        [WORK_ITEM, PRODUCT, "premises.stack"]
    );
    assert_eq!(
        fs::read_to_string(folder.join(".gitignore")).expect("read"),
        "mine/\n"
    );
    assert_eq!(fs::read_dir(machine.tmp()).expect("read").count(), 0);
}
