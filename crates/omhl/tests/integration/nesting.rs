use crate::support;

use std::fs;
use std::process::ExitCode;

use hexlog::{AppendItem, Snapshot, SnapshotKind};
use omhl::delivery_gate::{Abandonment, FailedDelivery, GateSnapshots, Integration};
use omhl::facade::{Closing, Omhl, WorkRequirements};
use omhl::probe::{ProbeOutcome, TreeSource};
use omhl::workflow::config::{NativeConfig, RequireAtom};
use omhl::workflow::division::{ChildState, Division, DivisionChild};
use serde_json::{Value, json};
use support::agent_author;
use support::delivery_gate::snapshots;
use support::forge::forge;
use support::hook::json_line;
use support::inproc::{run_cli_at, run_inproc};
use support::omhl::{
    OmhlHarness, acme, append_ok, append_ok_as, check_data, closed_with_gate, node_item,
    typed_work_item_data, work_item_data,
};
use support::project::Project;
use support::spec::write_valid_spec;
use support::{FakeProbe, author, loader_author, sid, snap};

fn tree(fill: char) -> Snapshot {
    Snapshot::new(SnapshotKind::GitTree, &fill.to_string().repeat(40)).expect("valid snapshot")
}

fn head_probe() -> FakeProbe {
    FakeProbe::clean(snap('a'))
        .with_tree(TreeSource::Head, Ok(ProbeOutcome::Reproducible(tree('c'))))
}

fn at_head() -> GateSnapshots {
    snapshots(&snap('a'), &tree('c'))
}

fn close_delivered(omhl: &mut Omhl<'_>, id: &str) {
    omhl.close_work_item(
        &acme(),
        &sid(id),
        &at_head(),
        &NativeConfig::default(),
        &WorkRequirements::none(),
        false,
        &Closing {
            author: &author(),
            note: None,
        },
    )
    .expect("work item closes as delivered");
}

fn approved_division(branch: &str, children: &[Value]) -> Value {
    json!({
        "branch": branch,
        "children": children,
        "confirmed_by": {
            "by": "person:gabriel",
            "question": "Approve this division?",
            "answer": "ok",
        }
    })
}

fn work_item_with_division(title: &str, branch: &str, children: &[Value]) -> Value {
    let mut data = work_item_data(title);
    data["division"] = approved_division(branch, children);
    data
}

fn child_spec(id: &str, title: &str, depends_on: &[&str]) -> Value {
    json!({
        "id": id,
        "title": title,
        "depends_on": depends_on,
    })
}

#[test]
fn it_should_resolve_division_children_waits_and_delivery_target() {
    let harness = OmhlHarness::new(head_probe());
    let mut omhl = harness.open();
    let parent_data = work_item_with_division(
        "Epic",
        "feat/wi-epic__core",
        &[
            child_spec("work-items.c1", "First", &[]),
            child_spec("work-items.c2", "Second", &["work-items.c1"]),
            child_spec(
                "work-items.c3",
                "Third",
                &["work-items.c1", "work-items.c2"],
            ),
        ],
    );
    append_ok(
        &mut omhl,
        vec![node_item("work-items.epic", "work-item", parent_data)],
    );
    append_ok(
        &mut omhl,
        vec![
            node_item("work-items.c1", "work-item", work_item_data("First")),
            node_item("work-items.c2", "work-item", work_item_data("Second")),
        ],
    );
    close_delivered(&mut omhl, "work-items.c1");

    let nesting = omhl.nesting(&acme()).expect("nesting is read");
    let head = omhl.chain_head(&acme()).expect("head is read");

    assert_eq!(nesting.head, head);
    assert_eq!(
        nesting.division("work-items.epic"),
        Some(&Division {
            branch: "feat/wi-epic__core".to_owned(),
            children: vec![
                DivisionChild {
                    id: "work-items.c1".to_owned(),
                    title: "First".to_owned(),
                    depends_on: vec![],
                },
                DivisionChild {
                    id: "work-items.c2".to_owned(),
                    title: "Second".to_owned(),
                    depends_on: vec!["work-items.c1".to_owned()],
                },
                DivisionChild {
                    id: "work-items.c3".to_owned(),
                    title: "Third".to_owned(),
                    depends_on: vec!["work-items.c1".to_owned(), "work-items.c2".to_owned()],
                },
            ],
            approved: true,
            amendment: None,
        })
    );
    assert_eq!(nesting.parent("work-items.c2"), Some("work-items.epic"));
    assert_eq!(nesting.waits_for("work-items.c2"), Vec::<&str>::new());
    assert_eq!(nesting.waits_for("work-items.c3"), vec!["work-items.c2"]);
    assert_eq!(
        nesting.delivery_target("work-items.c3"),
        Some("feat/wi-epic__core")
    );
    assert_eq!(nesting.delivery_target("work-items.epic"), None);
}

#[test]
fn it_should_classify_all_five_child_states_including_forced_gate() {
    let harness = OmhlHarness::new(head_probe());
    let mut omhl = harness.open();
    let parent_data = work_item_with_division(
        "Parent",
        "feat/wi-parent__states",
        &[
            child_spec("work-items.c-reserved", "Reserved", &[]),
            child_spec("work-items.c-open", "Open", &[]),
            child_spec("work-items.c-delivered", "Delivered", &[]),
            child_spec("work-items.c-forced", "Forced", &[]),
            child_spec("work-items.c-failed", "Failed", &[]),
            child_spec("work-items.c-abandoned", "Abandoned", &[]),
        ],
    );
    append_ok(
        &mut omhl,
        vec![node_item("work-items.parent", "work-item", parent_data)],
    );
    append_ok(
        &mut omhl,
        vec![
            node_item("work-items.c-open", "work-item", work_item_data("Open")),
            node_item(
                "work-items.c-delivered",
                "work-item",
                work_item_data("Delivered"),
            ),
            node_item("work-items.c-forced", "work-item", work_item_data("Forced")),
            node_item("work-items.c-failed", "work-item", work_item_data("Failed")),
            node_item(
                "work-items.c-abandoned",
                "work-item",
                work_item_data("Abandoned"),
            ),
        ],
    );
    close_delivered(&mut omhl, "work-items.c-delivered");
    omhl.close_with_failed_delivery(
        &acme(),
        &sid("work-items.c-failed"),
        &at_head(),
        &NativeConfig::default(),
        &WorkRequirements {
            atoms: vec![(RequireAtom::BusinessPremise, false)],
            ..WorkRequirements::none()
        },
        false,
        &FailedDelivery {
            author: &author(),
            note: "delivery failed",
            integration: &Integration {
                reference: "refs/heads/main".to_owned(),
                commit: "a".repeat(40),
            },
        },
    )
    .expect("failed delivery closes");
    omhl.abandon_work_item(
        &acme(),
        &sid("work-items.c-abandoned"),
        &author(),
        &snap('a'),
        &Abandonment {
            reason: "no longer needed",
            note: "dropped",
        },
    )
    .expect("work item abandons");
    append_ok_as(
        &mut omhl,
        loader_author(),
        vec![node_item(
            "checks.lint-block",
            "check",
            check_data("before-push", "Blocking check.", true),
        )],
    );
    omhl.close_work_item(
        &acme(),
        &sid("work-items.c-forced"),
        &at_head(),
        &NativeConfig::default(),
        &WorkRequirements::none(),
        false,
        &Closing {
            author: &author(),
            note: Some("owner override"),
        },
    )
    .expect("forced work item closes");

    let nesting = omhl.nesting(&acme()).expect("nesting is read");

    assert_eq!(nesting.state("work-items.c-reserved"), ChildState::Reserved);
    assert_eq!(nesting.state("work-items.c-open"), ChildState::Open);
    assert_eq!(
        nesting.state("work-items.c-delivered"),
        ChildState::Delivered
    );
    let forced = omhl
        .get(&acme(), &sid("work-items.c-forced"))
        .expect("the forced node is read")
        .expect("the forced node exists");
    assert_eq!(forced.data["gate"]["forced"], json!(true));
    assert_eq!(nesting.state("work-items.c-forced"), ChildState::Delivered);
    assert_eq!(
        nesting.state("work-items.c-failed"),
        ChildState::FailedDelivery
    );
    assert_eq!(
        nesting.state("work-items.c-abandoned"),
        ChildState::Abandoned
    );
    assert!(ChildState::Delivered.fulfills_dependency());
    assert!(ChildState::FailedDelivery.fulfills_dependency());
    assert!(!ChildState::Abandoned.fulfills_dependency());
}

#[test]
fn it_should_return_the_ancestor_chain_from_item_to_root() {
    let harness = OmhlHarness::new(head_probe());
    let mut omhl = harness.open();
    let root = work_item_with_division(
        "Root",
        "feat/wi-root__tree",
        &[child_spec("work-items.mid", "Mid", &[])],
    );
    let mid = work_item_with_division(
        "Mid",
        "feat/wi-mid__sub",
        &[child_spec("work-items.leaf", "Leaf", &[])],
    );
    append_ok(
        &mut omhl,
        vec![node_item("work-items.root", "work-item", root)],
    );
    append_ok(
        &mut omhl,
        vec![node_item("work-items.mid", "work-item", mid)],
    );
    append_ok(
        &mut omhl,
        vec![node_item(
            "work-items.leaf",
            "work-item",
            work_item_data("Leaf"),
        )],
    );

    let nesting = omhl.nesting(&acme()).expect("nesting is read");

    assert_eq!(
        nesting.ancestor_chain("work-items.leaf"),
        vec!["work-items.leaf", "work-items.mid", "work-items.root"]
    );
    assert_eq!(
        nesting.ancestor_chain("work-items.root"),
        vec!["work-items.root"]
    );
}

#[test]
fn it_should_return_only_open_descendants_across_levels() {
    let harness = OmhlHarness::new(head_probe());
    let mut omhl = harness.open();
    let root = work_item_with_division(
        "Root",
        "feat/wi-root__desc",
        &[
            child_spec("work-items.c1", "C1", &[]),
            child_spec("work-items.c2", "C2", &[]),
            child_spec("work-items.c3", "C3", &[]),
        ],
    );
    let c1 = work_item_with_division(
        "C1",
        "feat/wi-c1__sub",
        &[
            child_spec("work-items.g1", "G1", &[]),
            child_spec("work-items.g2", "G2", &[]),
        ],
    );
    let c2 = work_item_with_division(
        "C2",
        "feat/wi-c2__sub",
        &[child_spec("work-items.g3", "G3", &[])],
    );
    append_ok(
        &mut omhl,
        vec![node_item("work-items.root", "work-item", root)],
    );
    append_ok(
        &mut omhl,
        vec![
            node_item("work-items.c1", "work-item", c1),
            node_item("work-items.c2", "work-item", c2),
        ],
    );
    close_delivered(&mut omhl, "work-items.c2");
    append_ok(
        &mut omhl,
        vec![
            node_item("work-items.g1", "work-item", work_item_data("G1")),
            node_item("work-items.g2", "work-item", work_item_data("G2")),
            node_item("work-items.g3", "work-item", work_item_data("G3")),
        ],
    );
    close_delivered(&mut omhl, "work-items.g2");

    let nesting = omhl.nesting(&acme()).expect("nesting is read");

    assert_eq!(
        nesting.open_descendants("work-items.root"),
        vec!["work-items.c1", "work-items.g1", "work-items.g3"]
    );
}

#[test]
fn it_should_output_ancestor_chain_in_json_and_text_for_omhl_get() {
    let project = Project::with_workflow(None);
    let parent = work_item_with_division(
        "Parent",
        "feat/wi-parent__get",
        &[child_spec("work-items.child", "Child", &[])],
    );
    forge(
        &project,
        agent_author(),
        vec![
            node_item("work-items.parent", "work-item", parent),
            node_item("work-items.plain", "work-item", work_item_data("Plain")),
            node_item(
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
            ),
        ],
    );
    support::git::git_ok(project.dir(), &["branch", "feat/wi-parent__get"]);
    support::spec::write_valid_spec(&project, "wi-parent__get");
    let open_child = run_inproc(
        &project,
        &["append"],
        &json!({
            "items": [{
                "body": {
                    "kind": "node",
                    "id": "work-items.child",
                    "type": "work-item",
                    "data": work_item_data("Child"),
                }
            }]
        })
        .to_string(),
    );
    assert_eq!(open_child.stderr, "");

    let json_run = run_inproc(
        &project,
        &["--format", "json", "get", "work-items.child"],
        "",
    );
    let text_run = run_inproc(&project, &["get", "work-items.child"], "");
    let plain_run = run_inproc(
        &project,
        &["--format", "json", "get", "work-items.plain"],
        "",
    );

    assert_eq!(json_run.stderr, "");
    let payload: Value = serde_json::from_str(&json_run.stdout).expect("valid JSON");
    assert_eq!(
        payload["ancestor_chain"],
        json!(["work-items.child", "work-items.parent"])
    );
    assert_eq!(text_run.stderr, "");
    assert!(
        text_run.stdout.contains("ancestor_chain"),
        "{}",
        text_run.stdout
    );
    assert!(
        text_run.stdout.contains("work-items.child")
            && text_run.stdout.contains("work-items.parent"),
        "{}",
        text_run.stdout
    );
    let plain_payload: Value = serde_json::from_str(&plain_run.stdout).expect("valid JSON");
    assert!(plain_payload.get("ancestor_chain").is_none());
}

const PARENT: &str = "work-items.parent";
const PARENT_BRANCH: &str = "feat/wi-parent__amend";
const PARENT_DIV: &str = "divergences.parent-contract";
const SPEC_FOLDER: &str = "wi-parent__amend";
const FIRST: &str = "work-items.first";
const SECOND: &str = "work-items.second";

fn divergence_data(work_item: &str, resolution: &str) -> Value {
    json!({
        "work_item": work_item,
        "source_ref": "CMP-001",
        "kind": "partial",
        "text": "The parent contract changed.",
        "evidence": [{ "source": "docs", "summary": "The doc shows the new contract." }],
        "resolution": resolution,
    })
}

fn approval(amendment: &str) -> Value {
    let mut data = divergence_data(PARENT, "spec-stale");
    data["confirmed_by"] = json!({
        "by": "person:gabriel",
        "question": "Approve this amendment?",
        "answer": "ok",
    });
    data["amendment"] = json!(amendment);

    data
}

fn amended_division(amendment: Option<&str>, children: &[Value]) -> Value {
    let mut division = json!({
        "branch": PARENT_BRANCH,
        "children": children,
    });
    if let Some(amendment) = amendment {
        division["amendment"] = json!(amendment);
    }

    division
}

fn work_item_data_with_division(division: Value) -> Value {
    let mut data = work_item_data("Parent");
    data["division"] = division;

    data
}

fn json_node(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

fn current_record(project: &Project, id: &str) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", id],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    json_line(&stdout)["node"]["record_id"].clone()
}

fn json_revision(id: &str, type_name: &str, data: &Value, project: &Project) -> Value {
    let mut item = json_node(id, type_name, data);
    item["base"] = current_record(project, id);

    item
}

fn cli_append(project: &Project, json_output: bool, items: &[Value]) -> (ExitCode, String, String) {
    let batch = json!({ "items": items }).to_string();
    let mut args = vec!["append"];
    if json_output {
        args.extend(["--format", "json"]);
    }

    run_cli_at(project.dir(), project.xdg(), false, &args, &batch)
}

fn cli_append_ok(project: &Project, items: &[Value]) {
    let (code, _, stderr) = cli_append(project, false, items);

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
}

/// The refusal in the default text output (stderr) and in `--format json`.
fn cli_refusal(project: &Project, items: &[Value]) -> (String, Value) {
    let (text_code, text_stdout, text_stderr) = cli_append(project, false, items);
    let (json_code, json_stdout, json_stderr) = cli_append(project, true, items);

    assert_eq!(text_code, ExitCode::FAILURE, "{text_stderr}");
    assert_eq!(json_code, ExitCode::FAILURE, "{json_stderr}");
    assert_eq!(text_stdout, "");
    assert_eq!(json_stdout, "");

    (text_stderr, json_line(&json_stderr)["error"].clone())
}

fn write_amendment(project: &Project, name: &str, divergence: &str) {
    write_amendment_in(project, SPEC_FOLDER, name, divergence);
}

fn write_amendment_in(project: &Project, folder: &str, name: &str, divergence: &str) {
    let dir = project.dir().join(".omhl/specs").join(folder);
    fs::create_dir_all(&dir).expect("spec folder exists");
    let number = name
        .trim_end_matches(".md")
        .rsplit('-')
        .next()
        .expect("the amendment name ends in its number");
    fs::write(
        dir.join(name),
        format!(
            "## Divergence\n\n{divergence}\n\n## Corrections\n\n- EMD-0{number} CMP-001: the parent \
             contract carries the new field.\n\n## Reason\n\nThe spec omitted the field.\n"
        ),
    )
    .expect("the amendment is written");
}

/// The parent with its approved division and its open divergence, the confirmed premise its spec
/// cites, the spec with `amendment-01.md`, the parent branch, and a work item for each recorded
/// child.
fn parent_with_spec(children: &[Value], recorded: Vec<AppendItem>) -> Project {
    let project = Project::with_workflow(None);
    let mut items = vec![
        node_item(
            PARENT,
            "work-item",
            work_item_with_division("Parent", PARENT_BRANCH, children),
        ),
        node_item(PARENT_DIV, "divergence", divergence_data(PARENT, "open")),
        node_item(
            "premises.login-rule",
            "premise",
            json!({
                "text": "Users have accounts",
                "kind": "business",
                "work_item": PARENT,
                "status": "confirmed",
                "confirmed_by": {
                    "by": "person:gabriel",
                    "question": "Confirmed?",
                    "answer": "yes",
                }
            }),
        ),
    ];
    items.extend(recorded);
    forge(&project, agent_author(), items);
    write_valid_spec(&project, SPEC_FOLDER);
    write_amendment(&project, "amendment-01.md", PARENT_DIV);
    support::git::git_ok(project.dir(), &["add", "-A"]);
    support::git::git_ok(project.dir(), &["commit", "-m", "add spec"]);
    support::git::git_ok(project.dir(), &["branch", PARENT_BRANCH]);

    project
}

/// `parent_with_spec` with a recorded child, which freezes the division: a plan change without
/// `amendment` is refused as `division-frozen`.
fn frozen_parent(children: &[Value], recorded: Vec<AppendItem>) -> Project {
    let project = parent_with_spec(children, recorded);
    let mut changed_plan = children.to_vec();
    changed_plan.push(child_spec("work-items.unplanned", "Unplanned", &[]));
    let (code, _, stderr) = cli_append(
        &project,
        false,
        &[json_revision(
            PARENT,
            "work-item",
            &work_item_data_with_division(amended_division(None, &changed_plan)),
            &project,
        )],
    );

    assert_eq!(
        code,
        ExitCode::FAILURE,
        "the parent is frozen only with a recorded child: {stderr}"
    );
    assert!(stderr.contains("division-frozen"), "{stderr}");

    project
}

fn recorded(id: &str) -> AppendItem {
    node_item(id, "work-item", typed_work_item_data("Child"))
}

fn gate_json(project: &Project, id: &str) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "gate-delivery", id],
        "",
    );

    assert_ne!(code, ExitCode::from(2), "usage error: {stderr}");
    assert!(!stdout.is_empty(), "{stderr}");
    json_line(&stdout)
}

fn notice_questions(report: &Value) -> Vec<&Value> {
    report["questions"]
        .as_array()
        .expect("questions is an array")
        .iter()
        .filter(|question| {
            question["label"]
                .as_str()
                .is_some_and(|label| label.starts_with("amendment-notice:"))
        })
        .collect()
}

#[test]
fn it_should_accept_an_amended_frozen_division_approved_in_the_same_append_and_then_open_the_new_child()
 {
    let project = frozen_parent(&[child_spec(FIRST, "First", &[])], vec![recorded(FIRST)]);
    let plan = [
        child_spec(FIRST, "First", &[SECOND]),
        child_spec(SECOND, "Second", &[]),
    ];

    cli_append_ok(
        &project,
        &[
            json_revision(
                PARENT_DIV,
                "divergence",
                &approval("amendment-01"),
                &project,
            ),
            json_revision(
                PARENT,
                "work-item",
                &work_item_data_with_division(amended_division(Some("amendment-01"), &plan)),
                &project,
            ),
        ],
    );
    cli_append_ok(
        &project,
        &[json_node(SECOND, "work-item", &work_item_data("Second"))],
    );

    let parent = json_line(
        &run_cli_at(
            project.dir(),
            project.xdg(),
            false,
            &["--format", "json", "get", PARENT],
            "",
        )
        .1,
    );
    assert_eq!(
        parent["node"]["data"]["division"]["amendment"],
        json!("amendment-01")
    );
    assert_eq!(
        parent["node"]["data"]["division"]["children"][0]["depends_on"],
        json!([SECOND])
    );
    assert_eq!(
        json_line(
            &run_cli_at(
                project.dir(),
                project.xdg(),
                false,
                &["--format", "json", "get", SECOND],
                "",
            )
            .1
        )["node"]["id"],
        json!(SECOND)
    );
}

fn amendment_items(project: &Project, amendment: &str, division: &Value) -> Vec<Value> {
    vec![
        json_revision(PARENT_DIV, "divergence", &approval(amendment), project),
        json_revision(
            PARENT,
            "work-item",
            &work_item_data_with_division(division.clone()),
            project,
        ),
    ]
}

fn assert_refusal(text: &str, error: &Value, code: &str, pointer: &str, needles: &[&str]) {
    assert_eq!(error["code"], json!(code), "text: {text}\njson: {error}");
    assert_eq!(error["details"][0]["path"], json!(pointer), "{error}");
    assert_eq!(error["details"][0]["code"], json!(code), "{error}");
    assert!(text.contains(code), "{text}");

    for needle in needles {
        assert!(
            text.contains(needle),
            "the text output lacks {needle:?}: {text}"
        );
        assert!(
            error["details"][0]["next_step"]
                .as_str()
                .is_some_and(|step| step.contains(needle))
                || error["message"]
                    .as_str()
                    .is_some_and(|m| m.contains(needle)),
            "the json output lacks {needle:?}: {error}"
        );
    }
}

#[test]
fn it_should_require_the_approved_amendment_for_every_change_of_a_frozen_division() {
    let project = frozen_parent(&[child_spec(FIRST, "First", &[])], vec![recorded(FIRST)]);
    let with_second = [
        child_spec(FIRST, "First", &[]),
        child_spec(SECOND, "Second", &[FIRST]),
    ];
    let amended = amended_division(Some("amendment-01"), &with_second);

    let (text, error) = cli_refusal(
        &project,
        &[json_revision(
            PARENT,
            "work-item",
            &work_item_data_with_division(amended.clone()),
            &project,
        )],
    );
    assert_refusal(
        &text,
        &error,
        "division-amendment-not-approved",
        "/items/0/body/data/division/amendment",
        &["spec-stale", "omhl append"],
    );
    cli_append_ok(
        &project,
        &amendment_items(&project, "amendment-01", &amended),
    );

    let (text, error) = cli_refusal(
        &project,
        &[json_revision(
            PARENT,
            "work-item",
            &work_item_data_with_division(amended_division(None, &with_second)),
            &project,
        )],
    );
    assert_refusal(
        &text,
        &error,
        "division-approval-immutable",
        "/items/0/body/data/division/amendment",
        &[],
    );
    let (text, error) = cli_refusal(
        &project,
        &[json_revision(
            PARENT,
            "work-item",
            &work_item_data_with_division(amended_division(Some("amendment-02"), &with_second)),
            &project,
        )],
    );
    assert_refusal(
        &text,
        &error,
        "division-approval-immutable",
        "/items/0/body/data/division/amendment",
        &[],
    );
    let with_third = [
        child_spec(FIRST, "First", &[]),
        child_spec(SECOND, "Second", &[FIRST]),
        child_spec("work-items.third", "Third", &[SECOND]),
    ];
    let (text, error) = cli_refusal(
        &project,
        &[json_revision(
            PARENT,
            "work-item",
            &work_item_data_with_division(amended_division(Some("amendment-01"), &with_third)),
            &project,
        )],
    );
    assert_refusal(
        &text,
        &error,
        "division-amendment-not-approved",
        "/items/0/body/data/division/amendment",
        &["omhl append"],
    );

    cli_append_ok(
        &project,
        &[json_revision(
            PARENT_DIV,
            "divergence",
            &divergence_data(PARENT, "open"),
            &project,
        )],
    );
    let divergence = json_line(
        &run_cli_at(
            project.dir(),
            project.xdg(),
            false,
            &["--format", "json", "get", PARENT_DIV],
            "",
        )
        .1,
    );
    assert_eq!(divergence["node"]["data"]["resolution"], json!("open"));
    write_amendment(&project, "amendment-02.md", PARENT_DIV);
    cli_append_ok(
        &project,
        &amendment_items(
            &project,
            "amendment-02",
            &amended_division(Some("amendment-02"), &with_third),
        ),
    );
    let parent = json_line(
        &run_cli_at(
            project.dir(),
            project.xdg(),
            false,
            &["--format", "json", "get", PARENT],
            "",
        )
        .1,
    );
    assert_eq!(
        parent["node"]["data"]["division"]["amendment"],
        json!("amendment-02")
    );
}

const OPEN: &str = "work-items.open";
const DELIVERED: &str = "work-items.delivered";
const FAILED: &str = "work-items.failed";
const RESERVED: &str = "work-items.reserved";
const CHILDREN_POINTER: &str = "/items/1/body/data/division/children";

#[test]
fn it_should_refuse_removing_a_child_that_is_not_abandoned_from_an_amended_division() {
    let children = [
        child_spec(OPEN, "Open", &[]),
        child_spec(DELIVERED, "Delivered", &[]),
        child_spec(FAILED, "Failed", &[]),
        child_spec(RESERVED, "Reserved", &[FAILED]),
    ];
    let mut failed = closed_with_gate(work_item_data("Failed"));
    failed["gate"]["passed"] = json!(false);
    failed["delivery_failure"] = json!({
        "note": "the suite is flaky",
        "failed": [{ "label": "checks.ci-green-before-merge", "class": "refuse" }],
        "integration": { "ref": "develop", "commit": "b".repeat(40) },
    });
    let project = frozen_parent(
        &children,
        vec![
            recorded(OPEN),
            node_item(
                DELIVERED,
                "work-item",
                closed_with_gate(work_item_data("Delivered")),
            ),
            node_item(FAILED, "work-item", failed),
        ],
    );

    let data_of = |id: &str| {
        let (_, stdout, stderr) = run_cli_at(
            project.dir(),
            project.xdg(),
            false,
            &["--format", "json", "get", id],
            "",
        );
        assert!(!stdout.is_empty(), "{stderr}");
        json_line(&stdout)["node"]["data"].clone()
    };
    assert_eq!(data_of(OPEN)["status"], json!("open"));
    assert_eq!(data_of(DELIVERED)["status"], json!("closed"));
    assert!(data_of(DELIVERED).get("delivery_failure").is_none());
    assert!(data_of(FAILED).get("delivery_failure").is_some());
    assert_eq!(
        data_of(RESERVED),
        Value::Null,
        "a reserved child has no record"
    );

    for removed in [OPEN, DELIVERED, FAILED] {
        let kept: Vec<Value> = children
            .iter()
            .filter(|child| child["id"] != json!(removed))
            .cloned()
            .collect();
        let (text, error) = cli_refusal(
            &project,
            &amendment_items(
                &project,
                "amendment-01",
                &amended_division(Some("amendment-01"), &kept),
            ),
        );

        assert_refusal(
            &text,
            &error,
            "division-child-not-abandoned",
            CHILDREN_POINTER,
            &[removed, "omhl close --abandon"],
        );
    }

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "close",
            OPEN,
            "--abandon",
            "--reason",
            "no longer in the plan",
            "--note",
            "dropped by the amendment",
        ],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let kept: Vec<Value> = children
        .iter()
        .filter(|child| child["id"] != json!(OPEN) && child["id"] != json!(RESERVED))
        .cloned()
        .collect();

    cli_append_ok(
        &project,
        &amendment_items(
            &project,
            "amendment-01",
            &amended_division(Some("amendment-01"), &kept),
        ),
    );
}

#[test]
fn it_should_refuse_an_amendment_whose_children_form_a_dependency_cycle() {
    let project = frozen_parent(&[child_spec(FIRST, "First", &[])], vec![recorded(FIRST)]);
    let cycle = [
        child_spec(FIRST, "First", &[SECOND]),
        child_spec(SECOND, "Second", &[FIRST]),
    ];

    let (text, error) = cli_refusal(
        &project,
        &amendment_items(
            &project,
            "amendment-01",
            &amended_division(Some("amendment-01"), &cycle),
        ),
    );

    assert_refusal(
        &text,
        &error,
        "division-invalid",
        "/items/1/body/data/division/children",
        &[],
    );
}

fn answer_data(resolution: &str) -> Value {
    json!({
        "work_item": FIRST,
        "source_ref": PARENT_DIV,
        "kind": "missing",
        "text": "The child contract lacks the parent change.",
        "evidence": [{
            "source": ".omhl/specs/wi-parent__amend/amendment-01.md",
            "summary": "EMD-001 adds the field",
        }],
        "resolution": resolution,
    })
}

fn notice_label() -> String {
    format!("amendment-notice:{PARENT_DIV}")
}

fn notice_of(report: &Value) -> Value {
    let questions = notice_questions(report);

    assert_eq!(questions.len(), 1, "{report}");
    questions[0].clone()
}

fn gate_text(project: &Project, id: &str) -> String {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["gate-delivery", id],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stdout}{stderr}");
    assert_eq!(stderr, "", "the text output goes to stdout");

    stdout
}

#[test]
fn it_should_block_a_child_opened_before_the_amendment_until_its_notice_is_answered() {
    let project = frozen_parent(&[child_spec(FIRST, "First", &[])], vec![recorded(FIRST)]);
    let child = json_line(
        &run_cli_at(
            project.dir(),
            project.xdg(),
            false,
            &["--format", "json", "get", FIRST],
            "",
        )
        .1,
    );
    assert_eq!(child["node"]["data"]["status"], json!("open"));
    let plan = [
        child_spec(FIRST, "First", &[]),
        child_spec(SECOND, "Second", &[FIRST]),
    ];
    cli_append_ok(
        &project,
        &amendment_items(
            &project,
            "amendment-01",
            &amended_division(Some("amendment-01"), &plan),
        ),
    );

    let unanswered = notice_of(&gate_json(&project, FIRST));
    assert_eq!(unanswered["label"], json!(notice_label()));
    assert_eq!(unanswered["passed"], json!(false));
    let text = gate_text(&project, FIRST);
    assert!(text.contains("not passed"), "{text}");
    assert!(text.contains(&format!("✘ {}", notice_label())), "{text}");
    assert!(text.contains("source_ref"), "{text}");
    cli_append_ok(
        &project,
        &[json_node(
            "divergences.first-answer",
            "divergence",
            &answer_data("open"),
        )],
    );
    let open = notice_of(&gate_json(&project, FIRST));
    assert_eq!(open["label"], json!(notice_label()));
    assert_eq!(open["passed"], json!(false));
    cli_append_ok(
        &project,
        &[json_revision(
            "divergences.first-answer",
            "divergence",
            &answer_data("no-amendment-needed"),
            &project,
        )],
    );
    let answered = notice_of(&gate_json(&project, FIRST));
    assert_eq!(answered["label"], json!(notice_label()));
    assert_eq!(answered["passed"], json!(true));

    cli_append_ok(
        &project,
        &[json_node(
            "divergences.second-answer",
            "divergence",
            &answer_data("open"),
        )],
    );
    let mixed = notice_of(&gate_json(&project, FIRST));
    assert_eq!(
        mixed["passed"],
        json!(false),
        "every answer must be resolved"
    );

    write_valid_spec(&project, "wi-first__child");
    write_amendment_in(
        &project,
        "wi-first__child",
        "amendment-01.md",
        "divergences.second-answer",
    );
    support::git::git_ok(project.dir(), &["add", "-A"]);
    support::git::git_ok(project.dir(), &["commit", "-m", "add the child spec"]);
    let mut stale = answer_data("spec-stale");
    stale["confirmed_by"] = approval("amendment-01")["confirmed_by"].clone();
    stale["amendment"] = json!("amendment-01");
    cli_append_ok(
        &project,
        &[json_revision(
            "divergences.second-answer",
            "divergence",
            &stale,
            &project,
        )],
    );
    let resolved = notice_of(&gate_json(&project, FIRST));
    assert_eq!(resolved["passed"], json!(true));
}

#[test]
fn it_should_raise_no_amendment_notice_for_a_child_opened_after_the_amendment() {
    let project = frozen_parent(&[child_spec(FIRST, "First", &[])], vec![recorded(FIRST)]);
    let late = "work-items.late";
    let plan = [
        child_spec(FIRST, "First", &[]),
        child_spec(late, "Late", &[]),
    ];
    cli_append_ok(
        &project,
        &amendment_items(
            &project,
            "amendment-01",
            &amended_division(Some("amendment-01"), &plan),
        ),
    );
    cli_append_ok(
        &project,
        &[json_node(late, "work-item", &typed_work_item_data("Late"))],
    );

    let report = gate_json(&project, late);

    assert!(notice_questions(&report).is_empty(), "{report}");
    assert!(!gate_text(&project, late).contains("amendment-notice:"));
}
