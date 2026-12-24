use crate::support;

use std::path::Path;
use std::process::{Command, Output};

use hexcore::Limits;
use serde_json::{Value, json};
use support::child::{Cmd, Output as Child, omhl, omhl_json, private_data};
use support::ext::ExtTree;
use support::git::{GitRepo, git_in};
use support::omhl::{
    FIELD_NOT_TEXT, ID_PREFIX_RULE, LIMIT_RULE, OUTCOME_RULE, TYPE_NOT_DEFINED, WHERE_RULE,
    decision_data, divergence_wires, divergence_work_item_wires, enum_values, list_refusal,
    project_dir_refusal, typed_work_item_data,
};
use support::project::Project;
use tempfile::TempDir;

const W1: &str = "work-items.w1";
const LINT_CHECK: &str = "checks.lint";
const LINT_TOML: &str =
    "blocking = true\nhow = \"Run lint\"\n\n[when]\nevent = \"before-commit\"\n";
const RUN_TESTS: &str = "checks.run-tests";
const CI_GREEN: &str = "checks.ci-green-before-merge";
const COMMANDS: [&str; 9] = [
    "list",
    "get",
    "append",
    "attest",
    "render",
    "gate-delivery",
    "close",
    "verify",
    "hook",
];

fn run(args: &[&str]) -> Output {
    let data = private_data();

    Command::new(env!("CARGO_BIN_EXE_omhl"))
        .args(args)
        .env("XDG_DATA_HOME", data.path())
        .output()
        .expect("the omhl binary runs")
}

#[test]
fn it_should_print_the_version_and_exit_zero() {
    let output = run(&["--version"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stderr, b"");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("omhl {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn it_should_print_usage_and_exit_two_for_any_other_argument() {
    let none = run(&[]);
    let bogus = run(&["--bogus"]);

    assert_eq!(none.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&none.stdout), "");
    assert_eq!(
        String::from_utf8_lossy(&none.stderr).lines().next(),
        Some("Usage: omhl [OPTIONS] <COMMAND>")
    );

    assert_eq!(bogus.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&bogus.stdout), "");
    assert_eq!(
        String::from_utf8_lossy(&bogus.stderr),
        "error: unexpected argument '--bogus' found\n\nUsage: omhl [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n"
    );
}

// Apoio

/// Um `omhl` rodando dentro do projeto, com o banco na pasta de dados dele.
fn in_project(project: &Project, args: &[&str]) -> Cmd {
    omhl_json(args).cwd(project.dir()).xdg(project.xdg())
}

fn json_line(text: &str) -> Value {
    serde_json::from_str(text.trim_end()).expect("the line is JSON")
}

/// Transforma a pasta do projeto num repositório limpo, com o marcador commitado; devolve o HEAD.
fn commit_marker(project: &Project) -> String {
    support::git::commit_marker(project.dir());

    head_of(project.dir())
}

fn head_of(dir: &Path) -> String {
    let output = git_in(dir, &["rev-parse", "HEAD"]);

    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn append_in(project: &Project, id: &str, type_name: &str, data: &Value) -> Child {
    let request = json!({
        "items": [{ "body": { "kind": "node", "id": id, "type": type_name, "data": data } }]
    });

    in_project(project, &["append"])
        .stdin(request.to_string())
        .run()
}

fn open_work_item(project: &Project) {
    let appended = append_in(project, W1, "work-item", &typed_work_item_data("t"));

    assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
}

fn first_help_words(help: &str) -> Vec<&str> {
    help.lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect()
}

/// Como `in_project`, sem prepender `--format`: para os testes que passam o formato por conta própria.
fn in_project_raw(project: &Project, args: &[&str]) -> Cmd {
    omhl(args).cwd(project.dir()).xdg(project.xdg())
}

// Roteamento e uso

#[test]
fn it_should_list_gate_delivery_in_help() {
    let output = omhl(&["--help"]).run();

    let words = first_help_words(&output.stdout);
    assert!(words.contains(&"gate-delivery"), "help lists gate-delivery");
}

#[test]
fn it_should_list_the_commands_in_help() {
    let output = omhl(&["--help"]).run();

    let words = first_help_words(&output.stdout);
    assert_eq!(output.code, Some(0));
    assert_eq!(output.stderr, "");
    assert_eq!(
        output.stdout.lines().next(),
        Some("Usage: omhl [OPTIONS] <COMMAND>")
    );
    for command in COMMANDS {
        assert!(words.contains(&command), "help lists {command}");
    }
    assert!(!output.stdout.contains("sync"), "help does not cite sync");
    assert!(!words.contains(&"mcp"), "help does not list an mcp command");
}

#[test]
fn it_should_exit_two_for_an_unknown_subcommand() {
    let output = omhl(&["bogus"]).run();

    assert_eq!(output.code, Some(2));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(
        output.stderr,
        "error: unrecognized subcommand 'bogus'\n\nUsage: omhl [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n"
    );
}

#[test]
fn it_should_refuse_mcp_as_an_unknown_subcommand() {
    let output = omhl(&["mcp"]).run();

    assert_eq!(output.code, Some(2));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(
        output.stderr,
        "error: unrecognized subcommand 'mcp'\n\nUsage: omhl [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n"
    );
}

// Formato da saída

#[test]
fn it_should_print_one_compact_json_line_per_command() {
    let project = Project::new("acme");

    let output = in_project(&project, &["list"]).run();

    let line = output
        .stdout
        .strip_suffix('\n')
        .expect("the line ends with LF");
    let value: Value = serde_json::from_str(line).expect("the line is JSON");
    assert_eq!(output.code, Some(0));
    assert!(!line.contains('\n'), "one single line");
    assert_eq!(serde_json::to_string(&value).expect("re-serialized"), line);
}

#[test]
fn it_should_exit_one_with_a_json_error_when_there_is_no_marker() {
    let bare = TempDir::new().expect("bare directory is created");
    let xdg = TempDir::new().expect("data directory is created");
    for ancestor in bare.path().ancestors() {
        assert!(
            !ancestor.join(".omhl.toml").exists(),
            "no parent of the test directory carries a marker"
        );
    }

    let output = omhl_json(&["list"]).cwd(bare.path()).xdg(xdg.path()).run();

    assert_eq!(output.code, Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(output.stderr.matches('\n').count(), 1, "one error line");
    assert_eq!(
        json_line(&output.stderr)["error"]["code"],
        json!("no-marker")
    );
    assert!(
        json_line(&output.stderr)["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("rebase")),
        "the message points to a rebase: {}",
        output.stderr
    );
}

#[test]
fn it_should_refuse_a_malformed_id_prefix_from_the_cli() {
    let project = Project::new("acme");

    let output = in_project(&project, &["list", "--id-prefix", "decisions.Bad_Prefix"]).run();

    assert_eq!(output.code, Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(
        json_line(&output.stderr),
        json!({
            "error": {
                "code": "invalid-arguments",
                "message": ID_PREFIX_RULE,
                "details": [{
                    "path": "/id_prefix",
                    "code": "invalid-arguments",
                    "message": ID_PREFIX_RULE,
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_a_malformed_node_id_in_get_from_the_cli() {
    let project = Project::new("acme");

    let output = in_project(&project, &["get", "Bad Id"]).run();

    assert_eq!(output.code, Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    let error = &json_line(&output.stderr)["error"];
    assert_eq!(error["code"], json!("INVALID_INPUT"));
    assert_eq!(error["details"][0]["path"], json!("/id"));
}

#[test]
fn it_should_find_the_project_by_the_project_dir_flag() {
    let project = Project::new("acme");
    let elsewhere = TempDir::new().expect("other directory is created");
    let data = decision_data("Use WAL", None);
    append_in(&project, "decisions.x", "decision", &data);
    let dir = project.dir().to_str().expect("the path is UTF-8");

    let output = omhl_json(&["--project-dir", dir, "get", "decisions.x"])
        .cwd(elsewhere.path())
        .xdg(project.xdg())
        .run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(json_line(&output.stdout)["node"]["data"], data);
}

// --project-dir

/// Um `omhl` com `--project-dir` apontando para `dir`, o banco na pasta de dados do projeto.
fn with_project_dir(project: &Project, dir: &Path, args: &[&str]) -> Cmd {
    let dir = dir.to_str().expect("the path is UTF-8");
    let mut full = vec!["--project-dir", dir];
    full.extend(args);

    omhl_json(&full).xdg(project.xdg())
}

fn file_in(dir: &Path) -> std::path::PathBuf {
    let file = dir.join("a-file");
    std::fs::write(&file, "x").expect("the file is written");

    file
}

#[test]
fn it_should_refuse_a_project_dir_that_does_not_exist() {
    let project = Project::new("acme");
    let missing = project.dir().join("missing");

    let output = with_project_dir(&project, &missing, &["list"]).run();

    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(json_line(&output.stderr), project_dir_refusal());
}

#[test]
fn it_should_not_write_to_the_ancestor_project_when_the_project_dir_does_not_exist() {
    let project = Project::new("acme");
    let missing = project.dir().join("missing");
    let request = json!({
        "items": [{ "body": {
            "kind": "node",
            "id": "decisions.x",
            "type": "decision",
            "data": decision_data("Use WAL", None),
        } }]
    });

    let appended = with_project_dir(&project, &missing, &["append"])
        .stdin(request.to_string())
        .run();

    assert_eq!(appended.code, Some(1), "stdout: {}", appended.stdout);
    assert_eq!(json_line(&appended.stderr), project_dir_refusal());
    assert!(
        list_ids_of(&project, &[]).is_empty(),
        "the ancestor project stays empty"
    );
}

#[test]
fn it_should_keep_refusing_a_project_dir_that_is_a_file_as_invalid_marker() {
    let project = Project::new("acme");
    let scratch = TempDir::new().expect("scratch directory is created");
    let file = file_in(scratch.path());

    let output = with_project_dir(&project, &file, &["list"]).run();

    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert_eq!(
        json_line(&output.stderr)["error"]["code"],
        json!("invalid-marker")
    );
}

#[test]
fn it_should_keep_refusing_a_project_dir_below_a_file_as_invalid_marker() {
    let project = Project::new("acme");
    let scratch = TempDir::new().expect("scratch directory is created");
    let below = file_in(scratch.path()).join("xyz");

    let output = with_project_dir(&project, &below, &["list"]).run();

    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert_eq!(
        json_line(&output.stderr)["error"]["code"],
        json!("invalid-marker")
    );
}

// append, get e render

#[test]
fn it_should_append_from_stdin() {
    let project = Project::new("acme");
    let data = decision_data("Use WAL", None);

    let appended = append_in(&project, "decisions.x", "decision", &data);
    let fetched = in_project(&project, &["get", "decisions.x"]).run();

    assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
    assert_eq!(fetched.code, Some(0), "stderr: {}", fetched.stderr);
    assert_eq!(json_line(&fetched.stdout)["node"]["data"], data);
}

/// `author` gravado por um `omhl append`, com ou sem `CLAUDECODE=1` no ambiente do processo.
fn author_of_append(claude_code: bool) -> Value {
    let project = Project::new("acme");
    let request = json!({
        "items": [{ "body": {
            "kind": "node", "id": "decisions.x", "type": "decision",
            "data": decision_data("Use WAL", None),
        } }]
    });
    let mut append = in_project(&project, &["append"]).stdin(request.to_string());
    if claude_code {
        append = append.env("CLAUDECODE", "1");
    }

    let appended = append.run();
    let fetched = in_project(&project, &["get", "decisions.x"]).run();

    assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
    json_line(&fetched.stdout)["node"]["author"].clone()
}

#[test]
fn it_should_record_the_claude_agent_when_append_runs_under_claude_code() {
    let author = author_of_append(true);

    assert_eq!(author, json!({ "agent": "claude", "client": "cli" }));
}

#[test]
fn it_should_record_the_user_agent_when_append_runs_outside_claude_code() {
    let author = author_of_append(false);

    assert_eq!(author, json!({ "agent": "user", "client": "cli" }));
}

#[test]
fn it_should_exit_one_on_invalid_json_input() {
    let project = Project::new("acme");

    let output = in_project(&project, &["append"]).stdin("{").run();

    assert_eq!(output.code, Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(
        json_line(&output.stderr)["error"]["code"],
        json!("input-invalid-json")
    );
}

#[test]
fn it_should_print_null_for_an_unknown_node() {
    let project = Project::new("acme");

    let output = in_project(&project, &["get", "decisions.nope"]).run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(output.stdout, "{\"node\":null}\n");
}

#[test]
fn it_should_print_the_render_json() {
    let project = Project::new("acme");

    let output = in_project(&project, &["render"]).run();

    let value = json_line(&output.stdout);
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert!(
        value["text"]
            .as_str()
            .expect("text is a string")
            .starts_with("# omhl context for tenant acme\n")
    );
    assert_eq!(value["omitted"], json!(0));
}

// Fluxo do pull request num repositório real

#[test]
fn it_should_evaluate_and_refuse_to_close_a_pull_request_in_a_real_repo() {
    let project = Project::new("acme");
    project.enable_natives(&[RUN_TESTS, CI_GREEN]);
    commit_marker(&project);
    open_work_item(&project);

    let gate = in_project(&project, &["gate-delivery", W1]).run();
    let close = in_project(&project, &["close", W1]).run();
    let fetched = in_project(&project, &["get", W1]).run();

    let node = json_line(&fetched.stdout)["node"].clone();
    assert_eq!(
        [gate.code, close.code, fetched.code],
        [Some(0), Some(1), Some(0)]
    );
    assert_eq!(json_line(&gate.stdout)["gate"], json!("delivery"));
    assert_eq!(json_line(&gate.stdout)["passed"], json!(false));
    assert_eq!(
        json_line(&close.stderr)["error"]["code"],
        json!("close-refused")
    );
    assert_eq!(node["data"]["status"], json!("open"));
}

#[test]
fn it_should_attest_both_required_checks_and_pass_the_gate_in_a_real_repo() {
    let project = Project::new("acme");
    project.enable_natives(&[RUN_TESTS, CI_GREEN]);
    let head = commit_marker(&project);
    open_work_item(&project);

    let first = in_project(&project, &["attest", RUN_TESTS, W1, "--outcome", "passed"]).run();
    let second = in_project(
        &project,
        &[
            "attest",
            CI_GREEN,
            W1,
            "--outcome",
            "passed_with_warning",
            "--note",
            "ok",
        ],
    )
    .run();
    let gate = in_project(&project, &["gate-delivery", W1]).run();
    let gate_json = json_line(&gate.stdout);
    let questions: Vec<(&str, bool)> = gate_json["questions"]
        .as_array()
        .expect("the gate lists its questions")
        .iter()
        .map(|question| {
            (
                question["label"].as_str().expect("the label is text"),
                question["passed"].as_bool().expect("passed is a bool"),
            )
        })
        .collect();
    let first_json = json_line(&first.stdout);
    let attestation_id = first_json["attestation"]["id"]
        .as_str()
        .expect("the attestation id is text");
    let fetched = in_project(&project, &["get", attestation_id]).run();

    assert_eq!([first.code, second.code, gate.code], [Some(0); 3]);
    assert_eq!(first_json["attestation"]["snapshot"]["id"], json!(head));
    assert_eq!(
        json_line(&second.stdout)["attestation"]["snapshot"]["id"],
        json!(head)
    );
    assert_eq!(
        first_json["attestation"]["snapshot"]["kind"],
        json!("git-commit")
    );
    assert_eq!(json_line(&gate.stdout)["passed"], json!(true));
    assert_eq!(
        questions,
        vec![
            (RUN_TESTS, true),
            (CI_GREEN, true),
            ("no-open-contradiction", true),
            ("decisions-anchored", true),
            ("anchors-confirmed", true),
        ]
    );
    assert_eq!(
        json_line(&fetched.stdout)["node"]["data"]["outcome"],
        json!("passed")
    );
}

#[test]
fn it_should_refuse_to_close_twice() {
    let project = Project::new("acme");
    commit_marker(&project);
    open_work_item(&project);
    in_project(&project, &["close", W1]).run();

    let second = in_project(&project, &["close", W1]).run();

    assert_eq!(second.code, Some(1));
    assert_eq!(
        json_line(&second.stderr)["error"]["code"],
        json!("invalid-transition")
    );
}

#[test]
fn it_should_refuse_to_close_on_a_dirty_repo() {
    let project = Project::new("acme");
    commit_marker(&project);
    open_work_item(&project);
    std::fs::write(project.dir().join("dirty.txt"), "x").expect("dirty file is written");

    let output = in_project(&project, &["close", W1]).run();

    let error = json_line(&output.stderr)["error"].clone();
    assert_eq!(output.code, Some(1));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(error["code"], json!("snapshot-dirty"));
    assert_eq!(error["details"][0]["path"], json!("/snapshot"));
}

#[test]
fn it_should_ignore_hostile_git_environment() {
    let project = Project::new("acme");
    let head = commit_marker(&project);
    open_work_item(&project);
    let other = GitRepo::init();
    other.write("b.txt", "b");
    let other_head = other.commit_all("other repo");
    let other_git = other.path().join(".git");
    let other_index = other_git.join("index");

    let closed = in_project(&project, &["close", W1])
        .env("GIT_DIR", &other_git)
        .env("GIT_WORK_TREE", other.path())
        .env("GIT_INDEX_FILE", &other_index)
        .run();
    let fetched = in_project(&project, &["get", W1]).run();

    assert_ne!(head, other_head, "the two repositories differ");
    assert_eq!(closed.code, Some(0), "stderr: {}", closed.stderr);
    assert_eq!(
        json_line(&fetched.stdout)["node"]["data"]["gate"]["snapshot"]["id"],
        json!(head)
    );
}

// Banco

#[test]
fn it_should_create_the_database_at_the_db_flag_with_mode_0600() {
    use std::os::unix::fs::PermissionsExt;

    let project = Project::new("acme");
    let base = TempDir::new().expect("base directory is created");
    let dir = base.path().join("d");
    let db = dir.join("omhl.db");
    let db_arg = db.to_str().expect("the path is UTF-8");

    let output = omhl(&["--db", db_arg, "list"]).cwd(project.dir()).run();

    let file_mode = std::fs::metadata(&db)
        .expect("the database exists")
        .permissions()
        .mode();
    let dir_mode = std::fs::metadata(&dir)
        .expect("the directory exists")
        .permissions()
        .mode();
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(file_mode & 0o777, 0o600);
    assert_eq!(dir_mode & 0o777, 0o700);
}

#[test]
fn it_should_refuse_a_db_inside_the_project_root_without_creating_files() {
    let project = Project::new("acme");
    let inside = project.dir().join("abs.db");
    let cases = ["rel.db", inside.to_str().expect("the path is UTF-8")];

    for db in cases {
        let output = omhl_json(&["--db", db, "list"]).cwd(project.dir()).run();

        assert_eq!(output.code, Some(1), "stderr: {}", output.stderr);
        assert_eq!(
            json_line(&output.stderr)["error"]["code"],
            json!("db-inside-project")
        );
    }
    assert!(!project.dir().join("rel.db").exists());
    assert!(!project.dir().join("abs.db").exists());
    assert!(!project.dir().join("blobs").exists());
}

// load e project

fn listed_ids(project: &Project, type_name: &str) -> Vec<String> {
    let listed = in_project(project, &["list", "--type", type_name]).run();

    assert_eq!(listed.code, Some(0), "stderr: {}", listed.stderr);
    json_line(&listed.stdout)["items"]
        .as_array()
        .expect("items is an array")
        .iter()
        .map(|item| item["id"].as_str().expect("the id is text").to_owned())
        .collect()
}

#[test]
fn it_should_load_extensions_through_the_cli() {
    let project = Project::new("acme");
    ExtTree::at(project.dir()).check("lint", LINT_TOML);

    let output = in_project(&project, &["load"]).run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(json_line(&output.stdout)["created"], json!([LINT_CHECK]));
}

#[test]
fn it_should_dry_run_without_writing_through_the_cli() {
    let project = Project::new("acme");
    ExtTree::at(project.dir()).check("lint", LINT_TOML);

    let output = in_project(&project, &["load", "--dry-run"]).run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(json_line(&output.stdout)["dry_run"], json!(true));
    assert!(
        !listed_ids(&project, "check")
            .iter()
            .any(|id| id == LINT_CHECK),
        "the dry run stored nothing"
    );
}

#[test]
fn it_should_refuse_an_empty_run_argument_with_the_same_invalid_record_code_in_dry_run_and_load() {
    let project = Project::new("acme");
    ExtTree::at(project.dir()).check(
        "lint",
        "blocking = true\nhow = \"Run lint\"\nrun = [\"\"]\ntimeout_secs = 60\nexpect = [{ exit = 0, outcome = \"passed\" }]\n\n[when]\nevent = \"before-commit\"\n",
    );
    let verdict = |output: &Child| {
        let code = serde_json::from_str::<Value>(output.stderr.trim_end())
            .map(|error| error["error"]["code"].clone())
            .unwrap_or(Value::Null);
        (output.code, code)
    };

    let dry_run = in_project(&project, &["load", "--dry-run"]).run();
    let load = in_project(&project, &["load"]).run();

    let refused = (Some(1), json!("INVALID_RECORD"));
    assert_eq!(
        (verdict(&dry_run), verdict(&load)),
        (refused.clone(), refused)
    );
}

#[test]
fn it_should_project_through_the_cli() {
    let project = Project::new("acme");
    open_work_item(&project);

    let output = in_project(&project, &["project"]).run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(
        json_line(&output.stdout)["written"],
        json!(["work-items.w1.md"])
    );
    assert!(
        project
            .dir()
            .join(".omhl/projection/work-items.w1.md")
            .is_file(),
        "the projection file exists"
    );
}

// list --where

/// Grava os work items `w1` e `w2` e, depois, as três divergências de `DIVERGENCE_ROWS`.
fn seed_divergences(project: &Project) {
    for items in [divergence_work_item_wires(), divergence_wires()] {
        let appended = in_project(project, &["append"])
            .stdin(json!({ "items": items }).to_string())
            .run();

        assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
    }
}

fn list_divergences(project: &Project, filters: &[&str]) -> Child {
    let mut args = vec!["list", "--type", "divergence"];
    for filter in filters {
        args.extend(["--where", filter]);
    }

    in_project(project, &args).run()
}

fn divergence_ids_where(project: &Project, filters: &[&str]) -> Vec<String> {
    let listed = list_divergences(project, filters);

    assert_eq!(listed.code, Some(0), "stderr: {}", listed.stderr);
    json_line(&listed.stdout)["items"]
        .as_array()
        .expect("items is an array")
        .iter()
        .map(|item| item["id"].as_str().expect("the id is text").to_owned())
        .collect()
}

fn where_error_code(project: &Project, filters: &[&str]) -> Value {
    let output = list_divergences(project, filters);

    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert!(output.stdout.is_empty(), "stdout stays empty");

    json_line(&output.stderr)["error"]["code"].clone()
}

#[test]
fn it_should_list_the_divergences_of_a_work_item_with_where() {
    let project = Project::new("acme");
    seed_divergences(&project);

    let ids = divergence_ids_where(&project, &["work_item=work-items.w2"]);

    assert_eq!(ids, ["divergences.d2", "divergences.d3"]);
}

#[test]
fn it_should_list_the_divergences_of_a_kind_with_where() {
    let project = Project::new("acme");
    seed_divergences(&project);

    let ids = divergence_ids_where(&project, &["kind=missing"]);

    assert_eq!(ids, ["divergences.d1", "divergences.d2"]);
}

#[test]
fn it_should_list_the_divergences_of_a_resolution_with_where() {
    let project = Project::new("acme");
    seed_divergences(&project);

    let ids = divergence_ids_where(&project, &["resolution=open"]);

    assert_eq!(ids, ["divergences.d1", "divergences.d3"]);
}

#[test]
fn it_should_list_only_the_late_premises_with_where_origin() {
    let project = Project::new("acme");
    open_work_item(&project);
    let main = json!({ "text": "main", "status": "assumed", "work_item": W1, "kind": "business" });
    let late = json!({
        "text": "late", "status": "assumed", "work_item": W1, "kind": "business", "origin": "late"
    });
    for (id, data) in [("premises.main", main), ("premises.late", late)] {
        let appended = append_in(&project, id, "premise", &data);
        assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
    }

    let listed = in_project(
        &project,
        &["list", "--type", "premise", "--where", "origin=late"],
    )
    .run();

    assert_eq!(listed.code, Some(0), "stderr: {}", listed.stderr);
    assert_eq!(
        json_line(&listed.stdout)["items"]
            .as_array()
            .expect("items is an array")
            .iter()
            .map(|item| item["id"].clone())
            .collect::<Vec<_>>(),
        [json!("premises.late")]
    );
}

#[test]
fn it_should_combine_repeated_where_flags_into_one_match() {
    let project = Project::new("acme");
    seed_divergences(&project);
    let filters = [
        "work_item=work-items.w2",
        "kind=missing",
        "resolution=code-fixed",
    ];

    let ids = divergence_ids_where(&project, &filters);

    assert_eq!(ids, ["divergences.d2"]);
}

#[test]
fn it_should_return_nothing_when_no_divergence_matches_every_where_flag() {
    let project = Project::new("acme");
    seed_divergences(&project);
    let filters = ["work_item=work-items.w2", "kind=missing", "resolution=open"];

    let ids = divergence_ids_where(&project, &filters);

    assert!(ids.is_empty(), "each flag matches a different row: {ids:?}");
}

#[test]
fn it_should_accept_eight_where_flags() {
    let project = Project::new("acme");
    seed_divergences(&project);
    let filters = ["text=absent"; 8];

    let ids = divergence_ids_where(&project, &filters);

    assert!(ids.is_empty(), "no divergence has that text: {ids:?}");
}

#[test]
fn it_should_refuse_more_than_eight_where_flags() {
    let project = Project::new("acme");
    let filters = ["text=absent"; 9];

    let code = where_error_code(&project, &filters);

    assert_eq!(code, json!("where-eq-too-many"));
}

#[test]
fn it_should_accept_a_where_value_of_256_characters() {
    let project = Project::new("acme");
    seed_divergences(&project);
    let filter = format!("text={}", "x".repeat(256));

    let ids = divergence_ids_where(&project, &[&filter]);

    assert!(ids.is_empty(), "no divergence has that text: {ids:?}");
}

#[test]
fn it_should_refuse_a_where_value_longer_than_256_characters() {
    let project = Project::new("acme");
    let filter = format!("text={}", "x".repeat(257));

    let code = where_error_code(&project, &[&filter]);

    assert_eq!(code, json!("where-eq-value-too-long"));
}

#[test]
fn it_should_refuse_a_where_flag_without_an_equals_sign() {
    let project = Project::new("acme");

    let code = where_error_code(&project, &["kind"]);

    assert_eq!(code, json!("invalid-arguments"));
}

#[test]
fn it_should_refuse_a_where_flag_with_an_empty_field() {
    let project = Project::new("acme");

    let code = where_error_code(&project, &["=missing"]);

    assert_eq!(code, json!("invalid-arguments"));
}

// list: regras do filtro

fn list_refusal_of(project: &Project, filters: &[&str]) -> Value {
    let mut args = vec!["list"];
    args.extend(filters);

    let output = in_project(project, &args).run();

    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(output.stderr.matches('\n').count(), 1, "one error line");

    json_line(&output.stderr)
}

fn list_ids_of(project: &Project, filters: &[&str]) -> Vec<String> {
    let mut args = vec!["list"];
    args.extend(filters);

    let listed = in_project(project, &args).run();

    assert_eq!(listed.code, Some(0), "stderr: {}", listed.stderr);
    json_line(&listed.stdout)["items"]
        .as_array()
        .expect("items is an array")
        .iter()
        .map(|item| item["id"].as_str().expect("the id is text").to_owned())
        .collect()
}

#[test]
fn it_should_refuse_an_id_prefix_with_an_invalid_segment() {
    let project = Project::new("acme");
    let segment_too_long = format!("premises.{}", "a".repeat(64));
    let prefixes = [
        "",
        "premises.",
        ".a",
        "a..b",
        "premises.-x",
        &segment_too_long,
    ];

    for prefix in prefixes {
        let refusal = list_refusal_of(&project, &["--id-prefix", prefix]);

        assert_eq!(
            refusal,
            list_refusal("/id_prefix", ID_PREFIX_RULE),
            "{prefix:?}"
        );
    }
}

#[test]
fn it_should_refuse_a_type_that_is_not_in_the_catalog() {
    let project = Project::new("acme");

    for type_name in ["nopetype", "premises"] {
        let refusal = list_refusal_of(&project, &["--type", type_name]);

        assert_eq!(
            refusal,
            list_refusal("/type", TYPE_NOT_DEFINED),
            "{type_name}"
        );
    }
}

#[test]
fn it_should_list_only_the_items_under_the_id_prefix() {
    let project = Project::new("acme");
    seed_divergences(&project);

    let ids = list_ids_of(&project, &["--id-prefix", "divergences"]);

    assert_eq!(ids, ["divergences.d1", "divergences.d2", "divergences.d3"]);
}

#[test]
fn it_should_refuse_a_limit_above_the_page_maximum() {
    let project = Project::new("acme");
    let above = (Limits::default().page_max + 1).to_string();

    let refusal = list_refusal_of(&project, &["--limit", &above]);

    assert_eq!(refusal, list_refusal("/limit", LIMIT_RULE));
}

#[test]
fn it_should_accept_a_limit_of_exactly_200() {
    let project = Project::new("acme");
    let max = Limits::default().page_max.to_string();

    let ids = list_ids_of(&project, &["--limit", &max]);

    assert!(ids.is_empty(), "nothing is stored: {ids:?}");
}

#[test]
fn it_should_explain_the_where_syntax() {
    let project = Project::new("acme");

    for filter in ["kind", "=missing"] {
        let refusal = list_refusal_of(&project, &["--where", filter]);

        assert_eq!(
            refusal,
            list_refusal("/where/0", WHERE_RULE),
            "filter {filter}"
        );
    }
}

#[test]
fn it_should_explain_the_outcome_values() {
    let project = Project::new("acme");
    open_work_item(&project);

    let output = in_project(&project, &["attest", RUN_TESTS, W1, "--outcome", "nope"]).run();

    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert_eq!(
        json_line(&output.stderr),
        list_refusal("/outcome", OUTCOME_RULE)
    );
}

#[test]
fn it_should_refuse_where_on_a_non_text_field() {
    let project = Project::new("acme");

    let refusal = list_refusal_of(&project, &["--type", "check", "--where", "blocking=true"]);

    assert_eq!(refusal, list_refusal("/where/0", FIELD_NOT_TEXT));
}

// Formato de saída

const JSON_ONLY: &str = "this command only prints JSON; use --format json";

#[test]
fn it_should_accept_the_global_format_before_and_after_the_subcommand() {
    let project = Project::new("acme");

    let before = in_project_raw(&project, &["--format", "json", "list"]).run();
    let after = in_project_raw(&project, &["list", "--format", "json"]).run();

    assert_eq!((before.code, after.code), (Some(0), Some(0)));
    assert_eq!(before.stdout, after.stdout);
}

#[test]
fn it_should_let_the_format_after_the_subcommand_win() {
    let project = Project::new("acme");

    let output = in_project_raw(
        &project,
        &[
            "--format",
            "json",
            "hooks",
            "post-commit",
            "--format",
            "agent",
        ],
    )
    .run();

    assert_eq!(output.code, Some(2));
    assert!(
        output.stderr.contains(JSON_ONLY),
        "stderr: {}",
        output.stderr
    );
}

#[test]
fn it_should_exit_two_with_a_clap_error_when_the_format_is_given_twice_before_the_subcommand() {
    let project = Project::new("acme");

    let output = in_project_raw(&project, &["--format", "json", "--format", "human", "list"]).run();

    assert_eq!(output.code, Some(2));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(
        output.stderr,
        "error: the argument '--format <FORMAT>' cannot be used multiple times\n\nUsage: omhl [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n"
    );
}

#[test]
fn it_should_exit_two_for_an_unknown_format() {
    let project = Project::new("acme");

    let output = in_project_raw(&project, &["list", "--format", "xml"]).run();

    assert_eq!(output.code, Some(2));
    assert!(output.stdout.is_empty(), "stdout stays empty");
    assert_eq!(
        output.stderr,
        "error: invalid value 'xml' for '--format <FORMAT>'\n  [possible values: agent, human, json]\n\nFor more information, try '--help'.\n"
    );
}

const JSON_ONLY_COMMANDS: [&[&str]; 5] = [
    &["hook", "session-start"],
    &["hook", "spec-lock"],
    &["hook", "agent-role"],
    &["hooks", "post-commit"],
    &["gate-worktree", "--branch", "feat/wi-w1__x"],
];

#[test]
fn it_should_refuse_agent_and_human_on_the_json_only_commands() {
    for command in JSON_ONLY_COMMANDS {
        for format in ["agent", "human"] {
            let output = run(&[command, &["--format", format]].concat());

            assert_eq!(output.status.code(), Some(2), "{command:?} {format}");
            assert!(output.stdout.is_empty(), "{command:?} {format}: stdout");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(JSON_ONLY),
                "{command:?} {format}: stderr"
            );
        }
    }
}

#[test]
fn it_should_refuse_agent_and_human_given_before_the_subcommand_of_the_json_only_commands() {
    for command in JSON_ONLY_COMMANDS {
        for format in ["agent", "human"] {
            let output = run(&[&["--format", format], command].concat());

            assert_eq!(output.status.code(), Some(2), "{command:?} {format}");
            assert!(output.stdout.is_empty(), "{command:?} {format}: stdout");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(JSON_ONLY),
                "{command:?} {format}: stderr"
            );
        }
    }
}

#[test]
fn it_should_keep_gate_worktree_silent_without_a_marker_when_the_format_is_json() {
    let bare = TempDir::new().expect("bare directory is created");
    let xdg = TempDir::new().expect("data directory is created");

    let output = omhl(&[
        "gate-worktree",
        "--branch",
        "feat/wi-w1__x",
        "--format",
        "json",
    ])
    .cwd(bare.path())
    .xdg(xdg.path())
    .run();

    assert_eq!(output.code, Some(0));
    assert!(output.stdout.is_empty(), "stdout stays empty");
}

#[test]
fn it_should_cite_the_format_option_in_help() {
    let output = omhl(&["--help"]).run();

    assert!(
        output.stdout.contains("--format"),
        "help: {}",
        output.stdout
    );
}

// list: a linha `Next:` com o comando inteiro

const GAP_QUESTION: &str = "Who pays";
const GAP_CONTEXT: &str = "Ann's call";

fn seed_gaps(project: &Project, question: &str) {
    for id in ["gaps.g1", "gaps.g2"] {
        let data = json!({ "question": question, "context": GAP_CONTEXT });

        let appended = append_in(project, id, "gap", &data);

        assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
    }
}

fn gap_page_args(question: &str) -> Vec<String> {
    [
        "list",
        "--type",
        "gap",
        "--id-prefix",
        "gaps",
        "--where",
        &format!("question={question}"),
        "--where",
        &format!("context={GAP_CONTEXT}"),
        "--limit",
        "1",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn next_line(stdout: &str) -> &str {
    stdout
        .lines()
        .find(|line| line.starts_with("Next: "))
        .unwrap_or_else(|| panic!("no Next: line in:\n{stdout}"))
}

/// Roda a linha no `sh`, com `omhl` apontando para o binário do cargo.
fn run_in_shell(project: &Project, line: &str) -> std::process::Output {
    Command::new("sh")
        .args(["-c", &format!("omhl() {{ \"$OMHL\" \"$@\"; }}\n{line}")])
        .env("OMHL", env!("CARGO_BIN_EXE_omhl"))
        .env("XDG_DATA_HOME", project.xdg())
        .current_dir(project.dir())
        .output()
        .expect("sh runs")
}

#[test]
fn it_should_print_the_whole_quoted_command_on_the_next_line_of_the_human_list() {
    let project = Project::new("acme");
    seed_gaps(&project, GAP_QUESTION);
    let args = gap_page_args(GAP_QUESTION);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let seq = json_line(&in_project(&project, &args).run().stdout)["next_after_seq"].clone();

    let output = in_project_raw(
        &project,
        &[&["--format", "human"], args.as_slice()].concat(),
    )
    .run();

    assert_eq!(
        next_line(&output.stdout),
        format!(
            "Next: omhl list --type gap --id-prefix gaps --where 'question=Who pays' --where 'context=Ann'\\''s call' --limit 1 --after-seq {seq} --format human"
        )
    );
}

#[test]
fn it_should_return_the_next_page_when_the_next_line_runs_in_a_shell() {
    let project = Project::new("acme");
    seed_gaps(&project, GAP_QUESTION);
    let args = gap_page_args(GAP_QUESTION);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let first = in_project_raw(
        &project,
        &[&["--format", "human"], args.as_slice()].concat(),
    )
    .run();
    let line = next_line(&first.stdout)
        .trim_start_matches("Next: ")
        .to_owned();

    let next = run_in_shell(&project, &line);

    let stdout = String::from_utf8_lossy(&next.stdout);
    assert_eq!(
        next.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&next.stderr)
    );
    assert!(stdout.contains("gaps.g2"), "{stdout}");
    assert!(!stdout.contains("gaps.g1"), "{stdout}");
}

#[test]
fn it_should_keep_two_spaces_in_a_row_of_a_where_value_on_the_agent_next_line() {
    let project = Project::new("acme");
    seed_gaps(&project, "Who  pays");
    let args = gap_page_args("Who  pays");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let first = in_project_raw(
        &project,
        &[&["--format", "agent"], args.as_slice()].concat(),
    )
    .run();
    let line = next_line(&first.stdout)
        .trim_start_matches("Next: ")
        .to_owned();

    let next = run_in_shell(&project, &line);

    let stdout = String::from_utf8_lossy(&next.stdout);
    assert!(stdout.contains("gaps.g2"), "line: {line}\n{stdout}");
}

#[test]
fn it_should_keep_the_json_list_without_a_next_command() {
    let project = Project::new("acme");
    seed_gaps(&project, GAP_QUESTION);
    let args = gap_page_args(GAP_QUESTION);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let page = json_line(&in_project(&project, &args).run().stdout);

    assert!(page.get("next_command").is_none(), "{page}");
}

// list: limites e recusas do filtro

#[test]
fn it_should_return_one_node_and_a_next_line_with_a_limit_of_one() {
    let project = Project::new("acme");
    seed_gaps(&project, GAP_QUESTION);

    let output = in_project_raw(&project, &["list", "--limit", "1"]).run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert!(
        output.stdout.starts_with("✔ 1 node · "),
        "{}",
        output.stdout
    );
    assert!(
        output
            .stdout
            .contains("\nNext: omhl list --limit 1 --after-seq "),
        "{}",
        output.stdout
    );
}

#[test]
fn it_should_refuse_a_where_with_an_empty_value_on_an_enum_field() {
    let project = Project::new("acme");

    let refusal = list_refusal_of(&project, &["--where", "kind="]);

    assert_eq!(refusal["error"]["code"], json!("invalid-arguments"));
}

#[test]
fn it_should_match_only_the_node_whose_text_holds_the_equals_sign_after_the_first() {
    let project = Project::new("acme");
    open_work_item(&project);
    for (id, text) in [("premises.with-equals", "a=b"), ("premises.plain", "a")] {
        let data = json!({ "text": text, "status": "assumed", "work_item": W1 });
        let appended = append_in(&project, id, "premise", &data);
        assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
    }

    let ids = list_ids_of(&project, &["--where", "text=a=b"]);

    assert_eq!(ids, ["premises.with-equals"]);
}

fn text_refusal_of(project: &Project, args: &[&str]) -> Child {
    let output = in_project_raw(project, args).run();

    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert!(output.stdout.is_empty(), "stdout stays empty");

    output
}

#[test]
fn it_should_name_every_accepted_status_in_the_text_refusal_of_where_status() {
    let project = Project::new("acme");

    let output = text_refusal_of(&project, &["list", "--where", "status=nope"]);

    assert!(
        output.stderr.starts_with("✘ invalid-arguments · "),
        "{}",
        output.stderr
    );
    for value in ["open", "closed", "assumed", "confirmed"] {
        assert!(output.stderr.contains(value), "{value}: {}", output.stderr);
    }
}

#[test]
fn it_should_name_every_accepted_kind_in_the_text_refusal_of_where_kind() {
    let project = Project::new("acme");

    let output = text_refusal_of(
        &project,
        &["list", "--type", "divergence", "--where", "kind=nope"],
    );

    assert!(
        output.stderr.contains(&enum_values("divergence", "kind")),
        "{}",
        output.stderr
    );
}

#[test]
fn it_should_keep_the_json_fields_of_the_enum_refusal_of_where() {
    let project = Project::new("acme");

    let refusal = list_refusal_of(&project, &["--type", "premise", "--where", "status=nope"]);

    assert_eq!(
        refusal,
        list_refusal(
            "/where/0",
            &format!(
                "value is not one of the values the field allows: {}",
                enum_values("premise", "status")
            )
        )
    );
}

#[test]
fn it_should_refuse_an_invalid_where_with_the_same_code_when_an_id_prefix_is_given() {
    let project = Project::new("acme");
    let without = list_refusal_of(&project, &["--where", "kind"]);

    let with = list_refusal_of(&project, &["--id-prefix", "premises", "--where", "kind"]);

    assert_eq!(with["error"]["code"], without["error"]["code"]);
}

// attest: recusa do outcome

fn total_records(project: &Project) -> Value {
    json_line(&in_project(project, &["verify"]).run().stdout)["total_records"].clone()
}

#[test]
fn it_should_list_the_accepted_outcomes_in_the_text_refusal_of_attest() {
    let project = Project::new("acme");
    open_work_item(&project);

    let output = text_refusal_of(&project, &["attest", RUN_TESTS, W1, "--outcome", "nope"]);

    assert!(
        output
            .stderr
            .contains(&omhl::app::ATTEST_OUTCOMES.join(", ")),
        "{}",
        output.stderr
    );
}

#[test]
fn it_should_leave_the_chain_unchanged_when_attest_refuses_the_outcome() {
    let project = Project::new("acme");
    open_work_item(&project);
    let before = total_records(&project);

    let output = in_project(&project, &["attest", RUN_TESTS, W1, "--outcome", "nope"]).run();

    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert_eq!(total_records(&project), before);
}

#[test]
fn it_should_fall_back_to_the_after_seq_hint_when_a_where_value_has_a_tab() {
    let project = Project::new("acme");
    seed_gaps(&project, "Who\tpays");
    let args = gap_page_args("Who\tpays");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let seq = json_line(&in_project(&project, &args).run().stdout)["next_after_seq"].clone();

    let output = in_project_raw(&project, &args).run();

    assert_eq!(
        next_line(&output.stdout),
        format!(
            "Next: omhl list --after-seq {seq} with the same filters for more. One node in full: omhl get <id>."
        )
    );
}

#[test]
fn it_should_run_the_next_line_without_expanding_shell_metacharacters_of_a_where_value() {
    let project = Project::new("acme");
    let question = "a$(touch pwned);`touch pwned`|*!";
    seed_gaps(&project, question);
    let args = gap_page_args(question);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let first = in_project_raw(&project, &args).run();
    let line = next_line(&first.stdout)
        .trim_start_matches("Next: ")
        .to_owned();

    let next = run_in_shell(&project, &line);

    let stdout = String::from_utf8_lossy(&next.stdout);
    assert!(stdout.contains("gaps.g2"), "line: {line}\n{stdout}");
    assert!(!project.dir().join("pwned").exists(), "line: {line}");
}

#[test]
fn it_should_fall_back_to_the_after_seq_hint_when_a_where_value_has_a_zero_width_space() {
    let project = Project::new("acme");
    seed_gaps(&project, "Who\u{200B}pays");
    let args = gap_page_args("Who\u{200B}pays");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let seq = json_line(&in_project(&project, &args).run().stdout)["next_after_seq"].clone();

    let output = in_project_raw(&project, &args).run();

    assert_eq!(
        next_line(&output.stdout),
        format!(
            "Next: omhl list --after-seq {seq} with the same filters for more. One node in full: omhl get <id>."
        )
    );
}
