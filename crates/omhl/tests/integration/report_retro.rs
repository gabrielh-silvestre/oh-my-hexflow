use crate::support;

use std::fs;
use std::process::ExitCode;

use hexcore::AppendItem;
use serde_json::{Value, json};
use support::agent_author;
use support::check_run_tree::node_wire;
use support::forge::forge;
use support::gate::relation_item;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{node_item, work_item_data};
use support::project::Project;
use support::spec::write_valid_spec;

const W1: &str = "work-items.w1";

fn append_wire(project: &Project, body: &Value) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["append", "--format", "json"],
        &body.to_string(),
    );
    if code != ExitCode::SUCCESS {
        panic!("append failed: {stderr}");
    }
    json_line(&stdout)
}

fn close_ok(project: &Project, args: &[&str]) {
    let (code, _, stderr) = run_cli_at(project.dir(), project.xdg(), false, args, "");
    if code != ExitCode::SUCCESS {
        panic!("close failed: {stderr}");
    }
}

fn append_work_item(project: &Project, id: &str) {
    append_wire(
        project,
        &node_wire(id, "work-item", &work_item_data("task")),
    );
}

fn append_divergence(project: &Project, id: &str, resolution: &str) -> String {
    let data = json!({
        "source_ref": "CMP-001",
        "kind": "partial",
        "text": "code differs from spec",
        "evidence": [{ "source": "docs", "summary": "summary" }],
        "resolution": resolution,
        "work_item": W1,
    });
    let response = append_wire(project, &node_wire(id, "divergence", &data));
    response["records"][0]["id"]
        .as_str()
        .expect("record id in append response")
        .to_owned()
}

fn write_amendment(project: &Project, folder: &str, file: &str, divergence: &str) {
    let dir = project.dir().join(".omhl/specs").join(folder);
    fs::create_dir_all(&dir).expect("spec dir is created");
    fs::write(
        dir.join(file),
        format!(
            "## Divergence\n\n{divergence}\n\n## Corrections\n\n- EMD-001 CMP-001: the system authenticates the user.\n\n## Reason\n\nAdjustment.\n"
        ),
    )
    .expect("amendment is written");
}

#[test]
fn it_should_return_null_retro_without_reading_git_or_workflow_when_nothing_is_reported() {
    let project = Project::new("acme");
    fs::create_dir_all(project.dir().join(".omhl")).expect(".omhl dir is created");
    fs::write(project.dir().join(".omhl/workflow.toml"), "not toml = [")
        .expect("invalid workflow is written");
    append_work_item(&project, W1);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "retro": null }));
}

#[test]
fn it_should_return_null_retro_when_only_open_gaps_and_pending_amendments_exist() {
    let project = Project::new("acme");
    append_work_item(&project, W1);
    append_wire(
        &project,
        &node_wire(
            "gaps.g1",
            "gap",
            &json!({ "question": "open gap?", "context": "login", "work_item": W1 }),
        ),
    );
    append_wire(
        &project,
        &node_wire(
            "gaps.g2",
            "gap",
            &json!({ "question": "needs human?", "context": "login", "work_item": W1 }),
        ),
    );
    append_wire(
        &project,
        &node_wire(
            "guidelines.g1",
            "guideline",
            &json!({
                "kind": "business",
                "text": "rule",
                "confirmed_by": { "by": "person:ana", "question": "Ok?", "answer": "Yes." },
            }),
        ),
    );
    append_wire(
        &project,
        &node_wire(
            "premises.p2",
            "premise",
            &json!({ "text": "t", "status": "assumed", "work_item": W1 }),
        ),
    );
    append_wire(
        &project,
        &json!({
            "items": [
                { "body": { "kind": "relation", "relation_type": "answers", "from": "premises.p2", "to": "gaps.g2" } },
                { "body": { "kind": "relation", "relation_type": "contradicts", "from": "premises.p2", "to": "guidelines.g1" } },
            ]
        }),
    );
    write_amendment(
        &project,
        "wi-w1__login",
        "emenda-01.md",
        "divergences.missing",
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "retro": null }));
}

#[test]
fn it_should_group_divergences_and_list_amendments_and_open_gaps_in_retro() {
    let project = Project::with_git("acme");
    append_work_item(&project, W1);
    append_wire(
        &project,
        &node_wire(
            "premises.login-rule",
            "premise",
            &json!({
                "text": "t",
                "kind": "business",
                "work_item": W1,
                "status": "confirmed",
                "confirmed_by": { "by": "person:ana", "question": "Ok?", "answer": "Yes." },
            }),
        ),
    );
    write_valid_spec(&project, "wi-w1__login");
    fs::write(project.dir().join(".omhl/specs/.gitignore"), "*\n")
        .expect("specs gitignore is written");
    write_amendment(&project, "wi-w1__login", "emenda-01.md", "divergences.d1");
    write_amendment(&project, "wi-w1__login", "emenda-02.md", "divergences.d2");
    let d1_base = append_divergence(&project, "divergences.d1", "open");
    let approve = json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": "divergences.d1",
                "type": "divergence",
                "data": {
                    "source_ref": "CMP-001",
                    "kind": "partial",
                    "text": "code differs from spec",
                    "evidence": [{ "source": "docs", "summary": "summary" }],
                    "resolution": "spec-stale",
                    "work_item": W1,
                    "confirmed_by": { "by": "person:ana", "question": "Ok?", "answer": "Yes." },
                    "amendment": "emenda-01",
                },
            },
            "base": d1_base,
        }]
    });
    append_wire(&project, &approve);
    append_divergence(&project, "divergences.d2", "open");
    append_wire(
        &project,
        &node_wire(
            "gaps.g1",
            "gap",
            &json!({ "question": "open gap?", "context": "login", "work_item": W1 }),
        ),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retro": {
                "divergences": [
                    { "kind": "partial", "resolution": "open", "ids": ["divergences.d2"] },
                    { "kind": "partial", "resolution": "spec-stale", "ids": ["divergences.d1"] },
                ],
                "amendments": {
                    "approved": [{ "name": "emenda-01.md", "divergence": "divergences.d1" }],
                    "pending": ["emenda-02.md"],
                },
                "no_criterion": [],
                "technical_facts": [],
                "open_gaps": [{ "gap": "gaps.g1", "state": "open" }],
            }
        })
    );
}

#[test]
fn it_should_include_a_no_criterion_entry_for_a_gap_answered_without_a_confirmed_guideline() {
    let project = Project::with_git("acme");
    append_work_item(&project, W1);
    append_wire(
        &project,
        &node_wire(
            "gaps.g1",
            "gap",
            &json!({ "question": "uncovered gap?", "context": "login", "work_item": W1 }),
        ),
    );
    append_wire(
        &project,
        &node_wire(
            "premises.p1",
            "premise",
            &json!({
                "text": "t",
                "kind": "business",
                "work_item": W1,
                "status": "confirmed",
                "confirmed_by": { "by": "person:ana", "question": "Ok?", "answer": "Yes." },
            }),
        ),
    );
    append_wire(
        &project,
        &json!({
            "items": [{
                "body": {
                    "kind": "relation",
                    "relation_type": "answers",
                    "from": "premises.p1",
                    "to": "gaps.g1",
                }
            }]
        }),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retro": {
                "divergences": [],
                "amendments": { "approved": [], "pending": [] },
                "no_criterion": [{ "gap": "gaps.g1", "answered_by": "premises.p1" }],
                "technical_facts": [],
                "open_gaps": [],
            }
        })
    );
}

#[test]
fn it_should_include_gate_override_in_retro_after_a_forced_close() {
    let project = Project::with_git("acme");
    let mut data = work_item_data("task");
    data["type"] = json!("feat");
    append_wire(&project, &node_wire(W1, "work-item", &data));
    append_wire(
        &project,
        &node_wire(
            "premises.login-rule",
            "premise",
            &json!({
                "text": "t",
                "kind": "business",
                "work_item": W1,
                "status": "confirmed",
                "confirmed_by": { "by": "person:ana", "question": "Ok?", "answer": "Yes." },
            }),
        ),
    );
    write_valid_spec(&project, "wi-w1__login");
    fs::write(project.dir().join(".omhl/specs/.gitignore"), "*\n")
        .expect("specs gitignore is written");
    append_wire(
        &project,
        &node_wire(
            "decisions.d1",
            "decision",
            &json!({
                "text": "Use SQLite",
                "work_item": W1,
                "evidence": [{ "source": "docs", "summary": "the docs say so" }],
                "discarded": crate::support::omhl::discarded_option(),
            }),
        ),
    );
    close_ok(
        &project,
        &[
            "close",
            W1,
            "--force",
            "--note",
            "owner approved",
            "--format",
            "json",
        ],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retro": {
                "divergences": [],
                "amendments": { "approved": [], "pending": [] },
                "no_criterion": [],
                "technical_facts": [],
                "open_gaps": [],
                "gate_override": {
                    "note": "owner approved",
                    "overridden": ["decisions-anchored"],
                },
            }
        })
    );
}

#[test]
fn it_should_include_delivery_failure_in_retro_after_a_failed_delivery_close() {
    let project =
        Project::with_workflow(Some("version = 1\n\n[branch]\nintegration = \"develop\"\n"));
    append_work_item(&project, W1);
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(project.dir(), &["switch", "-q", "-c", "feat/wi-w1__login"]);
    close_ok(
        &project,
        &[
            "close",
            W1,
            "--failed-delivery",
            "--note",
            "CI pending",
            "--format",
            "json",
        ],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retro": {
                "divergences": [],
                "amendments": { "approved": [], "pending": [] },
                "no_criterion": [],
                "technical_facts": [],
                "open_gaps": [],
                "delivery_failure": {
                    "note": "CI pending",
                    "failed": [
                        { "label": "requires:business-premise", "class": "refuse" },
                        { "label": "requires:spec", "class": "refuse" },
                    ],
                },
            }
        })
    );
}

#[test]
fn it_should_include_abandonment_in_retro_after_an_abandoned_close() {
    let project = Project::with_git("acme");
    append_work_item(&project, W1);
    close_ok(
        &project,
        &[
            "close",
            W1,
            "--abandon",
            "--reason",
            "superseded",
            "--note",
            "replaced by w2",
            "--format",
            "json",
        ],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retro": {
                "divergences": [],
                "amendments": { "approved": [], "pending": [] },
                "no_criterion": [],
                "technical_facts": [],
                "open_gaps": [],
                "abandonment": {
                    "reason": "superseded",
                    "note": "replaced by w2",
                },
            }
        })
    );
}

#[test]
fn it_should_refuse_retro_with_spec_store_unusable_when_two_spec_folders_exist() {
    let project = Project::with_git("acme");
    append_work_item(&project, W1);
    append_divergence(&project, "divergences.d1", "open");
    fs::create_dir_all(project.dir().join(".omhl/specs/wi-w1__one"))
        .expect("first spec folder is created");
    fs::create_dir_all(project.dir().join(".omhl/specs/wi-w1__two"))
        .expect("second spec folder is created");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "spec-store-unusable",
                "message": "the work item has more than one spec folder",
                "details": [{
                    "path": "/work_item",
                    "code": "spec-store-unusable",
                    "message": "the work item has more than one spec folder",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_retro_with_probe_failed_when_outside_git() {
    let project = Project::new("acme");
    append_work_item(&project, W1);
    append_divergence(&project, "divergences.d1", "open");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(json_line(&stderr)["error"]["code"], json!("probe-failed"));
}

#[test]
fn it_should_refuse_retro_with_invalid_workflow_config_when_workflow_is_invalid() {
    let project = Project::with_git("acme");
    append_work_item(&project, W1);
    append_divergence(&project, "divergences.d1", "open");
    fs::create_dir_all(project.dir().join(".omhl")).expect(".omhl dir is created");
    fs::write(project.dir().join(".omhl/workflow.toml"), "not toml = [")
        .expect("invalid workflow is written");
    git_ok(project.dir(), &["add", ".omhl/workflow.toml"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "invalid workflow"]);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr)["error"]["code"],
        json!("invalid-workflow-config")
    );
}

#[test]
fn it_should_refuse_retro_for_an_unknown_work_item() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr)["error"]["code"],
        json!("work-item-not-found")
    );
}

#[test]
fn it_should_refuse_retro_for_a_malformed_work_item_id() {
    let project = Project::with_git("acme");

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", "Bad_Id", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    let error = json_line(&stderr);
    assert_eq!(error["error"]["code"], json!("INVALID_INPUT"));
    assert_eq!(error["error"]["details"][0]["path"], json!("/work_item"));
}

// ---------------------------------------------------------------- fatos técnicos

const INTEGRATION_WORKFLOW: &str = "version = 1\n\n[branch]\nintegration = \"develop\"\n";

fn technical_gap(id: &str) -> AppendItem {
    node_item(
        id,
        "gap",
        json!({ "question": "Q?", "context": "C.", "work_item": W1, "kind": "technical" }),
    )
}

/// Premissa técnica confirmada por `by`; `basis` é o marcador do fato, ausente nas premissas antigas.
fn technical_premise(id: &str, by: &str, basis: Option<&str>) -> AppendItem {
    let mut data = json!({
        "text": "The queue is durable.",
        "status": "confirmed",
        "kind": "technical",
        "work_item": W1,
        "confirmed_by": { "by": by, "question": "Is it durable?", "answer": "Yes." },
    });
    if let Some(basis) = basis {
        data["basis"] = json!(basis);
    }

    node_item(id, "premise", data)
}

fn answered_by(premise: &str, gap: &str) -> AppendItem {
    relation_item("answers", premise, gap)
}

fn forge_work_item(project: &Project, mut items: Vec<AppendItem>) {
    items.insert(0, node_item(W1, "work-item", work_item_data("task")));
    forge(project, agent_author(), items);
}

/// Um fato (`code`) e uma resposta humana sem critério, cada um no seu gap.
fn project_with_a_fact_and_a_no_criterion_gap() -> Project {
    let project = Project::with_git("acme");
    forge_work_item(
        &project,
        vec![
            technical_gap("gaps.g1"),
            technical_gap("gaps.g2"),
            technical_premise("premises.p1", "critic", Some("code")),
            technical_premise("premises.p2", "person:ana", None),
            answered_by("premises.p1", "gaps.g1"),
            answered_by("premises.p2", "gaps.g2"),
        ],
    );

    project
}

fn project_with_only_a_fact() -> Project {
    let project = Project::with_git("acme");
    forge_work_item(
        &project,
        vec![
            technical_gap("gaps.g1"),
            technical_premise("premises.p1", "critic", Some("measurement")),
            answered_by("premises.p1", "gaps.g1"),
        ],
    );

    project
}

fn project_with_an_old_premise() -> Project {
    let project = Project::with_git("acme");
    forge_work_item(
        &project,
        vec![
            technical_gap("gaps.g1"),
            technical_premise("premises.p1", "critic", None),
            answered_by("premises.p1", "gaps.g1"),
        ],
    );

    project
}

fn retro_text(project: &Project) -> String {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");

    stdout
}

fn retro_json(project: &Project) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["report", "retro", W1, "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");

    json_line(&stdout)
}

fn has_line(text: &str, fragment: &str) -> bool {
    text.lines().any(|line| line.contains(fragment))
}

#[test]
fn it_should_list_technical_facts_apart_from_no_criterion_in_the_text_retro() {
    let project = project_with_a_fact_and_a_no_criterion_gap();

    let text = retro_text(&project);

    assert!(
        has_line(&text, "technical fact · gaps.g1 · answered by premises.p1"),
        "{text}"
    );
    assert!(
        has_line(&text, "no criterion · gaps.g2 · answered by premises.p2"),
        "{text}"
    );
    assert!(
        !has_line(&text, "no criterion · gaps.g1"),
        "the fact leaked into no criterion: {text}"
    );
}

#[test]
fn it_should_list_technical_facts_apart_from_no_criterion_in_the_json_retro() {
    let project = project_with_a_fact_and_a_no_criterion_gap();

    let printed = retro_json(&project);

    assert_eq!(
        printed["retro"]["technical_facts"],
        json!([{ "gap": "gaps.g1", "answered_by": "premises.p1", "fact": "code" }])
    );
    assert_eq!(
        printed["retro"]["no_criterion"],
        json!([{ "gap": "gaps.g2", "answered_by": "premises.p2" }])
    );
}

#[test]
fn it_should_print_no_retro_in_text_when_the_only_answered_gaps_are_technical_facts() {
    let project = project_with_only_a_fact();

    let text = retro_text(&project);

    assert_eq!(text.trim_end(), "✔ report retro · none");
}

#[test]
fn it_should_return_a_null_json_retro_when_the_only_answered_gaps_are_technical_facts() {
    let project = project_with_only_a_fact();

    let printed = retro_json(&project);

    assert_eq!(printed, json!({ "retro": null }));
}

#[test]
fn it_should_keep_a_premise_without_basis_in_no_criterion_in_the_text_retro() {
    let project = project_with_an_old_premise();

    let text = retro_text(&project);

    assert!(
        has_line(&text, "no criterion · gaps.g1 · answered by premises.p1"),
        "{text}"
    );
    assert!(!has_line(&text, "technical fact"), "{text}");
}

#[test]
fn it_should_keep_a_premise_without_basis_in_no_criterion_in_the_json_retro() {
    let project = project_with_an_old_premise();

    let printed = retro_json(&project);

    assert_eq!(
        printed["retro"]["no_criterion"],
        json!([{ "gap": "gaps.g1", "answered_by": "premises.p1" }])
    );
    assert_eq!(printed["retro"]["technical_facts"], json!([]));
}

/// O fato entra no retro que o `close` imprime; a entrega falha para que o retro exista.
fn close_with_a_fact(format: &[&str]) -> String {
    let project = Project::with_workflow(Some(INTEGRATION_WORKFLOW));
    forge_work_item(
        &project,
        vec![
            technical_gap("gaps.g1"),
            technical_premise("premises.p1", "critic", Some("code")),
            answered_by("premises.p1", "gaps.g1"),
        ],
    );
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(project.dir(), &["switch", "-q", "-c", "feat/wi-w1__login"]);
    let mut args = vec!["close", W1, "--failed-delivery", "--note", "CI pending"];
    args.extend_from_slice(format);

    let (code, stdout, stderr) = run_cli_at(project.dir(), project.xdg(), false, &args, "");

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    stdout
}

#[test]
fn it_should_print_the_technical_fact_group_in_the_text_retro_of_close() {
    let text = close_with_a_fact(&[]);

    assert!(
        has_line(&text, "technical fact · gaps.g1 · answered by premises.p1"),
        "{text}"
    );
}

#[test]
fn it_should_carry_the_technical_facts_in_the_json_retro_of_close() {
    let stdout = close_with_a_fact(&["--format", "json"]);

    assert_eq!(
        json_line(&stdout)["retro"]["technical_facts"],
        json!([{ "gap": "gaps.g1", "answered_by": "premises.p1", "fact": "code" }])
    );
}
