use crate::support;

use omhl::probe::NativeRefusal;
use omhl::project::ProjectError;
use serde_json::json;
use support::FakeNative;
use support::appfx::AppFixture;

const RUN_TESTS: &str = "checks.run-tests";

fn text_of(fixture: &AppFixture) -> String {
    fixture.render()["text"]
        .as_str()
        .expect("the render has a text")
        .to_owned()
}

fn warnings_in(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| line.starts_with("WARNING:"))
        .collect()
}

fn invalid_workflow() -> NativeRefusal {
    NativeRefusal::InvalidWorkflow(ProjectError {
        code: "invalid-workflow-config",
        message: "/secret/path/.omhl/workflow.toml: invalid".to_owned(),
    })
}

// CA-003: o `render` imprime só o bloco dos checks nativos ligados

// CA-004: a linha `after` do par nativo depende dos dois ligados

// CA-004: só o texto é filtrado; a relação gravada segue lida por `list` e `get`

const LINT_TOML: &str =
    "blocking = true\nhow = \"Run lint\"\n\n[when]\nevent = \"before-commit\"\n";

fn fixture_with_lint_after_run_tests(native: FakeNative) -> AppFixture {
    let fixture = AppFixture::new().with_native(native);
    fixture.ext().check("lint", LINT_TOML);
    fixture.load(false).expect("the check is loaded");
    let relation = json!({ "items": [{ "body": {
        "kind": "relation", "relation_type": "after", "from": "checks.lint", "to": RUN_TESTS,
    } }] });
    fixture
        .append_as_user(relation)
        .expect("the relation is appended");

    fixture
}

#[test]
fn it_should_keep_the_stored_relation_to_a_disabled_native_check_readable() {
    let fixture = fixture_with_lint_after_run_tests(FakeNative::enabling(&[]));

    let edges = fixture.relation_edges("after");
    let listed = fixture.list("check");
    let node = fixture.get("checks.lint");

    assert!(edges.contains(&("checks.lint".to_owned(), RUN_TESTS.to_owned())));
    assert!(listed.to_string().contains("checks.lint"), "{listed}");
    assert_eq!(node["id"], json!("checks.lint"));
}

// CA-009 e CA-010

#[test]
fn it_should_render_with_the_main_dir_unknown_notice_when_no_resolver_was_injected() {
    let fixture = AppFixture::new().without_native();

    let text = text_of(&fixture);

    assert_eq!(warnings_in(&text).len(), 1, "{text}");
    assert!(warnings_in(&text)[0].contains("main-dir-unknown"), "{text}");
}

#[test]
fn it_should_warn_once_with_the_main_dir_unknown_code_and_git_init() {
    let fixture =
        AppFixture::new().with_native(FakeNative::refusing(NativeRefusal::MainDirUnknown));

    let text = text_of(&fixture);

    let [line] = warnings_in(&text)[..] else {
        panic!("one warning line expected: {text}");
    };
    assert!(line.contains("main-dir-unknown"), "{line}");
    assert!(line.contains("git init"), "{line}");
    assert!(!line.contains("omhl load --dry-run"), "{line}");
}

#[test]
fn it_should_warn_once_with_the_invalid_workflow_code_and_the_fix_as_next_step() {
    let fixture = AppFixture::new().with_native(FakeNative::refusing(invalid_workflow()));

    let text = text_of(&fixture);

    let [line] = warnings_in(&text)[..] else {
        panic!("one warning line expected: {text}");
    };
    assert!(line.contains("invalid-workflow-config"), "{line}");
    assert!(
        line.contains("gate-delivery and close refuse until"),
        "{line}"
    );
    assert!(line.contains("omhl load --dry-run"), "{line}");
    assert!(!line.contains("git init"), "{line}");
}

#[test]
fn it_should_not_leak_the_path_of_the_refused_file_into_the_warning() {
    let fixture = AppFixture::new().with_native(FakeNative::refusing(invalid_workflow()));

    let text = text_of(&fixture);

    assert!(!text.contains("/secret/path"), "{text}");
}

#[test]
fn it_should_print_no_warning_when_the_resolver_accepts_the_file() {
    let fixture = AppFixture::new().with_native(FakeNative::enabling(&[RUN_TESTS]));

    let text = text_of(&fixture);

    assert!(warnings_in(&text).is_empty(), "{text}");
}
