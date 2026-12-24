use crate::support;

use hexcore::{ErrorCode, Hexcore, ListFilter, NodeView, Page, PageRequest, Scalar};
use serde_json::json;
use support::{
    DEFINITIONS, Harness, all, append_one, assert_refusal, commit, field, node, page, relation,
    request, retire, revise, tenant, ty, with_snapshot,
};

fn listed_ids(hexcore: &mut Hexcore<'_>, filter: &ListFilter) -> Vec<String> {
    hexcore
        .list(&tenant("acme"), filter, &page(50))
        .unwrap()
        .items
        .into_iter()
        .map(|view| view.id.as_str().to_owned())
        .collect()
}

fn where_eq(name: &str, value: Scalar) -> ListFilter {
    ListFilter {
        where_eq: vec![(field(name), value)],
        ..all()
    }
}

fn summary(page: &Page<NodeView>) -> (Vec<u64>, Option<u64>) {
    let seqs = page.items.iter().map(|view| view.seq).collect();

    (seqs, page.next_after_seq)
}

#[test]
fn it_should_match_prefixes_only_at_dot_boundaries() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let items = vec![
        node("a.b", "note", json!({})),
        node("a.b.c", "note", json!({})),
        node("a.bc", "note", json!({})),
    ];
    hexcore.append(&request("acme", None, items)).unwrap();
    let filter = ListFilter {
        id_prefix: Some("a.b".to_owned()),
        ..all()
    };

    let ids = listed_ids(&mut hexcore, &filter);

    assert_eq!(ids, ["a.b", "a.b.c"]);
}

#[test]
fn it_should_filter_nodes_by_snapshot() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(
        &mut hexcore,
        with_snapshot(node("a.one", "strict-note", json!({})), commit('a')),
    );
    append_one(
        &mut hexcore,
        with_snapshot(node("a.two", "strict-note", json!({})), commit('b')),
    );
    let filter = ListFilter {
        snapshot: Some(commit('a')),
        ..all()
    };

    let ids = listed_ids(&mut hexcore, &filter);

    assert_eq!(ids, ["a.one"]);
}

#[test]
fn it_should_filter_by_a_top_level_scalar_field() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let items = vec![
        node("a.bool", "note", json!({"x": true})),
        node("a.int", "note", json!({"x": 1})),
        node("a.str", "note", json!({"x": "1"})),
    ];
    hexcore.append(&request("acme", None, items)).unwrap();

    let by_bool = listed_ids(&mut hexcore, &where_eq("x", Scalar::Bool(true)));
    let by_int = listed_ids(&mut hexcore, &where_eq("x", Scalar::Int(1)));
    let by_str = listed_ids(&mut hexcore, &where_eq("x", Scalar::Str("1".to_owned())));

    assert_eq!(by_bool, ["a.bool"]);
    assert_eq!(by_int, ["a.int"]);
    assert_eq!(by_str, ["a.str"]);
}

#[test]
fn it_should_match_a_where_field_only_inside_data_even_when_its_name_equals_an_envelope_field() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    let items = vec![
        node("a.one", "note", json!({"type": "x", "snapshot": "y"})),
        node("b.one", "note", json!({"type": "z"})),
    ];
    hexcore.append(&request("acme", None, items)).unwrap();

    let by_data_value = listed_ids(&mut hexcore, &where_eq("type", Scalar::Str("x".to_owned())));
    let by_envelope_value = listed_ids(
        &mut hexcore,
        &where_eq("type", Scalar::Str("note".to_owned())),
    );

    assert_eq!(by_data_value, ["a.one"]);
    assert!(by_envelope_value.is_empty());
}

#[test]
fn it_should_treat_a_hostile_scalar_value_as_data_and_leave_the_tables_intact() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(&mut hexcore, node("a.one", "note", json!({"x": "ok"})));
    let hostile = where_eq("x", Scalar::Str("'; DROP TABLE records; --".to_owned()));

    let matched = listed_ids(&mut hexcore, &hostile);

    let intact = listed_ids(&mut hexcore, &where_eq("x", Scalar::Str("ok".to_owned())));
    assert!(matched.is_empty());
    assert_eq!(intact, ["a.one"]);
}

#[test]
fn it_should_page_by_seq_with_a_keyset_cursor() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    for index in 1..=5 {
        append_one(
            &mut hexcore,
            node(&format!("a.n{index}"), "note", json!({})),
        );
    }
    let acme = tenant("acme");
    let by = |after_seq| PageRequest {
        limit: 2,
        after_seq,
    };

    let first = hexcore.list(&acme, &all(), &by(None)).unwrap();
    let second = hexcore
        .list(&acme, &all(), &by(first.next_after_seq))
        .unwrap();
    let third = hexcore
        .list(&acme, &all(), &by(second.next_after_seq))
        .unwrap();
    let exact_fit = hexcore
        .list(&acme, &all(), &by(Some(DEFINITIONS + 3)))
        .unwrap();

    assert_eq!(
        summary(&first),
        (
            vec![DEFINITIONS + 1, DEFINITIONS + 2],
            Some(DEFINITIONS + 2)
        )
    );
    assert_eq!(
        summary(&second),
        (
            vec![DEFINITIONS + 3, DEFINITIONS + 4],
            Some(DEFINITIONS + 4)
        )
    );
    assert_eq!(summary(&third), (vec![DEFINITIONS + 5], None));
    assert_eq!(
        summary(&exact_fit),
        (vec![DEFINITIONS + 4, DEFINITIONS + 5], None)
    );
}

#[test]
fn it_should_reject_a_page_limit_outside_1_to_200() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();

    for limit in [0, 201] {
        let error = hexcore
            .list(&tenant("acme"), &all(), &page(limit))
            .unwrap_err();

        assert_refusal(&error, ErrorCode::InvalidInput, "page-limit", "/page/limit");
    }
}

#[test]
fn it_should_refuse_an_after_seq_above_the_database_range() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    append_one(&mut hexcore, node("a.one", "note", json!({})));
    let above_range = u64::try_from(i64::MAX).unwrap() + 1;

    for after_seq in [u64::MAX, above_range] {
        let request = PageRequest {
            limit: 10,
            after_seq: Some(after_seq),
        };

        let error = hexcore.list(&tenant("acme"), &all(), &request).unwrap_err();

        assert_refusal(
            &error,
            ErrorCode::InvalidInput,
            "page-after-seq",
            "/page/after_seq",
        );
    }

    let largest = PageRequest {
        limit: 10,
        after_seq: Some(u64::try_from(i64::MAX).unwrap()),
    };
    let accepted = hexcore.list(&tenant("acme"), &all(), &largest).unwrap();
    assert!(accepted.items.is_empty());
}

fn seed_filter_fixture(hexcore: &mut Hexcore<'_>) {
    let revised = append_one(hexcore, node("a.rev", "note", json!({"v": 1})));
    append_one(
        hexcore,
        revise(
            node("a.rev", "note", json!({"v": 2, "zero": 0, "flag": false})),
            &revised,
        ),
    );
    let doomed = append_one(hexcore, node("a.gone", "note", json!({})));
    append_one(hexcore, retire("a.gone", &doomed));
    append_one(
        hexcore,
        node("a.task", "task", json!({"zero": false, "flag": 0})),
    );
    append_one(hexcore, relation("after", "a.rev", "a.task"));
}

#[test]
fn it_should_list_only_live_nodes_with_their_latest_data() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    seed_filter_fixture(&mut hexcore);

    let listed = hexcore.list(&tenant("acme"), &all(), &page(50)).unwrap();

    let summary: Vec<_> = listed
        .items
        .iter()
        .map(|view| (view.id.as_str(), view.data.clone()))
        .collect();
    assert_eq!(
        summary,
        [
            ("a.rev", json!({"v": 2, "zero": 0, "flag": false})),
            ("a.task", json!({"zero": false, "flag": 0})),
        ]
    );
}

#[test]
fn it_should_filter_nodes_by_type_name() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    seed_filter_fixture(&mut hexcore);
    let filter = ListFilter {
        type_name: Some(ty("task")),
        ..all()
    };

    let ids = listed_ids(&mut hexcore, &filter);

    assert_eq!(ids, ["a.task"]);
}

#[test]
fn it_should_return_an_empty_page_when_no_node_matches_the_snapshot() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    seed_filter_fixture(&mut hexcore);
    let filter = ListFilter {
        snapshot: Some(commit('f')),
        ..all()
    };

    let listed = hexcore.list(&tenant("acme"), &filter, &page(50)).unwrap();

    assert_eq!(listed.items, Vec::new());
}

#[test]
fn it_should_distinguish_zero_from_false_in_where_eq() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    seed_filter_fixture(&mut hexcore);

    let by_int_zero = listed_ids(&mut hexcore, &where_eq("zero", Scalar::Int(0)));
    let by_bool_false = listed_ids(&mut hexcore, &where_eq("zero", Scalar::Bool(false)));

    assert_eq!(by_int_zero, ["a.rev"]);
    assert_eq!(by_bool_false, ["a.task"]);
}

#[test]
fn it_should_combine_multiple_where_eq_filters_with_and() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    seed_filter_fixture(&mut hexcore);
    let filter = ListFilter {
        where_eq: vec![
            (field("zero"), Scalar::Int(0)),
            (field("flag"), Scalar::Bool(false)),
        ],
        ..all()
    };

    let ids = listed_ids(&mut hexcore, &filter);

    assert_eq!(ids, ["a.rev"]);
}

#[test]
fn it_should_return_an_empty_page_with_no_cursor_after_the_last_seq() {
    let harness = Harness::new();
    let mut hexcore = harness.open_acme();
    seed_filter_fixture(&mut hexcore);
    let cursor = PageRequest {
        limit: 10,
        after_seq: Some(DEFINITIONS + 6),
    };

    let listed = hexcore.list(&tenant("acme"), &all(), &cursor).unwrap();

    assert_eq!(listed.items, Vec::new());
    assert_eq!(listed.next_after_seq, None);
}
