use crate::extensions::model::{Extension, ExtensionIssue, ExtensionKind, RawExtension};
use crate::extensions::parse::parse;
use crate::test_support::omhl::check_data;
use serde_json::{Value, json};

const CHECK_TOML_PATH: &str = ".omhl/checks/lint.toml";
const CHECK_MARKDOWN_PATH: &str = ".omhl/checks/lint.md";
const GUIDELINE_TOML_PATH: &str = ".omhl/guidelines/tone.toml";
const GUIDELINE_MARKDOWN_PATH: &str = ".omhl/guidelines/tone.md";

const CHECK_TOP: &str = "blocking = true\nhow = \"Run lint\"\n";
const CHECK_WHEN: &str = "event = \"before-commit\"\n";

fn check_toml(top: &str, when: &str) -> String {
    format!("{top}\n[when]\n{when}\n")
}

fn raw_check(toml: &str, markdown: Option<&str>) -> RawExtension {
    RawExtension {
        kind: ExtensionKind::Check,
        slug: "lint".to_owned(),
        toml_path: CHECK_TOML_PATH.to_owned(),
        toml: toml.to_owned(),
        markdown_path: markdown.map(|_| CHECK_MARKDOWN_PATH.to_owned()),
        markdown: markdown.map(str::to_owned),
    }
}

fn raw_guideline(toml: &str, markdown: Option<&str>) -> RawExtension {
    RawExtension {
        kind: ExtensionKind::Guideline,
        slug: "tone".to_owned(),
        toml_path: GUIDELINE_TOML_PATH.to_owned(),
        toml: toml.to_owned(),
        markdown_path: markdown.map(|_| GUIDELINE_MARKDOWN_PATH.to_owned()),
        markdown: markdown.map(str::to_owned),
    }
}

fn parsed(raw: &RawExtension) -> Extension {
    parse(raw).expect("the extension parses")
}

fn issues(raw: &RawExtension) -> Vec<ExtensionIssue> {
    parse(raw).expect_err("the extension is refused")
}

fn codes(raw: &RawExtension) -> Vec<&'static str> {
    issues(raw).iter().map(|issue| issue.code).collect()
}

fn has_toml_position(message: &str) -> bool {
    let Some(rest) = message.strip_prefix("not valid TOML at line ") else {
        return false;
    };
    let Some((line, column)) = rest.split_once(", column ") else {
        return false;
    };

    let digits = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());

    digits(line) && digits(column)
}

#[test]
fn it_should_parse_a_complete_check() {
    let toml = check_toml(
        "blocking = true\nhow = \"Run lint\"\nafter = [\"checks.build\"]\n",
        "event = \"before-commit\"\nmatcher = \"Bash\"\n",
    );

    let extension = parsed(&raw_check(&toml, None));

    assert_eq!(extension.kind, ExtensionKind::Check);
    assert_eq!(extension.id, "checks.lint");
    assert_eq!(
        extension.data,
        json!({
            "blocking": true,
            "how": "Run lint",
            "when": {"vocabulary": "closed", "event": "before-commit", "matcher": "Bash"}
        })
    );
    assert_eq!(extension.after, vec!["checks.build".to_owned()]);
    assert_eq!(extension.path, CHECK_TOML_PATH);
}

#[test]
fn it_should_parse_a_check_without_matcher() {
    let toml = check_toml(CHECK_TOP, CHECK_WHEN);

    let extension = parsed(&raw_check(&toml, None));

    assert_eq!(
        extension.data,
        json!({
            "blocking": true,
            "how": "Run lint",
            "when": {"vocabulary": "closed", "event": "before-commit"}
        })
    );
    assert!(extension.data["when"].get("matcher").is_none());
}

#[test]
fn it_should_accept_vocabulary_closed_explicitly() {
    let toml = check_toml(
        CHECK_TOP,
        "event = \"before-commit\"\nvocabulary = \"closed\"\n",
    );

    let extension = parsed(&raw_check(&toml, None));

    assert_eq!(extension.data["when"]["vocabulary"], json!("closed"));
}

#[test]
fn it_should_take_how_from_the_markdown_sibling() {
    let toml = check_toml("blocking = true\n", CHECK_WHEN);

    let extension = parsed(&raw_check(&toml, Some("Long\ntext")));

    assert_eq!(extension.data["how"], json!("Long\ntext"));
}

#[test]
fn it_should_reject_how_in_toml_and_markdown_together() {
    let toml = check_toml(CHECK_TOP, CHECK_WHEN);

    let found = codes(&raw_check(&toml, Some("Long text")));

    assert_eq!(found, vec!["text-conflict"]);
}

#[test]
fn it_should_reject_a_check_without_how_anywhere() {
    let toml = check_toml("blocking = true\n", CHECK_WHEN);

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["text-missing"]);
}

#[test]
fn it_should_reject_a_markdown_that_is_only_line_breaks() {
    let toml = check_toml("blocking = true\n", CHECK_WHEN);

    let found = codes(&raw_check(&toml, Some("\n\r\n")));

    assert_eq!(found, vec!["text-missing"]);
}

#[test]
fn it_should_strip_trailing_newlines_from_the_markdown() {
    let toml = check_toml("blocking = true\n", CHECK_WHEN);

    let extension = parsed(&raw_check(&toml, Some("text\n\n")));

    assert_eq!(extension.data["how"], json!("text"));
}

#[test]
fn it_should_normalize_crlf_in_toml_text() {
    let toml = check_toml("blocking = true\nhow = \"a\\r\\nb\"\n", CHECK_WHEN);

    let extension = parsed(&raw_check(&toml, None));

    assert_eq!(extension.data["how"], json!("a\nb"));
}

#[test]
fn it_should_normalize_crlf_in_the_markdown() {
    let toml = check_toml("blocking = true\n", CHECK_WHEN);

    let extension = parsed(&raw_check(&toml, Some("a\r\nb\rc")));

    assert_eq!(extension.data["how"], json!("a\nb\nc"));
}

#[test]
fn it_should_normalize_lone_cr_in_event_and_matcher() {
    let matcher_toml = check_toml(
        CHECK_TOP,
        "event = \"before-commit\"\nmatcher = \"c\\rd\"\n",
    );
    let event_toml = check_toml(CHECK_TOP, "event = \"a\\rb\"\n");

    let extension = parsed(&raw_check(&matcher_toml, None));

    assert_eq!(extension.data["when"]["matcher"], json!("c\nd"));
    assert_eq!(
        codes(&raw_check(&event_toml, None)),
        vec!["event-unsupported"]
    );
}

#[test]
fn it_should_parse_after_into_the_after_list() {
    let toml = check_toml(
        "blocking = true\nhow = \"Run lint\"\nafter = [\"checks.a\", \"checks.b\"]\n",
        CHECK_WHEN,
    );

    let extension = parsed(&raw_check(&toml, None));

    assert_eq!(
        extension.after,
        vec!["checks.a".to_owned(), "checks.b".to_owned()]
    );
}

#[test]
fn it_should_reject_duplicate_after() {
    let toml = check_toml(
        "blocking = true\nhow = \"Run lint\"\nafter = [\"checks.a\", \"checks.a\"]\n",
        CHECK_WHEN,
    );

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["value-not-allowed"]);
}

#[test]
fn it_should_reject_after_that_is_not_a_check_id() {
    let other_kind = check_toml(
        "blocking = true\nhow = \"Run lint\"\nafter = [\"guidelines.x\"]\n",
        CHECK_WHEN,
    );
    let no_prefix = check_toml(
        "blocking = true\nhow = \"Run lint\"\nafter = [\"nope\"]\n",
        CHECK_WHEN,
    );

    let other_kind_codes = codes(&raw_check(&other_kind, None));
    let no_prefix_codes = codes(&raw_check(&no_prefix, None));

    assert_eq!(other_kind_codes, vec!["value-not-allowed"]);
    assert_eq!(no_prefix_codes, vec!["value-not-allowed"]);
}

#[test]
fn it_should_reject_a_check_depending_on_itself() {
    let toml = check_toml(
        "blocking = true\nhow = \"Run lint\"\nafter = [\"checks.lint\"]\n",
        CHECK_WHEN,
    );

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["value-not-allowed"]);
}

#[test]
fn it_should_parse_a_guideline() {
    let extension = parsed(&raw_guideline(
        "kind = \"business\"\ntext = \"Be brief\"\n",
        None,
    ));

    assert_eq!(extension.kind, ExtensionKind::Guideline);
    assert_eq!(extension.id, "guidelines.tone");
    assert_eq!(
        extension.data,
        json!({"text": "Be brief", "kind": "business"})
    );
    assert!(extension.after.is_empty());
}

#[test]
fn it_should_take_guideline_text_from_the_markdown() {
    let extension = parsed(&raw_guideline("kind = \"business\"\n", Some("Long")));

    assert_eq!(extension.data, json!({"text": "Long", "kind": "business"}));
}

#[test]
fn it_should_parse_a_guideline_with_each_kind() {
    let kinds: Vec<Value> = ["business", "architecture"]
        .iter()
        .map(|kind| {
            let toml = format!("kind = \"{kind}\"\ntext = \"x\"\n");

            parsed(&raw_guideline(&toml, None)).data["kind"].clone()
        })
        .collect();

    assert_eq!(kinds, vec![json!("business"), json!("architecture")]);
}

#[test]
fn it_should_reject_a_guideline_without_kind() {
    let found = issues(&raw_guideline("text = \"x\"\n", None));

    assert_eq!(
        found.iter().map(|issue| issue.code).collect::<Vec<_>>(),
        vec!["kind-missing"]
    );
    assert!(!found[0].message.is_empty());
    assert!(
        found[0]
            .next_step
            .is_some_and(|guidance| !guidance.next_step.is_empty())
    );
}

#[test]
fn it_should_reject_a_guideline_with_an_unknown_kind() {
    let found = issues(&raw_guideline("kind = \"banana\"\ntext = \"x\"\n", None));

    assert_eq!(
        found.iter().map(|issue| issue.code).collect::<Vec<_>>(),
        vec!["kind-invalid"]
    );
    assert!(!found[0].message.is_empty());
    assert!(
        found[0]
            .next_step
            .is_some_and(|guidance| !guidance.next_step.is_empty())
    );
}

#[test]
fn it_should_not_echo_the_unknown_kind_in_the_issue() {
    let found = issues(&raw_guideline("kind = \"banana\"\ntext = \"x\"\n", None));

    let echoed = found[0].message.contains("banana")
        || found[0].next_step.is_some_and(|guidance| {
            guidance.cause.contains("banana") || guidance.next_step.contains("banana")
        });
    assert!(!echoed);
}

#[test]
fn it_should_reject_a_guideline_without_text() {
    let found = codes(&raw_guideline("kind = \"business\"\n", None));

    assert_eq!(found, vec!["text-missing"]);
}

#[test]
fn it_should_reject_after_in_a_guideline() {
    let found = codes(&raw_guideline(
        "kind = \"business\"\ntext = \"x\"\nafter = [\"checks.a\"]\n",
        None,
    ));

    assert_eq!(found, vec!["invalid-toml"]);
}

#[test]
fn it_should_reject_blocking_in_a_guideline() {
    let found = codes(&raw_guideline(
        "kind = \"business\"\ntext = \"x\"\nblocking = true\n",
        None,
    ));

    assert_eq!(found, vec!["invalid-toml"]);
}

#[test]
fn it_should_reject_invalid_toml_with_line_and_column() {
    let raw = raw_check("blocking = \n", None);

    let found = issues(&raw);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].code, "invalid-toml");
    assert_eq!(found[0].path, CHECK_TOML_PATH);
    assert!(
        has_toml_position(&found[0].message),
        "unexpected message: {}",
        found[0].message
    );
    assert!(
        found[0]
            .message
            .starts_with("not valid TOML at line 1, column ")
    );
}

#[test]
fn it_should_not_echo_toml_content_in_the_error() {
    let raw = raw_check("blocking = SECRET-MARKER-9f3\n", None);

    let found = issues(&raw);

    assert!(found.iter().any(|issue| issue.code == "invalid-toml"));
    assert!(
        found
            .iter()
            .all(|issue| !issue.message.contains("SECRET-MARKER-9f3"))
    );
}

#[test]
fn it_should_reject_an_unknown_key() {
    let toml = check_toml(
        "blocking = true\nhow = \"Run lint\"\nextra = 1\n",
        CHECK_WHEN,
    );

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["invalid-toml"]);
}

#[test]
fn it_should_reject_an_unknown_when_key() {
    let toml = check_toml(CHECK_TOP, "event = \"before-commit\"\nfoo = 1\n");

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["invalid-toml"]);
}

#[test]
fn it_should_reject_a_wrong_type() {
    let toml = check_toml("blocking = \"yes\"\nhow = \"Run lint\"\n", CHECK_WHEN);

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["invalid-toml"]);
}

#[test]
fn it_should_reject_a_missing_blocking() {
    let toml = check_toml("how = \"Run lint\"\n", CHECK_WHEN);

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["invalid-toml"]);
}

#[test]
fn it_should_reject_a_missing_event() {
    let toml = check_toml(CHECK_TOP, "matcher = \"Bash\"\n");

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["invalid-toml"]);
}

#[test]
fn it_should_reject_a_vocabulary_other_than_closed() {
    let toml = check_toml(
        CHECK_TOP,
        "event = \"before-commit\"\nvocabulary = \"free\"\n",
    );

    let found = codes(&raw_check(&toml, None));

    assert_eq!(found, vec!["value-not-allowed"]);
}

#[test]
fn it_should_reject_empty_event_and_matcher() {
    let empty_event = check_toml(CHECK_TOP, "event = \"\"\n");
    let empty_matcher = check_toml(CHECK_TOP, "event = \"before-commit\"\nmatcher = \"\"\n");

    let event_codes = codes(&raw_check(&empty_event, None));
    let matcher_codes = codes(&raw_check(&empty_matcher, None));

    assert_eq!(event_codes, vec!["value-not-allowed"]);
    assert_eq!(matcher_codes, vec!["value-not-allowed"]);
}

#[test]
fn it_should_reject_control_characters_in_how() {
    let escape = check_toml("blocking = true\nhow = \"a\\u001bb\"\n", CHECK_WHEN);
    let c1 = check_toml("blocking = true\nhow = \"a\\u0085b\"\n", CHECK_WHEN);

    let escape_issues = issues(&raw_check(&escape, None));
    let c1_issues = issues(&raw_check(&c1, None));

    for found in [escape_issues, c1_issues] {
        assert_eq!(
            found.iter().map(|issue| issue.code).collect::<Vec<_>>(),
            vec!["value-not-allowed"]
        );
        assert!(found.iter().all(|issue| {
            !issue.message.contains('\u{1b}') && !issue.message.contains('\u{85}')
        }));
    }
}

#[test]
fn it_should_reject_control_characters_in_event_and_matcher() {
    let escape_in_event = check_toml(CHECK_TOP, "event = \"a\\u001bb\"\n");
    let del_in_matcher = check_toml(
        CHECK_TOP,
        "event = \"before-commit\"\nmatcher = \"a\\u007fb\"\n",
    );

    let event_codes = codes(&raw_check(&escape_in_event, None));
    let matcher_codes = codes(&raw_check(&del_in_matcher, None));

    assert_eq!(event_codes, vec!["value-not-allowed"]);
    assert_eq!(matcher_codes, vec!["value-not-allowed"]);
}

#[test]
fn it_should_accept_tab_and_newline_in_text() {
    let toml = check_toml("blocking = true\nhow = \"a\\tb\\nc\"\n", CHECK_WHEN);

    let extension = parsed(&raw_check(&toml, None));

    assert_eq!(extension.data["how"], json!("a\tb\nc"));
}

#[test]
fn it_should_reject_text_over_the_schema_limits() {
    let long_how = check_toml(
        &format!("blocking = true\nhow = \"{}\"\n", "x".repeat(8_001)),
        CHECK_WHEN,
    );
    let long_event = check_toml(CHECK_TOP, &format!("event = \"{}\"\n", "x".repeat(101)));
    let long_matcher = check_toml(
        CHECK_TOP,
        &format!(
            "event = \"before-commit\"\nmatcher = \"{}\"\n",
            "x".repeat(201)
        ),
    );
    let long_text = format!("kind = \"business\"\ntext = \"{}\"\n", "x".repeat(2_001));
    let at_limit_how = check_toml(
        &format!("blocking = true\nhow = \"{}\"\n", "é".repeat(8_000)),
        CHECK_WHEN,
    );
    let at_limit_event = check_toml(CHECK_TOP, &format!("event = \"{}\"\n", "é".repeat(100)));
    let at_limit_matcher = check_toml(
        CHECK_TOP,
        &format!(
            "event = \"before-commit\"\nmatcher = \"{}\"\n",
            "é".repeat(200)
        ),
    );
    let at_limit_text = format!("kind = \"business\"\ntext = \"{}\"\n", "é".repeat(2_000));

    let over = [
        issues(&raw_check(&long_how, None)),
        issues(&raw_check(&long_event, None)),
        issues(&raw_check(&long_matcher, None)),
        issues(&raw_guideline(&long_text, None)),
    ];
    let at_limit = [
        parse(&raw_check(&at_limit_how, None)).is_ok(),
        parse(&raw_check(&at_limit_matcher, None)).is_ok(),
        parse(&raw_guideline(&at_limit_text, None)).is_ok(),
    ];

    for found in &over {
        assert_eq!(
            found.iter().map(|issue| issue.code).collect::<Vec<_>>(),
            vec!["value-too-long"]
        );
        assert!(
            found
                .iter()
                .all(|issue| !issue.message.contains("xxxxxxxxxx"))
        );
    }
    assert_eq!(at_limit, [true, true, true]);
    assert_eq!(
        codes(&raw_check(&at_limit_event, None)),
        vec!["event-unsupported"]
    );
}

#[test]
fn it_should_derive_ids_from_kind_and_slug() {
    let check_raw = raw_check(&check_toml(CHECK_TOP, CHECK_WHEN), None);
    let guideline_raw = raw_guideline("kind = \"business\"\ntext = \"Be brief\"\n", None);

    let check = parsed(&check_raw);
    let guideline = parsed(&guideline_raw);

    assert_eq!(check.id, "checks.lint");
    assert_eq!(check.path, check_raw.toml_path);
    assert_eq!(guideline.id, "guidelines.tone");
    assert_eq!(guideline.path, guideline_raw.toml_path);
}

#[test]
fn it_should_reject_a_malformed_after_target_with_the_file_path() {
    let long_segment = format!("checks.{}", "a".repeat(64));
    let targets = [
        "checks.Bad Name",
        "checks.a..b",
        "checks.",
        long_segment.as_str(),
    ];

    let found: Vec<Vec<(String, &'static str)>> = targets
        .iter()
        .map(|target| {
            let top = format!("blocking = true\nhow = \"Run lint\"\nafter = [\"{target}\"]\n");
            issues(&raw_check(&check_toml(&top, CHECK_WHEN), None))
                .into_iter()
                .map(|issue| (issue.path, issue.code))
                .collect()
        })
        .collect();

    assert_eq!(
        found,
        vec![vec![(CHECK_TOML_PATH.to_owned(), "value-not-allowed")]; 4]
    );
}

#[test]
fn it_should_reject_more_than_sixteen_after_targets() {
    let after_of = |count: usize| {
        let targets: Vec<String> = (1..=count).map(|n| format!("\"checks.t{n:02}\"")).collect();
        let top = format!(
            "blocking = true\nhow = \"Run lint\"\nafter = [{}]\n",
            targets.join(", ")
        );
        raw_check(&check_toml(&top, CHECK_WHEN), None)
    };
    let over = after_of(17);
    let at_limit = after_of(16);

    let over_codes = codes(&over);
    let at_limit_parsed = parse(&at_limit).is_ok();

    assert_eq!(over_codes, vec!["value-too-long"]);
    assert!(at_limit_parsed, "sixteen targets must parse");
}

#[test]
fn it_should_reject_invisible_format_characters() {
    let code_points: [u32; 13] = [
        0x200B, 0x200F, 0x2028, 0x202A, 0x202E, 0x2060, 0x2064, 0xFEFF, 0xE0000, 0xE0001, 0xE0020,
        0xE007F, 0x2063,
    ];
    let literal = |code_point: u32| format!("\\U{code_point:08X}");

    let mut unexpected: Vec<String> = Vec::new();
    for code_point in code_points {
        let escaped = literal(code_point);
        let how = check_toml(
            &format!("blocking = true\nhow = \"a{escaped}b\"\n"),
            CHECK_WHEN,
        );
        let event = check_toml(CHECK_TOP, &format!("event = \"a{escaped}b\"\n"));
        let matcher = check_toml(
            CHECK_TOP,
            &format!("event = \"before-commit\"\nmatcher = \"a{escaped}b\"\n"),
        );
        let text = format!("kind = \"business\"\ntext = \"a{escaped}b\"\n");
        let outcomes = [
            ("how", issues(&raw_check(&how, None))),
            ("event", issues(&raw_check(&event, None))),
            ("matcher", issues(&raw_check(&matcher, None))),
            ("text", issues(&raw_guideline(&text, None))),
        ];
        for (field, found) in outcomes {
            let found_codes: Vec<&str> = found.iter().map(|issue| issue.code).collect();
            let echoed = found.iter().any(|issue| {
                issue
                    .message
                    .contains(char::from_u32(code_point).expect("valid code point"))
            });
            if found_codes != ["value-not-allowed"] || echoed {
                unexpected.push(format!("U+{code_point:04X} in {field}: {found_codes:?}"));
            }
        }
    }

    assert!(unexpected.is_empty(), "unexpected outcomes: {unexpected:?}");
}

#[test]
fn it_should_write_the_closed_vocabulary_when_parsing_an_extension() {
    let events = ["before-commit", "before-push", "before-merge"];

    let written: Vec<_> = events
        .iter()
        .map(|event| {
            let toml = check_toml(CHECK_TOP, &format!("event = \"{event}\"\n"));
            parsed(&raw_check(&toml, None)).data["when"].clone()
        })
        .collect();

    let expected: Vec<_> = events
        .iter()
        .map(|event| json!({ "vocabulary": "closed", "event": event }))
        .collect();
    assert_eq!(written, expected);
}

#[test]
fn it_should_reject_a_text_only_extension_whose_event_is_outside_the_closed_list() {
    let toml = check_toml(CHECK_TOP, "event = \"before-deploy\"\n");

    let found = issues(&raw_check(&toml, None));

    assert_eq!(
        found,
        vec![ExtensionIssue {
            path: ".omhl/checks/lint.toml".to_owned(),
            code: "event-unsupported",
            message: "`event` is not one of before-commit, before-push, before-merge, before-publishing-review-comments".to_owned(),
            next_step: None,
        }]
    );
    assert!(!found[0].message.contains("before-deploy"));
}

#[test]
fn it_should_accept_the_instruction_event_in_an_extension_without_run() {
    let toml = check_toml(CHECK_TOP, "event = \"before-publishing-review-comments\"\n");

    let extension = parsed(&raw_check(&toml, None));

    assert_eq!(
        extension.data["when"]["event"],
        json!("before-publishing-review-comments")
    );
}

#[test]
fn it_should_refuse_the_instruction_event_in_an_extension_with_run_as_not_runnable() {
    let toml = format!(
        "{CHECK_TOP}run = [\"true\"]\ntimeout_secs = 60\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-publishing-review-comments\"\n"
    );

    assert_eq!(codes(&raw_check(&toml, None)), vec!["event-not-runnable"]);
}

#[test]
fn it_should_keep_the_event_list_equal_to_the_catalog_enum() {
    let catalog = crate::graphs::catalog().expect("the embedded catalogs build");
    let check = catalog
        .type_def(&hexlog::TypeName::parse("check").expect("valid type name"))
        .expect("the check type exists");

    let listed = &check.schema["properties"]["when"]["properties"]["event"]["enum"];

    assert_eq!(
        crate::mechanical::EVENTS,
        [
            "before-commit",
            "before-push",
            "before-merge",
            "before-publishing-review-comments"
        ]
    );
    assert_eq!(listed, &json!(crate::mechanical::EVENTS));
}

#[test]
fn it_should_run_the_three_events_of_the_list_and_keep_the_instruction_event_apart() {
    assert_eq!(
        crate::mechanical::RUNNABLE_EVENTS,
        ["before-commit", "before-push", "before-merge"]
    );
    assert_eq!(
        crate::mechanical::INSTRUCTION_EVENT,
        "before-publishing-review-comments"
    );
}

#[test]
fn it_should_refuse_an_event_outside_the_list_in_the_load_parser() {
    let toml = check_toml(CHECK_TOP, "event = \"before-lunch\"\n");

    assert_eq!(codes(&raw_check(&toml, None)), vec!["event-unsupported"]);
}

#[test]
fn it_should_report_the_form_issue_of_an_event_before_event_unsupported() {
    let empty = check_toml(CHECK_TOP, "event = \"\"\n");
    let too_long = check_toml(CHECK_TOP, &format!("event = \"{}\"\n", "x".repeat(101)));
    let control = check_toml(CHECK_TOP, "event = \"a\\u001bb\"\n");
    let both = check_toml(
        CHECK_TOP,
        "event = \"before-deploy\"\nvocabulary = \"free\"\n",
    );

    let found = (
        codes(&raw_check(&empty, None)),
        codes(&raw_check(&too_long, None)),
        codes(&raw_check(&control, None)),
        codes(&raw_check(&both, None)),
    );

    assert_eq!(
        found,
        (
            vec!["value-not-allowed"],
            vec!["value-too-long"],
            vec!["value-not-allowed"],
            vec!["event-unsupported", "value-not-allowed"]
        )
    );
}

// Campos mecânicos do check

const REPORT_LINT_TOML: &str = r#"concern = "style"
variant = "lint"
when = { event = "before-commit" }
blocking = true
run = ["cargo", "clippy", "--workspace", "--all-targets", "--locked"]
timeout_secs = 600
expect = [
  { exit = 0, stderr = "(?m)^warning", outcome = "passed_with_warning" },
  { exit = 0, outcome = "passed" },
]
"#;
const REPORT_LINT_MD: &str = "Run clippy on the workspace.\n";

fn report_lint_data() -> Value {
    let mut data = check_data("before-commit", "Run clippy on the workspace.", true);
    data["concern"] = json!("style");
    data["variant"] = json!("lint");
    data["run"] = json!([
        "cargo",
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked"
    ]);
    data["timeout_secs"] = json!(600);
    data["expect"] = json!([
        {"exit": 0, "stderr": "(?m)^warning", "outcome": "passed_with_warning"},
        {"exit": 0, "outcome": "passed"},
    ]);

    data
}

fn mech_toml(over: &[(&str, Option<&str>)]) -> String {
    let mut lines: Vec<String> = [
        "blocking = true",
        "how = \"Run lint\"",
        "run = [\"true\"]",
        "timeout_secs = 60",
        "expect = [{ exit = 0, outcome = \"passed\" }]",
        "[when]",
        "event = \"before-push\"",
    ]
    .map(str::to_owned)
    .to_vec();

    for (key, value) in over {
        let prefix = format!("{key} = ");
        let found = lines.iter().position(|line| line.starts_with(&prefix));
        match (found, value) {
            (Some(index), Some(value)) => lines[index] = format!("{prefix}{value}"),
            (Some(index), None) => {
                lines.remove(index);
            }
            (None, Some(value)) => {
                let when = lines
                    .iter()
                    .position(|line| line == "[when]")
                    .expect("the base has a [when] table");
                lines.insert(when, format!("{prefix}{value}"));
            }
            (None, None) => {}
        }
    }

    format!("{}\n", lines.join("\n"))
}

fn mech_raw(over: &[(&str, Option<&str>)]) -> RawExtension {
    raw_check(&mech_toml(over), None)
}

fn code_list(found: &[ExtensionIssue]) -> Vec<&'static str> {
    found.iter().map(|issue| issue.code).collect()
}

fn echoes(found: &[ExtensionIssue], needle: &str) -> bool {
    found.iter().any(|issue| issue.message.contains(needle))
}

const TWO_STREAMS: &[(&str, Option<&str>)] = &[(
    "expect",
    Some("[{ exit = 0, stdout = \"a\", stderr = \"b\", outcome = \"passed\" }]"),
)];

#[test]
fn it_should_parse_the_lint_check_of_the_report_into_node_data() {
    let raw = raw_check(REPORT_LINT_TOML, Some(REPORT_LINT_MD));

    let extension = parsed(&raw);

    assert_eq!(extension.id, "checks.lint");
    assert_eq!(extension.data, report_lint_data());
    assert_eq!(extension.after, Vec::<String>::new());
    assert_eq!(extension.path, CHECK_TOML_PATH);
    assert!(extension.data.get("snapshot_kind").is_none());
}

#[test]
fn it_should_reject_a_run_with_an_empty_argv() {
    let found = issues(&mech_raw(&[("run", Some("[]"))]));

    assert_eq!(code_list(&found), vec!["run-empty"]);
    assert_eq!(found[0].path, CHECK_TOML_PATH);
    assert_eq!(found[0].message, "run-empty at /run");
}

const FIX: &str = "[\"cargo\", \"fmt\", \"--all\"]";

fn toml_argv(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("\"{item}\"")).collect();

    format!("[{}]", quoted.join(", "))
}

// A última entrada completa o tamanho exato pedido; as cinco primeiras são as maiores aceitas.
fn fix_near_units(last_item_chars: usize) -> String {
    let full = "f".repeat(1_000);
    let mut items = vec![full; 5];

    items.push("s".repeat(last_item_chars));
    toml_argv(&items)
}

#[test]
fn it_should_parse_fix_on_a_before_commit_check_into_node_data() {
    let extension = parsed(&mech_raw(&[
        ("event", Some("\"before-commit\"")),
        ("fix", Some(FIX)),
    ]));

    assert_eq!(extension.data["fix"], json!(["cargo", "fmt", "--all"]));
}

#[test]
fn it_should_accept_fix_at_the_argv_limits_of_run() {
    let accepted: Vec<bool> = [
        toml_argv(&vec!["f".to_owned(); 64]),
        toml_argv(&["f".repeat(1_000)]),
        fix_near_units(981),
    ]
    .into_iter()
    .map(|fix| {
        let over = [
            ("event", Some("\"before-commit\"")),
            ("fix", Some(fix.as_str())),
        ];

        parse(&mech_raw(&over)).is_ok()
    })
    .collect();

    assert_eq!(accepted, [true, true, true]);
}

struct RefusedFix<'a> {
    over: Vec<(&'static str, Option<&'a str>)>,
    code: &'static str,
    message: String,
}

#[test]
fn it_should_refuse_fix_where_the_check_cannot_declare_it() {
    let before_commit = ("event", Some("\"before-commit\""));
    let too_many = toml_argv(&vec!["f".to_owned(); 65]);
    let long_item = toml_argv(&["f".repeat(1_001)]);
    let too_large = fix_near_units(982);
    let refusals = vec![
        RefusedFix {
            over: vec![("run", None), ("fix", Some(FIX))],
            code: "fix-without-run",
            message: "fix-without-run at /fix".to_owned(),
        },
        RefusedFix {
            over: vec![("fix", Some(FIX))],
            code: "fix-event-unsupported",
            message: "fix-event-unsupported at /fix".to_owned(),
        },
        RefusedFix {
            over: vec![("event", Some("\"before-merge\"")), ("fix", Some(FIX))],
            code: "fix-event-unsupported",
            message: "fix-event-unsupported at /fix".to_owned(),
        },
        RefusedFix {
            over: vec![
                ("event", Some("\"before-publishing-review-comments\"")),
                ("fix", Some(FIX)),
            ],
            code: "event-not-runnable",
            message: "`event` before-publishing-review-comments is an instruction event and does \
                       not run a command"
                .to_owned(),
        },
        RefusedFix {
            over: vec![before_commit, ("fix", Some("[]"))],
            code: "fix-empty",
            message: "fix-empty at /fix".to_owned(),
        },
        RefusedFix {
            over: vec![before_commit, ("fix", Some(too_many.as_str()))],
            code: "fix-too-many-items",
            message: "fix-too-many-items at /fix".to_owned(),
        },
        RefusedFix {
            over: vec![before_commit, ("fix", Some(long_item.as_str()))],
            code: "fix-item-too-long",
            message: "fix-item-too-long at /fix/0".to_owned(),
        },
        RefusedFix {
            over: vec![before_commit, ("fix", Some(too_large.as_str()))],
            code: "fix-too-large",
            message: "fix-too-large at /fix".to_owned(),
        },
    ];

    for refusal in &refusals {
        let found = issues(&mech_raw(&refusal.over));

        assert_eq!(
            (
                code_list(&found),
                found[0].path.clone(),
                found[0].message.clone()
            ),
            (
                vec![refusal.code],
                CHECK_TOML_PATH.to_owned(),
                refusal.message.clone()
            ),
            "{:?}",
            refusal.over
        );
    }
}

#[test]
fn it_should_reject_a_timeout_of_zero() {
    let found = issues(&mech_raw(&[("timeout_secs", Some("0"))]));

    assert_eq!(code_list(&found), vec!["timeout-out-of-range"]);
    assert_eq!(found[0].message, "timeout-out-of-range at /timeout_secs");
}

#[test]
fn it_should_reject_a_timeout_above_the_limit() {
    let over = issues(&mech_raw(&[("timeout_secs", Some("7201"))]));
    let at_limit = parsed(&mech_raw(&[("timeout_secs", Some("7200"))]));

    assert_eq!(code_list(&over), vec!["timeout-out-of-range"]);
    assert_eq!(at_limit.data["timeout_secs"], json!(7200));
}

#[test]
fn it_should_reject_an_invalid_regex_without_echoing_it() {
    let over = [(
        "expect",
        Some("[{ exit = 0, stdout = \"(unclosed\", outcome = \"passed\" }]"),
    )];

    let found = issues(&mech_raw(&over));

    assert_eq!(code_list(&found), vec!["regex-invalid"]);
    assert_eq!(found[0].message, "regex-invalid at /expect/0/stdout");
    assert!(!echoes(&found, "unclosed"));
}

const LABEL_FIELDS: [&str; 2] = ["concern", "variant"];

fn label_raw(field: &str, value: &str) -> RawExtension {
    let quoted = format!("\"{value}\"");
    let other = if field == "concern" {
        "variant"
    } else {
        "concern"
    };

    mech_raw(&[(field, Some(&quoted)), (other, Some("\"ok\""))])
}

fn label_codes(field: &str, value: &str) -> Vec<&'static str> {
    code_list(&issues(&label_raw(field, value)))
}

#[test]
fn it_should_accept_a_label_of_one_character() {
    for field in LABEL_FIELDS {
        let extension = parsed(&label_raw(field, "a"));

        assert_eq!(extension.data[field], json!("a"));
    }
}

#[test]
fn it_should_accept_a_label_of_40_characters_with_lowercase_digits_and_hyphen() {
    let label = format!("{}z", "a1-".repeat(13));

    for field in LABEL_FIELDS {
        let extension = parsed(&label_raw(field, &label));

        assert_eq!(extension.data[field], json!(label));
    }
}

#[test]
fn it_should_accept_labels_outside_the_former_vocabulary() {
    let extension = parsed(&mech_raw(&[
        ("concern", Some("\"docs\"")),
        ("variant", Some("\"review\"")),
    ]));

    assert_eq!(
        (&extension.data["concern"], &extension.data["variant"]),
        (&json!("docs"), &json!("review"))
    );
}

#[test]
fn it_should_refuse_a_label_of_41_characters() {
    let found: Vec<_> = LABEL_FIELDS
        .iter()
        .map(|field| label_codes(field, &"a".repeat(41)))
        .collect();

    assert_eq!(found, vec![vec!["value-not-allowed"]; 2]);
}

#[test]
fn it_should_refuse_an_empty_label() {
    let found: Vec<_> = LABEL_FIELDS
        .iter()
        .map(|field| label_codes(field, ""))
        .collect();

    assert_eq!(found, vec![vec!["value-not-allowed"]; 2]);
}

#[test]
fn it_should_refuse_a_label_with_an_uppercase_letter() {
    let found: Vec<_> = LABEL_FIELDS
        .iter()
        .map(|field| label_codes(field, "Docs"))
        .collect();

    assert_eq!(found, vec![vec!["value-not-allowed"]; 2]);
}

#[test]
fn it_should_refuse_a_label_with_a_space() {
    let found: Vec<_> = LABEL_FIELDS
        .iter()
        .map(|field| label_codes(field, "my docs"))
        .collect();

    assert_eq!(found, vec![vec!["value-not-allowed"]; 2]);
}

#[test]
fn it_should_refuse_a_label_with_an_underscore() {
    let found: Vec<_> = LABEL_FIELDS
        .iter()
        .map(|field| label_codes(field, "my_docs"))
        .collect();

    assert_eq!(found, vec![vec!["value-not-allowed"]; 2]);
}

#[test]
fn it_should_refuse_a_label_with_a_non_ascii_letter() {
    let found: Vec<_> = LABEL_FIELDS
        .iter()
        .map(|field| label_codes(field, "revisão"))
        .collect();

    assert_eq!(found, vec![vec!["value-not-allowed"]; 2]);
}

#[test]
fn it_should_refuse_a_concern_without_a_variant() {
    let found = issues(&mech_raw(&[("concern", Some("\"docs\""))]));

    assert_eq!(code_list(&found), vec!["value-not-allowed"]);
}

#[test]
fn it_should_refuse_a_variant_without_a_concern() {
    let found = issues(&mech_raw(&[("variant", Some("\"review\""))]));

    assert_eq!(code_list(&found), vec!["value-not-allowed"]);
}

#[test]
fn it_should_keep_a_former_pair_valid() {
    let extension = parsed(&mech_raw(&[
        ("concern", Some("\"style\"")),
        ("variant", Some("\"lint\"")),
    ]));

    assert_eq!(
        (&extension.data["concern"], &extension.data["variant"]),
        (&json!("style"), &json!("lint"))
    );
}

#[test]
fn it_should_reject_run_without_expect() {
    let found = issues(&mech_raw(&[("expect", None)]));

    assert_eq!(code_list(&found), vec!["expect-missing"]);
    assert_eq!(found[0].message, "expect-missing at /expect");
}

#[test]
fn it_should_reject_an_empty_expect() {
    let found = issues(&mech_raw(&[("expect", Some("[]"))]));

    assert_eq!(code_list(&found), vec!["expect-empty"]);
    assert_eq!(found[0].message, "expect-empty at /expect");
}

#[test]
fn it_should_reject_a_check_over_the_aggregate_size_limit() {
    let how = format!("\"{}\"", "h".repeat(7000));
    let item = format!("\"{}\"", "r".repeat(1000));
    let run = format!("[{}]", vec![item; 5].join(", "));
    let expect = format!(
        "[{{ exit = 0, stdout = \"{}\", outcome = \"passed\" }}]",
        "a".repeat(2830)
    );
    let over = [
        ("how", Some(how.as_str())),
        ("run", Some(run.as_str())),
        ("expect", Some(expect.as_str())),
    ];

    let found = issues(&mech_raw(&over));

    assert_eq!(code_list(&found), vec!["data-too-large"]);
    assert_eq!(found[0].message, "data-too-large");
    assert!(!echoes(&found, "hhhh") && !echoes(&found, "rrrr") && !echoes(&found, "aaaa"));
}

#[test]
fn it_should_reject_a_snapshot_kind_key_as_unknown() {
    let found = issues(&mech_raw(&[("snapshot_kind", Some("\"git-tree\""))]));

    assert_eq!(code_list(&found), vec!["invalid-toml"]);
    assert!(has_toml_position(&found[0].message));
    assert!(!echoes(&found, "snapshot_kind"));
    assert!(
        parse(&mech_raw(&[])).is_ok(),
        "the control without the key parses"
    );
}

#[test]
fn it_should_keep_a_text_only_check_unchanged() {
    let toml = "blocking = true\nhow = \"Run lint\"\n\n[when]\nevent = \"before-commit\"\n";

    let extension = parsed(&raw_check(toml, None));

    assert_eq!(
        extension.data,
        check_data("before-commit", "Run lint", true)
    );
    assert_eq!(extension.data.as_object().map(|keys| keys.len()), Some(3));
}

#[test]
fn it_should_reject_an_unknown_key_in_an_expect_rule() {
    let over = [(
        "expect",
        Some("[{ exit = 0, outcome = \"passed\", extra = 1 }]"),
    )];

    let found = issues(&mech_raw(&over));

    assert_eq!(code_list(&found), vec!["invalid-toml"]);
    assert!(has_toml_position(&found[0].message));
    assert!(
        parse(&mech_raw(&[])).is_ok(),
        "the control without the key parses"
    );
}

#[test]
fn it_should_reject_an_event_outside_the_closed_list_for_a_check_with_run() {
    let found = issues(&mech_raw(&[("event", Some("\"before-deploy\""))]));

    assert_eq!(code_list(&found), vec!["event-unsupported"]);
    assert_eq!(found[0].path, CHECK_TOML_PATH);
    assert!(!echoes(&found, "before-deploy"));
}

#[test]
fn it_should_reject_a_rule_with_both_a_stdout_and_a_stderr_pattern() {
    let found = issues(&mech_raw(TWO_STREAMS));

    assert_eq!(code_list(&found), vec!["rule-two-streams"]);
    assert!(
        found[0]
            .message
            .starts_with("rule-two-streams at /expect/0")
    );
}

#[test]
fn it_should_name_the_one_command_per_check_practice_in_the_two_streams_error() {
    let found = issues(&mech_raw(TWO_STREAMS));

    assert_eq!(
        found[0].message,
        "rule-two-streams at /expect/0: a rule matches stdout or stderr, not both; keep one command per check"
    );
    assert!(found[0].message.contains("one command per check"));
}

mod loosening_criteria {
    use std::fs;
    use std::path::PathBuf;

    use super::super::{CheckToml, WhenToml};
    use crate::native::NativeBase;
    use crate::workflow::branch_policy::{BranchConfig, ExceptionMode, ExceptionRule};
    use crate::workflow::config::{
        CreationGateConfig, GitConfig, InterviewConfig, InterviewWeights, NestingConfig,
        PromotionConfig, ProviderConfig, ProviderName, RequireAtom, SpecsConfig, WorkflowConfig,
        WorktreeConfig,
    };

    const REFERENCE: &str = "skills/review/references/config-loosening-review.md";
    const SECTIONS: [&str; 4] = ["Criteria", "Scope", "Input", "What the reviewer returns"];
    const WORKFLOW_KEYS: [&str; 31] = [
        "[native.run]",
        "[interview]",
        "nesting.min_owner_answers",
        "nesting.max_gaps",
        "specs.dir",
        "specs.max_lines",
        "specs.placeholders",
        "specs.cite_business_premise",
        "promotion.min_work_items",
        "native.checks",
        "prefix",
        "require",
        "[branch]",
        "branch.format",
        "branch.integration",
        "branch.exception",
        "pattern",
        "mode",
        "dry-run-with-mark",
        "dry-run",
        "skip",
        "[git]",
        "git.hooks",
        "[creation_gate]",
        "creation_gate.enabled",
        "[provider]",
        "provider.name",
        "provider.host",
        "provider.require_ci",
        "[worktree]",
        "worktree.dir",
    ];
    const CHECK_FIELDS: [&str; 10] = [
        "blocking",
        "how",
        "after",
        "when",
        "concern",
        "variant",
        "run",
        "fix",
        "timeout_secs",
        "expect",
    ];
    const WHEN_FIELDS: [&str; 3] = ["event", "matcher", "vocabulary"];
    const LOOSENING_CASES: [&str; 12] = [
        "blocking true to false",
        "removing run",
        "REQUIRED_EVENTS",
        "deleting or retiring the check",
        "rising max_lines",
        "item leaving placeholders",
        "cite_business_premise going from true to false",
        "native activation item going from on to off",
        "closure",
        "floor",
        "transitive",
        "recorded type",
    ];

    fn reference_text() -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugin")
            .join(REFERENCE);
        fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()))
    }

    // O texto marca nomes com crases; o nome conta com ou sem elas.
    fn missing_names<'a>(text: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
        let text = text.replace('`', "");
        names
            .into_iter()
            .filter(|name| !text.contains(name))
            .collect()
    }

    fn has_section(text: &str, title: &str) -> bool {
        text.lines()
            .any(|line| line.starts_with('#') && line.trim_start_matches('#').trim() == title)
    }

    fn check_fields_paragraph(text: &str) -> &str {
        text.split("\n\n")
            .find(|paragraph| paragraph.contains(".omhl/checks/<slug>.toml"))
            .unwrap_or_else(|| panic!("missing .omhl/checks/<slug>.toml paragraph"))
    }

    fn check_field_names() -> Vec<&'static str> {
        let check: CheckToml =
            toml::from_str("blocking = true\n[when]\nevent = \"before-push\"\n").expect("check");
        let CheckToml {
            blocking: _,
            how: _,
            after: _,
            when,
            concern: _,
            variant: _,
            run: _,
            fix: _,
            timeout_secs: _,
            expect: _,
        } = check;
        let WhenToml {
            event: _,
            matcher: _,
            vocabulary: _,
        } = when;

        CHECK_FIELDS.into_iter().chain(WHEN_FIELDS).collect()
    }

    // Sem `..` e sem braço curinga: um campo, átomo ou chave novo quebra a compilação até entrar na lista.
    fn required_names() -> Vec<String> {
        let WorkflowConfig {
            specs,
            promotion,
            native: _,
            interview,
            prefixes,
            branch,
            git,
            creation_gate,
            provider: _,
            worktree,
            nesting,
            tests: _,
        } = WorkflowConfig::default();
        let NestingConfig {
            min_owner_answers: _,
            max_gaps: _,
        } = nesting;
        let GitConfig { hooks: _ } = git;
        let CreationGateConfig { enabled: _ } = creation_gate;
        let ProviderConfig {
            name: _,
            host: _,
            require_ci: _,
        } = ProviderConfig {
            name: ProviderName::Github,
            host: String::new(),
            require_ci: false,
        };
        let WorktreeConfig { dir: _ } = worktree;
        let SpecsConfig {
            dir: _,
            max_lines: _,
            placeholders: _,
            cite_business_premise: _,
        } = specs;
        let BranchConfig {
            format: _,
            integration: _,
            exceptions: _,
        } = branch;
        let ExceptionRule {
            pattern: _,
            mode: _,
        } = ExceptionRule {
            pattern: String::new(),
            mode: ExceptionMode::Skip,
        };
        let PromotionConfig { min_work_items: _ } = promotion;
        let InterviewConfig {
            threshold: _,
            weights,
        } = interview;
        let InterviewWeights {
            objective: _,
            constraints: _,
            success: _,
            context: _,
        } = weights;

        let atom = |atom: RequireAtom| match atom {
            RequireAtom::BusinessPremise => "business-premise",
            RequireAtom::TechnicalPremiseConfirmed => "technical-premise-confirmed",
            RequireAtom::AgentPremise => "agent-premise",
            RequireAtom::Spec => "spec",
        };
        let atoms = [
            RequireAtom::BusinessPremise,
            RequireAtom::TechnicalPremiseConfirmed,
            RequireAtom::AgentPremise,
            RequireAtom::Spec,
        ]
        .map(atom);

        let mode = |mode: ExceptionMode| match mode {
            ExceptionMode::DryRunWithMark => "dry-run-with-mark",
            ExceptionMode::DryRun => "dry-run",
            ExceptionMode::Skip => "skip",
        };
        let mode_order = [
            ExceptionMode::DryRunWithMark,
            ExceptionMode::DryRun,
            ExceptionMode::Skip,
        ]
        .map(mode)
        .join(", ");

        let default_types = prefixes.keys().map(String::as_str);
        let native_ids = NativeBase.checks().iter().map(|check| check.id);

        WORKFLOW_KEYS
            .into_iter()
            .chain(atoms)
            .chain(default_types)
            .chain(native_ids)
            .chain(LOOSENING_CASES)
            .map(str::to_owned)
            .chain([mode_order])
            .collect()
    }

    fn names_without(removed: &str) -> String {
        required_names()
            .into_iter()
            .filter(|name| name != removed)
            .collect::<Vec<_>>()
            .join("\n")
    }

    // Retira também os nomes que contêm o removido: a ordem dos modos carrega os três valores.
    fn names_without_any_containing(removed: &str) -> String {
        required_names()
            .into_iter()
            .filter(|name| !name.contains(removed))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn it_should_find_the_loosening_review_reference_with_its_four_sections() {
        let text = reference_text();

        let missing: Vec<_> = SECTIONS
            .into_iter()
            .filter(|title| !has_section(&text, title))
            .collect();

        assert_eq!(missing, Vec::<&str>::new());
    }

    #[test]
    fn it_should_name_every_key_atom_field_type_and_case_in_the_criteria_text() {
        let text = reference_text();
        let names = required_names();
        let paragraph = check_fields_paragraph(&text);

        let mut missing = missing_names(&text, names.iter().map(String::as_str));
        missing.extend(missing_names(paragraph, check_field_names()));

        assert_eq!(missing, Vec::<&str>::new());
    }

    #[test]
    fn it_should_list_the_default_types_and_native_ids_as_required_names() {
        let names = required_names();

        assert!(
            ["feat", "docs", "checks.config-loosening-review"]
                .iter()
                .all(|expected| names.iter().any(|name| name == expected))
        );
    }

    #[test]
    fn it_should_name_a_workflow_key_absent_from_the_text() {
        let text = names_without("specs.max_lines");

        assert_eq!(
            missing_names(&text, required_names().iter().map(String::as_str)),
            vec!["specs.max_lines"]
        );
    }

    #[test]
    fn it_should_name_an_atom_absent_from_the_text() {
        let text = names_without("agent-premise");

        assert_eq!(
            missing_names(&text, required_names().iter().map(String::as_str)),
            vec!["agent-premise"]
        );
    }

    #[test]
    fn it_should_name_a_check_field_absent_from_the_text() {
        let paragraph = check_fields_paragraph(&reference_text()).replace("fix", "");

        assert_eq!(missing_names(&paragraph, check_field_names()), vec!["fix"]);
    }

    #[test]
    fn it_should_name_a_default_type_absent_from_the_text() {
        let text = names_without("bugfix");

        assert_eq!(
            missing_names(&text, required_names().iter().map(String::as_str)),
            vec!["bugfix"]
        );
    }

    #[test]
    fn it_should_name_a_loosening_case_absent_from_the_text() {
        let text = names_without("removing run");

        assert_eq!(
            missing_names(&text, required_names().iter().map(String::as_str)),
            vec!["removing run"]
        );
    }

    #[test]
    fn it_should_name_branch_integration_absent_from_the_text() {
        let text = names_without("branch.integration");

        assert_eq!(
            missing_names(&text, required_names().iter().map(String::as_str)),
            vec!["branch.integration"]
        );
    }

    #[test]
    fn it_should_name_an_exception_mode_absent_from_the_text() {
        for mode in ["dry-run-with-mark", "skip"] {
            let text = names_without_any_containing(mode);
            let names = required_names();

            let missing = missing_names(&text, names.iter().map(String::as_str));

            assert!(missing.contains(&mode), "{mode} is named: {missing:?}");
        }
    }

    #[test]
    fn it_should_name_the_mode_order_absent_from_the_text() {
        let order = "dry-run-with-mark, dry-run, skip";
        let text = names_without(order);

        assert_eq!(
            missing_names(&text, required_names().iter().map(String::as_str)),
            vec![order]
        );
    }

    #[test]
    fn it_should_accept_the_mode_order_with_backticks_around_each_value() {
        let text = "`dry-run-with-mark`, `dry-run`, `skip`";

        assert_eq!(
            missing_names(text, ["dry-run-with-mark, dry-run, skip"]),
            Vec::<&str>::new()
        );
    }

    // Os parágrafos (separados por linha em branco) que nomeiam a âncora.
    fn paragraphs_naming(text: &str, anchor: &str) -> String {
        text.split("\n\n")
            .filter(|paragraph| paragraph.contains(anchor))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn it_should_give_the_direction_of_branch_exception_to_the_owner_and_to_the_agent() {
        let text = reference_text();

        let lines = lines_naming(&text, "branch.exception");

        assert!(lines.iter().any(|line| line.contains("owner")));
        assert!(lines.iter().any(|line| line.contains("agent")));
    }

    #[test]
    fn it_should_give_the_direction_of_branch_integration_to_the_owner() {
        let text = reference_text();

        let lines = lines_naming(&text, "branch.integration");

        assert!(lines.iter().any(|line| line.contains("owner")));
    }

    #[test]
    fn it_should_give_the_three_directions_of_branch_format_by_the_pr_diff() {
        let text = reference_text();

        let block = paragraphs_naming(&text, "branch.format");

        let missing = missing_names(
            &block,
            ["first declaration", "removal", "swap", "owner", "no change"],
        );
        assert_eq!(missing, Vec::<&str>::new());
    }

    fn lines_naming<'a>(text: &'a str, anchor: &str) -> Vec<&'a str> {
        text.lines().filter(|line| line.contains(anchor)).collect()
    }

    #[test]
    fn it_should_name_interview_only_as_outside_the_brake_with_no_direction() {
        let text = reference_text();

        let lines = lines_naming(&text, "[interview]");

        assert!(!lines.is_empty(), "the page names [interview]");
        assert!(lines.iter().all(|line| line.contains("outside the brake")));
        assert!(lines.iter().all(|line| !line.contains("loosen")));
    }

    #[test]
    fn it_should_not_list_interview_as_a_review_target() {
        let text = reference_text();

        let rows: Vec<_> = lines_naming(&text, "[interview]")
            .into_iter()
            .filter(|line| line.starts_with('|'))
            .collect();

        assert_eq!(rows, Vec::<&str>::new());
    }

    #[test]
    fn it_should_say_that_removing_the_native_command_loosens() {
        let text = reference_text();

        let lines = lines_naming(&text, "[native.run]");

        assert!(
            lines
                .iter()
                .any(|line| line.contains("removing") && line.contains("loosens"))
        );
    }

    #[test]
    fn it_should_send_a_changed_native_command_to_the_reviewer_who_judges_if_it_requires_less() {
        let text = reference_text();

        let lines = lines_naming(&text, "[native.run]");

        assert!(lines.iter().any(|line| line.contains("changing")
            && line.contains("reviewer")
            && line.contains("requires less")));
    }

    // CA-003 (EMD-021): as chaves das integrações e a direção de cada uma

    #[test]
    fn it_should_name_each_integration_key_absent_from_the_text() {
        for key in [
            "git.hooks",
            "creation_gate.enabled",
            "provider.name",
            "provider.host",
            "provider.require_ci",
            "worktree.dir",
        ] {
            let text = names_without(key);
            let names = required_names();

            let missing = missing_names(&text, names.iter().map(String::as_str));

            assert_eq!(missing, vec![key], "{key}");
        }
    }

    #[test]
    fn it_should_say_that_turning_the_integration_off_loosens() {
        let text = reference_text();

        let block = paragraphs_naming(&text, "[provider]").to_lowercase();

        assert!(block.contains("off") && block.contains("loosen"), "{block}");
    }

    #[test]
    fn it_should_say_that_removing_require_ci_loosens() {
        let text = reference_text();

        let lines = lines_naming(&text, "require_ci");

        assert!(
            lines.iter().any(|line| line.contains("loosen")),
            "{lines:?}"
        );
    }

    #[test]
    fn it_should_say_that_turning_the_integration_on_tightens() {
        let text = reference_text();

        let block = paragraphs_naming(&text, "[provider]").to_lowercase();

        assert!(block.contains("tighten"), "{block}");
    }

    #[test]
    fn it_should_say_that_changing_the_host_asks_for_attention() {
        let text = reference_text();

        let lines = lines_naming(&text, "provider.host");

        assert!(
            lines.iter().any(|line| line.contains("attention")),
            "{lines:?}"
        );
    }

    #[test]
    fn it_should_say_that_the_worktree_dir_is_neutral() {
        let text = reference_text();

        let lines = lines_naming(&text, "worktree.dir");

        assert!(
            lines.iter().any(|line| line.contains("neutral")),
            "{lines:?}"
        );
    }
}
