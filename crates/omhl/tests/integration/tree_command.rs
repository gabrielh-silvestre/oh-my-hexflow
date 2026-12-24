use std::fs;
use std::process::ExitCode;

use crate::support::agent_author;
use crate::support::forge::{forge, with_forged_hexcore};
use crate::support::gate::append_acme;
use crate::support::git::git_ok;
use crate::support::inproc::run_cli_at;
use crate::support::omhl::{acme, closed_with_gate, node_item, work_item_data};
use crate::support::project::Project;
use crate::support::spec::write_valid_spec;
use crate::support::{FakeProbe, FixedClock, NO_SESSION, SeqIds, snap};
use hexcore::{AppendItem, Config};
use omhl::facade::{Omhl, OmhlDeps};
use serde_json::{Value, json};

const PAYMENTS: &str = "work-items.sprint-payments";
const LOGIN: &str = "work-items.sprint-login";
const DONE: &str = "work-items.sprint-done";
const PLAIN: &str = "work-items.plain";
const C1: &str = "work-items.c1";
const C2: &str = "work-items.c2";
const C3: &str = "work-items.c3";
const C4: &str = "work-items.c4";
const SUB: &str = "work-items.sub";
const G1: &str = "work-items.g1";
const AMEND_REASON: &str = "The owner dropped two children after the freeze.";

fn approved(branch: &str, children: &[Value]) -> Value {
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

fn child(id: &str, title: &str, depends_on: &[&str]) -> Value {
    json!({ "id": id, "title": title, "depends_on": depends_on })
}

fn parent(id: &str, title: &str, branch: &str, children: &[Value]) -> AppendItem {
    let mut data = work_item_data(title);
    data["division"] = approved(branch, children);
    node_item(id, "work-item", data)
}

fn failed(title: &str) -> Value {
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

fn abandoned(title: &str) -> Value {
    let mut data = failed(title);
    data.as_object_mut()
        .expect("an object")
        .remove("delivery_failure");
    data["abandonment"] = json!({ "reason": "superseded", "note": "replaced" });

    data
}

fn open(id: &str, title: &str) -> AppendItem {
    node_item(id, "work-item", work_item_data(title))
}

fn delivered(id: &str, title: &str) -> AppendItem {
    node_item(id, "work-item", closed_with_gate(work_item_data(title)))
}

fn sprint_project() -> Project {
    let project = Project::with_workflow(None);
    let mut sub = work_item_data("Sub");
    sub["division"] = approved("feat/wi-sub__sub", &[child(G1, "Grandchild", &[])]);
    let divisions = vec![
        parent(
            PAYMENTS,
            "Payments",
            "feat/wi-sprint-payments__payments",
            &[
                child(C1, "First", &[]),
                child(C2, "Second", &[C1]),
                child(C3, "Third", &[C1, C2]),
                child(C4, "Fourth", &[C1]),
                child(SUB, "Sub", &[C1]),
            ],
        ),
        parent(
            LOGIN,
            "Login",
            "feat/wi-sprint-login__login",
            &[child("work-items.l1", "Session", &[])],
        ),
        parent(
            DONE,
            "Done sprint",
            "feat/wi-sprint-done__done",
            &[
                child("work-items.d1", "Auth", &[]),
                child("work-items.d2", "Menu", &[]),
            ],
        ),
        open(PLAIN, "Plain note"),
    ];
    let items = vec![
        open(C1, "First"),
        delivered(C2, "Second"),
        node_item(C4, "work-item", failed("Fourth")),
        node_item(SUB, "work-item", sub),
        open(G1, "Grandchild"),
        open("work-items.l1", "Session"),
        delivered("work-items.d1", "Auth"),
        node_item("work-items.d2", "work-item", failed("Menu")),
    ];
    with_forged_hexcore(&project, |hexcore| {
        append_acme(hexcore, divisions);
        append_acme(hexcore, items);
    });

    project
}

fn run(project: &Project, args: &[&str]) -> (ExitCode, String, String) {
    run_cli_at(project.dir(), project.xdg(), false, args, "")
}

fn success_json(project: &Project, args: &[&str]) -> Value {
    let (code, stdout, stderr) = run(project, args);

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(stderr, "");
    serde_json::from_str(stdout.trim_end()).expect("the output is one JSON value")
}

fn success_text(project: &Project, args: &[&str]) -> String {
    let (code, stdout, stderr) = run(project, args);

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
    assert_eq!(stderr, "");
    stdout
}

fn revision(project: &Project, id: &str, type_name: &str, data: &Value) -> Value {
    let current = success_json(project, &["--format", "json", "get", id]);

    json!({
        "base": current["node"]["record_id"],
        "body": { "kind": "node", "id": id, "type": type_name, "data": data },
    })
}

fn append_cli(project: &Project, items: &[Value]) {
    let batch = json!({ "items": items }).to_string();
    let (code, _, stderr) = run_cli_at(project.dir(), project.xdg(), false, &["append"], &batch);

    assert_eq!(code, ExitCode::SUCCESS, "stderr: {stderr}");
}

fn refused(project: &Project, args: &[&str]) -> (Value, String) {
    let (json_code, json_stdout, json_stderr) =
        run(project, &["--format", "json", "tree", args[1]]);
    assert_ne!(json_code, ExitCode::SUCCESS);
    let raw = if json_stdout.trim().is_empty() {
        json_stderr
    } else {
        json_stdout
    };

    let (text_code, _, text_stderr) = run(project, args);
    assert_ne!(text_code, ExitCode::SUCCESS);

    (
        serde_json::from_str(raw.trim_end()).expect("the refusal is one JSON value"),
        text_stderr,
    )
}

fn ids_of(nodes: &[Value]) -> Vec<&str> {
    nodes
        .iter()
        .map(|node| node["id"].as_str().expect("an id"))
        .collect()
}

fn line_of<'a>(text: &'a str, needle: &str) -> &'a str {
    let mut found = text.lines().filter(|line| line.contains(needle));
    let line = found
        .next()
        .unwrap_or_else(|| panic!("no line with {needle}:\n{text}"));
    assert!(
        found.next().is_none(),
        "more than one line with {needle}:\n{text}"
    );

    line
}

/// Linha do item na árvore: o resumo também cita os ids, sem o separador depois deles.
fn node_line<'a>(text: &'a str, id: &str) -> &'a str {
    let mut found = text.lines().filter(|line| is_node_line(line, id));
    let line = found
        .next()
        .unwrap_or_else(|| panic!("no tree line of {id}:\n{text}"));
    assert!(found.next().is_none(), "two tree lines of {id}:\n{text}");

    line
}

fn is_node_line(line: &str, id: &str) -> bool {
    line.trim_start()
        .split_once(' ')
        .is_some_and(|(_, rest)| rest.starts_with(&format!("{id} · ")))
}

fn assert_contains(text: &str, needle: &str) {
    assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
}

fn assert_absent(text: &str, needle: &str) {
    assert!(!text.contains(needle), "unexpected {needle:?} in:\n{text}");
}

#[test]
fn it_should_show_the_summary_first_then_the_children_in_division_order_for_a_parent() {
    let project = sprint_project();
    let clock = FixedClock::default();
    let ids = SeqIds::new();
    let probe = FakeProbe::clean(snap('a'));
    let deps = OmhlDeps {
        clock: &clock,
        ids: &ids,
        probe: &probe,
        session: &NO_SESSION,
    };
    let mut omhl = Omhl::open(&Config::new(project.db_path()), deps).expect("omhl opens");
    let nesting = omhl.nesting(&acme()).expect("nesting is read");

    assert_eq!(nesting.top_parents(), vec![DONE, LOGIN, PAYMENTS]);
    assert_eq!(nesting.waited_by(C1), vec![C2, C3, C4, SUB]);
    assert_eq!(nesting.waited_by(G1), Vec::<&str>::new());

    let payload = success_json(&project, &["--format", "json", "tree", PAYMENTS]);

    assert_eq!(
        payload,
        json!({
            "path": [PAYMENTS],
            "summary": {
                "total": 5,
                "delivered": 1,
                "failed_delivery": 1,
                "ready": [C1],
                "waiting_for": [],
                "pending": [C1, C3, SUB],
            },
            "item": {
                "id": PAYMENTS,
                "title": "Payments",
                "state": "open",
                "waits_for": [],
                "amendment": null,
                "children": [
                    {
                        "id": C1,
                        "title": "First",
                        "state": "open",
                        "waits_for": [],
                        "amendment": null,
                        "children": [],
                    },
                    {
                        "id": C2,
                        "title": "Second",
                        "state": "delivered",
                        "waits_for": [C1],
                        "amendment": null,
                        "children": [],
                    },
                    {
                        "id": C3,
                        "title": "Third",
                        "state": "reserved",
                        "waits_for": [C1],
                        "amendment": null,
                        "children": [],
                    },
                    {
                        "id": C4,
                        "title": "Fourth",
                        "state": "failed-delivery",
                        "waits_for": [C1],
                        "amendment": null,
                        "children": [],
                    },
                    {
                        "id": SUB,
                        "title": "Sub",
                        "state": "open",
                        "waits_for": [C1],
                        "amendment": null,
                        "children": [{
                            "id": G1,
                            "title": "Grandchild",
                            "state": "open",
                            "waits_for": [],
                            "amendment": null,
                            "children": [],
                        }],
                    },
                ],
            },
            "waited_by": [],
            "removed": [],
        })
    );

    let text = success_text(&project, &["tree", PAYMENTS]);
    let summary_at = text.find("1/5 delivered").expect("the summary");
    let tree_at = text.find(C3).expect("the tree");

    assert!(summary_at < tree_at, "{text}");
    assert_contains(&text, "1 failed-delivery");
    assert_contains(&text, "ready: work-items.c1");
    assert_absent(&text, "ready: work-items.c1, work-items.sub");
    assert_contains(
        &text,
        "plan holds: pending children: work-items.c1, work-items.c3, work-items.sub; 1 failed-delivery; answers, notices, CI, and review are not checked",
    );
    assert_contains(&text, "omhl gate-delivery work-items.sprint-payments");
    let lines: Vec<&str> = text.lines().collect();
    let at = |needle: &str| {
        lines
            .iter()
            .position(|line| is_node_line(line, needle))
            .unwrap_or_else(|| panic!("missing {needle} in:\n{text}"))
    };

    assert!(at(C1) < at(C2) && at(C2) < at(C3) && at(C3) < at(C4) && at(C4) < at(SUB));
    assert!(at(SUB) < at(G1));
    assert_contains(node_line(&text, C1), "open");
    assert_contains(node_line(&text, C2), "delivered");
    assert_contains(node_line(&text, C3), "reserved");
    assert_contains(node_line(&text, C3), "waits for work-items.c1");
    assert_absent(node_line(&text, C3), "work-items.c2");
    assert_contains(node_line(&text, C4), "failed-delivery");
    assert_contains(node_line(&text, G1), "open");

    // pais sem nada pendente: um livre e outro que ainda espera um irmão
    let shipped = "work-items.sprint-shipped";
    let prior = "work-items.prior";
    let waiting = "work-items.waiting";
    let mut waiting_data = work_item_data("Waiting");
    waiting_data["division"] = approved(
        "feat/wi-waiting__waiting",
        &[child("work-items.w1", "Done part", &[])],
    );
    let settled = Project::with_workflow(None);
    with_forged_hexcore(&settled, |hexcore| {
        append_acme(
            hexcore,
            vec![
                parent(
                    shipped,
                    "Shipped sprint",
                    "feat/wi-sprint-shipped__shipped",
                    &[child("work-items.s1", "Shipped part", &[])],
                ),
                parent(
                    "work-items.sprint-queued",
                    "Queued sprint",
                    "feat/wi-sprint-queued__queued",
                    &[
                        child(prior, "Prior", &[]),
                        child(waiting, "Waiting", &[prior]),
                    ],
                ),
            ],
        );
        append_acme(
            hexcore,
            vec![
                delivered("work-items.s1", "Shipped part"),
                open(prior, "Prior"),
                node_item(waiting, "work-item", waiting_data),
                delivered("work-items.w1", "Done part"),
            ],
        );
    });

    assert_contains(
        &success_text(&settled, &["tree", shipped]),
        "plan no longer holds the parent; answers, notices, CI, and review are not checked; omhl gate-delivery is missing",
    );
    assert_contains(
        &success_text(&settled, &["tree", waiting]),
        "plan no longer holds the parent (waits for work-items.prior); answers, notices, CI, and review are not checked; omhl gate-delivery is missing",
    );

    let delivered = success_json(&project, &["--format", "json", "tree", DONE]);

    assert_eq!(
        delivered["summary"],
        json!({
            "total": 2,
            "delivered": 1,
            "failed_delivery": 1,
            "ready": [],
            "waiting_for": [],
            "pending": [],
        })
    );
    let text = success_text(&project, &["tree", DONE]);

    assert_contains(&text, "1/2 delivered");
    assert_contains(
        &text,
        "plan no longer holds the parent (1 failed-delivery); answers, notices, CI, and review are not checked; omhl gate-delivery is missing",
    );
    assert_absent(&text, "ready to go");
}

#[test]
fn it_should_show_the_path_waits_and_own_children_for_a_child_and_the_state_for_an_ordinary_item() {
    let project = sprint_project();

    let payload = success_json(&project, &["--format", "json", "tree", SUB]);

    assert_eq!(payload["path"], json!([PAYMENTS, SUB]));
    assert_eq!(payload["summary"]["ready"], json!([]));
    assert_eq!(payload["summary"]["waiting_for"], json!([C1]));
    assert_eq!(payload["summary"]["pending"], json!([G1]));
    assert_eq!(payload["waited_by"], json!([]));
    assert_eq!(
        ids_of(payload["item"]["children"].as_array().expect("children")),
        vec![G1]
    );
    let text = success_text(&project, &["tree", SUB]);

    assert_contains(
        line_of(&text, "path"),
        "work-items.sprint-payments -> work-items.sub",
    );
    assert_contains(line_of(&text, "waited_by"), "none");
    assert_contains(&text, "waiting for: work-items.c1");
    assert_contains(&text, G1);
    assert_absent(&text, C2);
    assert_absent(&text, "work-items.sprint-login");

    let payload = success_json(&project, &["--format", "json", "tree", G1]);

    assert_eq!(payload["path"], json!([PAYMENTS, SUB, G1]));
    assert_eq!(payload["summary"], Value::Null);
    assert_eq!(payload["item"]["waits_for"], json!([]));
    assert_eq!(payload["item"]["children"], json!([]));
    assert_eq!(payload["waited_by"], json!([]));
    assert_eq!(payload["removed"], json!([]));
    let text = success_text(&project, &["tree", G1]);

    assert_contains(
        line_of(&text, "path"),
        "work-items.sprint-payments -> work-items.sub -> work-items.g1",
    );
    assert_contains(line_of(&text, "state"), "open");
    assert_contains(line_of(&text, "waits_for"), "none");
    assert_contains(line_of(&text, "waited_by"), "none");

    let payload = success_json(&project, &["--format", "json", "tree", C3]);

    assert_eq!(payload["path"], json!([PAYMENTS, C3]));
    assert_eq!(payload["item"]["state"], json!("reserved"));
    let text = success_text(&project, &["tree", C3]);

    assert_contains(line_of(&text, "state"), "reserved");
    assert_contains(line_of(&text, "waits_for"), "work-items.c1");

    let payload = success_json(&project, &["--format", "json", "tree", PLAIN]);

    assert_eq!(payload["path"], json!([PLAIN]));
    assert_eq!(payload["summary"], Value::Null);
    assert_eq!(payload["item"]["state"], json!("open"));
    assert_eq!(payload["item"]["children"], json!([]));
    let text = success_text(&project, &["tree", PLAIN]);

    assert_contains(line_of(&text, "state"), "open");
    assert_contains(&text, "no parent and no children");
}

#[test]
fn it_should_mark_the_child_added_by_an_amendment_and_list_the_removed_children_apart() {
    let project = Project::with_workflow(None);
    let (kept, gone, never, added) = (
        "work-items.c-kept",
        "work-items.c-gone",
        "work-items.c-never",
        "work-items.c-added",
    );
    let mut plan = json!({
        "source_ref": "spec#cmp-003",
        "kind": "partial",
        "text": AMEND_REASON,
        "evidence": [{ "source": "docs", "summary": "the owner asked for fewer children" }],
        "resolution": "open",
        "work_item": "work-items.sprint-amended",
    });
    let before = vec![
        parent(
            "work-items.sprint-amended",
            "Amended sprint",
            "feat/wi-sprint-amended__amended",
            &[
                child(kept, "Kept", &[]),
                child(gone, "Gone", &[]),
                child(never, "Never started", &[]),
            ],
        ),
        open(kept, "Kept"),
        node_item(gone, "work-item", abandoned("Gone")),
        node_item(
            "divergences.sprint-amended-plan",
            "divergence",
            plan.clone(),
        ),
        node_item(
            "premises.login-rule",
            "premise",
            json!({
                "text": "Users have accounts",
                "kind": "business",
                "work_item": "work-items.sprint-amended",
                "status": "confirmed",
                "confirmed_by": {
                    "by": "person:gabriel",
                    "question": "Confirmed?",
                    "answer": "yes",
                }
            }),
        ),
    ];
    with_forged_hexcore(&project, |hexcore| {
        append_acme(hexcore, before);
    });
    write_valid_spec(&project, "wi-sprint-amended__amended");
    fs::write(
        project
            .dir()
            .join(".omhl/specs/wi-sprint-amended__amended/amendment-01.md"),
        "## Divergence\n\ndivergences.sprint-amended-plan\n\n## Corrections\n\n\
         - EMD-001 CMP-001: two children leave the plan.\n\n## Reason\n\nThe owner asked.\n",
    )
    .expect("the amendment is written");
    git_ok(project.dir(), &["add", "-A"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "add spec"]);
    git_ok(
        project.dir(),
        &["branch", "feat/wi-sprint-amended__amended"],
    );
    assert_eq!(
        success_json(
            &project,
            &["--format", "json", "tree", "work-items.sprint-amended"]
        )["summary"]["total"],
        json!(3),
        "the starting point is the plan before the amendment"
    );

    plan["resolution"] = json!("spec-stale");
    plan["amendment"] = json!("amendment-01");
    plan["confirmed_by"] = json!({
        "by": "person:gabriel",
        "question": "Is the spec stale?",
        "answer": "Yes, it is.",
    });
    // uma emenda aprovada dispensa o confirmed_by antigo da divisão
    let mut amended = work_item_data("Amended sprint");
    amended["division"] = json!({
        "branch": "feat/wi-sprint-amended__amended",
        "children": [child(kept, "Kept", &[]), child(added, "Added", &[kept])],
        "amendment": "amendment-01",
    });
    append_cli(
        &project,
        &[
            revision(
                &project,
                "divergences.sprint-amended-plan",
                "divergence",
                &plan,
            ),
            revision(&project, "work-items.sprint-amended", "work-item", &amended),
        ],
    );
    append_cli(
        &project,
        &[json!({ "body": {
            "kind": "node",
            "id": added,
            "type": "work-item",
            "data": work_item_data("Added"),
        } })],
    );

    let payload = success_json(
        &project,
        &["--format", "json", "tree", "work-items.sprint-amended"],
    );

    assert_eq!(
        ids_of(payload["item"]["children"].as_array().expect("children")),
        vec![kept, added]
    );
    assert_eq!(payload["item"]["children"][0]["amendment"], Value::Null);
    assert_eq!(
        payload["item"]["children"][1]["amendment"],
        json!("amendment-01")
    );
    assert_eq!(
        payload["removed"],
        json!([
            {
                "id": gone,
                "title": "Gone",
                "state": "abandoned",
                "parent": "work-items.sprint-amended",
                "amendment": "amendment-01",
                "reason": AMEND_REASON,
            },
            {
                "id": never,
                "title": "Never started",
                "state": "reserved",
                "parent": "work-items.sprint-amended",
                "amendment": "amendment-01",
                "reason": AMEND_REASON,
            },
        ])
    );
    assert_eq!(payload["summary"]["total"], json!(2));
    assert_eq!(payload["summary"]["pending"], json!([kept, added]));
    assert_eq!(payload["summary"]["ready"], json!([kept]));

    let text = success_text(&project, &["tree", "work-items.sprint-amended"]);

    assert_contains(node_line(&text, kept), "open");
    assert_contains(node_line(&text, added), "open");
    assert_contains(node_line(&text, added), "waits for work-items.c-kept");
    assert_contains(node_line(&text, added), "amendment-01");
    assert_absent(node_line(&text, kept), "amendment");
    assert_contains(&text, "removed from plan");
    assert_contains(node_line(&text, gone), "abandoned");
    assert_contains(node_line(&text, gone), "work-items.sprint-amended");
    assert_contains(node_line(&text, gone), "amendment-01");
    assert_contains(node_line(&text, gone), AMEND_REASON);
    assert_contains(node_line(&text, never), "removed before starting");
    assert_contains(node_line(&text, never), "amendment-01");
    assert_contains(node_line(&text, never), AMEND_REASON);
    assert_contains(&text, "0/2 delivered");
    assert_absent(line_of(&text, "delivered"), gone);
    assert_absent(line_of(&text, "ready"), never);
    assert!(
        text.find("removed from plan").expect("the removed group")
            > text.find(node_line(&text, added)).expect("the tree"),
        "{text}"
    );
}

#[test]
fn it_should_keep_saying_the_plan_holds_the_parent_while_an_abandoned_child_is_still_in_the_division()
 {
    let project = Project::with_workflow(None);
    let (shipped, dropped) = ("work-items.c-shipped", "work-items.c-dropped");
    let (sprint, plan_div, reason) = (
        "work-items.sprint-dropping",
        "divergences.sprint-dropping-plan",
        "The owner dropped one child after the freeze.",
    );
    let branch = "feat/wi-sprint-dropping__dropping";
    let mut plan = json!({
        "source_ref": "spec#cmp-001",
        "kind": "partial",
        "text": reason,
        "evidence": [{ "source": "docs", "summary": "the owner asked for one child fewer" }],
        "resolution": "open",
        "work_item": sprint,
    });
    with_forged_hexcore(&project, |hexcore| {
        append_acme(
            hexcore,
            vec![
                parent(
                    sprint,
                    "Dropping sprint",
                    branch,
                    &[
                        child(shipped, "Shipped", &[]),
                        child(dropped, "Dropped", &[]),
                    ],
                ),
                delivered(shipped, "Shipped"),
                node_item(dropped, "work-item", abandoned("Dropped")),
                node_item(plan_div, "divergence", plan.clone()),
            ],
        );
    });

    let before = success_json(&project, &["--format", "json", "tree", sprint]);

    assert_eq!(before["item"]["state"], json!("open"));
    let children = before["item"]["children"].as_array().expect("children");
    assert_eq!(ids_of(children), vec![shipped, dropped]);
    assert_eq!(children[0]["state"], json!("delivered"));
    assert_eq!(children[1]["state"], json!("abandoned"));

    let text = success_text(&project, &["tree", sprint]);

    assert_contains(&text, "plan holds:");
    assert_contains(
        &text,
        &format!("abandoned children still in the division: {dropped}"),
    );
    assert_contains(&text, "remove them by an approved amendment");
    assert_absent(&text, "plan no longer holds the parent");

    write_valid_spec(&project, "wi-sprint-dropping__dropping");
    fs::write(
        project
            .dir()
            .join(".omhl/specs/wi-sprint-dropping__dropping/amendment-01.md"),
        "## Divergence\n\ndivergences.sprint-dropping-plan\n\n## Corrections\n\n\
         - EMD-001 CMP-001: the dropped child leaves the plan.\n\n## Reason\n\nThe owner \
         dropped it.\n",
    )
    .expect("the amendment is written");
    git_ok(project.dir(), &["add", "-A"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "add spec"]);
    git_ok(project.dir(), &["branch", branch]);
    plan["resolution"] = json!("spec-stale");
    plan["amendment"] = json!("amendment-01");
    plan["confirmed_by"] = json!({
        "by": "person:gabriel",
        "question": "Is the spec stale?",
        "answer": "Yes, it is.",
    });
    let mut amended = work_item_data("Dropping sprint");
    amended["division"] = json!({
        "branch": branch,
        "children": [child(shipped, "Shipped", &[])],
        "amendment": "amendment-01",
    });
    append_cli(
        &project,
        &[
            revision(&project, plan_div, "divergence", &plan),
            revision(&project, sprint, "work-item", &amended),
        ],
    );

    let after = success_json(&project, &["--format", "json", "tree", sprint]);

    assert_eq!(
        ids_of(after["item"]["children"].as_array().expect("children")),
        vec![shipped]
    );
    assert_eq!(after["removed"][0]["id"], json!(dropped));
    assert_eq!(after["removed"][0]["state"], json!("abandoned"));
    assert_contains(
        &success_text(&project, &["tree", sprint]),
        "plan no longer holds the parent",
    );
}

#[test]
fn it_should_list_the_open_top_level_sprints_and_the_closed_ones_only_with_all() {
    let project = Project::with_workflow(None);
    let (open_sprint, done, failed_sprint, abandoned_sprint) = (
        "work-items.sprint-open",
        "work-items.sprint-done",
        "work-items.sprint-failed",
        "work-items.sprint-abandoned",
    );
    let mut nested = work_item_data("Nested");
    nested["division"] = approved(
        "feat/wi-nested__nested",
        &[child("work-items.k1", "Leaf", &[])],
    );
    let sprints = vec![
        parent(
            open_sprint,
            "Open sprint",
            "feat/wi-sprint-open__open",
            &[
                child("work-items.o1", "First", &[]),
                child("work-items.o2", "Second", &[]),
                child("work-items.nested", "Nested", &[]),
            ],
        ),
        node_item(done, "work-item", {
            let mut data = closed_with_gate(work_item_data("Done sprint"));
            data["division"] = approved(
                "feat/wi-sprint-done__done",
                &[child("work-items.d1", "Auth", &[])],
            );
            data
        }),
        node_item(failed_sprint, "work-item", {
            let mut data = failed("Failed sprint");
            data["division"] = approved(
                "feat/wi-sprint-failed__failed",
                &[child("work-items.f1", "Payment", &[])],
            );
            data
        }),
        node_item(abandoned_sprint, "work-item", {
            let mut data = abandoned("Abandoned sprint");
            data["division"] = approved(
                "feat/wi-sprint-abandoned__abandoned",
                &[child("work-items.a1", "Report", &[])],
            );
            data
        }),
        open(PLAIN, "Plain note"),
    ];
    let items = vec![
        open("work-items.o1", "First"),
        delivered("work-items.o2", "Second"),
        node_item("work-items.nested", "work-item", nested),
        delivered("work-items.d1", "Auth"),
        open("work-items.f1", "Payment"),
    ];
    with_forged_hexcore(&project, |hexcore| {
        append_acme(hexcore, sprints);
        append_acme(hexcore, items);
    });

    let payload = success_json(&project, &["--format", "json", "tree"]);

    assert_eq!(
        payload,
        json!({
            "sprints": [{
                "id": open_sprint,
                "title": "Open sprint",
                "state": "open",
                "summary": {
                    "total": 3,
                    "delivered": 1,
                    "failed_delivery": 0,
                    "ready": ["work-items.o1", "work-items.nested"],
                    "waiting_for": [],
                    "pending": ["work-items.o1", "work-items.nested"],
                },
            }],
            "closed": 3,
        })
    );
    let text = success_text(&project, &["tree"]);

    assert_contains(line_of(&text, open_sprint), "1/3 delivered");
    assert_contains(
        line_of(&text, open_sprint),
        "ready: work-items.o1, work-items.nested",
    );
    assert_contains(&text, "3 closed");
    assert_absent(&text, done);
    assert_absent(&text, PLAIN);
    assert_absent(&text, "work-items.nested · ");

    let payload = success_json(&project, &["--format", "json", "tree", "--all"]);

    assert_eq!(
        ids_of(payload["sprints"].as_array().expect("sprints")),
        vec![abandoned_sprint, done, failed_sprint, open_sprint]
    );
    let states: Vec<&Value> = payload["sprints"]
        .as_array()
        .expect("sprints")
        .iter()
        .map(|sprint| &sprint["state"])
        .collect();
    assert_eq!(
        states,
        vec!["abandoned", "delivered", "failed-delivery", "open"]
    );
    assert_eq!(payload["closed"], json!(3));
    let text = success_text(&project, &["tree", "--all"]);

    assert_contains(line_of(&text, done), "delivered");
    assert_contains(line_of(&text, failed_sprint), "failed-delivery");
    assert_contains(line_of(&text, abandoned_sprint), "abandoned");
    assert_contains(&text, "3 closed");
    assert_absent(&text, PLAIN);

    let finished = Project::with_workflow(None);
    let mut data = closed_with_gate(work_item_data("Done sprint"));
    data["division"] = approved(
        "feat/wi-sprint-done__done",
        &[child("work-items.d1", "Auth", &[])],
    );
    let delivered_child = delivered("work-items.d1", "Auth");
    forge(
        &finished,
        agent_author(),
        vec![node_item(DONE, "work-item", data), delivered_child],
    );

    let payload = success_json(&finished, &["--format", "json", "tree"]);

    assert_eq!(payload, json!({ "sprints": [], "closed": 1 }));
    let text = success_text(&finished, &["tree"]);

    assert_contains(&text, "no open sprints");
    assert_contains(&text, "1 closed");
    assert_absent(&text, DONE);
}

#[test]
fn it_should_refuse_an_id_that_is_neither_a_work_item_nor_a_reserved_child() {
    let project = sprint_project();

    let (payload, stderr) = refused(&project, &["tree", "work-items.unknown"]);

    assert_eq!(payload["error"]["code"], json!("work-item-not-found"));
    let detail = &payload["error"]["details"][0];

    assert_eq!(detail["code"], json!("work-item-not-found"));
    assert_eq!(detail["path"], json!("/id"));
    let next_step = detail["next_step"].as_str().expect("a next step");

    assert!(next_step.contains("omhl tree"), "{next_step}");
    assert!(
        next_step.contains("omhl list --type work-item"),
        "{next_step}"
    );
    assert_contains(&stderr, "work-item-not-found");
    assert_contains(&stderr, "work item not found");
    assert_contains(&stderr, "omhl tree");
    assert_contains(&stderr, "omhl list --type work-item");
    assert_absent(&stderr, "node not found");
}
