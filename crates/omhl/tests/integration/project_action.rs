use crate::support;

use std::fs;

use serde_json::{Value, json};
use support::agent_author;
use support::appfx::AppFixture;
use support::forge::forge;
use support::inproc::run_inproc;
use support::omhl::{check_data, node_item, premise_data, pull_request_data, work_item_data};
use support::project::Project;

const HEADER: &str = "<!-- omhl: generated file, do not edit -->";
const PROJECTION: &str = ".omhl/projection";
const WORK_ITEM_A: &str = "work-items.a";
const WORK_ITEM_B: &str = "work-items.b";
const FILE_A: &str = "work-items.a.md";
const FILE_B: &str = "work-items.b.md";

// Montagem do estado

fn node_request(id: &str, type_name: &str, data: &Value) -> Value {
    json!({
        "items": [{ "body": { "kind": "node", "id": id, "type": type_name, "data": data } }]
    })
}

fn add(fx: &AppFixture, id: &str, type_name: &str, data: &Value) {
    fx.append_as_user(node_request(id, type_name, data))
        .expect("the append is accepted");
}

fn add_work_item(fx: &AppFixture, id: &str, title: &str) {
    add(fx, id, "work-item", &work_item_data(title));
}

fn add_premise(fx: &AppFixture, id: &str, text: &str, owner: &str) {
    add(fx, id, "premise", &premise_data(text, Some(owner)));
}

fn retire(fx: &AppFixture, id: &str) {
    let base = fx.get(id)["record_id"].clone();
    let request = json!({
        "items": [{
            "body": {"kind": "retirement", "lineage": {"kind": "node", "id": id}},
            "base": base,
        }]
    });

    fx.append_as_user(request)
        .expect("the retirement is accepted");
}

fn fixture_with_two_work_items() -> AppFixture {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    add_work_item(&fx, WORK_ITEM_B, "Second");

    fx
}

// Leitura das respostas e do disco

fn projected(fx: &AppFixture) -> Value {
    fx.project().expect("the projection is accepted")
}

fn refused(fx: &AppFixture) -> Value {
    fx.project().expect_err("the projection is refused")
}

fn projected_file(fx: &AppFixture, name: &str) -> String {
    let bytes = fx.ext().read(&format!("{PROJECTION}/{name}"));

    String::from_utf8(bytes).expect("the projected file is UTF-8")
}

fn first_detail_code(error: &Value) -> &str {
    error["error"]["details"][0]["code"]
        .as_str()
        .expect("the error has a detail code")
}

#[test]
fn it_should_write_one_file_per_work_item() {
    let fx = fixture_with_two_work_items();

    let report = projected(&fx);

    assert_eq!(report["written"], json!([FILE_A, FILE_B]));
    assert!(projected_file(&fx, FILE_A).starts_with(HEADER));
    assert!(projected_file(&fx, FILE_B).starts_with(HEADER));
}

#[test]
fn it_should_report_unchanged_on_a_second_run() {
    let fx = fixture_with_two_work_items();
    projected(&fx);

    let report = projected(&fx);

    assert_eq!(report["unchanged"], json!([FILE_A, FILE_B]));
    assert_eq!(report["written"], json!([]));
}

#[test]
fn it_should_return_the_documented_json_shape() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");

    let report = projected(&fx);

    let mut keys: Vec<&str> = report
        .as_object()
        .expect("the report is an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["dir", "removed", "unchanged", "written"]);
    assert_eq!(report["dir"], json!(".omhl/projection"));
}

#[test]
fn it_should_project_pull_requests_and_work_items() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    add(
        &fx,
        WORK_ITEM_B,
        "pull-request",
        &pull_request_data("Second"),
    );

    let report = projected(&fx);

    assert_eq!(report["written"], json!([FILE_A, FILE_B]));
    assert!(projected_file(&fx, FILE_A).contains("\n- type: work-item\n"));
    assert!(projected_file(&fx, FILE_B).contains("\n- type: pull-request\n"));
}

#[test]
fn it_should_remove_a_file_when_its_work_item_is_retired() {
    let fx = fixture_with_two_work_items();
    projected(&fx);
    retire(&fx, WORK_ITEM_A);

    let report = projected(&fx);

    assert_eq!(report["removed"], json!([FILE_A]));
    assert_eq!(report["unchanged"], json!([FILE_B]));
}

#[test]
fn it_should_create_only_the_directory_and_gitignore_for_an_empty_store() {
    let fx = AppFixture::new();

    let report = projected(&fx);

    assert_eq!(report["written"], json!([]));
    assert_eq!(
        projected_file(&fx, ".gitignore"),
        "# omhl: generated file, do not edit\n*\n"
    );
}

#[test]
fn it_should_refuse_a_project_without_a_root() {
    let fx = AppFixture::without_root();

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("no-project-root"));
}

#[test]
fn it_should_surface_a_symlinked_directory_as_projection_failed() {
    let fx = AppFixture::new();
    fx.ext()
        .dir("elsewhere")
        .symlink(PROJECTION, "../elsewhere");

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("projection-failed"));
    assert_eq!(first_detail_code(&error), "symlink");
}

#[test]
fn it_should_surface_projection_busy() {
    let fx = AppFixture::new();
    fx.ext().dir(PROJECTION);
    let held = fs::File::create(fx.ext().root().join(PROJECTION).join(".lock"))
        .expect("the lock file opens");
    held.try_lock().expect("the test takes the lock");

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("projection-failed"));
    assert_eq!(first_detail_code(&error), "projection-busy");
}

#[test]
fn it_should_surface_not_generated() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    fx.ext()
        .file(&format!("{PROJECTION}/{FILE_A}"), "written by hand\n");

    let error = refused(&fx);

    assert_eq!(error["error"]["code"], json!("projection-failed"));
    assert_eq!(first_detail_code(&error), "not-generated");
    assert_eq!(projected_file(&fx, FILE_A), "written by hand\n");
}

#[test]
fn it_should_produce_the_same_bytes_whatever_the_insertion_order() {
    let forward = AppFixture::new();
    add_work_item(&forward, WORK_ITEM_A, "First");
    add_work_item(&forward, WORK_ITEM_B, "Second");
    add_premise(&forward, "premises.p1", "One", WORK_ITEM_A);
    add_premise(&forward, "premises.p2", "Two", WORK_ITEM_A);
    let backward = AppFixture::new();
    add_work_item(&backward, WORK_ITEM_B, "Second");
    add_work_item(&backward, WORK_ITEM_A, "First");
    add_premise(&backward, "premises.p2", "Two", WORK_ITEM_A);
    add_premise(&backward, "premises.p1", "One", WORK_ITEM_A);

    projected(&forward);
    projected(&backward);

    assert_eq!(
        projected_file(&forward, FILE_A),
        projected_file(&backward, FILE_A)
    );
    assert_eq!(
        projected_file(&forward, FILE_B),
        projected_file(&backward, FILE_B)
    );
}

#[test]
fn it_should_not_write_records() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    add_premise(&fx, "premises.p1", "One", WORK_ITEM_A);
    let verify_before = fx.verify();
    let work_items_before = fx.list("work-item");
    let premises_before = fx.list("premise");

    projected(&fx);

    assert_eq!(fx.verify(), verify_before);
    assert_eq!(fx.list("work-item"), work_items_before);
    assert_eq!(fx.list("premise"), premises_before);
    assert_eq!(fx.verify()["ok"], json!(true));
}

#[test]
fn it_should_exclude_retired_nodes() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    add_premise(&fx, "premises.p1", "Kept", WORK_ITEM_A);
    add_premise(&fx, "premises.p2", "Retired", WORK_ITEM_A);
    retire(&fx, "premises.p2");

    projected(&fx);

    let text = projected_file(&fx, FILE_A);
    assert!(text.contains("### premises.p1"));
    assert!(!text.contains("premises.p2"));
}

#[test]
fn it_should_exclude_a_relation_with_a_retired_endpoint() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    add_premise(&fx, "premises.p1", "Answer.", WORK_ITEM_A);
    add(
        &fx,
        "gaps.g1",
        "gap",
        &json!({
            "question": "Which rule?",
            "context": "Need a rule.",
            "work_item": WORK_ITEM_A,
            "kind": "business",
        }),
    );
    fx.append_as_user(json!({
        "items": [{
            "body": {
                "kind": "relation",
                "relation_type": "answers",
                "from": "premises.p1",
                "to": "gaps.g1",
            }
        }]
    }))
    .expect("the relation is appended");
    retire(&fx, "gaps.g1");

    projected(&fx);

    let text = projected_file(&fx, FILE_A);
    assert!(!text.contains("## Relations"), "{text}");
    assert!(!text.contains("gaps.g1"), "{text}");
}

#[test]
fn it_should_write_work_item_sections_in_documented_order() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    add_premise(&fx, "premises.p1", "Main.", WORK_ITEM_A);
    add(
        &fx,
        "decisions.d1",
        "decision",
        &json!({
            "text": "Decided.",
            "evidence": [{ "source": "docs/a.md", "summary": "Doc." }],
            "discarded": crate::support::omhl::discarded_option(),
            "work_item": WORK_ITEM_A,
        }),
    );
    add(
        &fx,
        "premises.p2",
        "premise",
        &json!({
            "text": "Late.",
            "status": "assumed",
            "kind": "business",
            "origin": "late",
            "work_item": WORK_ITEM_A,
        }),
    );
    add(
        &fx,
        "gaps.g1",
        "gap",
        &json!({
            "question": "Which rule?",
            "context": "Need a rule.",
            "work_item": WORK_ITEM_A,
            "kind": "business",
        }),
    );
    add(
        &fx,
        "divergences.div1",
        "divergence",
        &json!({
            "source_ref": "spec#ac-1",
            "kind": "missing",
            "text": "Missing.",
            "evidence": [{ "source": "spec.md", "summary": "Spec." }],
            "resolution": "open",
            "work_item": WORK_ITEM_A,
        }),
    );
    fx.append_as_user(json!({
        "items": [{
            "body": {
                "kind": "relation",
                "relation_type": "answers",
                "from": "premises.p1",
                "to": "gaps.g1",
            }
        }]
    }))
    .expect("the relation is appended");

    projected(&fx);

    let text = projected_file(&fx, FILE_A);
    assert_eq!(
        text,
        r#"<!-- omhl: generated file, do not edit -->
# First

- id: work-items.a
- type: work-item
- status: open

## Premises

### premises.p1

- status: "assumed"
- text: "Main."

## Late premises

### premises.p2

- kind: "business"
- origin: "late"
- status: "assumed"
- text: "Late."

## Decisions

### decisions.d1

- discarded:
```json
{
  "option": "the other way",
  "reason": "it costs more"
}
```
- evidence:
```json
[
  {
    "source": "docs/a.md",
    "summary": "Doc."
  }
]
```
- text: "Decided."

## Gaps

### gaps.g1

- context: "Need a rule."
- kind: "business"
- question: "Which rule?"

## Divergences

### divergences.div1

- evidence:
```json
[
  {
    "source": "spec.md",
    "summary": "Spec."
  }
]
```
- kind: "missing"
- resolution: "open"
- source_ref: "spec#ac-1"
- text: "Missing."

## Relations

- answers: premises.p1 -> gaps.g1
"#
    );
}

#[test]
fn it_should_keep_premises_of_a_closed_work_item() {
    let project = Project::new("acme");
    let items = vec![
        node_item(
            WORK_ITEM_A,
            "work-item",
            json!({
                "title": "Closed",
                "status": "closed",
                "gate": {
                    "name": "delivery-gate",
                    "passed": true,
                    "chain_head_seq": 1,
                    "snapshot": { "kind": "git-commit", "id": "c81d0e5b7a4f92336e1d8b05a7f4c29e60b13d58" },
                },
            }),
        ),
        node_item(
            "premises.p1",
            "premise",
            premise_data("Kept.", Some(WORK_ITEM_A)),
        ),
    ];
    forge(&project, agent_author(), items);

    let run = run_inproc(&project, &["project"], "");

    assert_eq!(run.stderr, "");
    let text = fs::read_to_string(project.dir().join(PROJECTION).join(FILE_A))
        .expect("closed work-item file is written");
    assert!(text.contains("### premises.p1"), "{text}");
}

#[test]
fn it_should_truncate_a_projected_file_over_256_kib_with_the_marker_and_keep_main_premises() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    add_premise(&fx, "premises.p1", "Main premise.", WORK_ITEM_A);
    let big_text = "x".repeat(2_000);
    let evidence = vec![json!({ "source": "docs", "summary": big_text }); 6];
    let batch: Vec<Value> = (1..=25)
        .map(|n| {
            json!({
                "body": {
                    "kind": "node",
                    "id": format!("decisions.d{n:02}"),
                    "type": "decision",
                    "data": {
                        "text": big_text,
                        "evidence": evidence,
                        "discarded": crate::support::omhl::discarded_option(),
                        "work_item": WORK_ITEM_A,
                    },
                }
            })
        })
        .collect();
    fx.append_as_user(json!({ "items": batch }))
        .expect("decisions batch is appended");

    projected(&fx);

    let text = projected_file(&fx, FILE_A);
    assert!(text.len() <= 256 * 1024, "len={}", text.len());
    assert!(text.ends_with("<!-- omhl: truncated -->\n"), "{text}");
    assert!(text.contains("### premises.p1"), "{text}");
}

#[test]
fn it_should_refuse_a_hand_written_gitignore_as_not_generated() {
    let fx = AppFixture::new();
    fx.ext()
        .file(&format!("{PROJECTION}/.gitignore"), "my rules\n");

    let error = refused(&fx);

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "projection-failed",
                "message": "the projection could not be written",
                "details": [{
                    "path": ".omhl/projection/.gitignore",
                    "code": "not-generated",
                    "message": "the file was not generated by omhl",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_more_than_1100_entries_in_the_projection_directory() {
    let fx = AppFixture::new();
    for index in 0..1_101 {
        fx.ext().file(&format!("{PROJECTION}/e{index:04}.txt"), "");
    }

    let error = refused(&fx);

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "projection-failed",
                "message": "the projection could not be written",
                "details": [{
                    "path": ".omhl/projection",
                    "code": "too-many-entries",
                    "message": "the projection directory cannot be listed",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_to_project_more_than_one_thousand_work_items() {
    let fx = AppFixture::new();
    let items: Vec<Value> = (0..1_001)
        .map(|index| {
            json!({
                "body": {
                    "kind": "node",
                    "id": format!("work-items.w{index:04}"),
                    "type": "work-item",
                    "data": work_item_data(&format!("Work {index:04}")),
                }
            })
        })
        .collect();
    items.chunks(50).for_each(|batch| {
        fx.append_as_user(json!({ "items": batch }))
            .expect("the work-item batch is appended");
    });

    let error = refused(&fx);

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "projection-failed",
                "message": "the projection could not be written",
                "details": [{
                    "path": ".omhl/projection",
                    "code": "too-many-work-items",
                    "message": "there are more work items than the projection allows",
                }],
            }
        })
    );
}

#[cfg(unix)]
#[test]
fn it_should_write_projected_files_as_read_only_0444() {
    use std::os::unix::fs::PermissionsExt;

    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");

    projected(&fx);

    let mode = fs::metadata(fx.ext().root().join(PROJECTION).join(FILE_A))
        .expect("projected file metadata is readable")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o444);
}

#[test]
fn it_should_exclude_checks_and_guidelines() {
    let fx = AppFixture::new();
    add_work_item(&fx, WORK_ITEM_A, "First");
    add(
        &fx,
        "checks.c1",
        "check",
        &check_data("before-commit", "Run c1.", true),
    );
    add(
        &fx,
        "guidelines.g1",
        "guideline",
        &json!({
            "text": "Guideline.",
            "kind": "business",
            "confirmed_by": { "by": "person:ana", "question": "Adopt?", "answer": "Yes." },
        }),
    );

    let report = projected(&fx);

    assert_eq!(report["written"], json!([FILE_A]));
    let text = projected_file(&fx, FILE_A);
    assert!(!text.contains("checks.c1"), "{text}");
    assert!(!text.contains("guidelines.g1"), "{text}");
}

#[test]
fn it_should_exclude_a_shadowed_node_from_the_projection() {
    let project = Project::new("acme");
    let items = vec![
        node_item(WORK_ITEM_A, "work-item", work_item_data("First")),
        node_item(
            "checks.run-tests",
            "premise",
            premise_data("Shadowed.", Some(WORK_ITEM_A)),
        ),
        node_item(
            "premises.kept",
            "premise",
            premise_data("Kept.", Some(WORK_ITEM_A)),
        ),
    ];
    forge(&project, agent_author(), items);

    let run = run_inproc(&project, &["project"], "");

    assert_eq!(run.stderr, "");
    let text = fs::read_to_string(project.dir().join(PROJECTION).join(FILE_A))
        .expect("work-item file is written");
    assert!(text.contains("### premises.kept"), "{text}");
    assert!(!text.contains("### checks.run-tests"), "{text}");
}
