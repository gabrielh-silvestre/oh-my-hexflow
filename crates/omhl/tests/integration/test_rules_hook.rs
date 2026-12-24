//! O hook `subagent-start` injeta as regras de teste nos papéis que escrevem ou revisam teste.

use crate::support;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use omhl::adapters::hook::subagent_start;
use omhl::app::TEST_ROLE_NAMES;
use omhl::ports::workflow::read_workflow;
use omhl::project::{ClaudeEnv, Env};
use omhl::workflow::config::TEST_KEYS;
use serde_json::{Value, json};
use support::git::{commit_marker, git_ok};
use tempfile::TempDir;

/// O prefixo dos agentes do plugin, como o Claude Code os nomeia.
const PLUGIN_PREFIX: &str = "oh-my-hexflow:";
const UNIT: &str = "# Test rule: unit";
const INTEGRATION: &str = "# Test rule: integration";
const E2E: &str = "# Test rule: e2e";
const WRITING: &str = "# Test rule: writing";
const NATIVE_TEXTS: [&str; 4] = [UNIT, INTEGRATION, E2E, WRITING];
const PROJECT_E2E: &str = "# Project e2e rule: run the journeys against staging";
const NO_PLUGIN_ROOT: &str =
    "Warning: the plugin test rules could not be loaded (CLAUDE_PLUGIN_ROOT is not set).";

struct Start {
    code: ExitCode,
    stdout: String,
}

impl Start {
    /// Uma única linha JSON do evento `SubagentStart`; devolve o `additionalContext`.
    fn context(&self) -> String {
        assert_eq!(self.code, ExitCode::SUCCESS);
        assert_eq!(
            self.stdout.matches('\n').count(),
            1,
            "one line: {}",
            self.stdout
        );
        let value: Value = serde_json::from_str(self.stdout.trim_end()).expect("the line is JSON");
        assert_eq!(
            value["hookSpecificOutput"]["hookEventName"],
            json!("SubagentStart")
        );

        value["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .expect("additionalContext is a string")
            .to_owned()
    }
}

struct Project {
    dir: TempDir,
    home: TempDir,
}

impl Project {
    fn new() -> Project {
        Project {
            dir: TempDir::new().expect("project directory is created"),
            home: TempDir::new().expect("home directory is created"),
        }
    }

    fn with_workflow(workflow: &str) -> Project {
        let project = Project::new();
        project.write(".omhl/workflow.toml", workflow.as_bytes());

        project
    }

    fn write(&self, file: &str, bytes: &[u8]) {
        let path = self.dir.path().join(file);
        fs::create_dir_all(path.parent().expect("the file has a parent")).expect("parent");
        fs::write(path, bytes).expect("file is written");
    }

    fn start(&self, agent_type: &str) -> Start {
        self.start_with(agent_type, Some(&plugin_dir()), None)
    }

    fn start_with(
        &self,
        agent_type: &str,
        plugin_root: Option<&Path>,
        language: Option<&str>,
    ) -> Start {
        self.start_in(self.dir.path(), agent_type, plugin_root, language)
    }

    fn start_in(
        &self,
        cwd: &Path,
        agent_type: &str,
        plugin_root: Option<&Path>,
        language: Option<&str>,
    ) -> Start {
        let input = json!({
            "hook_event_name": "SubagentStart",
            "agent_id": "agent-1",
            "agent_type": agent_type,
            "cwd": cwd,
        })
        .to_string();
        let env = Env {
            xdg_data_home: None,
            home: Some(self.home.path().as_os_str()),
            git_index_file: None,
            parent_pid: 1,
            claude_code: true,
            role: None,
            plugin_root: plugin_root.map(Path::as_os_str),
            session: None,
            gh_repo: None,
            claude: ClaudeEnv {
                pid: None,
                plugin_option_language: language.map(Into::into),
                project_dir: None,
                config_dir: Some(self.home.path().join(".claude").into_os_string()),
                managed_settings: None,
            },
        };
        let mut out = Vec::new();

        let outcome = subagent_start(&mut input.as_bytes(), &mut out, &env);

        Start {
            code: outcome.exit,
            stdout: String::from_utf8(out).expect("stdout is UTF-8"),
        }
    }
}

fn plugin_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn missing(context: &str, texts: &[&str]) -> Vec<String> {
    texts
        .iter()
        .filter(|text| !context.contains(*text))
        .map(|text| (*text).to_owned())
        .collect()
}

fn workflow_error_warning(project: &Project, reason: &str) -> String {
    format!(
        "Warning: .omhl/workflow.toml could not be read ({}: {reason}); the native test rules apply.",
        project.dir.path().join(".omhl/workflow.toml").display()
    )
}

// Quais regras entram, por papel e por nível

#[test]
fn it_should_give_the_critic_every_rule_except_the_level_turned_off() {
    let project = Project::with_workflow("version = 1\n\n[tests]\nintegration = \"off\"\n");

    let context = project.start("oh-my-hexflow:critic").context();

    assert_eq!(
        missing(&context, &[UNIT, E2E, WRITING]),
        Vec::<String>::new()
    );
    assert!(!context.contains(INTEGRATION), "{context}");
}

#[test]
fn it_should_give_no_test_rule_to_the_analyst() {
    let project = Project::new();

    let start = project.start("oh-my-hexflow:analyst");

    assert_eq!(
        (start.code, start.stdout),
        (ExitCode::SUCCESS, String::new())
    );
}

#[test]
fn it_should_give_no_test_rule_to_an_agent_named_only_critic() {
    let project = Project::new();

    let start = project.start("critic");

    assert_eq!(
        (start.code, start.stdout),
        (ExitCode::SUCCESS, String::new())
    );
}

#[test]
fn it_should_give_no_test_rule_to_a_role_of_another_plugin() {
    let project = Project::new();

    let start = project.start("oh-my-claudecode:critic");

    assert_eq!(
        (start.code, start.stdout),
        (ExitCode::SUCCESS, String::new())
    );
}

#[test]
fn it_should_leave_out_the_text_of_each_level_turned_off_for_each_test_role() {
    let roles: Vec<String> = TEST_ROLE_NAMES
        .iter()
        .map(|name| format!("{PLUGIN_PREFIX}{name}"))
        .collect();

    let leaked: Vec<(&str, &str)> = TEST_KEYS
        .iter()
        .flat_map(|key| roles.iter().map(move |role| (*key, role.as_str())))
        .filter(|(key, role)| {
            let project =
                Project::with_workflow(&format!("version = 1\n\n[tests]\n{key} = \"off\"\n"));
            project
                .start(role)
                .context()
                .contains(&format!("# Test rule: {key}"))
        })
        .collect();

    assert_eq!(leaked, Vec::<(&str, &str)>::new());
}

#[test]
fn it_should_give_the_project_text_instead_of_the_native_text_for_a_replaced_level() {
    let project = Project::with_workflow("version = 1\n\n[tests]\ne2e = \".omhl/tests/e2e.md\"\n");
    project.write(".omhl/tests/e2e.md", PROJECT_E2E.as_bytes());

    let context = project.start("oh-my-hexflow:planner").context();

    assert!(context.contains(PROJECT_E2E), "{context}");
    assert!(!context.contains(E2E), "{context}");
}

#[test]
fn it_should_read_the_native_texts_from_the_plugin_root() {
    let project = Project::new();
    let plugin = TempDir::new().expect("plugin directory is created");
    let rules = plugin.path().join("skills/test-guidelines");
    fs::create_dir_all(&rules).expect("rules directory is created");
    for key in TEST_KEYS {
        fs::write(
            rules.join(format!("{key}.md")),
            format!("# Fake {key} rule\n"),
        )
        .expect("rule is written");
    }

    let context = project
        .start_with("oh-my-hexflow:code-reviewer", Some(plugin.path()), None)
        .context();

    assert_eq!(
        context,
        "# Fake unit rule\n\n# Fake integration rule\n\n# Fake e2e rule\n\n# Fake writing rule"
    );
}

#[test]
fn it_should_put_the_language_line_first_and_the_rules_in_level_order() {
    let project = Project::new();

    let context = project
        .start_with("oh-my-hexflow:critic", Some(&plugin_dir()), Some("pt-BR"))
        .context();

    let positions: Vec<usize> = ["pt-BR", UNIT, INTEGRATION, E2E, WRITING]
        .iter()
        .map(|text| context.find(text).expect("the text is in the context"))
        .collect();
    let mut sorted = positions.clone();
    sorted.sort_unstable();
    assert_eq!(positions, sorted, "{context}");
}

// Caso 1: `workflow.toml` ilegível

#[test]
fn it_should_give_the_native_rules_and_a_warning_naming_an_unknown_tests_key() {
    let project = Project::with_workflow("version = 1\n\n[tests]\nsmoke = \"off\"\n");

    let context = project.start("oh-my-hexflow:critic").context();

    assert_eq!(missing(&context, &NATIVE_TEXTS), Vec::<String>::new());
    assert!(
        context.ends_with(&workflow_error_warning(
            &project,
            "tests.smoke is not a known key; use unit, integration, e2e or writing"
        )),
        "{context}"
    );
}

#[test]
fn it_should_give_every_native_rule_and_a_warning_when_another_section_is_invalid() {
    let project = Project::with_workflow(
        "version = 1\n\n[tests]\nintegration = \"off\"\n\n[unknown]\nkey = 1\n",
    );

    let context = project.start("oh-my-hexflow:critic").context();

    assert_eq!(missing(&context, &NATIVE_TEXTS), Vec::<String>::new());
    let reason = read_workflow(project.dir.path())
        .expect_err("the workflow file is refused")
        .message;
    assert!(
        reason.ends_with("not a valid workflow file at line 6, column 2"),
        "{reason}"
    );
    assert!(
        context.ends_with(&format!(
            "Warning: .omhl/workflow.toml could not be read ({reason}); the native test rules apply."
        )),
        "{context}"
    );
}

#[test]
fn it_should_give_the_native_rules_without_a_warning_when_the_workflow_file_is_absent() {
    let project = Project::new();

    let context = project.start("oh-my-hexflow:critic").context();

    assert_eq!(missing(&context, &NATIVE_TEXTS), Vec::<String>::new());
    assert!(!context.contains("Warning:"), "{context}");
}

#[test]
fn it_should_give_the_analyst_no_rule_and_no_warning_with_an_invalid_workflow_file() {
    let project = Project::with_workflow("version = 1\n\n[tests]\nsmoke = \"off\"\n");

    let start = project.start("oh-my-hexflow:analyst");

    assert_eq!(
        (start.code, start.stdout),
        (ExitCode::SUCCESS, String::new())
    );
}

#[test]
fn it_should_give_the_native_rule_when_a_parent_folder_links_outside_the_repository() {
    let project =
        Project::with_workflow("version = 1\n\n[tests]\ne2e = \".omhl/tests/out/e2e.md\"\n");
    let outside = TempDir::new().expect("outside directory is created");
    fs::write(outside.path().join("e2e.md"), PROJECT_E2E).expect("outside rule is written");
    fs::create_dir_all(project.dir.path().join(".omhl/tests")).expect("tests folder");
    symlink(outside.path(), project.dir.path().join(".omhl/tests/out")).expect("symlink");

    let context = project.start("oh-my-hexflow:critic").context();

    assert!(context.contains(E2E), "{context}");
    assert!(!context.contains(PROJECT_E2E), "{context}");
    assert!(
        context.ends_with(&workflow_error_warning(
            &project,
            "tests.e2e: the file .omhl/tests/out/e2e.md does not exist or is not a regular file inside the repository"
        )),
        "{context}"
    );
}

#[test]
fn it_should_give_the_native_rule_when_a_parent_folder_links_into_the_git_folder() {
    let project =
        Project::with_workflow("version = 1\n\n[tests]\nunit = \".omhl/tests/g/config\"\n");
    project.write(
        ".git/config",
        b"[remote] url = https://token@example.com/x.git\n",
    );
    fs::create_dir_all(project.dir.path().join(".omhl/tests")).expect("tests folder");
    symlink("../../.git", project.dir.path().join(".omhl/tests/g")).expect("symlink");

    let context = project.start("oh-my-hexflow:critic").context();

    assert!(context.contains(UNIT), "{context}");
    assert!(!context.contains("token@example.com"), "{context}");
    assert!(
        context.ends_with(&workflow_error_warning(
            &project,
            "tests.unit: the file .omhl/tests/g/config does not exist or is not a regular file inside the repository"
        )),
        "{context}"
    );
}

// A pasta da política: o checkout principal do repositório

#[test]
fn it_should_read_the_main_workflow_file_from_a_subdirectory() {
    let project = Project::with_workflow("version = 1\n\n[tests]\nunit = \"off\"\n");
    commit_marker(project.dir.path());
    let subdir = project.dir.path().join("src/deep");
    fs::create_dir_all(&subdir).expect("subdirectory is created");

    let context = project
        .start_in(&subdir, "oh-my-hexflow:critic", Some(&plugin_dir()), None)
        .context();

    assert!(!context.contains(UNIT), "{context}");
    assert!(context.contains(INTEGRATION), "{context}");
}

#[test]
fn it_should_read_the_main_checkout_workflow_file_from_a_linked_worktree() {
    let project = Project::with_workflow("version = 1\n\n[tests]\nunit = \"off\"\n");
    commit_marker(project.dir.path());
    let scratch = TempDir::new().expect("scratch directory is created");
    let linked = scratch.path().join("wt");
    git_ok(
        project.dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/x",
            linked.to_str().expect("utf-8"),
        ],
    );
    fs::write(
        linked.join(".omhl/workflow.toml"),
        "version = 1\n\n[tests]\nintegration = \"off\"\n",
    )
    .expect("branch workflow is written");

    let context = project
        .start_in(&linked, "oh-my-hexflow:critic", Some(&plugin_dir()), None)
        .context();

    assert!(!context.contains(UNIT), "{context}");
    assert!(context.contains(INTEGRATION), "{context}");
}

// Caso 2: arquivo de substituição ilegível na injeção

#[test]
fn it_should_fall_back_to_the_native_text_of_an_unreadable_replacement_and_keep_the_other_levels() {
    let project = Project::with_workflow(
        "version = 1\n\n[tests]\nunit = \"off\"\ne2e = \".omhl/tests/e2e.md\"\n",
    );
    project.write(".omhl/tests/e2e.md", &[0xff, 0xfe, 0x00]);

    let context = project.start("oh-my-hexflow:code-reviewer").context();

    assert_eq!(
        missing(&context, &[INTEGRATION, E2E, WRITING]),
        Vec::<String>::new()
    );
    assert!(!context.contains(UNIT), "{context}");
    assert!(
        context.ends_with(
            "Warning: the test rule file .omhl/tests/e2e.md of tests.e2e could not be read; the native e2e rule applies."
        ),
        "{context}"
    );
}

#[test]
fn it_should_treat_a_removed_replacement_as_an_unreadable_workflow_file() {
    let project = Project::with_workflow(
        "version = 1\n\n[tests]\nunit = \"off\"\ne2e = \".omhl/tests/e2e.md\"\n",
    );

    let context = project.start("oh-my-hexflow:code-reviewer").context();

    assert_eq!(missing(&context, &NATIVE_TEXTS), Vec::<String>::new());
    assert!(
        context.ends_with(&workflow_error_warning(
            &project,
            "tests.e2e: the file .omhl/tests/e2e.md does not exist or is not a regular file inside the repository"
        )),
        "{context}"
    );
}

// Caso 3: regras do plugin ausentes

#[test]
fn it_should_give_the_language_the_project_text_and_a_warning_without_the_plugin_root() {
    let project = Project::with_workflow("version = 1\n\n[tests]\ne2e = \".omhl/tests/e2e.md\"\n");
    project.write(".omhl/tests/e2e.md", PROJECT_E2E.as_bytes());

    let context = project
        .start_with("oh-my-hexflow:planner", None, Some("pt-BR"))
        .context();

    let parts: Vec<&str> = context.split("\n\n").collect();
    assert_eq!(parts.len(), 3, "{context}");
    assert!(parts[0].contains("\"pt-BR\""), "{context}");
    assert_eq!(&parts[1..], [PROJECT_E2E, NO_PLUGIN_ROOT]);
}

#[test]
fn it_should_warn_when_a_native_text_cannot_be_read() {
    let project = Project::new();
    let plugin = TempDir::new().expect("plugin directory is created");
    let rules = plugin.path().join("skills/test-guidelines");
    fs::create_dir_all(&rules).expect("rules directory is created");
    for key in TEST_KEYS.into_iter().filter(|key| *key != "writing") {
        fs::write(
            rules.join(format!("{key}.md")),
            format!("# Fake {key} rule\n"),
        )
        .expect("rule is written");
    }

    let context = project
        .start_with("oh-my-hexflow:critic", Some(plugin.path()), None)
        .context();

    let warning = context.rsplit("\n\n").next().unwrap_or_default();
    assert!(
        warning.starts_with(&format!(
            "Warning: the plugin test rules could not be loaded (cannot read {}: ",
            rules.join("writing.md").display()
        )) && warning.ends_with(")."),
        "{context}"
    );
}
