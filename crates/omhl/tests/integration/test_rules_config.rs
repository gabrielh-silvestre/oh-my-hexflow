//! A tabela `[tests]` do `.omhl/workflow.toml`, lida pelo leitor estrito que os comandos usam.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use omhl::ports::workflow::read_workflow;
use omhl::project::ProjectError;
use omhl::workflow::config::{TestRule, TestsConfig, parse_workflow};
use tempfile::TempDir;

const ERROR_CODE: &str = "invalid-workflow-config";
const BARE_WORKFLOW_PATH: &str = ".omhl/workflow.toml";

fn project(workflow: &str, files: &[&str]) -> TempDir {
    let root = TempDir::new().expect("project directory is created");
    fs::create_dir_all(root.path().join(".omhl")).expect(".omhl is created");
    fs::write(root.path().join(BARE_WORKFLOW_PATH), workflow).expect("workflow.toml is written");
    for file in files {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().expect("the file has a parent")).expect("parent");
        fs::write(path, "# Project rule\n").expect("replacement file is written");
    }

    root
}

fn loaded(root: &TempDir) -> TestsConfig {
    read_workflow(root.path())
        .expect("the workflow file is accepted")
        .tests
}

fn refusal(root: &TempDir) -> ProjectError {
    read_workflow(root.path()).expect_err("the workflow file is refused")
}

fn bare_parse(workflow: &str) -> Result<TestsConfig, ProjectError> {
    parse_workflow(Path::new(BARE_WORKFLOW_PATH), workflow.as_bytes()).map(|config| config.tests)
}

fn assert_names(error: &ProjectError, parts: &[&str]) {
    assert_eq!(error.code, ERROR_CODE);
    for part in parts {
        assert!(error.message.contains(part), "{part} in: {}", error.message);
    }
}

#[test]
fn it_should_load_the_four_levels_as_native_without_a_tests_table() {
    let root = project("version = 1\n", &[]);

    let tests = loaded(&root);

    assert_eq!(tests, TestsConfig::default());
}

#[test]
fn it_should_load_levels_turned_off_and_a_replaced_level_with_their_shape() {
    let root = project(
        "version = 1\n\n[tests]\nunit = \"off\"\nwriting = \"off\"\ne2e = \".omhl/tests/e2e.md\"\n",
        &[".omhl/tests/e2e.md"],
    );

    let tests = loaded(&root);

    assert_eq!(
        tests,
        TestsConfig {
            unit: TestRule::Off,
            integration: TestRule::Native,
            e2e: TestRule::Project(".omhl/tests/e2e.md".to_owned()),
            writing: TestRule::Off,
        }
    );
}

#[test]
fn it_should_accept_native_written_out_for_each_level() {
    let root = project(
        "version = 1\n\n[tests]\nunit = \"native\"\nintegration = \"native\"\ne2e = \"native\"\nwriting = \"native\"\n",
        &[],
    );

    let tests = loaded(&root);

    assert_eq!(tests, TestsConfig::default());
}

#[test]
fn it_should_accept_off_for_each_level() {
    let root = project(
        "version = 1\n\n[tests]\nunit = \"off\"\nintegration = \"off\"\ne2e = \"off\"\nwriting = \"off\"\n",
        &[],
    );

    let tests = loaded(&root);

    assert_eq!(
        tests,
        TestsConfig {
            unit: TestRule::Off,
            integration: TestRule::Off,
            e2e: TestRule::Off,
            writing: TestRule::Off,
        }
    );
}

#[test]
fn it_should_accept_a_project_file_for_each_level() {
    let root = project(
        "version = 1\n\n[tests]\nunit = \"rules/unit.md\"\nintegration = \"rules/integration.md\"\ne2e = \"rules/e2e.md\"\nwriting = \"rules/writing.md\"\n",
        &[
            "rules/unit.md",
            "rules/integration.md",
            "rules/e2e.md",
            "rules/writing.md",
        ],
    );

    let tests = loaded(&root);

    assert_eq!(
        tests,
        TestsConfig {
            unit: TestRule::Project("rules/unit.md".to_owned()),
            integration: TestRule::Project("rules/integration.md".to_owned()),
            e2e: TestRule::Project("rules/e2e.md".to_owned()),
            writing: TestRule::Project("rules/writing.md".to_owned()),
        }
    );
}

#[test]
fn it_should_refuse_a_replacement_path_that_climbs_out_of_the_repository() {
    let root = project("version = 1\n\n[tests]\ne2e = \"../outside.md\"\n", &[]);

    let error = refusal(&root);

    assert_names(&error, &["tests.e2e", "../outside.md"]);
}

#[test]
fn it_should_refuse_a_rooted_replacement_path() {
    let root = project("version = 1\n\n[tests]\nunit = \"/etc/rules.md\"\n", &[]);

    let error = refusal(&root);

    assert_names(&error, &["tests.unit", "/etc/rules.md"]);
}

#[test]
fn it_should_refuse_an_unknown_key_inside_the_tests_table() {
    let root = project("version = 1\n\n[tests]\nsmoke = \"off\"\n", &[]);

    let error = refusal(&root);

    assert_names(&error, &["tests.smoke"]);
}

#[test]
fn it_should_refuse_a_value_that_is_not_a_string() {
    let root = project("version = 1\n\n[tests]\nwriting = 3\n", &[]);

    let error = refusal(&root);

    assert_names(&error, &["tests.writing"]);
}

#[test]
fn it_should_refuse_a_replacement_file_that_does_not_exist() {
    let root = project(
        "version = 1\n\n[tests]\nintegration = \".omhl/tests/integration.md\"\n",
        &[],
    );

    let error = refusal(&root);

    assert_eq!(
        (error.code, error.message),
        (
            ERROR_CODE,
            format!(
                "{}: tests.integration: the file .omhl/tests/integration.md does not exist or is not a regular file inside the repository",
                root.path().join(BARE_WORKFLOW_PATH).display()
            )
        )
    );
}

#[test]
fn it_should_not_refuse_a_missing_file_when_only_parsing_a_bare_path() {
    let workflow = "version = 1\n\n[tests]\ne2e = \".omhl/tests/missing-e2e.md\"\n";

    let tests = bare_parse(workflow);

    assert_eq!(
        tests.map(|tests| tests.e2e),
        Ok(TestRule::Project(".omhl/tests/missing-e2e.md".to_owned()))
    );
}

#[test]
fn it_should_not_refuse_a_missing_file_when_only_parsing_an_absolute_path() {
    let root = TempDir::new().expect("project directory is created");
    let workflow = "version = 1\n\n[tests]\ne2e = \".omhl/tests/missing-e2e.md\"\n";

    let tests = parse_workflow(&root.path().join(BARE_WORKFLOW_PATH), workflow.as_bytes());

    assert_eq!(
        tests.map(|config| config.tests.e2e),
        Ok(TestRule::Project(".omhl/tests/missing-e2e.md".to_owned()))
    );
}

#[test]
fn it_should_refuse_an_empty_path_when_only_parsing() {
    let workflow = "version = 1\n\n[tests]\nwriting = \"\"\n";

    let error = bare_parse(workflow).expect_err("the workflow file is refused");

    assert_names(&error, &["tests.writing"]);
}

#[test]
fn it_should_refuse_a_rooted_path_when_the_workflow_path_is_bare() {
    let workflow = "version = 1\n\n[tests]\nunit = \"/etc/rules.md\"\n";

    let error = bare_parse(workflow).expect_err("the workflow file is refused");

    assert_names(&error, &["tests.unit", "/etc/rules.md"]);
}

#[test]
fn it_should_refuse_a_climbing_path_when_the_workflow_path_is_bare() {
    let workflow = "version = 1\n\n[tests]\ne2e = \"../outside.md\"\n";

    let error = bare_parse(workflow).expect_err("the workflow file is refused");

    assert_names(&error, &["tests.e2e", "../outside.md"]);
}

#[test]
fn it_should_refuse_a_git_component_in_any_position_and_case_when_only_parsing() {
    let paths = [".git/config", "vendor/lib/.git/config", ".GIT/config"];

    let accepted: Vec<&str> = paths
        .into_iter()
        .filter(|path| bare_parse(&format!("version = 1\n\n[tests]\nunit = \"{path}\"\n")).is_ok())
        .collect();

    assert_eq!(accepted, Vec::<&str>::new());
}

#[test]
fn it_should_refuse_a_replacement_file_that_is_itself_a_symlink() {
    let root = project(
        "version = 1\n\n[tests]\ne2e = \".omhl/tests/link.md\"\n",
        &["docs/rule.md"],
    );
    fs::create_dir_all(root.path().join(".omhl/tests")).expect("tests folder");
    symlink(
        "../../docs/rule.md",
        root.path().join(".omhl/tests/link.md"),
    )
    .expect("symlink");

    let error = refusal(&root);

    assert_names(&error, &["tests.e2e", ".omhl/tests/link.md"]);
}

#[test]
fn it_should_refuse_a_replacement_under_a_parent_folder_that_links_outside_the_repository() {
    let root = project(
        "version = 1\n\n[tests]\ne2e = \".omhl/tests/out/e2e.md\"\n",
        &[],
    );
    let outside = TempDir::new().expect("outside directory is created");
    fs::write(outside.path().join("e2e.md"), "# Outside rule\n").expect("outside rule");
    fs::create_dir_all(root.path().join(".omhl/tests")).expect("tests folder");
    symlink(outside.path(), root.path().join(".omhl/tests/out")).expect("symlink");

    let error = refusal(&root);

    assert_names(&error, &["tests.e2e", ".omhl/tests/out/e2e.md"]);
}

#[test]
fn it_should_refuse_a_replacement_under_a_parent_folder_that_links_into_the_git_folder() {
    let root = project(
        "version = 1\n\n[tests]\nunit = \".omhl/tests/g/config\"\n",
        &[".git/config"],
    );
    fs::create_dir_all(root.path().join(".omhl/tests")).expect("tests folder");
    symlink("../../.git", root.path().join(".omhl/tests/g")).expect("symlink");

    let error = refusal(&root);

    assert_names(&error, &["tests.unit", ".omhl/tests/g/config"]);
}
