use std::fmt::Debug;

use crate::test_support::SeqIds;
use crate::{
    ErrorCode, ExternalId, Hash, HexcoreError, IdGenerator, IdempotencyKey, Name, RecordId,
    RelationTypeName, SemanticId, SessionLabel, TenantId, TypeName,
};

fn assert_accepts<T: Debug>(parse: fn(&str) -> Result<T, HexcoreError>, cases: &[String]) {
    for text in cases {
        assert!(parse(text).is_ok(), "should accept {text:?}");
    }
}

fn assert_rejects<T: Debug>(
    parse: fn(&str) -> Result<T, HexcoreError>,
    cases: &[String],
    code: ErrorCode,
    detail_code: &str,
) {
    for text in cases {
        let error = parse(text).unwrap_err();

        assert_eq!(error.code, code, "code for {text:?}");
        assert_eq!(error.details.len(), 1, "details for {text:?}");
        assert_eq!(
            error.details[0].code, detail_code,
            "detail code for {text:?}"
        );
        assert_eq!(error.details[0].path, "", "path for {text:?}");
    }
}

fn texts<const N: usize>(cases: [&str; N]) -> Vec<String> {
    cases.iter().map(|text| (*text).to_owned()).collect()
}

fn assert_name_rules<T: Debug>(parse: fn(&str) -> Result<T, HexcoreError>) {
    let mut accepted = texts(["a", "acme", "a-b", "0a", "a1b2", "a-"]);
    accepted.push("a".repeat(63));
    let mut rejected = texts(["", "A", "a.b", "a_b", "-a", "a b", "á", "a:b"]);
    rejected.push("a".repeat(64));

    assert_accepts(parse, &accepted);
    assert_rejects(parse, &rejected, ErrorCode::InvalidInput, "name-format");
}

#[test]
fn it_should_validate_names_per_the_contract_table() {
    assert_name_rules(Name::parse);
    assert_name_rules(TenantId::parse);
    assert_name_rules(TypeName::parse);
    assert_name_rules(RelationTypeName::parse);
}

#[test]
fn it_should_validate_record_ids_per_the_contract_table() {
    let ids = SeqIds::new();
    let generated = format!("acme:{}", ids.next());
    let mut accepted = texts([
        "acme:0192a000-0000-7000-8000-000000000001",
        "acme:0192a000-0000-7000-9000-000000000001",
        "acme:0192a000-0000-7000-a000-000000000001",
        "acme:0192a000-0000-7000-b000-000000000001",
        "a-b:0192a000-0000-7abc-8def-0123456789ab",
    ]);
    accepted.push(generated);
    let mut rejected = texts([
        "",
        "0192a000-0000-7000-8000-000000000001",
        ":0192a000-0000-7000-8000-000000000001",
        "ACME:0192a000-0000-7000-8000-000000000001",
        "acme:0192A000-0000-7000-8000-000000000001",
        "acme:0192a000-0000-4000-8000-000000000001",
        "acme:0192a000-0000-6000-8000-000000000001",
        "acme:0192a000-0000-7000-7000-000000000001",
        "acme:0192a000-0000-7000-c000-000000000001",
        "acme:0192a00000007000800000000000000001",
        "acme:0192a000-0000-7000-8000-00000000001",
        "acme:0192a000-0000-7000-8000-0000000000011",
        "acme:acme:0192a000-0000-7000-8000-000000000001",
        "acme-0192a000-0000-7000-8000-000000000001",
    ]);
    rejected.push(format!(
        "{}:0192a000-0000-7000-8000-000000000001",
        "a".repeat(64)
    ));

    assert_accepts(RecordId::parse, &accepted);
    assert_rejects(
        RecordId::parse,
        &rejected,
        ErrorCode::InvalidInput,
        "record-id-format",
    );
}

#[test]
fn it_should_validate_hashes_per_the_contract_table() {
    let accepted = vec!["0123456789abcdef".repeat(4), "f".repeat(64)];
    let mut rejected = texts(["", "abc"]);
    rejected.push("a".repeat(63));
    rejected.push("a".repeat(65));
    rejected.push("A".repeat(64));
    rejected.push(format!("{}g", "a".repeat(63)));
    rejected.push(format!("0x{}", "a".repeat(62)));

    assert_accepts(Hash::parse, &accepted);
    assert_rejects(
        Hash::parse,
        &rejected,
        ErrorCode::InvalidInput,
        "hash-format",
    );
}

#[derive(Clone, Copy)]
enum BoundedKind {
    IdempotencyKey,
    ExternalId,
    SessionLabel,
}

fn parse_bounded(kind: BoundedKind, text: &str) -> Result<(), (ErrorCode, String, String)> {
    let result = match kind {
        BoundedKind::IdempotencyKey => IdempotencyKey::parse(text).map(|_| ()),
        BoundedKind::ExternalId => ExternalId::parse(text).map(|_| ()),
        BoundedKind::SessionLabel => SessionLabel::parse(text).map(|_| ()),
    };
    result.map_err(|error| {
        assert_eq!(error.details.len(), 1, "details for {text:?}");
        (
            error.code,
            error.details[0].code.clone(),
            error.details[0].path.clone(),
        )
    })
}

fn dotted(segments: usize, segment: &str) -> String {
    vec![segment; segments].join(".")
}

#[test]
fn it_should_validate_bounded_texts_in_utf16_units() {
    struct Row {
        case: &'static str,
        kind: BoundedKind,
        input: String,
        expected: Result<(), (ErrorCode, String, String)>,
    }
    let refused = |code: ErrorCode, detail: &str| Err((code, detail.to_owned(), String::new()));
    let rows = vec![
        Row {
            case: "validate_idempotency_keys_in_utf16_units/min",
            kind: BoundedKind::IdempotencyKey,
            input: "k".to_owned(),
            expected: Ok(()),
        },
        Row {
            case: "validate_idempotency_keys_in_utf16_units/200_ascii",
            kind: BoundedKind::IdempotencyKey,
            input: "a".repeat(200),
            expected: Ok(()),
        },
        Row {
            case: "validate_idempotency_keys_in_utf16_units/100_emoji",
            kind: BoundedKind::IdempotencyKey,
            input: "😀".repeat(100),
            expected: Ok(()),
        },
        Row {
            case: "validate_idempotency_keys_in_utf16_units/200_bmp",
            kind: BoundedKind::IdempotencyKey,
            input: "é".repeat(200),
            expected: Ok(()),
        },
        Row {
            case: "validate_idempotency_keys_in_utf16_units/empty",
            kind: BoundedKind::IdempotencyKey,
            input: String::new(),
            expected: refused(ErrorCode::InvalidInput, "idempotency-key-format"),
        },
        Row {
            case: "validate_idempotency_keys_in_utf16_units/201_ascii",
            kind: BoundedKind::IdempotencyKey,
            input: "a".repeat(201),
            expected: refused(ErrorCode::InvalidInput, "idempotency-key-format"),
        },
        Row {
            case: "validate_idempotency_keys_in_utf16_units/101_emoji",
            kind: BoundedKind::IdempotencyKey,
            input: "😀".repeat(101),
            expected: refused(ErrorCode::InvalidInput, "idempotency-key-format"),
        },
        Row {
            case: "validate_external_ids_in_utf16_units/min",
            kind: BoundedKind::ExternalId,
            input: "x".to_owned(),
            expected: Ok(()),
        },
        Row {
            case: "validate_external_ids_in_utf16_units/200_ascii",
            kind: BoundedKind::ExternalId,
            input: "a".repeat(200),
            expected: Ok(()),
        },
        Row {
            case: "validate_external_ids_in_utf16_units/100_emoji",
            kind: BoundedKind::ExternalId,
            input: "😀".repeat(100),
            expected: Ok(()),
        },
        Row {
            case: "validate_external_ids_in_utf16_units/200_bmp",
            kind: BoundedKind::ExternalId,
            input: "é".repeat(200),
            expected: Ok(()),
        },
        Row {
            case: "validate_external_ids_in_utf16_units/empty",
            kind: BoundedKind::ExternalId,
            input: String::new(),
            expected: refused(ErrorCode::InvalidRecord, "external-id-format"),
        },
        Row {
            case: "validate_external_ids_in_utf16_units/201_ascii",
            kind: BoundedKind::ExternalId,
            input: "a".repeat(201),
            expected: refused(ErrorCode::InvalidRecord, "external-id-format"),
        },
        Row {
            case: "validate_external_ids_in_utf16_units/101_emoji",
            kind: BoundedKind::ExternalId,
            input: "😀".repeat(101),
            expected: refused(ErrorCode::InvalidRecord, "external-id-format"),
        },
        Row {
            case: "reject_external_id_that_is_empty_or_longer_than_200_characters/surrogate_pair",
            kind: BoundedKind::ExternalId,
            input: format!("{}{}", "a".repeat(199), "\u{1F4A9}"),
            expected: refused(ErrorCode::InvalidRecord, "external-id-format"),
        },
        Row {
            case: "validate_session_labels_in_utf16_units/min",
            kind: BoundedKind::SessionLabel,
            input: "s".to_owned(),
            expected: Ok(()),
        },
        Row {
            case: "validate_session_labels_in_utf16_units/100_ascii",
            kind: BoundedKind::SessionLabel,
            input: "a".repeat(100),
            expected: Ok(()),
        },
        Row {
            case: "validate_session_labels_in_utf16_units/50_emoji",
            kind: BoundedKind::SessionLabel,
            input: "😀".repeat(50),
            expected: Ok(()),
        },
        Row {
            case: "validate_session_labels_in_utf16_units/100_bmp",
            kind: BoundedKind::SessionLabel,
            input: "é".repeat(100),
            expected: Ok(()),
        },
        Row {
            case: "validate_session_labels_in_utf16_units/empty",
            kind: BoundedKind::SessionLabel,
            input: String::new(),
            expected: refused(ErrorCode::InvalidInput, "session-label-format"),
        },
        Row {
            case: "validate_session_labels_in_utf16_units/101_ascii",
            kind: BoundedKind::SessionLabel,
            input: "a".repeat(101),
            expected: refused(ErrorCode::InvalidInput, "session-label-format"),
        },
        Row {
            case: "validate_session_labels_in_utf16_units/51_emoji",
            kind: BoundedKind::SessionLabel,
            input: "😀".repeat(51),
            expected: refused(ErrorCode::InvalidInput, "session-label-format"),
        },
    ];

    for row in rows {
        let actual = parse_bounded(row.kind, &row.input);

        assert_eq!(actual, row.expected, "case {}", row.case);
    }
}

#[test]
fn it_should_validate_semantic_ids_per_the_contract_table() {
    struct Row {
        case: &'static str,
        input: String,
        expected: Result<(), (ErrorCode, String, String)>,
    }
    let refused = Err((
        ErrorCode::InvalidInput,
        "semantic-id-format".to_owned(),
        String::new(),
    ));
    let rows = vec![
        Row {
            case: "accept_valid_semantic_ids/dotted",
            input: "area.sub.item".to_owned(),
            expected: Ok(()),
        },
        Row {
            case: "accept_valid_semantic_ids/single_char",
            input: "a".to_owned(),
            expected: Ok(()),
        },
        Row {
            case: "accept_valid_semantic_ids/hyphen_and_digit",
            input: "a.b-c.d1".to_owned(),
            expected: Ok(()),
        },
        Row {
            case: "accept_valid_semantic_ids/max_length",
            input: format!("{}.aa", dotted(99, "a")),
            expected: Ok(()),
        },
        Row {
            case: "accept_valid_semantic_ids/max_segment",
            input: "a".repeat(63),
            expected: Ok(()),
        },
        Row {
            case: "reject_invalid_semantic_ids/empty",
            input: String::new(),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/leading_dot",
            input: ".a".to_owned(),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/trailing_dot",
            input: "a.".to_owned(),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/double_dot",
            input: "a..b".to_owned(),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/uppercase",
            input: "A.b".to_owned(),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/underscore",
            input: "a_b".to_owned(),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/leading_hyphen",
            input: "-a".to_owned(),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/segment_64",
            input: "a".repeat(64),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/too_long",
            input: format!("{}.aaa", dotted(99, "a")),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/non_ascii",
            input: "á.b".to_owned(),
            expected: refused.clone(),
        },
        Row {
            case: "reject_invalid_semantic_ids/space",
            input: "a b".to_owned(),
            expected: refused,
        },
    ];

    for row in rows {
        let parsed = SemanticId::parse(&row.input);
        if let Ok(ref id) = parsed {
            assert_eq!(id.as_str(), row.input, "case {}", row.case);
        }
        if let Err(ref error) = parsed
            && row.input.chars().count() >= 8
        {
            assert!(
                !error.message.contains(&row.input),
                "message echoes {:?} ({})",
                row.input,
                row.case
            );
        }
        let actual = parsed.map(|_| ()).map_err(|error| {
            assert_eq!(error.details.len(), 1, "case {}", row.case);
            (
                error.code,
                error.details[0].code.clone(),
                error.details[0].path.clone(),
            )
        });

        assert_eq!(actual, row.expected, "case {}", row.case);
    }
}
