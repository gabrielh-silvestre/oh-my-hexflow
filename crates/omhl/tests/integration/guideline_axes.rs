use crate::support;

use crate::support::without_definitions;
use serde_json::{Value, json};
use support::delivery_gate::relation_item;
use support::forge::forge;
use support::inproc::run_inproc;
use support::loader_author;
use support::omhl::node_item;
use support::output_agent_report::context_text;
use support::project::Project;

const LEGACY: &str = "guidelines.legacy-defaults";
const VISIBLE: &str = "guidelines.session-visible";
const PARTIAL: &str = "guidelines.session-partial";
const TRANSPOSED: &str = "guidelines.session-transposed";
const RETIRED: &str = "guidelines.session-retired";
const EXPLICIT_IN_FORCE: &str = "guidelines.explicit-in-force";
const DEFAULTED_IN_FORCE: &str = "guidelines.defaulted-in-force";
const EXPLICIT_RETIRED: &str = "guidelines.explicit-retired";
const EXPLICIT_NOT_TRANSPOSED: &str = "guidelines.explicit-not-transposed";
const DEFAULTED_NOT_TRANSPOSED: &str = "guidelines.defaulted-not-transposed";
const EXPLICIT_PARTIALLY: &str = "guidelines.explicit-partially-transposed";
const EXPLICIT_TRANSPOSED: &str = "guidelines.explicit-transposed";
/// Mesmo id que o check nativo `checks.run-tests`: o nó forjado fica `shadowed` na CLI.
const SHADOWED_GUIDELINE: &str = "checks.run-tests";

fn business_guideline(text: &str) -> Value {
    json!({ "text": text, "kind": "business" })
}

fn stdout_of(project: &Project, args: &[&str]) -> String {
    let run = run_inproc(project, args, "");

    assert_eq!(run.stderr, "", "unexpected stderr for {args:?}");

    without_definitions(&run.stdout)
}

fn list_guideline_line(project: &Project, id: &str) -> String {
    let stdout = stdout_of(project, &["list", "--type", "guideline"]);

    stdout
        .lines()
        .map(str::trim_start)
        .find(|line| line.starts_with(&format!("{id} · ")))
        .unwrap_or_else(|| panic!("no guideline line for {id} in:\n{stdout}"))
        .to_owned()
}

fn seed_legacy_guideline(project: &Project) {
    forge(
        project,
        loader_author(),
        vec![node_item(
            LEGACY,
            "guideline",
            business_guideline("Keep defaults visible."),
        )],
    );
}

// CMP-001 / A1

#[test]
fn it_should_read_force_and_transposition_defaults_in_the_agent_get_of_a_legacy_guideline() {
    let project = Project::new("acme");
    seed_legacy_guideline(&project);

    let stdout = stdout_of(&project, &["get", LEGACY]);

    assert_eq!(
        stdout,
        "✔ get · guidelines.legacy-defaults · guideline · seq 1
  at: 2026-11-07T12:00:00.000Z
  author.agent: loader
  author.client: loader
  record_id: acme:0192a000-0000-7000-8000-000000000001
  shadowed: false
  version: 1.0
data
  force: in-force
  kind: business
  text: Keep defaults visible.
  transposition: not-transposed
"
    );
}

#[test]
fn it_should_read_force_and_transposition_defaults_in_the_json_get_of_a_legacy_guideline() {
    let project = Project::new("acme");
    seed_legacy_guideline(&project);

    let stdout = stdout_of(&project, &["--format", "json", "get", LEGACY]);

    let expected = json!({
        "node": {
            "id": LEGACY,
            "type": "guideline",
            "record_id": "acme:0192a000-0000-7000-8000-000000000001",
            "seq": 1,
            "at": "2026-11-07T12:00:00.000Z",
            "data": {
                "force": "in-force",
                "kind": "business",
                "text": "Keep defaults visible.",
                "transposition": "not-transposed",
            },
            "author": { "agent": "loader", "client": "loader" },
            "shadowed": false,
            "version": "1.0",
        },
        "adjustments": [],
    });
    assert_eq!(stdout, format!("{expected}\n"));
}

#[test]
fn it_should_read_force_and_transposition_defaults_in_the_agent_list_of_a_legacy_guideline() {
    let project = Project::new("acme");
    seed_legacy_guideline(&project);

    let line = list_guideline_line(&project, LEGACY);

    assert_eq!(
        line,
        "guidelines.legacy-defaults · guideline · seq 1 · in-force · not-transposed · business · Keep defaults visible."
    );
}

#[test]
fn it_should_use_develop_list_headers_for_guideline_queries() {
    let project = Project::new("acme");
    seed_legacy_guideline(&project);

    let stdout = stdout_of(&project, &["list", "--type", "guideline"]);

    assert_eq!(
        stdout,
        "✔ 1 node · seq 1
  guidelines.legacy-defaults · guideline · seq 1 · in-force · not-transposed · business · Keep defaults visible.
"
    );
}

#[test]
fn it_should_read_force_and_transposition_defaults_in_the_json_list_of_a_legacy_guideline() {
    let project = Project::new("acme");
    seed_legacy_guideline(&project);

    let stdout = stdout_of(
        &project,
        &["--format", "json", "list", "--type", "guideline"],
    );

    let expected = json!({
        "items": [{
            "id": LEGACY,
            "type": "guideline",
            "record_id": "acme:0192a000-0000-7000-8000-000000000001",
            "seq": 1,
            "at": "2026-11-07T12:00:00.000Z",
            "data": {
                "force": "in-force",
                "kind": "business",
                "text": "Keep defaults visible.",
                "transposition": "not-transposed",
            },
            "author": { "agent": "loader", "client": "loader" },
            "shadowed": false,
        }]
    });
    assert_eq!(stdout, format!("{expected}\n"));
}

#[test]
fn it_should_mark_a_shadowed_guideline_in_the_agent_list() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            SHADOWED_GUIDELINE,
            "guideline",
            business_guideline("Native check id shadows this row."),
        )],
    );

    let line = list_guideline_line(&project, SHADOWED_GUIDELINE);

    assert_eq!(
        line,
        "checks.run-tests · guideline · seq 1 · shadowed · in-force · not-transposed · business · Native check id shadows this row."
    );
}

// CMP-002 / A2

#[test]
fn it_should_include_an_in_force_not_transposed_guideline_in_session_render() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            VISIBLE,
            "guideline",
            business_guideline("Visible in session."),
        )],
    );

    let text = context_text(&project);

    assert!(text.contains("- guidelines.session-visible"), "{text}");
}

#[test]
fn it_should_omit_a_partially_transposed_guideline_from_session_render() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                VISIBLE,
                "guideline",
                business_guideline("Visible in session."),
            ),
            node_item(
                PARTIAL,
                "guideline",
                json!({
                    "text": "Partially transposed.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                }),
            ),
        ],
    );

    let text = context_text(&project);

    assert!(text.contains("- guidelines.session-visible"), "{text}");
    assert!(!text.contains("- guidelines.session-partial"), "{text}");
}

#[test]
fn it_should_omit_a_transposed_guideline_from_session_render() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                VISIBLE,
                "guideline",
                business_guideline("Visible in session."),
            ),
            node_item(
                TRANSPOSED,
                "guideline",
                json!({
                    "text": "Already transposed.",
                    "kind": "business",
                    "transposition": "transposed",
                }),
            ),
        ],
    );

    let text = context_text(&project);

    assert!(text.contains("- guidelines.session-visible"), "{text}");
    assert!(!text.contains("- guidelines.session-transposed"), "{text}");
}

#[test]
fn it_should_omit_a_retired_guideline_from_session_render() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                VISIBLE,
                "guideline",
                business_guideline("Visible in session."),
            ),
            node_item(
                RETIRED,
                "guideline",
                json!({
                    "text": "Retired guideline.",
                    "kind": "business",
                    "force": "retired",
                }),
            ),
        ],
    );

    let text = context_text(&project);

    assert!(text.contains("- guidelines.session-visible"), "{text}");
    assert!(!text.contains("- guidelines.session-retired"), "{text}");
}

// CMP-009 / A3

#[test]
fn it_should_match_explicit_and_defaulted_guidelines_when_where_force_is_in_force() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                EXPLICIT_IN_FORCE,
                "guideline",
                json!({
                    "text": "Explicit in-force.",
                    "kind": "business",
                    "force": "in-force",
                }),
            ),
            node_item(
                DEFAULTED_IN_FORCE,
                "guideline",
                business_guideline("Defaulted in-force."),
            ),
            node_item(
                EXPLICIT_RETIRED,
                "guideline",
                json!({
                    "text": "Explicit retired.",
                    "kind": "business",
                    "force": "retired",
                }),
            ),
        ],
    );

    let stdout = stdout_of(
        &project,
        &["list", "--type", "guideline", "--where", "force=in-force"],
    );

    assert_eq!(
        stdout,
        "✔ 2 nodes · seq 1–2
  guidelines.explicit-in-force · guideline · seq 1 · in-force · not-transposed · business · Explicit in-force.
  guidelines.defaulted-in-force · guideline · seq 2 · in-force · not-transposed · business · Defaulted in-force.
"
    );
}

#[test]
fn it_should_match_only_explicit_retired_guidelines_when_where_force_is_retired() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                EXPLICIT_RETIRED,
                "guideline",
                json!({
                    "text": "Explicit retired.",
                    "kind": "business",
                    "force": "retired",
                }),
            ),
            node_item(
                DEFAULTED_IN_FORCE,
                "guideline",
                business_guideline("Defaulted in-force."),
            ),
        ],
    );

    let stdout = stdout_of(
        &project,
        &["list", "--type", "guideline", "--where", "force=retired"],
    );

    assert_eq!(
        stdout,
        "✔ 1 node · seq 1
  guidelines.explicit-retired · guideline · seq 1 · retired · not-transposed · business · Explicit retired.
"
    );
}

#[test]
fn it_should_match_explicit_and_defaulted_guidelines_when_where_transposition_is_not_transposed() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                EXPLICIT_NOT_TRANSPOSED,
                "guideline",
                json!({
                    "text": "Explicit not-transposed.",
                    "kind": "business",
                    "transposition": "not-transposed",
                }),
            ),
            node_item(
                DEFAULTED_NOT_TRANSPOSED,
                "guideline",
                business_guideline("Defaulted not-transposed."),
            ),
            node_item(
                EXPLICIT_PARTIALLY,
                "guideline",
                json!({
                    "text": "Partially transposed.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                }),
            ),
        ],
    );

    let stdout = stdout_of(
        &project,
        &[
            "list",
            "--type",
            "guideline",
            "--where",
            "transposition=not-transposed",
        ],
    );

    assert_eq!(
        stdout,
        "✔ 2 nodes · seq 1–2
  guidelines.explicit-not-transposed · guideline · seq 1 · in-force · not-transposed · business · Explicit not-transposed.
  guidelines.defaulted-not-transposed · guideline · seq 2 · in-force · not-transposed · business · Defaulted not-transposed.
"
    );
}

#[test]
fn it_should_match_only_explicit_partially_transposed_guidelines_when_where_transposition_is_partially_transposed()
 {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                EXPLICIT_PARTIALLY,
                "guideline",
                json!({
                    "text": "Partially transposed.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                }),
            ),
            node_item(
                DEFAULTED_NOT_TRANSPOSED,
                "guideline",
                business_guideline("Defaulted not-transposed."),
            ),
        ],
    );

    let stdout = stdout_of(
        &project,
        &[
            "list",
            "--type",
            "guideline",
            "--where",
            "transposition=partially-transposed",
        ],
    );

    assert_eq!(
        stdout,
        "✔ 1 node · seq 1
  guidelines.explicit-partially-transposed · guideline · seq 1 · in-force · partially-transposed · business · Partially transposed.
"
    );
}

#[test]
fn it_should_match_only_explicit_transposed_guidelines_when_where_transposition_is_transposed() {
    let project = Project::new("acme");
    forge(
        &project,
        loader_author(),
        vec![
            node_item(
                EXPLICIT_TRANSPOSED,
                "guideline",
                json!({
                    "text": "Transposed guideline.",
                    "kind": "business",
                    "transposition": "transposed",
                }),
            ),
            node_item(
                DEFAULTED_NOT_TRANSPOSED,
                "guideline",
                business_guideline("Defaulted not-transposed."),
            ),
        ],
    );

    let stdout = stdout_of(
        &project,
        &[
            "list",
            "--type",
            "guideline",
            "--where",
            "transposition=transposed",
        ],
    );

    assert_eq!(
        stdout,
        "✔ 1 node · seq 1
  guidelines.explicit-transposed · guideline · seq 1 · in-force · transposed · business · Transposed guideline.
"
    );
}

// CMP-009 / A4

const TARGET: &str = "guidelines.adjustment-target";
const ADJ_OPEN: &str = "harness-adjustments.adj-open";
const ADJ_DELIVERED: &str = "harness-adjustments.adj-delivered";
const ADJ_FAILURE: &str = "harness-adjustments.adj-failure";
const ADJ_ABANDONED: &str = "harness-adjustments.adj-abandoned";
const WI_OPEN: &str = "work-items.open-adjust";
const WI_DELIVERED: &str = "work-items.closed-delivered";
const WI_FAILURE: &str = "work-items.closed-failure";
const WI_ABANDON: &str = "work-items.abandoned-adjust";

const COMMIT_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn transposition_confirmation() -> Value {
    json!({
        "by": "person:owner",
        "question": "Is transposition complete?",
        "answer": "Yes, it is complete.",
    })
}

fn closed_delivered_work_item(title: &str) -> Value {
    json!({
        "title": title,
        "status": "closed",
        "gate": {
            "name": "delivery-gate",
            "passed": true,
            "chain_head_seq": 3,
            "snapshot": { "kind": "git-commit", "id": "b".repeat(40) },
        },
    })
}

fn closed_failure_work_item(title: &str) -> Value {
    json!({
        "title": title,
        "status": "closed",
        "gate": {
            "name": "delivery-gate",
            "passed": false,
            "chain_head_seq": 4,
            "snapshot": { "kind": "git-commit", "id": "c".repeat(40) },
        },
        "delivery_failure": {
            "note": "reverted after merge",
            "failed": [{ "label": "checks.ci-green-before-merge", "class": "refuse" }],
            "integration": { "ref": "develop", "commit": "d".repeat(40) },
        },
    })
}

fn abandoned_work_item(title: &str) -> Value {
    json!({
        "title": title,
        "status": "closed",
        "gate": {
            "name": "delivery-gate",
            "passed": false,
            "chain_head_seq": 3,
            "snapshot": { "kind": "git-commit", "id": "e".repeat(40) },
        },
        "abandonment": { "reason": "superseded", "note": "replaced" },
    })
}

fn seed_guideline_with_confirmation(project: &Project) {
    forge(
        project,
        loader_author(),
        vec![node_item(
            TARGET,
            "guideline",
            json!({
                "text": "Directive under adjustment.",
                "kind": "business",
                "transposition": "partially-transposed",
                "transposition_confirmed_by": transposition_confirmation(),
            }),
        )],
    );
}

fn seed_open_adjustment(project: &Project) {
    forge(
        project,
        loader_author(),
        vec![
            node_item(
                WI_OPEN,
                "work-item",
                json!({ "title": "Open adjust", "status": "open" }),
            ),
            node_item(
                TARGET,
                "guideline",
                json!({
                    "text": "Directive under adjustment.",
                    "kind": "business",
                    "transposition": "partially-transposed",
                }),
            ),
            node_item(
                ADJ_OPEN,
                "harness-adjustment",
                json!({ "text": "Open adjustment.", "work_item": WI_OPEN }),
            ),
            relation_item("transposes", ADJ_OPEN, TARGET),
        ],
    );
}

fn seed_delivered_adjustment(project: &Project) {
    forge(
        project,
        loader_author(),
        vec![
            node_item(
                WI_DELIVERED,
                "work-item",
                closed_delivered_work_item("Delivered adjust"),
            ),
            node_item(
                TARGET,
                "guideline",
                business_guideline("Directive under adjustment."),
            ),
            node_item(
                ADJ_DELIVERED,
                "harness-adjustment",
                json!({
                    "text": "Delivered adjustment.",
                    "work_item": WI_DELIVERED,
                    "commit": COMMIT_SHA,
                }),
            ),
            relation_item("transposes", ADJ_DELIVERED, TARGET),
        ],
    );
}

fn seed_failure_adjustment(project: &Project) {
    forge(
        project,
        loader_author(),
        vec![
            node_item(
                WI_FAILURE,
                "work-item",
                closed_failure_work_item("Failed delivery adjust"),
            ),
            node_item(
                TARGET,
                "guideline",
                business_guideline("Directive under adjustment."),
            ),
            node_item(
                ADJ_FAILURE,
                "harness-adjustment",
                json!({
                    "text": "Failed-delivery adjustment.",
                    "work_item": WI_FAILURE,
                    "commit": COMMIT_SHA,
                }),
            ),
            relation_item("transposes", ADJ_FAILURE, TARGET),
        ],
    );
}

fn seed_abandoned_adjustment(project: &Project) {
    forge(
        project,
        loader_author(),
        vec![
            node_item(
                WI_ABANDON,
                "work-item",
                abandoned_work_item("Abandoned adjust"),
            ),
            node_item(
                TARGET,
                "guideline",
                business_guideline("Directive under adjustment."),
            ),
            node_item(
                ADJ_ABANDONED,
                "harness-adjustment",
                json!({
                    "text": "Abandoned adjustment.",
                    "work_item": WI_ABANDON,
                    "commit": COMMIT_SHA,
                }),
            ),
            relation_item("transposes", ADJ_ABANDONED, TARGET),
        ],
    );
}

#[test]
fn it_should_show_transposition_confirmed_by_in_the_agent_get_of_a_guideline() {
    let project = Project::new("acme");
    seed_guideline_with_confirmation(&project);

    let stdout = stdout_of(&project, &["get", TARGET]);

    assert_eq!(
        stdout,
        "✔ get · guidelines.adjustment-target · guideline · seq 1
  at: 2026-11-07T12:00:00.000Z
  author.agent: loader
  author.client: loader
  record_id: acme:0192a000-0000-7000-8000-000000000001
  shadowed: false
  version: 1.0
data
  force: in-force
  kind: business
  text: Directive under adjustment.
  transposition: partially-transposed
  transposition_confirmed_by.answer: Yes, it is complete.
  transposition_confirmed_by.by: person:owner
  transposition_confirmed_by.question: Is transposition complete?
"
    );
}

#[test]
fn it_should_show_transposition_confirmed_by_in_the_json_get_of_a_guideline() {
    let project = Project::new("acme");
    seed_guideline_with_confirmation(&project);

    let stdout = stdout_of(&project, &["--format", "json", "get", TARGET]);

    let expected = json!({
        "node": {
            "id": TARGET,
            "type": "guideline",
            "record_id": "acme:0192a000-0000-7000-8000-000000000001",
            "seq": 1,
            "at": "2026-11-07T12:00:00.000Z",
            "data": {
                "force": "in-force",
                "kind": "business",
                "text": "Directive under adjustment.",
                "transposition": "partially-transposed",
                "transposition_confirmed_by": transposition_confirmation(),
            },
            "author": { "agent": "loader", "client": "loader" },
            "shadowed": false,
            "version": "1.0",
        },
        "adjustments": [],
    });
    assert_eq!(stdout, format!("{expected}\n"));
}

#[test]
fn it_should_show_adjustments_with_holds_false_for_an_open_work_item_in_agent_get() {
    let project = Project::new("acme");
    seed_open_adjustment(&project);

    let stdout = stdout_of(&project, &["get", TARGET]);

    assert_eq!(
        stdout,
        "✔ get · guidelines.adjustment-target · guideline · seq 2
  at: 2026-11-07T12:00:00.000Z
  author.agent: loader
  author.client: loader
  record_id: acme:0192a000-0000-7000-8000-000000000002
  shadowed: false
  version: 1.0
data
  force: in-force
  kind: business
  text: Directive under adjustment.
  transposition: partially-transposed
adjustments
  harness-adjustments.adj-open · work_item: work-items.open-adjust · commit: none · holds: false
"
    );
}

#[test]
fn it_should_show_adjustments_in_the_json_get_of_a_guideline() {
    let project = Project::new("acme");
    seed_open_adjustment(&project);

    let stdout = stdout_of(&project, &["--format", "json", "get", TARGET]);

    let expected = json!({
        "node": {
            "id": TARGET,
            "type": "guideline",
            "record_id": "acme:0192a000-0000-7000-8000-000000000002",
            "seq": 2,
            "at": "2026-11-07T12:00:00.000Z",
            "data": {
                "force": "in-force",
                "kind": "business",
                "text": "Directive under adjustment.",
                "transposition": "partially-transposed",
            },
            "author": { "agent": "loader", "client": "loader" },
            "shadowed": false,
            "version": "1.0",
        },
        "adjustments": [{
            "id": ADJ_OPEN,
            "work_item": WI_OPEN,
            "commit": null,
            "holds": false,
        }],
    });
    assert_eq!(stdout, format!("{expected}\n"));
}

#[test]
fn it_should_report_holds_true_for_an_adjustment_on_a_delivered_work_item_in_agent_get() {
    let project = Project::new("acme");
    seed_delivered_adjustment(&project);

    let stdout = stdout_of(&project, &["get", TARGET]);

    assert_eq!(
        stdout,
        "✔ get · guidelines.adjustment-target · guideline · seq 2
  at: 2026-11-07T12:00:00.000Z
  author.agent: loader
  author.client: loader
  record_id: acme:0192a000-0000-7000-8000-000000000002
  shadowed: false
  version: 1.0
data
  force: in-force
  kind: business
  text: Directive under adjustment.
  transposition: not-transposed
adjustments
  harness-adjustments.adj-delivered · work_item: work-items.closed-delivered · commit: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa · holds: true
"
    );
}

#[test]
fn it_should_report_holds_true_for_an_adjustment_on_a_delivery_failure_work_item_in_agent_get() {
    let project = Project::new("acme");
    seed_failure_adjustment(&project);

    let stdout = stdout_of(&project, &["get", TARGET]);

    assert_eq!(
        stdout,
        "✔ get · guidelines.adjustment-target · guideline · seq 2
  at: 2026-11-07T12:00:00.000Z
  author.agent: loader
  author.client: loader
  record_id: acme:0192a000-0000-7000-8000-000000000002
  shadowed: false
  version: 1.0
data
  force: in-force
  kind: business
  text: Directive under adjustment.
  transposition: not-transposed
adjustments
  harness-adjustments.adj-failure · work_item: work-items.closed-failure · commit: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa · holds: true
"
    );
}

#[test]
fn it_should_list_a_harness_adjustment_with_the_contract_line_shape() {
    let project = Project::new("acme");
    seed_open_adjustment(&project);

    let stdout = stdout_of(&project, &["list", "--type", "harness-adjustment"]);

    assert_eq!(
        stdout.trim_end(),
        format!(
            "✔ 1 node · seq 3
  {ADJ_OPEN} · harness-adjustment · seq 3 · {WI_OPEN} · Open adjustment."
        ),
    );
}

#[test]
fn it_should_report_holds_false_for_an_adjustment_on_an_abandoned_work_item_in_agent_get() {
    let project = Project::new("acme");
    seed_abandoned_adjustment(&project);

    let stdout = stdout_of(&project, &["get", TARGET]);

    assert_eq!(
        stdout,
        "✔ get · guidelines.adjustment-target · guideline · seq 2
  at: 2026-11-07T12:00:00.000Z
  author.agent: loader
  author.client: loader
  record_id: acme:0192a000-0000-7000-8000-000000000002
  shadowed: false
  version: 1.0
data
  force: in-force
  kind: business
  text: Directive under adjustment.
  transposition: not-transposed
adjustments
  harness-adjustments.adj-abandoned · work_item: work-items.abandoned-adjust · commit: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa · holds: false
"
    );
}
