use std::fs;
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::checks::{EVENT_COMMIT, run_load, write_check};
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::project::Project;

fn refusal(path: &str, code: &str, message: &str) -> Value {
    json!({
        "error": {
            "code": "extensions-invalid",
            "message": "extensions are invalid: 1 error(s) shown, 0 omitted; nothing was loaded",
            "details": [{ "path": path, "code": code, "message": message }],
        }
    })
}

#[test]
fn it_should_refuse_check_with_how_in_both_toml_and_md() {
    let project = Project::new("acme");
    write_check(
        &project,
        "dup",
        &format!("{EVENT_COMMIT}how = \"In toml.\"\nblocking = true\n"),
    );
    fs::write(project.dir().join(".omhl/checks/dup.md"), "In md.\n").expect("md written");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/dup.toml",
            "text-conflict",
            "`how` is set in both the TOML and the markdown file"
        )
    );
}

#[test]
fn it_should_refuse_check_with_no_how_anywhere() {
    let project = Project::new("acme");
    write_check(
        &project,
        "empty",
        &format!("{EVENT_COMMIT}blocking = true\n"),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(".omhl/checks/empty.toml", "text-missing", "`how` is empty")
    );
}

#[test]
fn it_should_refuse_check_with_how_over_8000_chars() {
    let project = Project::new("acme");
    let long_how = "a".repeat(8001);
    write_check(
        &project,
        "long",
        &format!("{EVENT_COMMIT}how = \"{long_how}\"\nblocking = true\n"),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/long.toml",
            "value-too-long",
            "`how` is longer than 8000 characters"
        )
    );
}

#[test]
fn it_should_refuse_check_with_more_than_16_after_targets() {
    let project = Project::new("acme");
    // the targets need no file: the count is refused by the parser, before any target is resolved
    let targets = [
        "\"checks.c0\"",
        "\"checks.c1\"",
        "\"checks.c2\"",
        "\"checks.c3\"",
        "\"checks.c4\"",
        "\"checks.c5\"",
        "\"checks.c6\"",
        "\"checks.c7\"",
        "\"checks.c8\"",
        "\"checks.c9\"",
        "\"checks.c10\"",
        "\"checks.c11\"",
        "\"checks.c12\"",
        "\"checks.c13\"",
        "\"checks.c14\"",
        "\"checks.c15\"",
        "\"checks.c16\"",
    ];
    write_check(
        &project,
        "many",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nafter = [{}]\n",
            targets.join(", ")
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/many.toml",
            "value-too-long",
            "`after` has more than 16 items"
        )
    );
}

#[test]
fn it_should_refuse_mechanical_check_with_empty_run_array() {
    let project = Project::new("acme");
    write_check(
        &project,
        "empty-run",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = []\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n"
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/empty-run.toml",
            "run-empty",
            "run-empty at /run"
        )
    );
}

#[test]
fn it_should_refuse_empty_run_argument_on_load() {
    let project = Project::new("acme");
    write_check(
        &project,
        "empty-arg",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = [\"\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n"
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "INVALID_RECORD",
                "message": "record content is invalid",
                "details": [{
                    "path": ".omhl/checks/empty-arg.toml",
                    "code": "min-length",
                    "message": "min length",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_empty_run_argument_on_dry_run_with_same_code() {
    let project = Project::new("acme");
    write_check(
        &project,
        "empty-arg",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = [\"\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n"
        ),
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "load", "--dry-run"],
        "",
    );

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "INVALID_RECORD",
                "message": "record content is invalid",
                "details": [{
                    "path": ".omhl/checks/empty-arg.toml",
                    "code": "min-length",
                    "message": "min length",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_mechanical_check_without_expect() {
    let project = Project::new("acme");
    write_check(
        &project,
        "no-expect",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = [\"true\"]\ntimeout_secs = 10\n"
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/no-expect.toml",
            "expect-missing",
            "expect-missing at /expect"
        )
    );
}

#[test]
fn it_should_refuse_mechanical_check_with_empty_expect_array() {
    let project = Project::new("acme");
    write_check(
        &project,
        "empty-expect",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = [\"true\"]\ntimeout_secs = 10\nexpect = []\n"
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/empty-expect.toml",
            "expect-empty",
            "expect-empty at /expect"
        )
    );
}

#[test]
fn it_should_refuse_expect_rule_without_exit() {
    let project = Project::new("acme");
    write_check(
        &project,
        "no-exit",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = [\"true\"]\ntimeout_secs = 10\nexpect = [{{ outcome = \"passed\" }}]\n"
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/no-exit.toml",
            "exit-missing",
            "exit-missing at /expect/0/exit"
        )
    );
}

#[test]
fn it_should_refuse_expect_rule_with_both_stdout_and_stderr() {
    let project = Project::new("acme");
    write_check(
        &project,
        "two-streams",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = [\"true\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, stdout = \"ok\", stderr = \"warn\", outcome = \"passed\" }}]\n"
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/two-streams.toml",
            "rule-two-streams",
            "rule-two-streams at /expect/0: a rule matches stdout or stderr, not both; keep one command per check"
        )
    );
}

#[test]
fn it_should_refuse_regex_exceeding_compiled_size_limit() {
    let project = Project::new("acme");
    write_check(
        &project,
        "huge-regex",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = [\"true\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, stdout = \"a{{1000}}{{500}}\", outcome = \"passed\" }}]\n"
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/huge-regex.toml",
            "regex-too-large",
            "regex-too-large at /expect/0/stdout"
        )
    );
}

#[test]
fn it_should_refuse_mechanical_check_with_run_over_6000_utf16_units() {
    let project = Project::new("acme");
    let items = vec![format!("\"{}\"", "x".repeat(950)); 7];
    write_check(
        &project,
        "big-run",
        &format!(
            "{EVENT_COMMIT}how = \"Run.\"\nblocking = true\nrun = [{}]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n",
            items.join(", ")
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/big-run.toml",
            "run-too-large",
            "run-too-large at /run"
        )
    );
}

#[test]
fn it_should_refuse_mechanical_check_with_canonical_data_over_15000_utf16_units() {
    let project = Project::new("acme");
    let how = "h".repeat(7500);
    let run_items = vec![format!("\"{}\"", "r".repeat(900)); 6];
    let rules = vec![
        format!(
            "{{ exit = 0, stdout = \"{}\", outcome = \"passed\" }}",
            "p".repeat(300)
        );
        10
    ];
    write_check(
        &project,
        "big-data",
        &format!(
            "{EVENT_COMMIT}how = \"{how}\"\nblocking = true\nrun = [{}]\ntimeout_secs = 10\nexpect = [{}]\n",
            run_items.join(", "),
            rules.join(", ")
        ),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        refusal(
            ".omhl/checks/big-data.toml",
            "data-too-large",
            "data-too-large"
        )
    );
}

#[test]
fn it_should_fall_back_to_defaults_with_warning_when_workflow_toml_is_invalid_during_load() {
    let project = Project::new("acme");
    project.write_workflow("version = 999\n");
    write_check(
        &project,
        "lint",
        &format!("{EVENT_COMMIT}how = \"Run lint.\"\nblocking = true\n"),
    );
    let workflow_file = project.dir().join(".omhl/workflow.toml");

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "tenant": "acme",
            "dry_run": false,
            "created": ["checks.lint"],
            "revised": [],
            "unchanged": [],
            "skipped": [],
            "relations_created": [],
            "orphans": [],
            "orphan_relations": [],
            "warnings": [{
                "path": ".omhl/workflow.toml",
                "code": "invalid-workflow-config",
                "message": format!(
                    "{}: unsupported version at line 1, column 11",
                    workflow_file.display()
                ),
            }],
        })
    );
}

#[test]
fn it_should_refuse_invalid_fix_declarations_in_load_dry_run_with_extensions_invalid() {
    let too_many_items: Vec<String> = (0..65).map(|i| format!("\"arg{i}\"")).collect();
    let too_many_items_toml = format!(
        "{EVENT_COMMIT}how = \"Fix\"\nblocking = true\nrun = [\"true\"]\nfix = [{}]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n",
        too_many_items.join(", ")
    );
    let long_item = "a".repeat(1001);
    let long_item_toml = format!(
        "{EVENT_COMMIT}how = \"Fix\"\nblocking = true\nrun = [\"true\"]\nfix = [\"{long_item}\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n"
    );
    // 7 items of 500 supplementary-plane chars = 3,500 chars (< 6,000), but > 6,000 UTF-16 units.
    let utf16_item = "😀".repeat(500);
    let utf16_items: Vec<String> = (0..7).map(|_| format!("\"{utf16_item}\"")).collect();
    let utf16_limit_toml = format!(
        "{EVENT_COMMIT}how = \"Fix\"\nblocking = true\nrun = [\"true\"]\nfix = [{}]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n",
        utf16_items.join(", ")
    );
    let cases = [
        (
            "before-push",
            "when = { vocabulary = \"closed\", event = \"before-push\" }\nhow = \"Fix\"\nblocking = true\nrun = [\"true\"]\nfix = [\"true\"]\ntimeout_secs = 10\nexpect = [{ exit = 0, outcome = \"passed\" }]\n"
                .to_owned(),
        ),
        (
            "before-merge",
            "when = { vocabulary = \"closed\", event = \"before-merge\" }\nhow = \"Fix\"\nblocking = true\nrun = [\"true\"]\nfix = [\"true\"]\ntimeout_secs = 10\nexpect = [{ exit = 0, outcome = \"passed\" }]\n"
                .to_owned(),
        ),
        (
            "before-publishing-review-comments",
            "when = { vocabulary = \"closed\", event = \"before-publishing-review-comments\" }\nhow = \"Fix\"\nblocking = true\nrun = [\"true\"]\nfix = [\"true\"]\ntimeout_secs = 10\nexpect = [{ exit = 0, outcome = \"passed\" }]\n"
                .to_owned(),
        ),
        (
            "empty-fix",
            format!(
                "{EVENT_COMMIT}how = \"Fix\"\nblocking = true\nrun = [\"true\"]\nfix = []\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n"
            ),
        ),
        (
            "fix-without-run",
            format!("{EVENT_COMMIT}how = \"Fix\"\nblocking = true\nfix = [\"true\"]\n"),
        ),
        ("too-many-items", too_many_items_toml),
        ("item-too-long", long_item_toml),
        ("utf16-canonical-limit", utf16_limit_toml),
    ];

    for (label, body) in cases {
        let project = Project::new("acme");
        write_check(&project, "bad-fix", &body);

        let (code, stdout, stderr) = run_load(&project, true);

        assert_eq!(code, ExitCode::from(1), "case {label}");
        assert_eq!(stdout, "", "case {label}");
        assert_eq!(
            json_line(&stderr)["error"]["code"],
            json!("extensions-invalid"),
            "case {label}: {stderr}"
        );
    }
}

// rests_on de uma diretiva

fn write_guideline(project: &Project, slug: &str, body: &str) {
    let dir = project.dir().join(".omhl/guidelines");
    fs::create_dir_all(&dir).expect("guidelines dir created");
    fs::write(dir.join(format!("{slug}.toml")), body).expect("guideline toml written");
}

fn guideline_with_rests_on(items: &[&str]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("\"{item}\"")).collect();

    format!(
        "kind = \"business\"\ntext = \"Be brief\"\nrests_on = [{}]\n",
        quoted.join(", ")
    )
}

/// O primeiro detalhe da recusa `extensions-invalid` impressa no stderr.
fn first_detail(stderr: &str) -> Value {
    let error = json_line(stderr);
    assert_eq!(error["error"]["code"], json!("extensions-invalid"));

    error["error"]["details"][0].clone()
}

fn assert_rests_on_refusal(detail: &Value, path: &str, code: &str, item: &str) {
    assert_eq!(detail["path"], json!(path));
    assert_eq!(detail["code"], json!(code));
    let message = detail["message"]
        .as_str()
        .expect("the detail has a message");
    assert!(message.contains(item), "unexpected message: {message}");
}

#[test]
fn it_should_accept_a_guideline_with_a_rests_on_list() {
    let project = Project::new("acme");
    write_guideline(&project, "a", "kind = \"business\"\ntext = \"Base\"\n");
    write_guideline(&project, "b", &guideline_with_rests_on(&["guidelines.a"]));

    let (code, stdout, stderr) = run_load(&project, true);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout)["created"],
        json!(["guidelines.a", "guidelines.b"])
    );
}

#[test]
fn it_should_refuse_a_guideline_with_more_than_16_rests_on_targets() {
    let project = Project::new("acme");
    let targets: Vec<String> = (0..17).map(|n| format!("guidelines.t{n}")).collect();
    let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
    write_guideline(&project, "many", &guideline_with_rests_on(&targets));

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_rests_on_refusal(
        &first_detail(&stderr),
        ".omhl/guidelines/many.toml",
        "value-too-long",
        "rests_on",
    );
}

#[test]
fn it_should_refuse_a_rests_on_item_that_is_not_a_guideline_id() {
    let project = Project::new("acme");
    write_guideline(
        &project,
        "bad",
        &guideline_with_rests_on(&["guidelines.a", "premises.p"]),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_rests_on_refusal(
        &first_detail(&stderr),
        ".omhl/guidelines/bad.toml",
        "value-not-allowed",
        "rests_on[1]",
    );
}

#[test]
fn it_should_refuse_a_guideline_that_rests_on_itself() {
    let project = Project::new("acme");
    write_guideline(&project, "me", &guideline_with_rests_on(&["guidelines.me"]));

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_rests_on_refusal(
        &first_detail(&stderr),
        ".omhl/guidelines/me.toml",
        "value-not-allowed",
        "rests_on[0]",
    );
}

#[test]
fn it_should_refuse_a_repeated_rests_on_item() {
    let project = Project::new("acme");
    write_guideline(
        &project,
        "twice",
        &guideline_with_rests_on(&["guidelines.a", "guidelines.a"]),
    );

    let (code, stdout, stderr) = run_load(&project, false);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_rests_on_refusal(
        &first_detail(&stderr),
        ".omhl/guidelines/twice.toml",
        "value-not-allowed",
        "rests_on[1]",
    );
}
