//! Jornadas das regras de teste pelo binário real: o hook `subagent-start` e o `omhl spec validate` (CMP-008, CA-007).

use crate::spec_validate::{Fixture, assert_text_refusal};
use crate::support;

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use support::child::omhl;
use tempfile::TempDir;

const UNIT: &str = "# Test rule: unit";
const INTEGRATION: &str = "# Test rule: integration";
const E2E: &str = "# Test rule: e2e";
const WRITING: &str = "# Test rule: writing";
const PROJECT_E2E: &str = "# Project e2e rule: run the journeys against staging";
const CONFIG_WARNING: &str = "Warning: .omhl/workflow.toml could not be read (";

/// Inicia o agente pelo hook real e devolve o `additionalContext` da única linha JSON.
fn start_agent(project: &Path, agent_type: &str) -> String {
    let home = TempDir::new().expect("home directory is created");
    let event = json!({
        "hook_event_name": "SubagentStart",
        "agent_id": "agent-1",
        "agent_type": agent_type,
        "cwd": project,
    })
    .to_string();

    let output = omhl(&["hook", "subagent-start"])
        .cwd(project)
        .env("HOME", home.path())
        .env(
            "CLAUDE_PLUGIN_ROOT",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        )
        .stdin(event)
        .run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(output.stdout.matches('\n').count(), 1, "one line");
    let value: Value = serde_json::from_str(output.stdout.trim_end()).expect("the line is JSON");
    value["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string")
        .to_owned()
}

fn write(root: &Path, file: &str, content: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().expect("the file has a parent")).expect("parent");
    fs::write(path, content).expect("file is written");
}

#[test]
fn it_should_give_the_critic_every_native_rule_when_the_project_declares_no_tests_table() {
    let project = TempDir::new().expect("project directory is created");
    write(project.path(), ".omhl/workflow.toml", "version = 1\n");

    let context = start_agent(project.path(), "oh-my-hexflow:critic");

    for heading in [UNIT, INTEGRATION, E2E, WRITING] {
        assert!(context.contains(heading), "{heading} in:\n{context}");
    }
    assert!(!context.contains("Warning:"), "{context}");
}

#[test]
fn it_should_give_the_code_reviewer_only_the_levels_the_project_keeps_on() {
    let project = TempDir::new().expect("project directory is created");
    write(
        project.path(),
        ".omhl/workflow.toml",
        "version = 1\n\n[tests]\nunit = \"off\"\ne2e = \".omhl/tests/e2e.md\"\n",
    );
    write(project.path(), ".omhl/tests/e2e.md", PROJECT_E2E);

    let context = start_agent(project.path(), "oh-my-hexflow:code-reviewer");

    assert!(context.contains(INTEGRATION), "{context}");
    assert!(context.contains(PROJECT_E2E), "{context}");
    assert!(!context.contains(UNIT), "{context}");
    assert!(!context.contains(E2E), "{context}");
}

#[test]
fn it_should_refuse_an_unknown_tests_key_and_still_start_the_critic_with_the_native_rules() {
    let fixture = Fixture::new();
    write(
        &fixture.main_dir(),
        ".omhl/workflow.toml",
        "version = 1\n\n[tests]\nsmoke = \"off\"\n",
    );

    let refusal = fixture.validate_text_from(&fixture.main_dir());
    let context = start_agent(&fixture.main_dir(), "oh-my-hexflow:critic");

    assert_text_refusal(&refusal, &["tests.smoke"]);
    for heading in [UNIT, INTEGRATION, E2E, WRITING] {
        assert!(context.contains(heading), "{heading} in:\n{context}");
    }
    let warning = context
        .lines()
        .find(|line| line.starts_with(CONFIG_WARNING))
        .unwrap_or_else(|| panic!("a config warning in:\n{context}"));
    assert!(warning.contains("tests.smoke"), "{warning}");
    assert!(
        warning.ends_with("); the native test rules apply."),
        "{warning}"
    );
}
