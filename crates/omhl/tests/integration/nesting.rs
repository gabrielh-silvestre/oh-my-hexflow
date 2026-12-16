use crate::support;

use hexlog::{Snapshot, SnapshotKind};
use omhl::delivery_gate::{Abandonment, FailedDelivery, GateSnapshots, Integration};
use omhl::facade::{Closing, Omhl, WorkRequirements};
use omhl::probe::{ProbeOutcome, TreeSource};
use omhl::workflow::config::{NativeConfig, RequireAtom};
use omhl::workflow::division::{ChildState, Division, DivisionChild};
use serde_json::{Value, json};
use support::agent_author;
use support::delivery_gate::snapshots;
use support::forge::forge;
use support::inproc::run_inproc;
use support::omhl::{
    OmhlHarness, acme, append_ok, append_ok_as, check_data, node_item, work_item_data,
};
use support::project::Project;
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
