use crate::support;

use serde_json::{Value, json};
use support::child::omhl_json;
use support::delivery_gate::CI_GREEN;
use support::git::git_ok;
use support::omhl::{RUN_TESTS, typed_work_item_data};
use support::project::Project;

const W1: &str = "work-items.w1";
const INVENTED_NATIVE: &str = "checks.native-from-the-future";
const BASE_LABELS: [&str; 3] = [
    "no-open-contradiction",
    "decisions-anchored",
    "anchors-confirmed",
];

/// A superfície que o guard exige vazia de nativo.
struct Surfaces {
    labels: Vec<String>,
}

fn json_line(text: &str) -> Value {
    serde_json::from_str(text.trim_end()).expect("the line is JSON")
}

fn surfaces(project: &Project) -> Surfaces {
    let run = |args: &[&str], stdin: &str| {
        let output = omhl_json(args)
            .cwd(project.dir())
            .xdg(project.xdg())
            .stdin(stdin)
            .run();
        assert_eq!(output.code, Some(0), "{args:?}: {}", output.stderr);

        json_line(&output.stdout)
    };
    run(&["append"], &open_work_item_request());
    let gate = run(&["gate-delivery", W1], "");
    Surfaces {
        labels: gate["questions"]
            .as_array()
            .expect("the gate lists its questions")
            .iter()
            .map(|question| question["label"].as_str().expect("a label").to_owned())
            .collect(),
    }
}

fn open_work_item_request() -> String {
    json!({ "items": [{ "body": {
        "kind": "node", "id": W1, "type": "work-item", "data": typed_work_item_data("t"),
    } }] })
    .to_string()
}

/// Os asserts do projeto sem configuração: vazio é a prova; cada item é um motivo de falha.
fn violations(surfaces: &Surfaces) -> Vec<String> {
    let mut found = Vec::new();
    if surfaces.labels != BASE_LABELS {
        found.push(format!("gate-delivery asks {:?}", surfaces.labels));
    }

    found
}

fn has(found: &[String], reason: &str) -> bool {
    found.iter().any(|violation| violation.starts_with(reason))
}

fn enabling(ids: &[&str]) -> Surfaces {
    let project = Project::with_git("acme");
    project.enable_natives(ids);
    git_ok(project.dir(), &["add", "-A"]);
    git_ok(project.dir(), &["commit", "-q", "-m", "enable the natives"]);

    surfaces(&project)
}

// CMP-014: o projeto sem configuração

#[test]
fn it_should_ask_no_native_check_question_in_a_project_without_configuration() {
    let project = Project::with_git("acme");

    let found = violations(&surfaces(&project));

    assert_eq!(found, Vec::<String>::new());
}

// CA-014: os mesmos asserts falham com cada variante

#[test]
fn it_should_flag_the_gate_when_run_tests_or_ci_green_is_enabled() {
    for id in [RUN_TESTS, CI_GREEN] {
        let found = violations(&enabling(&[id]));

        assert!(has(&found, "gate-delivery asks"), "{id}: {found:?}");
    }
}

#[test]
fn it_should_flag_a_question_of_a_native_id_that_does_not_exist() {
    let project = Project::with_git("acme");
    let clean = surfaces(&project);
    let mut labels = clean.labels;
    labels.push(INVENTED_NATIVE.to_owned());
    let invented = Surfaces { labels };

    let found = violations(&invented);

    assert!(has(&found, "gate-delivery asks"), "{found:?}");
}
