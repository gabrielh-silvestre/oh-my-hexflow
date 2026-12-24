use crate::support;

use hexcore::chain::{anchor, anchor_doc};
use hexcore::{ChainHead, ErrorCode};
use serde_json::json;
use support::catalog::{catalog_of, note_history, reference_catalog};
use support::tamper::Tamper;
use support::{
    DEFAULT_INSTANT, DEFINITIONS, FixedClock, Harness, Raw, all, append_one, assert_fork_rejected,
    assert_refusal, detail_pairs, nested_data, node, node_lineage, on_small_stack, page, request,
    retire, revise, sid, tenant, ty, unused_record_id,
};

#[test]
fn it_should_return_the_current_revision_when_getting_by_semantic_id() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(
        &mut hexcore,
        node("area.sub.item", "note", json!({"text": "one"})),
    );
    let second = append_one(
        &mut hexcore,
        revise(
            node("area.sub.item", "note", json!({"text": "two"})),
            &first,
        ),
    );

    let view = hexcore
        .get(&tenant("acme"), &sid("area.sub.item"))
        .unwrap()
        .unwrap();

    assert_eq!(view.record_id, second);
    assert_eq!(view.type_name, ty("note"));
    assert_eq!(view.data, json!({"text": "two"}));
    assert_eq!(view.seq, DEFINITIONS + 2);
}

#[test]
fn it_should_list_the_records_of_a_lineage_in_order_when_reading_lineage_records() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(
        &mut hexcore,
        node("area.sub.item", "note", json!({"text": "one"})),
    );
    append_one(
        &mut hexcore,
        revise(
            node("area.sub.item", "note", json!({"text": "two"})),
            &first,
        ),
    );

    let records = hexcore
        .lineage_records(&tenant("acme"), &node_lineage("area.sub.item"))
        .unwrap();

    let summary: Vec<_> = records
        .into_iter()
        .map(|record| (record.seq, record.revises))
        .collect();
    assert_eq!(
        summary,
        [(DEFINITIONS + 1, None), (DEFINITIONS + 2, Some(first))]
    );
}

#[test]
fn it_should_return_none_when_the_id_was_never_written() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();

    let view = hexcore.get(&tenant("acme"), &sid("area.sub.item")).unwrap();

    assert_eq!(view, None);
}

#[test]
fn it_should_hide_a_retired_node_and_allow_revising_on_top_of_the_retirement() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({"text": "one"})));
    let retirement = append_one(&mut hexcore, retire("a.one", &first));
    let hidden = hexcore.get(&tenant("acme"), &sid("a.one")).unwrap();

    append_one(
        &mut hexcore,
        revise(node("a.one", "note", json!({"text": "back"})), &retirement),
    );

    let revived = hexcore
        .get(&tenant("acme"), &sid("a.one"))
        .unwrap()
        .unwrap();
    assert_eq!(hidden, None);
    assert_eq!(revived.data, json!({"text": "back"}));
}

#[test]
fn it_should_copy_type_and_def_hash_from_the_latest_record_when_retiring() {
    let harness = Harness::new();
    let original_hash = reference_catalog()
        .type_hash(&ty("note"))
        .unwrap()
        .as_str()
        .to_owned();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({"text": "one"})));
    drop(hexcore);
    let mut hexcore = harness.open_with(&harness.config(), catalog_of(Vec::new()));

    append_one(&mut hexcore, retire("a.one", &first));

    let retirement_seq = hexcore.chain_head(&tenant("acme")).unwrap().seq;
    drop(hexcore);
    let stored = Tamper::open(&harness.db_path()).read_text(
        "SELECT type || ' ' || def_hash FROM records WHERE tenant = ? AND seq = ?",
        &["acme", &retirement_seq.to_string()],
    );
    assert_eq!(stored, [format!("note {original_hash}")]);
}

#[test]
fn it_should_copy_def_hash_from_the_latest_revision_when_retiring() {
    let harness = Harness::new();
    let first_rule = note_history(&["text"]);
    let grown_rule = note_history(&["text", "extra"]);
    let original_hash = first_rule
        .type_hash(&ty("note"))
        .unwrap()
        .as_str()
        .to_owned();
    let grown_hash = grown_rule
        .type_hash(&ty("note"))
        .unwrap()
        .as_str()
        .to_owned();
    let mut hexcore = harness.open_acme_with(&harness.config(), first_rule);
    let first = append_one(&mut hexcore, node("a.one", "note", json!({"text": "one"})));
    drop(hexcore);
    let mut hexcore = harness.open_with(&harness.config(), grown_rule);
    let second = append_one(
        &mut hexcore,
        revise(node("a.one", "note", json!({"text": "two"})), &first),
    );
    drop(hexcore);
    let mut hexcore = harness.open_with(&harness.config(), catalog_of(Vec::new()));

    append_one(&mut hexcore, retire("a.one", &second));

    let retirement_seq = hexcore.chain_head(&tenant("acme")).unwrap().seq;
    drop(hexcore);
    let (_, def_hash) =
        Raw::open(&harness.db_path()).record_row("acme", i64::try_from(retirement_seq).unwrap());
    assert_ne!(grown_hash, original_hash);
    assert_eq!(def_hash, grown_hash);
}

#[test]
fn it_should_reject_a_second_root_for_an_existing_semantic_id() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap_err();

    assert_fork_rejected(&error, "/items/0/base", &first, false);
}

#[test]
fn it_should_reject_a_revision_with_a_stale_base() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));
    let second = append_one(
        &mut hexcore,
        revise(node("a.one", "note", json!({})), &first),
    );

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![revise(node("a.one", "note", json!({})), &first)],
        ))
        .unwrap_err();

    assert_fork_rejected(&error, "/items/0/base", &second, false);
}

#[test]
fn it_should_reject_a_base_for_a_semantic_id_that_was_never_written() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let item = revise(node("a.one", "note", json!({})), &unused_record_id());

    let error = hexcore
        .append(&request("acme", None, vec![item]))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "base-unknown",
        "/items/0/base",
    );
}

#[test]
fn it_should_reject_a_revision_that_changes_the_type() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![revise(node("a.one", "task", json!({})), &first)],
        ))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "type-changed",
        "/items/0/body/type",
    );
}

#[test]
fn it_should_reject_data_violating_the_schema_and_list_every_violation_of_the_batch() {
    let harness = Harness::new();
    let titled = catalog_of(vec![(
        "titled",
        json!({
            "type": "object",
            "required": ["title"],
            "properties": {"title": {"type": "string", "maxLength": 10}}
        }),
    )]);
    let mut hexcore = harness.open_acme_with(&harness.config(), titled);
    let items = vec![
        node("a.one", "titled", json!({"title": "far too long a title"})),
        node("a.two", "titled", json!({})),
    ];

    let error = hexcore.append(&request("acme", None, items)).unwrap_err();

    assert_eq!(error.code, ErrorCode::InvalidRecord);
    assert_eq!(
        detail_pairs(&error),
        [
            ("/items/0/body/data/title", "max-length"),
            ("/items/1/body/data/title", "required"),
        ]
    );
}

#[test]
fn it_should_reject_a_reserved_semantic_id() {
    let mut harness = Harness::new();
    harness
        .native
        .reserve(sid("reserved.example.id"), ty("note"));
    let mut hexcore = harness.open_acme();

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![node("reserved.example.id", "note", json!({}))],
        ))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::ReservedId,
        "reserved-id",
        "/items/0/body/id",
    );
    assert_eq!(hexcore.chain_head(&tenant("acme")).unwrap().seq, 0);
}

#[test]
fn it_should_mark_a_tenant_node_as_shadowed_when_a_native_gains_the_same_id() {
    let mut harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(&mut hexcore, node("a.one", "note", json!({})));
    drop(hexcore);
    harness.native.reserve(sid("a.one"), ty("note"));
    let mut hexcore = harness.open();

    let view = hexcore
        .get(&tenant("acme"), &sid("a.one"))
        .unwrap()
        .unwrap();

    assert!(view.shadowed);
}

#[test]
fn it_should_not_echo_data_values_in_error_messages() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let secret = "SECRET-VALUE-XYZ";
    let item = node("a.one", "note", json!({"count": secret}));

    let error = hexcore
        .append(&request("acme", None, vec![item]))
        .unwrap_err();

    assert!(!format!("{error:?}").contains(secret));
}

#[test]
fn it_should_round_trip_data_nested_to_the_limit_and_refuse_one_level_more() {
    let (stored, error, head_before, head_after) = on_small_stack(|| {
        let harness = Harness::new();
        let mut hexcore = harness.open_acme();
        append_one(&mut hexcore, node("a.deep", "note", nested_data(126)));
        let head_before = hexcore.chain_head(&tenant("acme")).unwrap();
        let stored = hexcore
            .get(&tenant("acme"), &sid("a.deep"))
            .unwrap()
            .unwrap()
            .data;

        let error = hexcore
            .append(&request(
                "acme",
                None,
                vec![node("a.deeper", "note", nested_data(127))],
            ))
            .unwrap_err();

        let head_after = hexcore.chain_head(&tenant("acme")).unwrap();
        (stored, error, head_before, head_after)
    });

    assert_eq!(stored, nested_data(126));
    assert_refusal(
        &error,
        ErrorCode::InvalidInput,
        "max-depth-exceeded",
        "/items/0/body/data",
    );
    assert_eq!(head_after, head_before);
}

#[test]
fn it_should_refuse_data_nested_thousands_of_levels_without_overflowing_the_stack() {
    const BIG_STACK: usize = 64 * 1024 * 1024;
    const SMALL_STACK: usize = 2 * 1024 * 1024;

    // O valor fundo nasce e morre na thread grande: o `Drop` recursivo do `Value` não cabe em 2 MiB.
    let (error, head_before, head_after) = std::thread::Builder::new()
        .stack_size(BIG_STACK)
        .spawn(|| {
            let harness = Harness::new();
            let mut hexcore = harness.open_acme();
            let deep = request(
                "acme",
                None,
                vec![node("a.deep", "note", nested_data(5_000))],
            );
            let head_before = hexcore.chain_head(&tenant("acme")).unwrap();

            let error = std::thread::scope(|scope| {
                std::thread::Builder::new()
                    .stack_size(SMALL_STACK)
                    .spawn_scoped(scope, || hexcore.append(&deep).unwrap_err())
                    .expect("thread spawns")
                    .join()
                    .expect("thread does not panic")
            });

            let head_after = hexcore.chain_head(&tenant("acme")).unwrap();
            (error, head_before, head_after)
        })
        .expect("thread spawns")
        .join()
        .expect("thread does not panic");

    assert_refusal(
        &error,
        ErrorCode::InvalidInput,
        "max-depth-exceeded",
        "/items/0/body/data",
    );
    assert_eq!(head_after, head_before);
}

#[test]
fn it_should_report_tenant_not_found_for_reads_and_writes_of_an_unknown_tenant() {
    let harness = Harness::new();
    let mut hexcore = harness.open();
    let ghost = tenant("ghost");

    let errors = [
        hexcore
            .append(&request(
                "ghost",
                None,
                vec![node("a.one", "note", json!({}))],
            ))
            .unwrap_err(),
        hexcore.get(&ghost, &sid("a.one")).unwrap_err(),
        hexcore
            .lineage_records(&ghost, &node_lineage("a.one"))
            .unwrap_err(),
        hexcore.list(&ghost, &all(), &page(10)).unwrap_err(),
        hexcore.chain_head(&ghost).unwrap_err(),
    ];

    for error in &errors {
        assert_refusal(
            error,
            ErrorCode::TenantNotFound,
            "tenant-not-found",
            "/tenant",
        );
    }
}

#[test]
fn it_should_reject_a_retirement_of_a_lineage_that_was_never_written() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![retire("a.one", &unused_record_id())],
        ))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "lineage-not-found",
        "/items/0/body/lineage",
    );
}

#[test]
fn it_should_reject_retiring_a_node_that_is_already_retired() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));
    let retirement = append_one(&mut hexcore, retire("a.one", &first));

    let again = hexcore
        .append(&request("acme", None, vec![retire("a.one", &retirement)]))
        .unwrap_err();
    let stale = hexcore
        .append(&request("acme", None, vec![retire("a.one", &first)]))
        .unwrap_err();

    assert_refusal(
        &again,
        ErrorCode::InvalidRecord,
        "already-retired",
        "/items/0/body/lineage",
    );
    assert_fork_rejected(&stale, "/items/0/base", &retirement, true);
}

#[test]
fn it_should_reject_a_retirement_with_a_stale_base() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));
    let second = append_one(
        &mut hexcore,
        revise(node("a.one", "note", json!({})), &first),
    );

    let error = hexcore
        .append(&request("acme", None, vec![retire("a.one", &first)]))
        .unwrap_err();

    assert_fork_rejected(&error, "/items/0/base", &second, false);
}

#[test]
fn it_should_flag_retired_true_in_the_fork_detail_when_the_latest_record_is_a_retirement() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let first = append_one(&mut hexcore, node("a.one", "note", json!({})));
    let retirement = append_one(&mut hexcore, retire("a.one", &first));

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![revise(node("a.one", "note", json!({})), &first)],
        ))
        .unwrap_err();

    assert_fork_rejected(&error, "/items/0/base", &retirement, true);
}

#[test]
fn it_should_fail_with_internal_and_write_nothing_when_the_clock_returns_a_malformed_instant() {
    let mut harness = Harness::new();
    let head_before = harness.open_acme().chain_head(&tenant("acme")).unwrap();
    harness.clock = FixedClock::at("2026-11-07 12:00:00");
    let mut hexcore = harness.open();

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap_err();

    assert_refusal(&error, ErrorCode::Internal, "clock-format", "");
    assert_eq!(hexcore.chain_head(&tenant("acme")).unwrap(), head_before);
}

#[test]
fn it_should_fail_with_internal_and_create_no_tenant_when_the_clock_returns_a_malformed_instant() {
    let mut harness = Harness::new();
    harness.clock = FixedClock::at("2026-11-07 12:00:00");
    let mut hexcore = harness.open();

    let error = hexcore.ensure_tenant(&tenant("acme")).unwrap_err();

    drop(hexcore);
    harness.clock = FixedClock::default();
    let mut reopened = harness.open();
    let info = reopened.ensure_tenant(&tenant("acme")).unwrap();
    assert_refusal(&error, ErrorCode::Internal, "clock-format", "");
    assert!(info.created);
}

#[test]
fn it_should_stamp_every_record_of_a_batch_with_the_same_instant_and_contiguous_seq() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let items = vec![
        node("a.one", "note", json!({})),
        node("a.two", "note", json!({})),
        node("a.three", "note", json!({})),
    ];

    let outcome = hexcore.append(&request("acme", None, items)).unwrap();

    let stamps: Vec<_> = ["a.one", "a.two", "a.three"]
        .into_iter()
        .map(|id| {
            let mut records = hexcore
                .lineage_records(&tenant("acme"), &node_lineage(id))
                .unwrap();
            records.remove(0).at
        })
        .collect();
    let seqs: Vec<_> = outcome.records.iter().map(|record| record.seq).collect();
    assert_eq!(stamps, [DEFAULT_INSTANT; 3]);
    assert_eq!(seqs, [DEFINITIONS + 1, DEFINITIONS + 2, DEFINITIONS + 3]);
}

#[test]
fn it_should_create_a_tenant_once_and_derive_its_anchor_from_the_clock() {
    let harness = Harness::new();
    let mut hexcore = harness.open();
    let acme = tenant("acme");

    let first = hexcore.ensure_tenant(&acme).unwrap();
    let second = hexcore.ensure_tenant(&acme).unwrap();

    assert!(first.created);
    assert!(!second.created);
    assert_eq!(second.anchor, first.anchor);
    assert_eq!(second.created_at, first.created_at);
    assert_eq!(first.created_at, DEFAULT_INSTANT);
    assert_eq!(first.anchor, anchor(&anchor_doc(&acme, DEFAULT_INSTANT)));
}

#[test]
fn it_should_report_the_anchor_as_chain_head_of_an_empty_tenant_and_the_last_record_after_a_write()
{
    let harness = Harness::new();
    let mut hexcore = harness.open();
    let info = hexcore.ensure_tenant(&tenant("acme")).unwrap();
    let empty = hexcore.chain_head(&tenant("acme")).unwrap();

    let outcome = hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({}))],
        ))
        .unwrap();

    let after = hexcore.chain_head(&tenant("acme")).unwrap();
    assert_eq!(
        empty,
        ChainHead {
            seq: 0,
            hash: info.anchor
        }
    );
    assert_eq!(after, outcome.chain_head);
}

#[test]
fn it_should_refuse_an_integer_beyond_safe_integer_range() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let unsafe_int = 1_i64 << 53;

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "note", json!({"count": unsafe_int}))],
        ))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "number-not-safe-integer",
        "/items/0/body/data/count",
    );
}

#[test]
fn it_should_prepend_a_prefix_to_every_detail_path() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![
                node("a.one", "strict-note", json!({})),
                node("a.two", "strict-note", json!({})),
            ],
        ))
        .unwrap_err();

    let prefixed = error.at("/batch/0");

    assert_eq!(
        detail_pairs(&prefixed),
        [
            ("/batch/0/items/0/snapshot", "snapshot-required"),
            ("/batch/0/items/1/snapshot", "snapshot-required"),
        ]
    );
}

#[test]
fn it_should_keep_detail_paths_unchanged_when_prefixing_with_an_empty_string() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![
                node("a.one", "strict-note", json!({})),
                node("a.two", "strict-note", json!({})),
            ],
        ))
        .unwrap_err();

    let prefixed = error.at("");

    assert_eq!(
        detail_pairs(&prefixed),
        [
            ("/items/0/snapshot", "snapshot-required"),
            ("/items/1/snapshot", "snapshot-required"),
        ]
    );
}

#[test]
fn it_should_return_an_empty_list_for_an_unwritten_lineage() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();

    let records = hexcore
        .lineage_records(&tenant("acme"), &node_lineage("a.missing"))
        .unwrap();

    assert_eq!(records, Vec::new());
}
