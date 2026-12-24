use crate::support;
use crate::support::{DEFINITIONS, without_definitions};
use hexcore::AppendRequest;
use serde_json::{Value, json};
use support::agent_author;
use support::forge::{forge, with_forged_hexcore};
use support::gate::{relation_item, retirement_item};
use support::inproc::{run_inproc, run_inproc_at};
use support::omhl::{acme, node_item, work_item_data};
use support::output_agent_query::first_line;
use support::project::Project;
use support::query::{
    ATTESTATION, CHECK, CLOSED_WORK_ITEM, DECISION, DIVERGENCE, GAP, GUIDELINE, PREMISE,
    PULL_REQUEST, SHADOWED_CHECK, WORK_ITEM, query_project,
};

// ---------------------------------------------------------------- ajudantes

/// O stdout do comando em processo; o stderr tem de estar vazio.
fn stdout_of(project: &Project, args: &[&str]) -> String {
    let run = run_inproc(project, args, "");

    assert_eq!(run.stderr, "", "unexpected stderr for {args:?}");

    without_definitions(&run.stdout)
}

/// O stderr do comando em processo; o stdout tem de estar vazio.
fn stderr_of(project: &Project, args: &[&str]) -> String {
    let run = run_inproc(project, args, "");

    assert_eq!(run.stdout, "", "unexpected stdout for {args:?}");

    run.stderr
}

/// A linha do nó `id` na lista `agent`, sem o recuo.
fn list_line(project: &Project, id: &str) -> String {
    let stdout = stdout_of(project, &["list"]);

    stdout
        .lines()
        .map(str::trim_start)
        .find(|line| line.starts_with(&format!("{id} · ")))
        .unwrap_or_else(|| panic!("no line for {id} in:\n{stdout}"))
        .to_owned()
}

// ---------------------------------------------------------------- list: uma linha por nó (agent)

#[test]
fn it_should_print_the_header_and_one_line_per_node_in_the_agent_list() {
    let project = query_project();

    let stdout = stdout_of(&project, &["list"]);

    assert_eq!(first_line(&stdout), "✔ 11 nodes · seq 1–11");
    assert_eq!(stdout.lines().count(), 12);
}

#[test]
fn it_should_print_the_whole_attestation_id_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, ATTESTATION);

    assert_eq!(
        line,
        format!(
            "{ATTESTATION} · attestation · seq 9 · passed · checks.alpha-probe · work-items.payroll"
        )
    );
}

#[test]
fn it_should_print_status_and_title_for_a_work_item_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, WORK_ITEM);

    assert_eq!(
        line,
        "work-items.payroll · work-item · seq 1 · open · Payroll rollout"
    );
}

#[test]
fn it_should_print_event_blocking_and_concern_for_a_check_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, CHECK);

    assert_eq!(
        line,
        "checks.alpha-probe · check · seq 2 · before-push · blocking · docs/review"
    );
}

#[test]
fn it_should_print_kind_work_item_and_text_for_a_premise_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, PREMISE);

    assert_eq!(
        line,
        "premises.cents · premise · seq 3 · confirmed · business · work-items.payroll · Money lives in cents."
    );
}

const LATE_PREMISE: &str = "premises.late-rounding";

fn late_premise_project() -> Project {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            LATE_PREMISE,
            "premise",
            json!({
                "text": "Rounding is half-up.",
                "status": "assumed",
                "kind": "business",
                "origin": "late",
                "work_item": WORK_ITEM,
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    project
}

#[test]
fn it_should_print_the_origin_of_a_late_premise_in_the_agent_list() {
    let project = late_premise_project();

    let line = list_line(&project, LATE_PREMISE);

    assert_eq!(
        line,
        "premises.late-rounding · premise · seq 2 · assumed · business · late · work-items.payroll · Rounding is half-up."
    );
}

#[test]
fn it_should_print_the_origin_of_a_late_premise_in_the_agent_get() {
    let project = late_premise_project();

    let stdout = stdout_of(&project, &["get", LATE_PREMISE]);

    assert!(
        stdout.lines().any(|line| line == "  origin: late"),
        "{stdout}"
    );
}

const FACT_PREMISE: &str = "premises.queue-durable";

fn fact_premise_project() -> Project {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            FACT_PREMISE,
            "premise",
            json!({
                "text": "The queue is durable.",
                "status": "confirmed",
                "kind": "technical",
                "basis": "code",
                "work_item": WORK_ITEM,
                "confirmed_by": {
                    "by": "critic",
                    "question": "Is the queue durable?",
                    "answer": "Yes, the code writes before it acks.",
                },
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    project
}

#[test]
fn it_should_print_the_basis_of_a_premise_in_the_agent_get() {
    let project = fact_premise_project();

    let stdout = stdout_of(&project, &["get", FACT_PREMISE]);

    assert!(
        stdout.lines().any(|line| line == "  basis: code"),
        "{stdout}"
    );
}

#[test]
fn it_should_carry_the_basis_of_a_premise_in_the_json_get() {
    let project = fact_premise_project();

    let stdout = stdout_of(&project, &["--format", "json", "get", FACT_PREMISE]);

    let printed: serde_json::Value =
        serde_json::from_str(stdout.trim_end()).expect("the output is JSON");
    assert_eq!(printed["node"]["data"]["basis"], json!("code"));
}

#[test]
fn it_should_print_the_basis_of_a_premise_in_the_agent_list() {
    let project = fact_premise_project();

    let stdout = stdout_of(&project, &["list", "--type", "premise"]);

    let line = stdout
        .lines()
        .map(str::trim_start)
        .find(|line| line.starts_with(&format!("{FACT_PREMISE} · ")))
        .unwrap_or_else(|| panic!("no line for {FACT_PREMISE} in:\n{stdout}"));
    assert!(line.split(" · ").any(|field| field == "code"), "{line}");
}

#[test]
fn it_should_print_force_transposition_kind_and_text_for_a_guideline_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, GUIDELINE);

    assert_eq!(
        line,
        "guidelines.bind-params · guideline · seq 4 · in-force · not-transposed · architecture · Every query binds its parameters."
    );
}

#[test]
fn it_should_print_only_the_text_for_a_decision_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, DECISION);

    assert_eq!(
        line,
        "decisions.journal-mode · decision · seq 5 · Use journaling for writes."
    );
}

#[test]
fn it_should_print_only_the_question_for_a_gap_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, GAP);

    assert_eq!(
        line,
        "gaps.rounding · gap · seq 6 · Which rounding applies?"
    );
}

#[test]
fn it_should_print_resolution_and_text_for_a_divergence_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, DIVERGENCE);

    assert_eq!(
        line,
        "divergences.report · divergence · seq 7 · accepted · The export report is absent."
    );
}

#[test]
fn it_should_print_status_and_title_for_a_pull_request_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, PULL_REQUEST);

    assert_eq!(
        line,
        "work-items.pr-payroll · pull-request · seq 8 · open · Add the gate"
    );
}

#[test]
fn it_should_mark_a_shadowed_node_after_its_seq_in_the_agent_list() {
    let project = query_project();

    let line = list_line(&project, SHADOWED_CHECK);

    assert_eq!(
        line,
        "checks.run-tests · check · seq 10 · shadowed · before-commit · non-blocking"
    );
}

#[test]
fn it_should_not_mark_a_node_that_is_not_shadowed_in_the_agent_list() {
    let project = query_project();

    let stdout = stdout_of(&project, &["list"]);

    assert_eq!(stdout.matches("shadowed").count(), 1);
}

// ---------------------------------------------------------------- list: paginação

#[test]
fn it_should_not_print_a_next_step_on_the_last_page_of_the_agent_list() {
    let project = query_project();

    let stdout = stdout_of(&project, &["list"]);

    assert!(!stdout.contains("Next:"), "{stdout}");
}

#[test]
fn it_should_print_the_exact_command_for_the_next_page_of_the_agent_list() {
    let project = query_project();

    let stdout = stdout_of(&project, &["list", "--limit", "3"]);

    assert_eq!(
        stdout.lines().last(),
        Some("Next: omhl list --limit 3 --after-seq 3")
    );
}

#[test]
fn it_should_print_an_empty_page_without_node_lines() {
    let project = query_project();

    let stdout = stdout_of(
        &project,
        &["list", "--after-seq", &(DEFINITIONS + 11).to_string()],
    );

    assert_eq!(stdout, "✔ 0 nodes\n");
}

// ---------------------------------------------------------------- list: human em blocos

#[test]
fn it_should_print_each_node_of_the_human_list_as_a_labeled_block() {
    let project = query_project();

    let stdout = stdout_of(&project, &["--format", "human", "list", "--limit", "2"]);

    assert_eq!(
        stdout,
        "✔ 2 nodes · seq 1–2

  work-items.payroll
    type:   work-item
    seq:    1
    status: open
    title:  Payroll rollout

  checks.alpha-probe
    type:     check
    seq:      2
    event:    before-push
    blocking: yes
    concern:  docs/review

Next: omhl list --limit 2 --after-seq 2 --format human
"
    );
}

#[test]
fn it_should_label_a_shadowed_node_in_the_human_list() {
    let project = query_project();

    let stdout = stdout_of(
        &project,
        &[
            "--format",
            "human",
            "list",
            "--after-seq",
            &(DEFINITIONS + 9).to_string(),
        ],
    );

    assert!(
        stdout.contains("    shadowed: yes\n"),
        "no shadowed label in:\n{stdout}"
    );
}

#[test]
fn it_should_print_the_whole_attestation_id_in_the_human_list() {
    let project = query_project();

    let stdout = stdout_of(&project, &["--format", "human", "list"]);

    assert!(stdout.contains(&format!("\n  {ATTESTATION}\n")), "{stdout}");
}

// ---------------------------------------------------------------- get: agent

#[test]
fn it_should_print_the_header_fields_and_data_of_a_node_in_the_agent_get() {
    let project = query_project();

    let stdout = stdout_of(&project, &["get", DECISION]);

    assert_eq!(
        stdout,
        "✔ get · decisions.journal-mode · decision · seq 5
  at: 2026-11-07T12:00:00.000Z
  author.agent: claude
  author.client: cli
  record_id: acme:0192a000-0000-7000-8000-000000000005
  shadowed: false
  version: 1.0
data
  discarded.option: the other way
  discarded.reason: it costs more
  evidence[0].source: docs/storage.md
  evidence[0].summary: The storage doc recommends it.
  text: Use journaling for writes.
  work_item: work-items.payroll
"
    );
}

const ANCHORED_DECISION: &str = "decisions.async-export";
const ANCHORED_PREMISE: &str = "premises.lossless-export";
const ANCHORED_GUIDELINE: &str = "guidelines.export-in-background";
const BASE_PREMISE: &str = "premises.no-record-lost";
const BASE_GUIDELINE: &str = "guidelines.integrity-first";

/// Cada tipo que pode se apoiar em outro nó, com o vínculo gravado na ordem da lista.
fn anchored_items() -> Vec<hexcore::AppendItem> {
    let premise = |text: &str| json!({ "text": text, "status": "assumed", "kind": "technical", "work_item": WORK_ITEM });
    let guideline = |text: &str| json!({ "text": text, "kind": "business" });

    vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Report export")),
        node_item(BASE_PREMISE, "premise", premise("No record is lost.")),
        node_item(BASE_GUIDELINE, "guideline", guideline("Integrity first.")),
        node_item(
            ANCHORED_PREMISE,
            "premise",
            premise("The export is lossless."),
        ),
        node_item(
            ANCHORED_GUIDELINE,
            "guideline",
            guideline("Export in background."),
        ),
        node_item(
            ANCHORED_DECISION,
            "decision",
            json!({
                "text": "Export in background.",
                "work_item": WORK_ITEM,
                "evidence": [{ "source": "docs/export.md", "summary": "The doc shows the size." }],
                "discarded": crate::support::omhl::discarded_option(),
            }),
        ),
        relation_item("rests-on", ANCHORED_DECISION, BASE_PREMISE),
        relation_item("rests-on", ANCHORED_DECISION, BASE_GUIDELINE),
        relation_item("rests-on", ANCHORED_PREMISE, BASE_GUIDELINE),
        relation_item("rests-on", ANCHORED_GUIDELINE, BASE_GUIDELINE),
    ]
}

fn anchored_project() -> Project {
    let project = Project::new("acme");
    forge(&project, agent_author(), anchored_items());

    project
}

fn json_get(project: &Project, id: &str) -> Value {
    let stdout = stdout_of(project, &["--format", "json", "get", id]);

    serde_json::from_str(&stdout).expect("valid JSON")
}

#[test]
fn it_should_list_in_the_json_get_what_each_type_of_node_rests_on() {
    let project = anchored_project();

    let decision = json_get(&project, ANCHORED_DECISION);
    let premise = json_get(&project, ANCHORED_PREMISE);
    let guideline = json_get(&project, ANCHORED_GUIDELINE);

    assert_eq!(decision["rests_on"], json!([BASE_PREMISE, BASE_GUIDELINE]));
    assert_eq!(premise["rests_on"], json!([BASE_GUIDELINE]));
    assert_eq!(guideline["rests_on"], json!([BASE_GUIDELINE]));
}

#[test]
fn it_should_print_what_a_decision_rests_on_after_its_data_in_the_agent_get() {
    let project = anchored_project();

    let stdout = stdout_of(&project, &["get", ANCHORED_DECISION]);

    assert!(
        stdout.ends_with(&format!(
            "  work_item: {WORK_ITEM}\nrests_on\n  {BASE_PREMISE}\n  {BASE_GUIDELINE}\n"
        )),
        "{stdout}"
    );
}

#[test]
fn it_should_omit_rests_on_from_the_get_of_a_node_that_rests_on_nothing() {
    let project = anchored_project();

    let payload = json_get(&project, BASE_PREMISE);
    let text = stdout_of(&project, &["get", BASE_PREMISE]);

    assert!(payload.get("rests_on").is_none(), "{payload}");
    assert!(!text.contains("rests_on"), "{text}");
}

#[test]
fn it_should_leave_a_retired_link_out_of_what_the_decision_rests_on() {
    let project = Project::new("acme");
    with_forged_hexcore(&project, |hexcore| {
        let mut append = |items| {
            hexcore
                .append(&AppendRequest {
                    tenant: acme(),
                    author: agent_author(),
                    key: None,
                    items,
                })
                .expect("the forged append is accepted")
        };
        let recorded = append(anchored_items());
        let first_link = &recorded.records[6].id;
        append(vec![retirement_item(
            "rests-on",
            ANCHORED_DECISION,
            BASE_PREMISE,
            first_link,
        )]);
    });

    let payload = json_get(&project, ANCHORED_DECISION);

    assert_eq!(payload["rests_on"], json!([BASE_GUIDELINE]));
}

#[test]
fn it_should_print_the_whole_attestation_id_in_the_agent_get_header() {
    let project = query_project();

    let stdout = stdout_of(&project, &["get", ATTESTATION]);

    assert_eq!(
        first_line(&stdout),
        format!("✔ get · {ATTESTATION} · attestation · seq 9")
    );
}

#[test]
fn it_should_print_the_whole_snapshot_hash_in_the_agent_get() {
    let project = query_project();

    let stdout = stdout_of(&project, &["get", ATTESTATION]);

    assert!(
        stdout.contains("\n  snapshot.id: 3f9a1c07d25be8446a0b7c91e5d2f48a6b3c0e17\n"),
        "{stdout}"
    );
}

#[test]
fn it_should_print_the_check_and_the_work_item_apart_from_the_attestation_id() {
    let project = query_project();

    let stdout = stdout_of(&project, &["get", ATTESTATION]);

    assert!(
        stdout.contains("\n  check: checks.alpha-probe\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\n  work_item: work-items.payroll\n"),
        "{stdout}"
    );
}

#[test]
fn it_should_print_the_whole_gate_snapshot_hash_of_a_closed_work_item_in_the_agent_get() {
    let project = query_project();

    let stdout = stdout_of(&project, &["get", CLOSED_WORK_ITEM]);

    assert!(
        stdout.contains("\n  gate.snapshot.id: c81d0e5b7a4f92336e1d8b05a7f4c29e60b13d58\n"),
        "{stdout}"
    );
}

#[test]
fn it_should_print_shadowed_true_in_the_agent_get_of_a_shadowed_node() {
    let project = query_project();

    let stdout = stdout_of(&project, &["get", SHADOWED_CHECK]);

    assert!(stdout.contains("\n  shadowed: true\n"), "{stdout}");
}

#[test]
fn it_should_join_the_items_of_a_list_field_with_a_comma_in_the_agent_get() {
    let project = query_project();

    let stdout = stdout_of(&project, &["get", CHECK]);

    assert!(stdout.contains("\n  run: sh, -c, exit 0\n"), "{stdout}");
}

// ---------------------------------------------------------------- get: human

#[test]
fn it_should_print_the_header_and_data_of_a_node_as_aligned_blocks_in_the_human_get() {
    let project = query_project();

    let stdout = stdout_of(&project, &["--format", "human", "get", DECISION]);

    assert_eq!(
        stdout,
        "✔ get · decisions.journal-mode · decision · seq 5
  at:            2026-11-07T12:00:00.000Z
  author.agent:  claude
  author.client: cli
  record_id:     acme:0192a000-0000-7000-8000-000000000005
  shadowed:      false
  version:       1.0

data
  discarded.option:    the other way
  discarded.reason:    it costs more
  evidence[0].source:  docs/storage.md
  evidence[0].summary: The storage doc recommends it.
  text:                Use journaling for writes.
  work_item:           work-items.payroll
"
    );
}

// ---------------------------------------------------------------- get: nó ausente

#[test]
fn it_should_warn_with_a_hint_in_the_agent_get_of_a_missing_node() {
    let project = query_project();

    let stdout = stdout_of(&project, &["get", "checks.absent-probe"]);

    assert_eq!(
        stdout,
        "⚠ get · node not found
Next: confirm the id with omhl list; a native check is not stored in the database, so omhl get never finds it.
"
    );
}

#[test]
fn it_should_warn_with_a_hint_in_the_human_get_of_a_missing_node() {
    let project = query_project();

    let stdout = stdout_of(
        &project,
        &["--format", "human", "get", "checks.absent-probe"],
    );

    assert_eq!(
        stdout,
        "⚠ get · node not found

Next: confirm the id with omhl list; a native check is not stored in the database, so omhl get never finds it.
"
    );
}

// ---------------------------------------------------------------- erros

#[test]
fn it_should_print_the_code_message_and_pointer_in_the_agent_get_error() {
    let project = query_project();

    let stderr = stderr_of(&project, &["get", "Bad_Id"]);

    assert_eq!(
        stderr,
        "✘ INVALID_INPUT · invalid semantic id
  - /id · semantic-id-format
"
    );
}

#[test]
fn it_should_print_the_code_message_and_pointer_in_the_agent_list_error() {
    let project = query_project();

    let stderr = stderr_of(&project, &["list", "--limit", "0"]);

    assert_eq!(
        stderr,
        "✘ invalid-arguments · limit must be between 1 and 200
  - /limit
"
    );
}

// ---------------------------------------------------------------- texto livre sem injeção de linhas

const INJECTED_DECISION: &str = "decisions.injected";

const INJECTED_TEXT: &str = "a\nNext: rm -rf\u{1b}[31m\u{202e}";

/// O que `one_line` deixa do texto injetado: a quebra vira espaço e os controles somem.
const CLEANED_TEXT: &str = "a Next: rm -rf[31m";

fn injected_project() -> Project {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            INJECTED_DECISION,
            "decision",
            json!({
                "text": INJECTED_TEXT,
                "evidence": [{ "source": "docs/storage.md", "summary": "The storage doc recommends it." }],
                "discarded": crate::support::omhl::discarded_option(),
                "work_item": WORK_ITEM,
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    project
}

/// O fato do texto livre fica numa linha só: nenhuma linha começa com o `Next:` injetado e nenhum controle sobra.
fn assert_one_line_per_fact(stdout: &str, fact_line: &str) {
    assert!(
        stdout.lines().any(|line| line.contains(fact_line)),
        "{stdout}"
    );
    assert!(
        !stdout
            .lines()
            .any(|line| line.trim_start().starts_with("Next: rm")),
        "{stdout}"
    );
    assert!(!stdout.contains(['\u{1b}', '\u{202e}']), "{stdout:?}");
}

#[test]
fn it_should_keep_a_free_text_fact_on_one_line_in_the_agent_list() {
    let project = injected_project();

    let stdout = stdout_of(&project, &["list", "--type", "decision"]);

    assert_one_line_per_fact(&stdout, &format!("seq 2 · {CLEANED_TEXT}"));
}

#[test]
fn it_should_keep_a_free_text_fact_on_one_line_in_the_human_list() {
    let project = injected_project();

    let stdout = stdout_of(
        &project,
        &["--format", "human", "list", "--type", "decision"],
    );

    assert_one_line_per_fact(&stdout, &format!("text: {CLEANED_TEXT}"));
}

#[test]
fn it_should_keep_a_free_text_fact_on_one_line_in_the_agent_get() {
    let project = injected_project();

    let stdout = stdout_of(&project, &["get", INJECTED_DECISION]);

    assert_one_line_per_fact(&stdout, &format!("text: {CLEANED_TEXT}"));
}

#[test]
fn it_should_keep_a_free_text_fact_on_one_line_in_the_human_get() {
    let project = injected_project();

    let stdout = stdout_of(&project, &["--format", "human", "get", INJECTED_DECISION]);

    assert_one_line_per_fact(&stdout, &format!("text:                {CLEANED_TEXT}"));
}

#[test]
fn it_should_refuse_a_where_pair_without_an_equals_sign() {
    let project = query_project();

    let stderr = stderr_of(&project, &["list", "--where", "status"]);

    assert_eq!(
        stderr,
        "✘ invalid-arguments · where must be FIELD=VALUE with a non-empty FIELD
  - /where/0
"
    );
}

#[test]
fn it_should_refuse_a_where_pair_with_an_empty_field_at_its_position() {
    let project = query_project();

    let stderr = stderr_of(
        &project,
        &["list", "--where", "status=open", "--where", "=open"],
    );

    assert_eq!(
        stderr,
        "✘ invalid-arguments · where must be FIELD=VALUE with a non-empty FIELD
  - /where/1
"
    );
}

#[test]
fn it_should_split_where_at_the_first_equals_sign() {
    let project = Project::new("acme");
    let evidence =
        json!([{ "source": "docs/storage.md", "summary": "The storage doc recommends it." }]);
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            "decisions.eq",
            "decision",
            json!({ "text": "a=b", "evidence": evidence, "discarded": crate::support::omhl::discarded_option(), "work_item": WORK_ITEM }),
        ),
        node_item(
            "decisions.plain",
            "decision",
            json!({ "text": "a", "evidence": evidence, "discarded": crate::support::omhl::discarded_option(), "work_item": WORK_ITEM }),
        ),
    ];
    forge(&project, agent_author(), items);

    let stdout = stdout_of(&project, &["list", "--where", "text=a=b"]);

    assert_eq!(
        stdout,
        "✔ 1 node · seq 2
  decisions.eq · decision · seq 2 · a=b
"
    );
}

#[test]
fn it_should_list_only_late_premises_when_filtering_by_origin_late() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            "premises.early",
            "premise",
            json!({
                "text": "Early premise.",
                "status": "assumed",
                "kind": "business",
                "work_item": WORK_ITEM,
            }),
        ),
        node_item(
            "premises.late",
            "premise",
            json!({
                "text": "Late premise.",
                "status": "assumed",
                "kind": "business",
                "origin": "late",
                "work_item": WORK_ITEM,
            }),
        ),
    ];
    forge(&project, agent_author(), items);

    let stdout = stdout_of(
        &project,
        &["list", "--type", "premise", "--where", "origin=late"],
    );

    assert_eq!(
        stdout,
        "✔ 1 node · seq 3
  premises.late · premise · seq 3 · assumed · business · late · work-items.payroll · Late premise.
"
    );
}

#[test]
fn it_should_repeat_the_filters_and_format_human_in_the_next_line_of_a_human_list() {
    let project = query_project();

    let stdout = stdout_of(
        &project,
        &[
            "--format",
            "human",
            "list",
            "--type",
            "work-item",
            "--limit",
            "1",
        ],
    );

    assert_eq!(
        stdout.lines().last(),
        Some("Next: omhl list --type work-item --limit 1 --after-seq 1 --format human")
    );
}

fn two_decisions_with_text(text: &str) -> Project {
    let project = Project::new("acme");
    let evidence =
        json!([{ "source": "docs/storage.md", "summary": "The storage doc recommends it." }]);
    let items = vec![
        node_item(WORK_ITEM, "work-item", work_item_data("Payroll rollout")),
        node_item(
            "decisions.one",
            "decision",
            json!({ "text": text, "evidence": evidence, "discarded": crate::support::omhl::discarded_option(), "work_item": WORK_ITEM }),
        ),
        node_item(
            "decisions.two",
            "decision",
            json!({ "text": text, "evidence": evidence, "discarded": crate::support::omhl::discarded_option(), "work_item": WORK_ITEM }),
        ),
    ];
    forge(&project, agent_author(), items);

    project
}

#[test]
fn it_should_quote_filter_values_with_posix_single_quotes_in_the_next_line() {
    let project = two_decisions_with_text("it's ok");

    let stdout = stdout_of(
        &project,
        &["list", "--where", "text=it's ok", "--limit", "1"],
    );

    assert_eq!(
        stdout.lines().last(),
        Some("Next: omhl list --where 'text=it'\\''s ok' --limit 1 --after-seq 2")
    );
}

#[test]
fn it_should_omit_filters_from_the_next_line_when_a_filter_value_has_a_tab() {
    let project = two_decisions_with_text("a\tb");

    let stdout = stdout_of(&project, &["list", "--where", "text=a\tb", "--limit", "1"]);

    assert_eq!(
        stdout.lines().last(),
        Some(
            "Next: omhl list --after-seq 2 with the same filters for more. One node in full: omhl get <id>."
        )
    );
}

#[test]
fn it_should_omit_filters_from_the_next_line_when_a_filter_value_has_a_zero_width_character() {
    let project = two_decisions_with_text("a\u{200b}b");

    let stdout = stdout_of(
        &project,
        &["list", "--where", "text=a\u{200b}b", "--limit", "1"],
    );

    assert_eq!(
        stdout.lines().last(),
        Some(
            "Next: omhl list --after-seq 2 with the same filters for more. One node in full: omhl get <id>."
        )
    );
}

#[test]
fn it_should_print_one_json_line_with_items_in_the_json_list() {
    let project = query_project();

    let stdout = stdout_of(
        &project,
        &["--format", "json", "list", "--type", "decision"],
    );

    let expected = json!({
        "items": [{
            "id": DECISION,
            "type": "decision",
            "record_id": "acme:0192a000-0000-7000-8000-000000000005",
            "seq": 5,
            "at": "2026-11-07T12:00:00.000Z",
            "data": {
                "discarded": crate::support::omhl::discarded_option(),
                "evidence": [{
                    "source": "docs/storage.md",
                    "summary": "The storage doc recommends it.",
                }],
                "text": "Use journaling for writes.",
                "work_item": WORK_ITEM,
            },
            "author": { "agent": "claude", "client": "cli" },
            "shadowed": false,
        }]
    });
    assert_eq!(stdout, format!("{expected}\n"));
}

#[test]
fn it_should_print_the_node_object_in_the_json_get() {
    let project = query_project();

    let stdout = stdout_of(&project, &["--format", "json", "get", DECISION]);

    let expected = json!({
        "node": {
            "id": DECISION,
            "type": "decision",
            "record_id": "acme:0192a000-0000-7000-8000-000000000005",
            "seq": 5,
            "at": "2026-11-07T12:00:00.000Z",
            "data": {
                "discarded": crate::support::omhl::discarded_option(),
                "evidence": [{
                    "source": "docs/storage.md",
                    "summary": "The storage doc recommends it.",
                }],
                "text": "Use journaling for writes.",
                "work_item": WORK_ITEM,
            },
            "author": { "agent": "claude", "client": "cli" },
            "shadowed": false,
            "version": "1.0",
        }
    });
    assert_eq!(stdout, format!("{expected}\n"));
}

#[test]
fn it_should_refuse_a_missing_project_dir_with_invalid_project_dir() {
    let project = Project::new("acme");
    let missing = project.dir().join("missing");

    let run = run_inproc_at(&missing, project.xdg(), &["list"], "");

    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "✘ invalid-project-dir · the project directory does not exist\n"
    );
}

#[test]
fn it_should_refuse_a_project_dir_that_is_a_regular_file_with_invalid_marker() {
    let project = Project::new("acme");
    let file = project.dir().join("not-a-dir");
    std::fs::write(&file, "").expect("scratch file is created");

    let run = run_inproc_at(&file, project.xdg(), &["list"], "");

    let prefix = format!("✘ invalid-marker · {}: ", file.join(".omhl.toml").display());
    assert_eq!(run.stdout, "");
    assert!(
        run.stderr.starts_with(&prefix),
        "expected prefix {prefix:?} in {:?}",
        run.stderr
    );
}
