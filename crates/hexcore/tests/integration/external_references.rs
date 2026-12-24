use crate::support;

use hexcore::{ErrorCode, Snapshot};
use serde_json::json;
use support::{Harness, append_one, node, sid, tenant, with_snapshot};

#[test]
fn it_should_accept_and_read_back_a_reference_that_is_not_of_git() {
    let harness = Harness::new();
    let reference = Snapshot::new("jira-issue", "PROJ-123").expect("valid reference");
    {
        let mut hexcore = harness.open_acme();
        append_one(
            &mut hexcore,
            with_snapshot(node("a.one", "strict-note", json!({})), reference.clone()),
        );
    }

    let mut hexcore = harness.open();
    let view = hexcore
        .get(&tenant("acme"), &sid("a.one"))
        .unwrap()
        .unwrap();

    let read = view.snapshot.unwrap();
    assert_eq!(read, reference);
    assert_eq!((read.kind(), read.id()), ("jira-issue", "PROJ-123"));
    assert_eq!(
        serde_json::to_value(read).unwrap(),
        json!({"kind": "jira-issue", "id": "PROJ-123"})
    );
}

#[test]
fn it_should_accept_a_reference_at_the_edges_of_the_format() {
    let rows = [
        ("shortest kind", "a".to_owned(), "x".to_owned()),
        ("longest kind", "k".repeat(63), "x".to_owned()),
        (
            "digits and hyphens",
            "s3-object-2-".to_owned(),
            "x".to_owned(),
        ),
        ("31 hex digits", "a".repeat(31), "x".to_owned()),
        (
            "32 hex digits and another letter",
            format!("{}z", "a".repeat(32)),
            "x".to_owned(),
        ),
        ("longest id", "doc".to_owned(), "x".repeat(256)),
        (
            "first and last visible ascii",
            "doc".to_owned(),
            "!~".to_owned(),
        ),
    ];

    for (case, kind, id) in rows {
        let actual = Snapshot::new(&kind, &id)
            .map(|reference| (reference.kind().to_owned(), reference.id().to_owned()))
            .map_err(|error| error.code);

        assert_eq!(actual, Ok((kind, id)), "case {case}");
    }
}

#[test]
fn it_should_refuse_a_reference_just_past_the_edges_of_the_format() {
    let rows = [
        ("empty kind", String::new(), "x".to_owned()),
        ("kind of 64", "k".repeat(64), "x".to_owned()),
        ("number first", "1doc".to_owned(), "x".to_owned()),
        ("hyphen first", "-doc".to_owned(), "x".to_owned()),
        ("uppercase", "Doc".to_owned(), "x".to_owned()),
        ("underscore", "jira_issue".to_owned(), "x".to_owned()),
        (
            "uuid shaped",
            "a1b2c3d4-e5f6-7890-abcd-ef1234567890".to_owned(),
            "x".to_owned(),
        ),
        ("hash of 32", "a".repeat(32), "x".to_owned()),
        ("hash of 40", "c".repeat(40), "x".to_owned()),
        ("empty id", "doc".to_owned(), String::new()),
        ("id of 257", "doc".to_owned(), "x".repeat(257)),
        ("id with space", "doc".to_owned(), "a b".to_owned()),
        (
            "id with control character",
            "doc".to_owned(),
            "a\u{7f}".to_owned(),
        ),
        ("id not ascii", "doc".to_owned(), "caf\u{e9}".to_owned()),
    ];

    for (case, kind, id) in rows {
        let error = Snapshot::new(&kind, &id).expect_err(case);

        assert_eq!(error.code, ErrorCode::InvalidRecord, "case {case}");
        assert_eq!(error.details.len(), 1, "case {case}");
        assert_eq!(error.details[0].code, "snapshot-format", "case {case}");
        assert_eq!(error.details[0].message, "invalid snapshot", "case {case}");
    }
}
