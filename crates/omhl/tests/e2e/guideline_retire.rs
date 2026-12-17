use crate::support;

use std::fs;

use serde_json::{Value, json};
use support::child::{Cmd, omhl_json};
use support::ext::ExtTree;
use support::git::publish_origin_main;
use support::guideline_retire::{BRIEF, REASON, TONE, no_destination_warning};
use support::project::Project;

// Linha de comando

const TONE_TOML: &str = "kind = \"business\"\ntext = \"Keep every answer brief\"\n";
const BRIEF_TOML: &str = "kind = \"business\"\ntext = \"Be concise\"\n";

fn omhl_in(project: &Project, args: &[&str]) -> Cmd {
    omhl_json(args).cwd(project.dir()).xdg(project.xdg())
}

/// Projeto com as diretivas `tone` e `brief` já carregadas; os arquivos seguem na árvore.
fn loaded_project() -> Project {
    let project = Project::new("acme");
    ExtTree::at(project.dir())
        .guideline("tone", TONE_TOML)
        .guideline("brief", BRIEF_TOML);
    let loaded = omhl_in(&project, &["load"]).run();
    assert_eq!(loaded.code, Some(0), "load stderr: {}", loaded.stderr);

    project
}

fn json_line(text: &str) -> Value {
    serde_json::from_str(text.trim_end()).expect("the line is JSON")
}

#[test]
fn it_should_retire_a_guideline_with_its_successor_from_the_command_line() {
    let project = loaded_project();
    fs::remove_file(project.dir().join(".omhl/guidelines/tone.toml"))
        .expect("the guideline file is removed");
    publish_origin_main(project.dir());

    let output = omhl_in(
        &project,
        &[
            "guideline",
            "retire",
            TONE,
            "--by",
            BRIEF,
            "--reason",
            REASON,
        ],
    )
    .run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(
        json_line(&output.stdout),
        json!({ "retired": TONE, "superseded_by": BRIEF, "reason": REASON })
    );
}

fn get_guideline(project: &Project, id: &str) -> Value {
    let output = omhl_in(project, &["get", id]).run();
    assert_eq!(output.code, Some(0), "get stderr: {}", output.stderr);
    json_line(&output.stdout)
}

#[test]
fn it_should_retire_from_the_command_line_while_the_toml_file_exists() {
    let project = loaded_project();
    publish_origin_main(project.dir());

    let output = omhl_in(&project, &["guideline", "retire", TONE, "--reason", REASON]).run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(
        json_line(&output.stdout),
        json!({
            "retired": TONE,
            "superseded_by": null,
            "reason": REASON,
            "warnings": no_destination_warning(),
        })
    );
    assert_eq!(
        get_guideline(&project, TONE)["node"]["data"]["force"],
        json!("retired")
    );
}

#[test]
fn it_should_retire_a_guideline_in_default_text_when_the_file_is_gone_but_origin_main_was_not_pushed()
 {
    let project = loaded_project();
    fs::remove_file(project.dir().join(".omhl/guidelines/tone.toml"))
        .expect("the guideline file is removed");

    let output = support::child::omhl(&["guideline", "retire", TONE, "--reason", REASON])
        .cwd(project.dir())
        .xdg(project.xdg())
        .run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(output.stderr, "");
    assert_eq!(
        output.stdout.trim_end(),
        format!(
            "⚠ guideline retire · retired {TONE} · 1 warning\n  reason: {REASON}\n- warning · retired-without-destination · nothing took the place of the guideline"
        )
    );
    assert_eq!(
        get_guideline(&project, TONE)["node"]["data"]["force"],
        json!("retired")
    );
}

// Raiz do omhl em `sub/` de um repositório git

const MANUAL_CHECK_TOML: &str =
    "blocking = true\nhow = \"Review by hand\"\n\n[when]\nevent = \"before-commit\"\n";

/// Repositório git na pasta do projeto com a raiz do omhl em `sub/`, com `rel` carregado.
fn nested_root_with(rel: &str, toml: &str) -> (Project, std::path::PathBuf) {
    let project = Project::new("acme");
    let sub = project.dir().join("sub");
    fs::create_dir_all(&sub).expect("the nested root is created");
    fs::copy(project.dir().join(".omhl.toml"), sub.join(".omhl.toml"))
        .expect("the marker is copied");
    ExtTree::at(&sub).file(rel, toml);
    let loaded = omhl_json(&["load"]).cwd(&sub).xdg(project.xdg()).run();
    assert_eq!(loaded.code, Some(0), "load stderr: {}", loaded.stderr);

    (project, sub)
}

fn retire_in(project: &Project, sub: &std::path::Path, args: &[&str]) -> Value {
    let output = omhl_json(args).cwd(sub).xdg(project.xdg()).run();
    if output.code == Some(0) {
        return json!("retired");
    }

    json_line(&output.stderr)["error"]["code"].clone()
}

#[test]
fn it_should_retire_a_guideline_under_a_nested_root_while_origin_main_has_the_file() {
    let (project, sub) = nested_root_with(".omhl/guidelines/tone.toml", TONE_TOML);
    publish_origin_main(project.dir());
    fs::remove_file(sub.join(".omhl/guidelines/tone.toml")).expect("the file is removed");

    let code = retire_in(
        &project,
        &sub,
        &["guideline", "retire", TONE, "--reason", REASON],
    );

    assert_eq!(code, json!("retired"));
    let get = omhl_json(&["get", TONE]).cwd(&sub).xdg(project.xdg()).run();
    assert_eq!(get.code, Some(0), "get stderr: {}", get.stderr);
    assert_eq!(
        json_line(&get.stdout)["node"]["data"]["force"],
        json!("retired")
    );
}

#[test]
fn it_should_retire_a_guideline_under_a_nested_root_when_the_file_is_gone_everywhere() {
    let (project, sub) = nested_root_with(".omhl/guidelines/tone.toml", TONE_TOML);
    fs::remove_file(sub.join(".omhl/guidelines/tone.toml")).expect("the file is removed");
    publish_origin_main(project.dir());

    let code = retire_in(
        &project,
        &sub,
        &["guideline", "retire", TONE, "--reason", REASON],
    );

    assert_eq!(code, json!("retired"));
}

#[test]
fn it_should_refuse_a_check_retire_under_a_nested_root_while_origin_main_has_the_file() {
    let (project, sub) = nested_root_with(".omhl/checks/gate.toml", MANUAL_CHECK_TOML);
    publish_origin_main(project.dir());
    fs::remove_file(sub.join(".omhl/checks/gate.toml")).expect("the file is removed");

    let code = retire_in(
        &project,
        &sub,
        &["check", "retire", "checks.gate", "--owner-override"],
    );

    assert_eq!(code, json!("check-not-orphaned"));
}

#[test]
fn it_should_retire_a_check_under_a_nested_root_when_the_file_is_gone_everywhere() {
    let (project, sub) = nested_root_with(".omhl/checks/gate.toml", MANUAL_CHECK_TOML);
    fs::remove_file(sub.join(".omhl/checks/gate.toml")).expect("the file is removed");
    publish_origin_main(project.dir());

    let code = retire_in(
        &project,
        &sub,
        &["check", "retire", "checks.gate", "--owner-override"],
    );

    assert_eq!(code, json!("retired"));
}

#[test]
fn it_should_read_the_reason_and_the_destination_after_a_check_takes_the_place_of_a_guideline() {
    let project = loaded_project();
    ExtTree::at(project.dir()).check(
        "lint",
        "blocking = true\nhow = \"Run lint\"\n\n[when]\nevent = \"before-commit\"\n",
    );
    let loaded = omhl_in(&project, &["load"]).run();
    assert_eq!(loaded.code, Some(0), "load stderr: {}", loaded.stderr);

    let retired = omhl_in(
        &project,
        &[
            "guideline",
            "retire",
            TONE,
            "--by",
            "checks.lint",
            "--reason",
            REASON,
        ],
    )
    .run();
    let json = omhl_in(&project, &["get", TONE]).run();
    let text = support::child::omhl(&["get", TONE])
        .cwd(project.dir())
        .xdg(project.xdg())
        .run();

    assert_eq!(retired.code, Some(0), "stderr: {}", retired.stderr);
    let response = json_line(&json.stdout);
    assert_eq!(
        (
            &response["node"]["data"]["retirement_reason"],
            &response["superseded_by"]
        ),
        (&json!(REASON), &json!("checks.lint"))
    );
    assert!(
        text.stdout
            .contains(&format!("  retirement_reason: {REASON}")),
        "{}",
        text.stdout
    );
    assert!(
        text.stdout.contains("  superseded_by: checks.lint"),
        "{}",
        text.stdout
    );
}

#[test]
fn it_should_tell_the_next_step_when_the_reason_is_missing() {
    let project = loaded_project();

    let output = support::child::omhl(&["guideline", "retire", TONE])
        .cwd(project.dir())
        .xdg(project.xdg())
        .run();

    assert_eq!(output.code, Some(1));
    assert!(
        output.stderr.contains("retirement-reason-required"),
        "{}",
        output.stderr
    );
    assert!(
        output.stderr.contains("Next: ask the owner"),
        "{}",
        output.stderr
    );
}
