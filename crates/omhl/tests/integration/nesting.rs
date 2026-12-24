use crate::support;
use omhl::git_snapshot::SnapshotKind;

use std::fs;
use std::process::ExitCode;

use hexcore::{AppendItem, Snapshot};
use omhl::delivery_gate::{Abandonment, FailedDelivery, GateSnapshots, Integration};
use omhl::facade::{Closing, Delivery, Omhl, WorkRequirements};
use omhl::probe::{ProbeOutcome, TreeSource};
use omhl::workflow::config::{NativeConfig, RequireAtom};
use omhl::workflow::division::{ChildState, Division, DivisionChild};
use serde_json::{Value, json};
use support::agent_author;
use support::appfx::AppFixture;
use support::delivery_gate::snapshots;
use support::forge::{forge, with_forged_hexcore};
use support::git::{git_in, git_ok};
use support::hook::json_line;
use support::inproc::{run_cli_at, run_inproc};
use support::nesting as sprint;
use support::omhl::{
    OmhlHarness, acme, append_ok, append_ok_as, check_data, closed_with_gate, node_item,
    typed_work_item_data, work_item_data,
};
use support::project::Project;
use support::spec::write_valid_spec;
use support::{FakeProbe, author, loader_author, sid, snap, wi_head_facts};

fn tree(fill: char) -> Snapshot {
    SnapshotKind::GitTree
        .snapshot(&fill.to_string().repeat(40))
        .expect("valid snapshot")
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
        &Delivery {
            work_item: &sid(id),
            snapshots: &at_head(),
            enabled: &NativeConfig::default(),
            requirements: &WorkRequirements::none(),
            review_required: false,
        },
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
        &Delivery {
            work_item: &sid("work-items.c-failed"),
            snapshots: &at_head(),
            enabled: &NativeConfig::default(),
            requirements: &WorkRequirements {
                atoms: vec![(RequireAtom::BusinessPremise, false)],
                ..WorkRequirements::none()
            },
            review_required: false,
        },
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
    let abandoned = omhl
        .get(&acme(), &sid("work-items.c-abandoned"))
        .expect("the node is read")
        .expect("the node exists");
    let head_seq = omhl.chain_head(&acme()).expect("head is read").seq;
    omhl.abandon_work_item(
        &acme(),
        abandoned,
        Vec::new(),
        head_seq,
        &author(),
        &snap('a'),
        &Abandonment {
            reason: "no longer needed",
            note: "dropped",
            branch: None,
            confirmed_by: None,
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
        &Delivery {
            work_item: &sid("work-items.c-forced"),
            snapshots: &at_head(),
            enabled: &NativeConfig::default(),
            requirements: &WorkRequirements::none(),
            review_required: false,
        },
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
    git_ok(project.dir(), &["branch", "feat/wi-parent__get"]);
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

/// A child in the self-contained flow: its planning records have the author `omhl:solo`.
fn recorded_solo(id: &str) -> AppendItem {
    let mut data = typed_work_item_data("Child");
    data["flow"] = json!("solo");

    node_item(id, "work-item", data)
}

fn author_of(project: &Project, id: &str) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", id],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    json_line(&stdout)["node"]["author"]["agent"].clone()
}

/// The main session under Claude Code appends the batch.
fn cli_append_as_session_ok(project: &Project, items: &[Value]) {
    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        true,
        &["append"],
        &json!({ "items": items }).to_string(),
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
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
    let project = frozen_parent(
        &[child_spec(FIRST, "First", &[])],
        vec![recorded_solo(FIRST)],
    );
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
    assert_eq!(child["node"]["data"]["flow"], json!("solo"));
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
    cli_append_as_session_ok(
        &project,
        &[json_node(
            "divergences.first-answer",
            "divergence",
            &answer_data("open"),
        )],
    );
    assert_eq!(
        author_of(&project, "divergences.first-answer"),
        json!("omhl:solo")
    );
    let open = notice_of(&gate_json(&project, FIRST));
    assert_eq!(open["label"], json!(notice_label()));
    assert_eq!(open["passed"], json!(false));
    cli_append_as_session_ok(
        &project,
        &[json_revision(
            "divergences.first-answer",
            "divergence",
            &answer_data("no-amendment-needed"),
            &project,
        )],
    );
    assert_eq!(
        author_of(&project, "divergences.first-answer"),
        json!("omhl:solo")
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

const SPRINT: &str = "work-items.sprint";
const SPRINT_BRANCH: &str = "feat/wi-sprint__core";
const CHILD_BRANCH: &str = "feat/wi-c1__sub";

fn item(id: &str, data: Value) -> hexcore::AppendItem {
    node_item(id, "work-item", data)
}

/// Sprint with two levels: c1 (divided, with open child g1), c2 delivered, c3 reserved and c4 open.
/// Returns the commit of the sprint branch, which is behind HEAD.
fn two_level_sprint(project: &Project) -> String {
    let sprint = work_item_with_division(
        "Sprint",
        SPRINT_BRANCH,
        &[
            child_spec("work-items.c1", "C1", &[]),
            child_spec("work-items.c2", "C2", &[]),
            child_spec("work-items.c3", "C3", &[]),
            child_spec("work-items.c4", "C4", &[]),
        ],
    );
    let c1 = work_item_with_division(
        "C1",
        CHILD_BRANCH,
        &[child_spec("work-items.g1", "G1", &[])],
    );
    forge(
        project,
        agent_author(),
        vec![
            item(SPRINT, sprint),
            item("work-items.c1", c1),
            item("work-items.c2", closed_with_gate(work_item_data("C2"))),
            item("work-items.g1", work_item_data("G1")),
            item("work-items.c4", work_item_data("C4")),
        ],
    );
    git_ok(project.dir(), &["branch", SPRINT_BRANCH]);
    let branch_commit = head_of(project);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "move on"],
    );
    assert_ne!(head_of(project), branch_commit);
    let child_branch = git_in(
        project.dir(),
        &["rev-parse", "--verify", "-q", CHILD_BRANCH],
    );
    assert!(!child_branch.status.success(), "the child branch is absent");

    branch_commit
}

fn head_of(project: &Project) -> String {
    git_ok(project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned()
}

fn json_of(project: &Project, args: &[&str]) -> Value {
    let run = run_inproc(project, args, "");
    assert_eq!(run.stderr, "", "{args:?}");
    serde_json::from_str(&run.stdout).expect("valid JSON")
}

fn data_of(project: &Project, id: &str) -> Value {
    json_of(project, &["--format", "json", "get", id])["node"]["data"].clone()
}

fn chain_of(project: &Project) -> Value {
    json_of(project, &["--format", "json", "verify"])
}

#[test]
fn it_should_abandon_the_parent_and_its_open_descendants_in_one_batch() {
    let project = Project::with_workflow(None);
    let branch_commit = two_level_sprint(&project);
    let head = head_of(&project);
    let delivered_before = data_of(&project, "work-items.c2");
    let head_seq_before = chain_of(&project)["total_records"]
        .as_u64()
        .expect("the chain counts its records");

    let closed = json_of(
        &project,
        &[
            "--format",
            "json",
            "close",
            SPRINT,
            "--abandon",
            "--reason",
            "dropped",
            "--note",
            "owner asked",
            "--descendant",
            "work-items.c4",
            "--descendant",
            "work-items.g1",
            "--descendant",
            "work-items.c1",
            "--by",
            "person:gabriel",
            "--question",
            "Abandon all?",
            "--answer",
            "yes",
        ],
    );

    let ids = [SPRINT, "work-items.c1", "work-items.c4", "work-items.g1"];
    let expected_records: Vec<Value> = ids
        .iter()
        .zip(head_seq_before + 1..)
        .map(|(id, seq)| {
            let node = json_of(&project, &["--format", "json", "get", id]);
            json!({ "id": node["node"]["record_id"], "seq": seq })
        })
        .collect();
    assert_eq!(closed["outcome"]["records"], json!(expected_records));
    let shared = json!({ "reason": "dropped", "note": "owner asked" });
    let expected_abandonments = [
        json!({
            "descendants": ["work-items.c1", "work-items.c4", "work-items.g1"],
            "confirmed_by": { "by": "person:gabriel", "question": "Abandon all?", "answer": "yes" },
            "branch": { "name": SPRINT_BRANCH, "commit": branch_commit },
        }),
        json!({ "parent": SPRINT, "branch": { "name": CHILD_BRANCH } }),
        json!({ "parent": SPRINT }),
        json!({ "parent": SPRINT }),
    ];
    for (id, mut expected) in ids.into_iter().zip(expected_abandonments) {
        expected["reason"] = shared["reason"].clone();
        expected["note"] = shared["note"].clone();
        let data = data_of(&project, id);
        assert_eq!(data["status"], json!("closed"), "{id}");
        assert_eq!(data["abandonment"], expected, "{id}");
        assert_eq!(
            data["gate"]["chain_head_seq"],
            json!(head_seq_before),
            "{id}"
        );
        assert_eq!(
            data["gate"]["snapshot"],
            json!({ "kind": "git-commit", "id": head }),
            "{id}"
        );
    }
    assert_eq!(data_of(&project, "work-items.c2"), delivered_before);
    let reserved = json_of(&project, &["--format", "json", "get", "work-items.c3"]);
    assert_eq!(reserved, json!({ "node": null }));
}

#[test]
fn it_should_refuse_a_descendant_list_that_is_not_the_open_one_and_write_nothing() {
    let project = Project::with_workflow(None);
    two_level_sprint(&project);
    let open = ["work-items.c1", "work-items.c4", "work-items.g1"];
    let lists: [&[&str]; 3] = [
        &[],
        &["work-items.c1", "work-items.g1"],
        &[
            "work-items.c1",
            "work-items.g1",
            "work-items.c4",
            "work-items.c2",
        ],
    ];
    let head_before = chain_of(&project);

    for list in lists {
        let mut args = vec![
            "close",
            SPRINT,
            "--abandon",
            "--reason",
            "dropped",
            "--note",
            "owner asked",
        ];
        for id in list {
            args.extend(["--descendant", id]);
        }
        if !list.is_empty() {
            args.extend([
                "--by",
                "person:gabriel",
                "--question",
                "Abandon all?",
                "--answer",
                "yes",
            ]);
        }
        let text = run_inproc(&project, &args, "");
        let json_run = run_inproc(&project, &[&["--format", "json"], &args[..]].concat(), "");

        let error: Value = serde_json::from_str(&json_run.stderr).expect("valid JSON");
        assert_eq!(
            error["error"]["code"],
            json!("abandon-list-mismatch"),
            "{list:?}"
        );
        assert_eq!(
            error["error"]["details"][0]["context"]["open_descendants"],
            json!(open),
            "{list:?}"
        );
        assert!(
            text.stderr.contains("abandon-list-mismatch"),
            "{}",
            text.stderr
        );
        for id in open {
            assert!(text.stderr.contains(id), "{list:?} {}", text.stderr);
        }
    }
    assert_eq!(chain_of(&project), head_before);
}

#[test]
fn it_should_refuse_more_than_49_open_descendants_and_write_nothing() {
    let project = Project::with_workflow(None);
    let open: Vec<String> = (0..50)
        .map(|index| format!("work-items.c{index:02}"))
        .collect();
    let children: Vec<Value> = open.iter().map(|id| child_spec(id, "Child", &[])).collect();
    let mut items = vec![item(
        SPRINT,
        work_item_with_division("Sprint", SPRINT_BRANCH, &children),
    )];
    items.extend(open.iter().map(|id| item(id, work_item_data("Child"))));
    let rest = items.split_off(25);
    with_forged_hexcore(&project, |hexcore| {
        for batch in [items, rest] {
            hexcore
                .append(&hexcore::AppendRequest {
                    tenant: acme(),
                    author: agent_author(),
                    key: None,
                    items: batch,
                })
                .expect("the forged append is accepted");
        }
    });
    let head_before = chain_of(&project);
    let args = [
        "close",
        SPRINT,
        "--abandon",
        "--reason",
        "dropped",
        "--note",
        "owner asked",
    ];

    let text = run_inproc(&project, &args, "");
    let json_run = run_inproc(&project, &[&["--format", "json"], &args[..]].concat(), "");

    let error: Value = serde_json::from_str(&json_run.stderr).expect("valid JSON");
    assert_eq!(error["error"]["code"], json!("abandon-list-too-long"));
    assert_eq!(
        error["error"]["details"][0]["context"]["open_descendants"],
        json!(open)
    );
    assert!(
        text.stderr.contains("abandon-list-too-long"),
        "{}",
        text.stderr
    );
    for id in &open {
        assert!(text.stderr.contains(id.as_str()), "{id} {}", text.stderr);
    }
    assert_eq!(chain_of(&project), head_before);
}

#[test]
fn it_should_refuse_the_abandon_with_probe_failed_when_git_cannot_read_a_division_branch() {
    let broken = Project::with_broken_gitfile("version = 1\n");
    let git = git_in(
        broken.dir(),
        &["rev-parse", "--verify", "-q", SPRINT_BRANCH],
    );
    assert_eq!(git.status.code(), Some(128), "git fails on this folder");
    let probe = FakeProbe::clean(snap('a')).with_head_facts(wi_head_facts());
    let fixture = AppFixture::new()
        .with_probe(probe)
        .with_project_root(broken.dir());
    let sprint = work_item_with_division(
        "Sprint",
        SPRINT_BRANCH,
        &[child_spec("work-items.c1", "C1", &[])],
    );
    fixture.forge(agent_author(), vec![item(SPRINT, sprint)]);
    let head_before = fixture.verify();

    let refused = fixture
        .abandon(SPRINT, "dropped", "owner asked")
        .expect_err("the abandon is refused");

    assert_eq!(refused["error"]["code"], json!("probe-failed"), "{refused}");
    assert_eq!(fixture.verify(), head_before);
}

// Bloqueios de entrega de um filho e de um pai

const AGGREGATE: &str = "checks.aggregate-verification";
const AGGREGATE_STEP: &str = "have oh-my-hexflow:verifier (which wrote nothing in the sprint) verify the aggregate set on the parent branch against the parent contract and approved amendments, record where each recorded failure ended, and attest the passing result on the evaluated commit";
const PENDING_CHILD_STEP: &str =
    "deliver this child or remove it from the division by an amendment";

fn run(project: &Project, args: &[&str]) -> (ExitCode, String, String) {
    run_cli_at(project.dir(), project.xdg(), false, args, "")
}

fn question_of(report: &Value, label: &str) -> Value {
    report["questions"]
        .as_array()
        .expect("questions is an array")
        .iter()
        .find(|question| question["label"] == label)
        .unwrap_or_else(|| panic!("no question {label} in {report}"))
        .clone()
}

fn labels_of(report: &Value) -> Vec<&str> {
    report["questions"]
        .as_array()
        .expect("questions is an array")
        .iter()
        .filter_map(|question| question["label"].as_str())
        .collect()
}

/// Asserts one nesting question in JSON and, when it fails, in the default text output.
fn assert_requirement(report: &Value, text: &str, label: &str, next_step: Option<&str>) {
    let question = question_of(report, label);
    assert_eq!(question["kind"], json!("requirement"), "{question}");
    assert_eq!(question["passed"], json!(next_step.is_none()), "{question}");
    assert_eq!(question["next_step"].as_str(), next_step, "{question}");
    match next_step {
        Some(step) => {
            assert_eq!(question["class"], json!("refuse"), "{question}");
            assert!(text.contains(&format!("✘ {label} · refuse")), "{text}");
            assert!(text.contains(step), "{text}");
        }
        None => assert!(text.contains(&format!("✔ {label}")), "{text}"),
    }
}

fn assert_close_refused(project: &Project, id: &str, failing: &[&str]) {
    for extra in [&[][..], &["--force", "--note", "owner override"][..]] {
        let mut args = vec!["close", id];
        args.extend_from_slice(extra);

        let (code, _, stderr) = run(project, &args);

        assert_eq!(code, ExitCode::from(1), "{args:?}: {stderr}");
        assert!(stderr.contains("close-refused"), "{args:?}: {stderr}");
        for label in failing {
            assert!(stderr.contains(label), "{label}: {stderr}");
        }
    }
    let report = json_of(project, &["--format", "json", "get", id]);
    assert_eq!(report["node"]["data"]["status"], json!("open"));
}

fn attest_aggregate(project: &Project) {
    let (code, stdout, stderr) = run(
        project,
        &["attest", AGGREGATE, sprint::PARENT, "--outcome", "passed"],
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stdout}{stderr}");
}

#[test]
fn it_should_refuse_the_delivery_of_a_child_until_every_child_requirement_holds() {
    let children: &[(&str, &[&str])] =
        &[(sprint::SIBLING, &[]), (sprint::CHILD, &[sprint::SIBLING])];
    let blocked = sprint::eligible_sprint(
        None,
        children,
        vec![
            sprint::open_child(sprint::SIBLING, "chore"),
            sprint::open_child(sprint::CHILD, "feat"),
        ],
    );
    write_valid_spec(&blocked, "wi-child__sub");
    fs::write(
        blocked.dir().join(".omhl/specs/wi-parent__epic/part-01.md"),
        "## Objective\n",
    )
    .expect("the parent spec is broken");
    sprint::commit_all(&blocked, "break the parent spec");
    let open = format!("parent-open:{}", sprint::PARENT);
    let approved = format!("parent-division-approved:{}", sprint::PARENT);
    let branch = format!("parent-branch-exists:{}", sprint::PARENT);
    let spec = format!("parent-spec-valid:{}", sprint::PARENT);
    let dependency = format!("dependency-delivered:{}", sprint::SIBLING);
    let answers = "owner-answers-minimum";
    let expected = [
        (open.as_str(), None),
        (approved.as_str(), None),
        (branch.as_str(), None),
        (
            spec.as_str(),
            Some("run omhl spec validate on the parent and fix it"),
        ),
        (
            dependency.as_str(),
            Some("deliver that child first; if the wait is not real, remove it by an amendment"),
        ),
        (
            answers,
            Some("record the missing answers or the owner's release; see omhl report answers"),
        ),
    ];

    let report = gate_json(&blocked, sprint::CHILD);
    let text = gate_text(&blocked, sprint::CHILD);

    assert_eq!(report["passed"], json!(false), "{report}");
    for (label, next_step) in expected {
        assert_requirement(&report, &text, label, next_step);
    }
    assert_close_refused(&blocked, sprint::CHILD, &[&spec, &dependency, answers]);
    let (code, _, stderr) = run(
        &blocked,
        &[
            "close",
            sprint::CHILD,
            "--abandon",
            "--reason",
            "superseded",
            "--note",
            "dropped",
        ],
    );
    assert_eq!(
        code,
        ExitCode::SUCCESS,
        "abandon skips the questions: {stderr}"
    );

    let mut items = vec![
        sprint::delivered_child(sprint::SIBLING),
        sprint::open_child(sprint::CHILD, "feat"),
    ];
    items.extend(sprint::owner_answers(sprint::CHILD, 5));
    let ready = sprint::eligible_sprint(None, children, items);
    write_valid_spec(&ready, "wi-child__sub");
    sprint::commit_all(&ready, "add the child spec");

    let report = gate_json(&ready, sprint::CHILD);
    let text = gate_text(&ready, sprint::CHILD);

    assert_eq!(report["passed"], json!(true), "{report}");
    for (label, _) in expected {
        assert_requirement(&report, &text, label, None);
    }
    let (code, _, stderr) = run(&ready, &["close", sprint::CHILD]);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
}

#[test]
fn it_should_refuse_the_delivery_of_a_parent_while_a_child_of_the_division_is_pending() {
    let pending = [
        "work-items.reserved",
        "work-items.open",
        "work-items.abandoned",
    ];
    let done = ["work-items.delivered", "work-items.failed"];
    let children: Vec<(&str, &[&str])> = pending
        .iter()
        .chain(&done)
        .map(|id| (*id, &[][..]))
        .collect();
    let project = sprint::eligible_sprint(
        None,
        &children,
        vec![
            sprint::open_child(pending[1], "chore"),
            sprint::open_child(pending[2], "chore"),
            sprint::delivered_child(done[0]),
            sprint::failed_delivery_child(done[1]),
        ],
    );
    let (code, _, stderr) = run(
        &project,
        &[
            "close",
            pending[2],
            "--abandon",
            "--reason",
            "superseded",
            "--note",
            "dropped",
        ],
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    let report = gate_json(&project, sprint::PARENT);
    let text = gate_text(&project, sprint::PARENT);

    assert_eq!(report["passed"], json!(false), "{report}");
    for id in pending {
        let label = format!("child-delivered:{id}");
        assert_requirement(&report, &text, &label, Some(PENDING_CHILD_STEP));
    }
    for id in done {
        assert_requirement(&report, &text, &format!("child-delivered:{id}"), None);
    }
    attest_aggregate(&project);
    let label = format!("child-delivered:{}", pending[0]);
    assert_close_refused(&project, sprint::PARENT, &[&label]);

    let complete = sprint::eligible_sprint(
        None,
        &[(done[0], &[]), (done[1], &[])],
        vec![
            sprint::delivered_child(done[0]),
            sprint::failed_delivery_child(done[1]),
        ],
    );
    attest_aggregate(&complete);

    let report = gate_json(&complete, sprint::PARENT);

    assert_eq!(report["passed"], json!(true), "{report}");
    let (code, _, stderr) = run(&complete, &["close", sprint::PARENT]);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
}

#[test]
fn it_should_require_an_aggregate_verification_of_the_evaluated_commit_after_the_latest_amendment()
{
    let project = parent_with_spec(
        &[child_spec(FIRST, "First", &[])],
        vec![
            sprint::delivered_child(FIRST),
            node_item("work-items.solo", "work-item", typed_work_item_data("Solo")),
        ],
    );
    project.write_workflow(&format!(
        "version = 1\n\n[native]\nchecks = [\"{AGGREGATE}\"]\n"
    ));
    sprint::commit_all(&project, "turn the aggregate check on");
    let assert_unverified = |step: &str| {
        let report = gate_json(&project, PARENT);
        let text = gate_text(&project, PARENT);
        assert_eq!(report["passed"], json!(false), "{step}: {report}");
        assert_requirement(&report, &text, AGGREGATE, Some(AGGREGATE_STEP));
    };
    let assert_verified = |step: &str| {
        let report = gate_json(&project, PARENT);
        let text = gate_text(&project, PARENT);
        assert_requirement(&report, &text, AGGREGATE, None);
        let asked = labels_of(&report)
            .into_iter()
            .filter(|label| *label == AGGREGATE)
            .count();
        assert_eq!(asked, 1, "{step}: {report}");
    };

    let solo = gate_json(&project, "work-items.solo");
    assert!(!labels_of(&solo).contains(&AGGREGATE), "{solo}");
    assert_unverified("no attestation");

    attest_aggregate(&project);
    assert_verified("attested on the evaluated commit");

    sprint::commit_all(&project, "move on");
    assert_unverified("attested on an older commit");

    attest_aggregate(&project);
    assert_verified("attested on the new commit");

    cli_append_ok(
        &project,
        &[json_revision(
            PARENT_DIV,
            "divergence",
            &approval("amendment-01"),
            &project,
        )],
    );
    assert_unverified("attested before the amendment");

    attest_aggregate(&project);
    assert_verified("attested after the amendment");
}
