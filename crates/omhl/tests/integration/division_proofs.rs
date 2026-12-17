use std::fs;
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::agent_author;
use support::forge::forge;
use support::git::git_ok;
use support::inproc::run_cli_at;
use support::omhl::{node_item, work_item_data};
use support::project::Project;
use support::spec::write_valid_spec;

fn append_json(project: &Project, payload: &Value) -> (ExitCode, Value) {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "append"],
        &payload.to_string(),
    );
    let raw = if stdout.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    let parsed: Value = serde_json::from_str(&raw).expect("valid JSON output");
    (code, parsed)
}

fn division_payload(
    id: &str,
    branch: &str,
    children: &[Value],
    confirmed_by: Option<Value>,
    base: Option<&str>,
) -> Value {
    let mut div = json!({
        "branch": branch,
        "children": children,
    });
    if let Some(cb) = confirmed_by {
        div["confirmed_by"] = cb;
    }
    let mut data = work_item_data("Parent");
    data["division"] = div;
    let mut item = json!({
        "body": {
            "kind": "node",
            "id": id,
            "type": "work-item",
            "data": data,
        }
    });
    if let Some(record_id) = base {
        item["base"] = json!(record_id);
    }
    json!({ "items": [item] })
}

fn child_entry(id: &str, title: &str) -> Value {
    json!({ "id": id, "title": title, "depends_on": [] })
}

fn approval() -> Value {
    json!({
        "by": "person:gabriel",
        "question": "Approve this division?",
        "answer": "ok",
    })
}

fn confirmed_premise(project: &Project) {
    forge(
        project,
        agent_author(),
        vec![node_item(
            "premises.login-rule",
            "premise",
            json!({
                "text": "Users have accounts",
                "kind": "business",
                "work_item": "work-items.parent",
                "status": "confirmed",
                "confirmed_by": {
                    "by": "person:gabriel",
                    "question": "Confirmed?",
                    "answer": "yes",
                }
            }),
        )],
    );
}

#[test]
fn it_should_refuse_division_whose_branch_does_not_classify_as_the_parent() {
    let project = Project::with_workflow(None);
    let payload = division_payload(
        "work-items.parent",
        "feat/wi-other__wrong",
        &[child_entry("work-items.c1", "Child 1")],
        None,
        None,
    );

    let (code, body) = append_json(&project, &payload);

    assert_ne!(code, ExitCode::SUCCESS);
    assert_eq!(body["error"]["code"], "division-branch-mismatch");
    assert!(
        body["error"]["details"][0]["next_step"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "{body}"
    );
}

fn get_record_id(project: &Project, id: &str) -> String {
    let (_, raw, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", id],
        "",
    );
    let got: Value = serde_json::from_str(&raw).expect("valid JSON");
    got["node"]["record_id"]
        .as_str()
        .expect("record_id")
        .to_owned()
}

#[test]
fn it_should_refuse_late_first_division_or_plan_change_when_frozen_by_branch_or_mark() {
    let mark_project = Project::with_workflow(None);
    forge(
        &mark_project,
        agent_author(),
        vec![node_item(
            "work-items.parent",
            "work-item",
            work_item_data("Parent"),
        )],
    );
    let mark_base = get_record_id(&mark_project, "work-items.parent");
    let spec_dir = mark_project.dir().join(".omhl/specs/wi-parent__epic");
    fs::create_dir_all(&spec_dir).expect("spec dir created");
    fs::write(spec_dir.join(".frozen"), "frozen\n").expect(".frozen written");
    let late_division = division_payload(
        "work-items.parent",
        "feat/wi-parent__epic",
        &[child_entry("work-items.c1", "Child 1")],
        None,
        Some(&mark_base),
    );

    let (mark_code, mark_body) = append_json(&mark_project, &late_division);

    let branch_project = Project::with_workflow(None);
    let initial = division_payload(
        "work-items.parent",
        "feat/wi-parent__epic",
        &[child_entry("work-items.c1", "Child 1")],
        Some(approval()),
        None,
    );
    let (init_code, init_body) = append_json(&branch_project, &initial);
    assert_eq!(init_code, ExitCode::SUCCESS, "{init_body}");
    let branch_base = get_record_id(&branch_project, "work-items.parent");
    git_ok(branch_project.dir(), &["branch", "feat/wi-parent__epic"]);
    let plan_change = division_payload(
        "work-items.parent",
        "feat/wi-parent__epic",
        &[
            child_entry("work-items.c1", "Child 1"),
            child_entry("work-items.c2", "Child 2"),
        ],
        Some(json!({
            "by": "person:gabriel",
            "question": "Approve expanded plan?",
            "answer": "ok",
        })),
        Some(&branch_base),
    );

    let (branch_code, branch_body) = append_json(&branch_project, &plan_change);

    assert_ne!(mark_code, ExitCode::SUCCESS);
    assert_eq!(mark_body["error"]["code"], "division-frozen");
    assert_ne!(branch_code, ExitCode::SUCCESS);
    assert_eq!(branch_body["error"]["code"], "division-frozen");
}

#[test]
fn it_should_allow_adding_missing_approval_once_after_freeze_on_unchanged_plan() {
    let project = Project::with_workflow(None);
    let proposal = division_payload(
        "work-items.parent",
        "feat/wi-parent__epic",
        &[child_entry("work-items.c1", "Child 1")],
        None,
        None,
    );
    let (init_code, init_body) = append_json(&project, &proposal);
    assert_eq!(init_code, ExitCode::SUCCESS, "{init_body}");
    let base = get_record_id(&project, "work-items.parent");
    git_ok(project.dir(), &["branch", "feat/wi-parent__epic"]);
    let approve = division_payload(
        "work-items.parent",
        "feat/wi-parent__epic",
        &[child_entry("work-items.c1", "Child 1")],
        Some(approval()),
        Some(&base),
    );

    let (code, body) = append_json(&project, &approve);

    assert_eq!(code, ExitCode::SUCCESS, "{body}");
}

fn open_child_payload() -> Value {
    json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": "work-items.c1",
                "type": "work-item",
                "data": work_item_data("Child 1"),
            }
        }]
    })
}

#[test]
fn it_should_refuse_opening_a_child_when_parent_is_not_eligible_and_allow_when_eligible() {
    let cases = [
        ("unapproved division", false, true, true, "approved=false"),
        (
            "missing parent branch",
            true,
            false,
            true,
            "branch_exists=false",
        ),
        ("missing parent spec", true, true, false, "spec_valid=false"),
        ("closed parent", true, true, true, "open=false"),
    ];

    for (label, with_approval, with_branch, with_spec, unmet_flag) in cases {
        let project = Project::with_workflow(None);
        confirmed_premise(&project);
        let parent = division_payload(
            "work-items.parent",
            "feat/wi-parent__epic",
            &[child_entry("work-items.c1", "Child 1")],
            with_approval.then(approval),
            None,
        );
        let (p_code, p_body) = append_json(&project, &parent);
        assert_eq!(p_code, ExitCode::SUCCESS, "{label}: {p_body}");
        if with_branch {
            git_ok(project.dir(), &["branch", "feat/wi-parent__epic"]);
        }
        if with_spec {
            write_valid_spec(&project, "wi-parent__epic");
        }
        if unmet_flag == "open=false" {
            // O fechamento exige a árvore limpa, e a spec recém-gravada ainda não tem commit.
            git_ok(project.dir(), &["add", "."]);
            git_ok(project.dir(), &["commit", "-m", "add the parent spec"]);
            let (close_code, _, close_err) = run_cli_at(
                project.dir(),
                project.xdg(),
                false,
                &[
                    "close",
                    "work-items.parent",
                    "--abandon",
                    "--reason",
                    "superseded",
                    "--note",
                    "parent closed",
                ],
                "",
            );
            assert_eq!(close_code, ExitCode::SUCCESS, "case: {label}: {close_err}");
        }
        let open_child = open_child_payload();

        let (code, body) = append_json(&project, &open_child);

        assert_ne!(code, ExitCode::SUCCESS, "case: {label}");
        assert_eq!(
            body["error"]["code"], "parent-not-eligible",
            "case: {label}"
        );
        let message = body["error"]["message"]
            .as_str()
            .expect("the error message");
        assert!(
            message.contains(unmet_flag),
            "case: {label}: {unmet_flag} is not in {message:?}"
        );
    }

    let ok_project = Project::with_workflow(None);
    confirmed_premise(&ok_project);
    let parent = division_payload(
        "work-items.parent",
        "feat/wi-parent__epic",
        &[child_entry("work-items.c1", "Child 1")],
        Some(approval()),
        None,
    );
    let (p_code, _) = append_json(&ok_project, &parent);
    assert_eq!(p_code, ExitCode::SUCCESS);
    git_ok(ok_project.dir(), &["branch", "feat/wi-parent__epic"]);
    write_valid_spec(&ok_project, "wi-parent__epic");

    let (ok_code, ok_body) = append_json(&ok_project, &open_child_payload());

    assert_eq!(ok_code, ExitCode::SUCCESS, "{ok_body}");
}
