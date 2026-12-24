use crate::support;

use std::process::ExitCode;

use omhl::project::Env;
use serde_json::{Value, json};
use support::agent_author;
use support::appfx::AppFixture;
use support::forge::forge;
use support::inproc::{base_env, run_cli_at, run_cli_with_env};
use support::omhl::node_item;
use support::project::Project;

const W1: &str = "work-items.w1";
const W2: &str = "work-items.w2";
const SOLO: &str = "omhl:solo";
const CLAUDE: &str = "claude";
const PREMISE: &str = "premises.p1";
const GAP: &str = "gaps.g1";
const DECISION: &str = "decisions.x1";
const DIVERGENCE: &str = "divergences.d1";
const PARENT_DIV: &str = "divergences.parent-contract";

const RECORD_FORBIDDEN: &str = "role-record-forbidden";
const REVISION_FORBIDDEN: &str = "role-revision-forbidden";
const RETIREMENT_FORBIDDEN: &str = "role-retirement-forbidden";
const ANSWER_FORBIDDEN: &str = "role-answer-forbidden";
const CONFIRMATION_INVALID: &str = "confirmation-invalid";
const MIXED_AUTHORS_CAUSE: &str =
    "the batch mixes records of the solo role with records of the main session";
const MIXED_AUTHORS_STEP: &str = "send one append request per author";
const ANSWER_FORBIDDEN_CAUSE: &str = "the critic answers only a technical gap, and solo answers a business or untyped gap only from a person-confirmed premise";
const ANSWER_FORBIDDEN_STEP: &str = "leave the gap to the owner, confirm the premise with a person, or point the answers relation at a technical gap";

// ---------------------------------------------------------------- ajudantes

fn with_field(mut data: Value, key: &str, value: Value) -> Value {
    data[key] = value;

    data
}

fn work_item(flow: Option<&str>) -> Value {
    let data = json!({ "title": "Ship it", "status": "open" });

    match flow {
        Some(flow) => with_field(data, "flow", json!(flow)),
        None => data,
    }
}

fn premise(kind: &str, work_item: Option<&str>) -> Value {
    let data = json!({ "text": "The queue is durable", "status": "assumed", "kind": kind });
    let data = match kind {
        "business" => with_field(data, "origin", json!("late")),
        _ => data,
    };

    match work_item {
        Some(work_item) => with_field(data, "work_item", json!(work_item)),
        None => data,
    }
}

fn gap(kind: Option<&str>, work_item: &str) -> Value {
    let data = json!({
        "question": "Who deploys?",
        "context": "the spec does not say",
        "work_item": work_item,
    });

    match kind {
        Some(kind) => with_field(data, "kind", json!(kind)),
        None => data,
    }
}

fn decision(work_item: Option<&str>) -> Value {
    let data = json!({
        "text": "Use WAL",
        "evidence": [{ "source": "docs", "summary": "the docs say so" }],
        "discarded": crate::support::omhl::discarded_option(),
    });

    match work_item {
        Some(work_item) => with_field(data, "work_item", json!(work_item)),
        None => data,
    }
}

fn divergence(resolution: &str) -> Value {
    json!({
        "source_ref": "CMP-001",
        "kind": "partial",
        "text": "the code differs from the spec",
        "evidence": [{ "source": "docs", "summary": "the docs say so" }],
        "resolution": resolution,
        "work_item": W1,
    })
}

/// A divergence of `W1` whose `source_ref` points at `source_ref`.
fn divergence_on(source_ref: &str, resolution: &str) -> Value {
    with_field(divergence(resolution), "source_ref", json!(source_ref))
}

fn confirmation(by: &str) -> Value {
    json!({ "by": by, "question": "Is the queue durable?", "answer": "Yes, it is." })
}

fn confirmed_by(mut data: Value, by: &str) -> Value {
    data["status"] = json!("confirmed");
    data["confirmed_by"] = confirmation(by);

    data
}

fn node(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

fn relation(relation_type: &str, from: &str, to: &str) -> Value {
    json!({ "body": { "kind": "relation", "relation_type": relation_type, "from": from, "to": to } })
}

fn retirement(lineage: Value) -> Value {
    let mut item = json!({ "body": { "kind": "retirement" } });
    item["body"]["lineage"] = lineage;

    item
}

fn node_retirement(id: &str) -> Value {
    retirement(json!({ "kind": "node", "id": id }))
}

fn relation_retirement(relation_type: &str, from: &str, to: &str) -> Value {
    retirement(
        json!({ "kind": "relation", "relation_type": relation_type, "from": from, "to": to }),
    )
}

/// A revisão de `id`: o mesmo node com `base` no record vigente.
fn revision(fx: &AppFixture, id: &str, type_name: &str, data: Value) -> Value {
    let current = fx.get(id);
    let base = current["record_id"]
        .as_str()
        .expect("the node carries its record id");

    let mut item = node(id, type_name, &data);
    item["body"]["data"] = data;
    item["base"] = json!(base);

    item
}

fn request(items: Vec<Value>) -> Value {
    let mut request = json!({ "items": [] });
    request["items"] = Value::Array(items);

    request
}

/// O `W1` aberto com o `flow` dado, gravado pelo usuário.
fn fixture_with_work_item(flow: Option<&str>) -> AppFixture {
    let fx = AppFixture::new();
    fx.append_as_user(request(vec![node(W1, "work-item", &work_item(flow))]))
        .expect("the work item is appended");

    fx
}

/// `W1` no fluxo `solo` com a premissa técnica `PREMISE` confirmada por `solo`, o gap técnico `GAP`
/// e a decisão `DECISION`, todos gravados pela sessão principal.
fn solo_fixture() -> AppFixture {
    let fx = fixture_with_work_item(Some("solo"));
    assert_eq!(fx.get(W1)["data"]["flow"], json!("solo"));
    let items = vec![
        node(
            PREMISE,
            "premise",
            &confirmed_by(premise("technical", Some(W1)), "solo"),
        ),
        node(GAP, "gap", &gap(Some("technical"), W1)),
        node(DECISION, "decision", &decision(Some(W1))),
    ];
    fx.append_as_session(request(items))
        .expect("the planning of the solo work item is appended");

    fx
}

fn author_of(fx: &AppFixture, id: &str) -> String {
    fx.get(id)["author"]["agent"]
        .as_str()
        .expect("the node carries its author")
        .to_owned()
}

fn refusal_of(fx: &AppFixture, request: &Value) -> Value {
    fx.append_as_session(request.clone())
        .expect_err("the append is refused")
}

fn code_of(error: &Value) -> String {
    error["error"]["code"]
        .as_str()
        .expect("the error carries a code")
        .to_owned()
}

fn paths_of(error: &Value) -> Vec<String> {
    error["error"]["details"]
        .as_array()
        .expect("the error carries details")
        .iter()
        .map(|detail| {
            detail["path"]
                .as_str()
                .expect("a detail carries a path")
                .to_owned()
        })
        .collect()
}

fn record_count(fx: &AppFixture, type_name: &str) -> usize {
    fx.list(type_name).as_array().map(Vec::len).unwrap_or(0)
}

// ---------------------------------------------------------------- autor

#[test]
fn it_should_record_as_omhl_solo_the_planning_of_a_solo_work_item() {
    let fx = solo_fixture();
    let revision_without_work_item = revision(&fx, DECISION, "decision", decision(None));
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "premise",
            request(vec![node(
                "premises.p2",
                "premise",
                &premise("technical", Some(W1)),
            )]),
            vec!["premises.p2"],
        ),
        (
            "gap",
            request(vec![node("gaps.g2", "gap", &gap(Some("technical"), W1))]),
            vec!["gaps.g2"],
        ),
        (
            "decision",
            request(vec![node("decisions.x2", "decision", &decision(Some(W1)))]),
            vec!["decisions.x2"],
        ),
        (
            "open divergence",
            request(vec![node(DIVERGENCE, "divergence", &divergence("open"))]),
            vec![DIVERGENCE],
        ),
        (
            "rests-on from a stored decision",
            request(vec![relation("rests-on", DECISION, PREMISE)]),
            vec![],
        ),
        (
            "answers from a stored premise",
            request(vec![relation("answers", PREMISE, GAP)]),
            vec![],
        ),
        (
            "source created earlier in the same batch",
            request(vec![
                node("premises.p3", "premise", &premise("technical", Some(W1))),
                node("decisions.x3", "decision", &decision(Some(W1))),
                relation("rests-on", "decisions.x3", "premises.p3"),
            ]),
            vec!["premises.p3", "decisions.x3"],
        ),
        (
            "revision whose payload omits work_item",
            request(vec![revision_without_work_item]),
            vec![DECISION],
        ),
    ];

    for (name, request, ids) in cases {
        fx.append_as_session(request.clone())
            .unwrap_or_else(|error| panic!("{name} is accepted: {error}"));

        for id in ids {
            assert_eq!(author_of(&fx, id), SOLO, "{name}");
        }
    }
}

#[test]
fn it_should_refuse_disallowed_relations_retirements_and_records_in_the_solo_flow() {
    let fx = solo_fixture();
    fx.append_as_session(request(vec![node(
        "premises.p2",
        "premise",
        &premise("technical", Some(W1)),
    )]))
    .expect("the assumed premise is appended");
    let changed_kind = revision(&fx, "premises.p2", "premise", premise("business", Some(W1)));
    let cases = [
        (
            "supports",
            request(vec![relation("supports", DECISION, PREMISE)]),
            RECORD_FORBIDDEN,
        ),
        (
            "contradicts",
            request(vec![relation("contradicts", PREMISE, DECISION)]),
            RECORD_FORBIDDEN,
        ),
        (
            "node retirement",
            request(vec![node_retirement(PREMISE)]),
            RETIREMENT_FORBIDDEN,
        ),
        (
            "relation retirement",
            request(vec![relation_retirement("answers", PREMISE, GAP)]),
            RETIREMENT_FORBIDDEN,
        ),
        (
            "premise without kind",
            request(vec![node(
                "premises.p3",
                "premise",
                &json!({
                    "text": "The queue is durable", "status": "assumed", "work_item": W1,
                }),
            )]),
            RECORD_FORBIDDEN,
        ),
        (
            "gap without kind",
            request(vec![node("gaps.g2", "gap", &gap(None, W1))]),
            RECORD_FORBIDDEN,
        ),
        (
            "changed kind",
            request(vec![changed_kind]),
            REVISION_FORBIDDEN,
        ),
        (
            "divergence created closed",
            request(vec![node(
                DIVERGENCE,
                "divergence",
                &divergence("code-fixed"),
            )]),
            RECORD_FORBIDDEN,
        ),
    ];

    for (name, request, code) in cases {
        let error = refusal_of(&fx, &request);

        assert_eq!(code_of(&error), code, "{name}");
    }
}

#[test]
fn it_should_record_as_claude_what_is_not_the_planning_of_a_solo_work_item() {
    let fx = solo_fixture();
    let adjustment =
        json!({ "text": "Record the harness change.", "work_item": W1, "commit": "a".repeat(40) });
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "work item",
            request(vec![node(W2, "work-item", &work_item(Some("solo")))]),
            vec![W2],
        ),
        (
            "harness adjustment",
            request(vec![node(
                "harness-adjustments.adj-one",
                "harness-adjustment",
                &adjustment,
            )]),
            vec!["harness-adjustments.adj-one"],
        ),
        (
            "record with no work item",
            request(vec![node("decisions.orphan", "decision", &decision(None))]),
            vec!["decisions.orphan"],
        ),
    ];

    for (name, request, ids) in cases {
        fx.append_as_session(request.clone())
            .unwrap_or_else(|error| panic!("{name} is accepted: {error}"));

        for id in ids {
            assert_eq!(author_of(&fx, id), CLAUDE, "{name}");
        }
    }
}

#[test]
fn it_should_record_as_claude_the_planning_of_a_work_item_without_solo_flow() {
    for flow in [None, Some("roles")] {
        let fx = fixture_with_work_item(flow);
        let items = vec![
            node(PREMISE, "premise", &premise("technical", Some(W1))),
            node(GAP, "gap", &gap(Some("technical"), W1)),
            node(DECISION, "decision", &decision(Some(W1))),
            node(DIVERGENCE, "divergence", &divergence("open")),
        ];

        fx.append_as_session(request(items.clone()))
            .unwrap_or_else(|error| panic!("{flow:?}: the planning is accepted: {error}"));

        for item in items {
            let id = item["body"]["id"].as_str().expect("a node carries its id");
            assert_eq!(author_of(&fx, id), CLAUDE, "{flow:?}");
        }
    }
}

// ---------------------------------------------------------------- lote misto

#[test]
fn it_should_refuse_a_mixed_batch_at_the_first_item_of_the_other_author_writing_nothing() {
    let solo_item = node("premises.p2", "premise", &premise("technical", Some(W1)));
    let session_item = node(W2, "work-item", &work_item(None));
    let orders = [
        (
            vec![solo_item.clone(), session_item.clone()],
            "/items/1/body",
        ),
        (
            vec![session_item.clone(), solo_item.clone()],
            "/items/1/body",
        ),
        (
            vec![solo_item.clone(), solo_item, session_item],
            "/items/2/body",
        ),
    ];

    for (items, path) in orders {
        let fx = solo_fixture();
        let before = (record_count(&fx, "premise"), record_count(&fx, "work-item"));

        let error = refusal_of(&fx, &request(items));

        assert_eq!(code_of(&error), "mixed-authors");
        assert_eq!(paths_of(&error), [path]);
        assert_eq!(
            (record_count(&fx, "premise"), record_count(&fx, "work-item")),
            before
        );
    }
}

#[test]
fn it_should_explain_a_mixed_batch_in_the_text_and_json_outputs() {
    let project = Project::new("acme");
    forge(
        &project,
        agent_author(),
        vec![node_item(W1, "work-item", work_item(Some("solo")))],
    );
    let mixed = request(vec![
        node("premises.p2", "premise", &premise("technical", Some(W1))),
        node(W2, "work-item", &work_item(None)),
    ]);

    for args in [&["append"][..], &["append", "--format", "json"][..]] {
        let (code, stdout, stderr) =
            run_cli_at(project.dir(), project.xdg(), true, args, &mixed.to_string());

        assert_eq!(code, ExitCode::FAILURE, "{args:?}");
        assert!(stdout.is_empty(), "{args:?}: {stdout}");
        assert!(stderr.contains(MIXED_AUTHORS_CAUSE), "{args:?}: {stderr}");
        assert!(stderr.contains(MIXED_AUTHORS_STEP), "{args:?}: {stderr}");
    }
}

#[test]
fn it_should_refuse_with_mixed_authors_a_batch_revising_an_unscoped_decision_into_solo_and_adding_rests_on()
 {
    let fx = solo_fixture();
    fx.append_as_session(request(vec![node(
        "decisions.x2",
        "decision",
        &decision(None),
    )]))
    .expect("the unscoped decision is appended as claude");
    let before_record_id = fx.get("decisions.x2")["record_id"].clone();
    let batch = request(vec![
        revision(&fx, "decisions.x2", "decision", decision(Some(W1))),
        relation("rests-on", "decisions.x2", PREMISE),
    ]);

    let error = refusal_of(&fx, &batch);

    assert_eq!(code_of(&error), "mixed-authors");
    assert_eq!(paths_of(&error), ["/items/1/body"]);
    assert_eq!(fx.get("decisions.x2")["record_id"], before_record_id);
    assert!(fx.relation_edges("rests-on").is_empty());
}

// ---------------------------------------------------------------- confirmação

#[test]
fn it_should_let_the_solo_session_confirm_a_technical_premise_with_solo_or_a_business_premise_with_the_owner()
 {
    let fx = solo_fixture();
    let own = confirmed_by(premise("technical", Some(W1)), "solo");
    fx.append_as_session(request(vec![node(
        "premises.p4",
        "premise",
        &premise("technical", Some(W1)),
    )]))
    .expect("the assumed technical premise is appended");
    let other_role_technical = node("premises.p2", "premise", &premise("technical", Some(W1)));
    fx.append_as_role("omhl:analyst", request(vec![other_role_technical]))
        .expect("the analyst records an assumed technical premise");
    let other_role_business = node("premises.p3", "premise", &premise("business", Some(W1)));
    fx.append_as_role("omhl:analyst", request(vec![other_role_business]))
        .expect("the analyst records an assumed business premise");
    let cases: Vec<(&str, Value, &str, &str)> = vec![
        (
            "own technical premise",
            request(vec![node("premises.c1", "premise", &own)]),
            "premises.c1",
            "solo",
        ),
        (
            "own assumed technical premise",
            request(vec![revision(
                &fx,
                "premises.p4",
                "premise",
                confirmed_by(premise("technical", Some(W1)), "solo"),
            )]),
            "premises.p4",
            "solo",
        ),
        (
            "technical premise assumed by another role",
            request(vec![revision(
                &fx,
                "premises.p2",
                "premise",
                confirmed_by(premise("technical", Some(W1)), "solo"),
            )]),
            "premises.p2",
            "solo",
        ),
        (
            "business premise assumed by another role, confirmed by the owner",
            request(vec![revision(
                &fx,
                "premises.p3",
                "premise",
                confirmed_by(premise("business", Some(W1)), "person:ana"),
            )]),
            "premises.p3",
            "person:ana",
        ),
    ];

    for (name, request, id, expected_by) in cases {
        fx.append_as_session(request.clone())
            .unwrap_or_else(|error| panic!("{name} is accepted: {error}"));

        assert_eq!(author_of(&fx, id), SOLO, "{name}");
        assert_eq!(fx.get(id)["data"]["status"], json!("confirmed"), "{name}");
        assert_eq!(
            fx.get(id)["data"]["confirmed_by"]["by"],
            json!(expected_by),
            "{name}"
        );
    }
}

#[test]
fn it_should_refuse_solo_confirmation_of_a_business_premise_or_critic_confirmation_with_confirmation_invalid()
 {
    let fx = solo_fixture();
    fx.append_as_session(request(vec![node(
        "premises.p2",
        "premise",
        &premise("business", Some(W1)),
    )]))
    .expect("the assumed business premise is appended");
    let cases = [
        (
            "business premise confirmed by solo",
            request(vec![revision(
                &fx,
                "premises.p2",
                "premise",
                confirmed_by(premise("business", Some(W1)), "solo"),
            )]),
        ),
        (
            "technical premise confirmed by critic",
            request(vec![node(
                "premises.p3",
                "premise",
                &confirmed_by(premise("technical", Some(W1)), "critic"),
            )]),
        ),
    ];

    for (name, request) in cases {
        let error = refusal_of(&fx, &request);

        assert_eq!(code_of(&error), CONFIRMATION_INVALID, "{name}");
    }
}

#[test]
fn it_should_refuse_with_role_revision_forbidden_when_confirming_own_assumed_technical_premise_changes_text()
 {
    let fx = solo_fixture();
    fx.append_as_session(request(vec![node(
        "premises.p2",
        "premise",
        &premise("technical", Some(W1)),
    )]))
    .expect("the assumed technical premise is appended");
    let changed = with_field(
        confirmed_by(premise("technical", Some(W1)), "solo"),
        "text",
        json!("The queue is not durable"),
    );

    let error = refusal_of(
        &fx,
        &request(vec![revision(&fx, "premises.p2", "premise", changed)]),
    );

    assert_eq!(code_of(&error), REVISION_FORBIDDEN);
}

// ---------------------------------------------------------------- respostas

/// `W1` no fluxo `solo` com os gaps técnico, de negócio e sem `kind`, e a premissa técnica `PREMISE`
/// confirmada pela pessoa.
fn answers_fixture() -> AppFixture {
    let fx = fixture_with_work_item(Some("solo"));
    fx.append_as_user(request(vec![node(
        W2,
        "work-item",
        &work_item(Some("roles")),
    )]))
    .expect("the second work item is appended");
    fx.append_as_user(request(vec![
        node("gaps.technical", "gap", &gap(Some("technical"), W1)),
        node("gaps.business", "gap", &gap(Some("business"), W1)),
        node("gaps.untyped", "gap", &gap(None, W1)),
        node("gaps.foreign", "gap", &gap(Some("technical"), W2)),
    ]))
    .expect("the gaps are appended");
    fx.append_as_session(request(vec![
        node(
            "premises.solo",
            "premise",
            &confirmed_by(premise("technical", Some(W1)), "solo"),
        ),
        node(
            PREMISE,
            "premise",
            &confirmed_by(premise("technical", Some(W1)), "person:ana"),
        ),
    ]))
    .expect("the confirmed premises are appended");

    fx
}

#[test]
fn it_should_let_omhl_solo_answer_from_its_own_confirmed_premise() {
    let fx = answers_fixture();
    let cases = [
        (
            "solo-confirmed technical premise to a technical gap",
            "premises.solo",
            "gaps.technical",
        ),
        (
            "person-confirmed premise to a business gap",
            PREMISE,
            "gaps.business",
        ),
        (
            "person-confirmed premise to a technical gap",
            PREMISE,
            "gaps.technical",
        ),
        (
            "person-confirmed premise to an untyped gap",
            PREMISE,
            "gaps.untyped",
        ),
    ];

    for (name, from, to) in cases {
        fx.append_as_session(request(vec![relation("answers", from, to)]))
            .unwrap_or_else(|error| panic!("{name} is accepted: {error}"));

        assert!(
            fx.relation_edges("answers")
                .contains(&(from.to_owned(), to.to_owned())),
            "{name}"
        );
    }
}

#[test]
fn it_should_refuse_the_answers_of_omhl_solo_outside_its_rule() {
    let fx = answers_fixture();
    let cases = [
        (
            "solo-confirmed technical premise to a business gap",
            "premises.solo",
            "gaps.business",
            ANSWER_FORBIDDEN,
        ),
        (
            "solo-confirmed technical premise to an untyped gap",
            "premises.solo",
            "gaps.untyped",
            ANSWER_FORBIDDEN,
        ),
        (
            "premise to a gap of another work item",
            PREMISE,
            "gaps.foreign",
            ANSWER_FORBIDDEN,
        ),
    ];

    for (name, from, to, code) in cases {
        let error = refusal_of(&fx, &request(vec![relation("answers", from, to)]));

        assert_eq!(code_of(&error), code, "{name}");
    }
}

#[test]
fn it_should_explain_role_answer_forbidden_for_solo_on_a_business_gap_in_text_and_json() {
    let project = Project::new("acme");
    forge(
        &project,
        agent_author(),
        vec![
            node_item(W1, "work-item", work_item(Some("solo"))),
            node_item("gaps.business", "gap", gap(Some("business"), W1)),
        ],
    );
    let setup = request(vec![node(
        "premises.solo",
        "premise",
        &confirmed_by(premise("technical", Some(W1)), "solo"),
    )]);
    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["append"],
        &setup.to_string(),
    );
    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    let body = request(vec![relation("answers", "premises.solo", "gaps.business")]);

    for args in [&["append"][..], &["append", "--format", "json"][..]] {
        let (code, stdout, stderr) =
            run_cli_at(project.dir(), project.xdg(), true, args, &body.to_string());

        assert_eq!(code, ExitCode::FAILURE, "{args:?}");
        assert!(stdout.is_empty(), "{args:?}: {stdout}");
        assert!(
            stderr.contains(ANSWER_FORBIDDEN_CAUSE),
            "{args:?}: {stderr}"
        );
        assert!(stderr.contains(ANSWER_FORBIDDEN_STEP), "{args:?}: {stderr}");
    }
}

// ---------------------------------------------------------------- divergência

fn code_fixed() -> Value {
    let mut data = divergence("code-fixed");
    data["evidence"]
        .as_array_mut()
        .expect("evidence is a list")
        .push(json!({ "source": "git", "summary": "fixed in the last commit" }));

    data
}

/// A divergência `DIVERGENCE` com um segundo item de evidência; sem `base`, a sessão a grava antes.
fn with_second_evidence(fx: &AppFixture, resolution: &str, base: Option<String>) -> Value {
    let mut data = divergence(resolution);
    data["evidence"]
        .as_array_mut()
        .expect("evidence is a list")
        .push(json!({ "source": "docs", "summary": "a second finding" }));

    match base {
        Some(base) => with_field(node(DIVERGENCE, "divergence", &data), "base", json!(base)),
        None => {
            let item = revision(fx, DIVERGENCE, "divergence", data);
            fx.append_as_session(request(vec![item.clone()]))
                .expect("the session adds evidence to its own open divergence");
            item
        }
    }
}

/// `W1` no fluxo `solo` com a divergência `DIVERGENCE` aberta pela sessão.
fn divergence_fixture() -> AppFixture {
    let fx = solo_fixture();

    fx.append_as_session(request(vec![node(
        DIVERGENCE,
        "divergence",
        &divergence("open"),
    )]))
    .expect("the session opens the divergence");
    assert_eq!(author_of(&fx, DIVERGENCE), SOLO);

    fx
}

/// A revisão pedida pela sessão, montada sobre o estado da fixture já preparada.
type OutcomeRevision = Box<dyn Fn(&AppFixture) -> Value>;

#[test]
fn it_should_refuse_with_role_revision_forbidden_an_owner_outcome_outside_its_conditions() {
    let cases: Vec<(&str, OutcomeRevision)> = vec![
        (
            "code-fixed from the main session",
            Box::new(|fx| revision(fx, DIVERGENCE, "divergence", code_fixed())),
        ),
        (
            "changed finding field",
            Box::new(|fx| {
                let accepted = with_field(divergence("accepted"), "text", json!("another finding"));
                revision(fx, DIVERGENCE, "divergence", accepted)
            }),
        ),
        (
            "removed evidence",
            Box::new(|fx| {
                with_second_evidence(fx, "open", None);
                revision(fx, DIVERGENCE, "divergence", divergence("accepted"))
            }),
        ),
        (
            "stale base",
            Box::new(|fx| {
                let stale = fx.get(DIVERGENCE)["record_id"]
                    .as_str()
                    .expect("the node carries its record id")
                    .to_owned();
                with_second_evidence(fx, "open", None);
                with_second_evidence(fx, "accepted", Some(stale))
            }),
        ),
        (
            "settled divergence",
            Box::new(|fx| {
                fx.append_as_session(request(vec![revision(
                    fx,
                    DIVERGENCE,
                    "divergence",
                    divergence("accepted"),
                )]))
                .expect("the owner accepts the divergence");
                revision(fx, DIVERGENCE, "divergence", divergence("accepted"))
            }),
        ),
    ];

    for (name, revision_of) in cases {
        let fx = divergence_fixture();

        let error = refusal_of(&fx, &request(vec![revision_of(&fx)]));

        assert_eq!(code_of(&error), REVISION_FORBIDDEN, "{name}");
    }
}

// ---------------------------------------------------------------- resposta a um aviso de emenda

fn resolution_of(fx: &AppFixture, id: &str) -> Value {
    fx.get(id)["data"]["resolution"].clone()
}

fn append_notice_answer(fx: &AppFixture, item: Value, step: &str) {
    fx.append_as_session(request(vec![item]))
        .unwrap_or_else(|error| panic!("{step}: {error}"));
}

#[test]
fn it_should_record_as_omhl_solo_the_session_answers_to_a_parent_amendment_notice() {
    let fx = fixture_with_work_item(Some("solo"));
    assert_eq!(fx.get(W1)["data"]["flow"], json!("solo"));

    append_notice_answer(
        &fx,
        node(
            DIVERGENCE,
            "divergence",
            &divergence_on(PARENT_DIV, "no-amendment-needed"),
        ),
        "the session answers the notice",
    );
    assert_eq!(author_of(&fx, DIVERGENCE), SOLO);
    assert_eq!(resolution_of(&fx, DIVERGENCE), json!("no-amendment-needed"));

    append_notice_answer(
        &fx,
        revision(
            &fx,
            DIVERGENCE,
            "divergence",
            divergence_on(PARENT_DIV, "open"),
        ),
        "the session moves its answer back to open",
    );
    assert_eq!(author_of(&fx, DIVERGENCE), SOLO);
    assert_eq!(resolution_of(&fx, DIVERGENCE), json!("open"));

    append_notice_answer(
        &fx,
        revision(
            &fx,
            DIVERGENCE,
            "divergence",
            divergence_on(PARENT_DIV, "no-amendment-needed"),
        ),
        "the session answers the notice again",
    );
    assert_eq!(author_of(&fx, DIVERGENCE), SOLO);
    assert_eq!(resolution_of(&fx, DIVERGENCE), json!("no-amendment-needed"));
}

#[test]
fn it_should_refuse_with_role_record_forbidden_no_amendment_needed_on_a_divergence_that_does_not_answer_a_notice()
 {
    let fx = fixture_with_work_item(Some("solo"));
    assert_eq!(fx.get(W1)["data"]["flow"], json!("solo"));

    for source_ref in ["CMP-001", PREMISE] {
        let error = refusal_of(
            &fx,
            &request(vec![node(
                DIVERGENCE,
                "divergence",
                &divergence_on(source_ref, "no-amendment-needed"),
            )]),
        );

        assert_eq!(code_of(&error), RECORD_FORBIDDEN, "{source_ref}");
    }
    assert_eq!(record_count(&fx, "divergence"), 0);
}

#[test]
fn it_should_refuse_with_role_revision_forbidden_no_amendment_needed_on_a_divergence_that_does_not_answer_a_notice()
 {
    for source_ref in ["CMP-001", PREMISE] {
        let fx = fixture_with_work_item(Some("solo"));
        assert_eq!(fx.get(W1)["data"]["flow"], json!("solo"));
        fx.append_as_session(request(vec![node(
            DIVERGENCE,
            "divergence",
            &divergence_on(source_ref, "open"),
        )]))
        .expect("the session opens the divergence");
        assert_eq!(author_of(&fx, DIVERGENCE), SOLO);

        let error = refusal_of(
            &fx,
            &request(vec![revision(
                &fx,
                DIVERGENCE,
                "divergence",
                divergence_on(source_ref, "no-amendment-needed"),
            )]),
        );

        assert_eq!(code_of(&error), REVISION_FORBIDDEN, "{source_ref}");
        assert_eq!(
            resolution_of(&fx, DIVERGENCE),
            json!("open"),
            "{source_ref}"
        );
    }
}

// ---------------------------------------------------------------- OMHL_ROLE e report answers

#[test]
fn it_should_refuse_omhl_role_solo_and_omhl_colon_solo_as_role_unknown() {
    let project = Project::new("acme");
    let request = json!({
        "items": [{ "body": {
            "kind": "node", "id": DECISION, "type": "decision", "data": decision(None),
        } }]
    });

    for role in ["solo", "omhl:solo"] {
        let env = Env {
            role: Some(role.into()),
            ..base_env(project.xdg(), true)
        };
        let (code, stdout, stderr) = run_cli_with_env(
            project.dir(),
            &env,
            &["append", "--format", "json"],
            &request.to_string(),
        );

        assert_eq!(code, ExitCode::FAILURE, "{role}");
        assert!(stdout.is_empty(), "{role}: {stdout}");
        let error: Value = serde_json::from_str(stderr.trim_end()).expect("the line is JSON");
        assert_eq!(error["error"]["code"], json!("role-unknown"), "{role}");
    }
}

#[test]
fn it_should_report_the_person_when_a_solo_answer_is_followed_by_a_person_confirmed_answer() {
    let project = Project::new("acme");
    forge(
        &project,
        agent_author(),
        vec![node_item(W1, "work-item", work_item(Some("solo")))],
    );
    let solo_answer = vec![
        node(GAP, "gap", &gap(Some("technical"), W1)),
        node(
            PREMISE,
            "premise",
            &confirmed_by(premise("technical", Some(W1)), "solo"),
        ),
        relation("answers", PREMISE, GAP),
    ];
    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["append", "--format", "json"],
        &request(solo_answer).to_string(),
    );
    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");

    let person_answer = vec![
        node(
            "premises.p2",
            "premise",
            &confirmed_by(premise("technical", Some(W1)), "person:ana"),
        ),
        relation("answers", "premises.p2", GAP),
    ];
    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["append", "--format", "json"],
        &request(person_answer).to_string(),
    );
    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");

    let text = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["report", "answers", "--work-item", W1],
        "",
    );
    let json_run = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["report", "answers", "--work-item", W1, "--format", "json"],
        "",
    );

    assert_eq!(text.0, ExitCode::SUCCESS, "{}", text.2);
    assert!(
        text.1.contains(&format!(
            "{GAP} · answered · by premises.p2 · human answer ·"
        )),
        "{}",
        text.1
    );
    assert_eq!(json_run.0, ExitCode::SUCCESS, "{}", json_run.2);
    let report: Value = serde_json::from_str(json_run.1.trim_end()).expect("the line is JSON");
    let entry = report["gaps"]
        .as_array()
        .expect("the report lists the gaps")
        .iter()
        .find(|entry| entry["id"] == json!(GAP))
        .unwrap_or_else(|| panic!("the gap is reported: {report}"));
    assert_eq!(entry["answerer"], json!("human"));
    assert_eq!(entry["answered_by"], json!("premises.p2"));
}

#[test]
fn it_should_report_the_older_answer_between_critic_and_solo_answers() {
    let cases = [
        (
            "solo then critic",
            (None, "solo", PREMISE),
            (Some("omhl:critic"), "critic", "premises.p2"),
            "solo",
        ),
        (
            "critic then solo",
            (Some("omhl:critic"), "critic", PREMISE),
            (None, "solo", "premises.p2"),
            "critic",
        ),
    ];

    for (name, first, second, expected_answerer) in cases {
        let project = Project::new("acme");
        forge(
            &project,
            agent_author(),
            vec![
                node_item(W1, "work-item", work_item(Some("solo"))),
                node_item(GAP, "gap", gap(Some("technical"), W1)),
            ],
        );
        for (role, by, premise_id) in [first, second] {
            let env = Env {
                role: role.map(str::to_owned),
                ..base_env(project.xdg(), true)
            };
            let answer = vec![
                node(
                    premise_id,
                    "premise",
                    &confirmed_by(premise("technical", Some(W1)), by),
                ),
                relation("answers", premise_id, GAP),
            ];
            let (code, _, stderr) = run_cli_with_env(
                project.dir(),
                &env,
                &["append", "--format", "json"],
                &request(answer).to_string(),
            );
            assert_eq!(code, ExitCode::SUCCESS, "{name} ({by}): stderr: {stderr}");
        }

        let text = run_cli_at(
            project.dir(),
            project.xdg(),
            true,
            &["report", "answers", "--work-item", W1],
            "",
        );
        let json_run = run_cli_at(
            project.dir(),
            project.xdg(),
            true,
            &["report", "answers", "--work-item", W1, "--format", "json"],
            "",
        );

        assert_eq!(text.0, ExitCode::SUCCESS, "{name}: {}", text.2);
        assert!(
            text.1.contains(&format!(
                "{GAP} · answered · by {PREMISE} · {expected_answerer} answer ·"
            )),
            "{name}: {}",
            text.1
        );
        assert_eq!(json_run.0, ExitCode::SUCCESS, "{name}: {}", json_run.2);
        let report: Value = serde_json::from_str(json_run.1.trim_end()).expect("the line is JSON");
        let entry = report["gaps"]
            .as_array()
            .expect("the report lists the gaps")
            .iter()
            .find(|entry| entry["id"] == json!(GAP))
            .unwrap_or_else(|| panic!("{name}: the gap is reported: {report}"));
        assert_eq!(entry["answerer"], json!(expected_answerer), "{name}");
        assert_eq!(entry["answered_by"], json!(PREMISE), "{name}");
    }
}

// ---------------------------------------------------------------- basis da premissa

const BASIS_NOT_ALLOWED: &str = "basis-not-allowed";

fn with_basis(data: Value, basis: &str) -> Value {
    with_field(data, "basis", json!(basis))
}

fn assert_basis_refused(error: &Value) {
    assert_eq!(code_of(error), BASIS_NOT_ALLOWED);
    assert!(
        paths_of(error)
            .iter()
            .any(|path| path.ends_with("body/data/basis")),
        "no path points at the basis: {error}"
    );
}

#[test]
fn it_should_accept_basis_on_a_technical_premise_confirmed_by_solo() {
    let fx = solo_fixture();
    let data = with_basis(
        confirmed_by(premise("technical", Some(W1)), "solo"),
        "measurement",
    );

    fx.append_as_session(request(vec![node("premises.fact", "premise", &data)]))
        .expect("the premise with basis is appended");

    assert_eq!(
        fx.get("premises.fact")["data"]["basis"],
        json!("measurement")
    );
}

#[test]
fn it_should_accept_basis_on_a_technical_premise_confirmed_by_the_critic() {
    let fx = fixture_with_work_item(Some("roles"));
    let data = with_basis(
        confirmed_by(premise("technical", Some(W1)), "critic"),
        "code",
    );

    fx.append_as_role(
        "omhl:critic",
        request(vec![node("premises.fact", "premise", &data)]),
    )
    .expect("the premise with basis is appended");

    assert_eq!(fx.get("premises.fact")["data"]["basis"], json!("code"));
}

#[test]
fn it_should_refuse_basis_on_an_assumed_premise() {
    let fx = fixture_with_work_item(Some("roles"));
    let data = with_basis(premise("technical", Some(W1)), "code");

    let error = fx
        .append_as_role(
            "omhl:analyst",
            request(vec![node("premises.fact", "premise", &data)]),
        )
        .expect_err("the append is refused");

    assert_basis_refused(&error);
}

#[test]
fn it_should_refuse_basis_on_a_technical_premise_confirmed_by_a_person() {
    let fx = fixture_with_work_item(Some("roles"));
    let data = with_basis(
        confirmed_by(premise("technical", Some(W1)), "person:ana"),
        "code",
    );

    let error = refusal_of(&fx, &request(vec![node("premises.fact", "premise", &data)]));

    assert_basis_refused(&error);
}

#[test]
fn it_should_refuse_basis_on_a_business_premise() {
    let fx = fixture_with_work_item(Some("roles"));
    let data = with_basis(
        confirmed_by(premise("business", Some(W1)), "person:ana"),
        "measurement",
    );

    let error = refusal_of(&fx, &request(vec![node("premises.fact", "premise", &data)]));

    assert_basis_refused(&error);
}
