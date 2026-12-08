use crate::support;

use std::fs;
use std::process::ExitCode;

use serde_json::{Value, json};
use support::check_run_tree::node_wire;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::work_item_data;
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
