use crate::support;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use support::forge::forge;
use support::git::git_ok;
use support::hook::{bash_call, pre_tool_use};
use support::inproc::{base_env, run_cli_at, run_cli_with_env};
use support::knowledge::{
    SOURCE_FILE, SOURCE_TEXT, Who, accept, decision, fact, limit_fact, node, write_source,
};
use support::nesting::commit_all;
use support::omhl::{node_item, typed_work_item_data, work_item_data};
use support::project::Project;
use support::run::{Run, run_omhl_with_session};
use tempfile::TempDir;

const MARKER: &str = "MARKER-9b2a-free-text";
const DAY_NS: u64 = 86_400 * 1_000_000_000;
/// Separa o cabeçalho de hoje do envelhecido em um dia, com folga para o relógio de parede recuar.
const HALF_DAY_NS: u64 = DAY_NS / 2;
const KINDS: [&str; 4] = ["omhl.run", "omhl.total", "omhl.head", "omhl.cleanup"];
const OFF: &str = "version = 1\n\n[telemetry]\nenabled = false\n";
const NO_TABLE: &str = "version = 1\n";
const PROVIDER_ON: &str = "version = 1\n\n[provider]\nname = \"github\"\n";
const GATE_AND_PROVIDER_ON: &str =
    "version = 1\n\n[provider]\nname = \"github\"\n\n[creation_gate]\nenabled = true\n";
const BRANCH: &str = "feat/wi-w1__login";
const HOOK_PASS: &str = "ls -la";
/// Em minúsculas para caber num nome de branch e numa pasta de spec.
const SLUG_MARKER: &str = "marker-9b2a-free-text";
const SESSION: &str = "0b6f3c1e-5a2d-4f7b-9c11-8d2e4a6b7c90";

fn run(project: &Project, args: &[&str], stdin: &str) -> (ExitCode, Run) {
    run_omhl_with_session(project, args, stdin, false, None, None)
}

fn telemetry(project: &Project) -> PathBuf {
    project.xdg().join("omhl").join("telemetry.jsonl")
}

fn refused_append() -> String {
    json!({ "items": [{ "body": { "id": "work-items.w9", "type": "work-item", "data": { "title": MARKER } } }] })
        .to_string()
}

#[derive(Debug, Clone)]
struct Event {
    name: String,
    time: u64,
    observed: u64,
    attrs: BTreeMap<String, Value>,
}

fn lines_of(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The line as an event, or `None` when it is not a log line omhl understands.
fn maybe_event(line: &str) -> Option<Event> {
    let value: Value = serde_json::from_str(line).ok()?;

    value["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0]["eventName"]
        .is_string()
        .then(|| event_of(line))
}

fn event_of(line: &str) -> Event {
    let value: Value =
        serde_json::from_str(line).unwrap_or_else(|_| panic!("the line is JSON: {line}"));
    let record = &value["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0];
    let number = |name: &str| {
        record[name]
            .as_str()
            .and_then(|text| text.parse().ok())
            .unwrap_or(0)
    };
    let attrs = record["attributes"]
        .as_array()
        .expect("the record has attributes")
        .iter()
        .map(|entry| {
            let value = entry["value"]
                .as_object()
                .and_then(|kind| kind.values().next())
                .cloned()
                .unwrap_or(Value::Null);

            (
                entry["key"].as_str().expect("the key is text").to_owned(),
                value,
            )
        })
        .collect();

    Event {
        name: record["eventName"]
            .as_str()
            .expect("the event name is text")
            .to_owned(),
        time: number("timeUnixNano"),
        observed: number("observedTimeUnixNano"),
        attrs,
    }
}

fn events_of(path: &Path) -> Vec<Event> {
    lines_of(path)
        .iter()
        .filter_map(|line| maybe_event(line))
        .collect()
}

fn runs_of(project: &Project) -> Vec<Event> {
    events_of(&telemetry(project))
        .into_iter()
        .filter(|event| event.name == "omhl.run")
        .collect()
}

fn attr(event: &Event, key: &str) -> Value {
    event.attrs.get(key).cloned().unwrap_or(Value::Null)
}

fn code_of(event: &Event) -> String {
    event
        .attrs
        .get("error.type")
        .and_then(Value::as_str)
        .unwrap_or("none")
        .to_owned()
}

fn texts(event: &Event, key: &str) -> Vec<String> {
    attr(event, key)["values"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|value| value["stringValue"].as_str().map(str::to_owned))
        .collect()
}

/// `omhl` com sessão, papel e a marca do Claude Code dados.
fn run_as(
    project: &Project,
    args: &[&str],
    claude_code: bool,
    role: Option<&str>,
    session: Option<&str>,
) -> (ExitCode, Run) {
    run_omhl_with_session(
        project,
        args,
        "",
        claude_code,
        role,
        session.map(OsString::from),
    )
}

/// Roda `command` até a limpeza diária acontecer. A limpeza tenta a trava uma vez só, e um teste
/// em paralelo que esteja criando um processo pode segurá-la por um instante: cada tentativa parte
/// do mesmo arquivo.
fn until_cleaned<T>(project: &Project, mut command: impl FnMut() -> T) -> T {
    let path = telemetry(project);
    let seeded = fs::read(&path).ok();
    let started = now_ns();

    for _ in 0..50 {
        let outcome = command();
        let head = events_of(&path).into_iter().next();

        if head.is_some_and(|head| head.name == "omhl.head" && head.time > started - HALF_DAY_NS) {
            return outcome;
        }
        match &seeded {
            Some(bytes) => fs::write(&path, bytes).expect("the seeded file is restored"),
            None => fs::remove_file(&path).expect("the new file is removed"),
        }
    }
    panic!("no cleanup happened");
}

fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos() as u64
}

/// The same line with the instant of its record moved to `at_ns`.
fn at(line: &str, at_ns: u64) -> String {
    let mut value: Value = serde_json::from_str(line).expect("the line is JSON");

    value["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0]["timeUnixNano"] =
        json!(at_ns.to_string());

    value.to_string()
}

fn write(path: &Path, lines: &[String]) {
    let mut text = lines.join("\n");

    text.push('\n');
    fs::write(path, text).expect("the telemetry file is written");
}

/// One record in the project, so that runs that open the database have something to count.
fn with_a_record(project: &Project) {
    forge(
        project,
        support::author(),
        vec![node_item(
            "work-items.w1",
            "work-item",
            work_item_data("Login"),
        )],
    );
}

// One event per returning run

#[test]
fn it_should_append_one_run_event_for_each_returning_run_of_a_marked_project() {
    let project = Project::new("acme");
    let refusal = refused_append();
    let pass = bash_call(HOOK_PASS, None);
    let calls: [(&[&str], &str); 5] = [
        (&["list"], ""),
        (&["append"], refusal.as_str()),
        (&["list", "--no-such-option"], ""),
        (&["--help"][..], ""),
        (&["hook", "agent-role"][..], pass.as_str()),
    ];
    let mut recorded = Vec::new();

    for (args, stdin) in calls {
        let before = runs_of(&project).len();

        let (exit, _) = run(&project, args, stdin);

        let after = runs_of(&project);
        assert_eq!(after.len() - before, 1, "{args:?} leaves one run event");
        recorded.push((args.to_vec(), exit, after[after.len() - 1].clone()));
    }

    let [listed, refused, misused, helped, hooked] =
        <[(Vec<&str>, ExitCode, Event); 5]>::try_from(recorded).expect("five runs were recorded");
    let has = |event: &Event, key: &str| event.attrs.contains_key(key);

    assert_eq!(
        (
            listed.1,
            attr(&listed.2, "omhl.command"),
            attr(&listed.2, "omhl.project"),
            attr(&listed.2, "omhl.caller"),
            code_of(&listed.2),
        ),
        (
            ExitCode::SUCCESS,
            json!("list"),
            json!("acme"),
            json!("unmarked"),
            "none".to_owned()
        )
    );
    assert_eq!(
        (
            refused.1,
            code_of(&refused.2),
            attr(&refused.2, "omhl.field"),
        ),
        (
            ExitCode::FAILURE,
            "append-invalid".to_owned(),
            json!("items/body/kind")
        )
    );
    assert_eq!(
        (
            misused.1,
            code_of(&misused.2),
            attr(&misused.2, "omhl.command"),
            attr(&misused.2, "omhl.field"),
        ),
        (
            ExitCode::from(2),
            "usage-error".to_owned(),
            json!("list"),
            json!("UnknownArgument")
        )
    );
    assert_eq!(
        (helped.1, has(&helped.2, "omhl.command")),
        (ExitCode::SUCCESS, false)
    );
    assert_eq!(
        (
            hooked.1,
            attr(&hooked.2, "omhl.command"),
            attr(&hooked.2, "omhl.caller"),
            code_of(&hooked.2),
        ),
        (
            ExitCode::SUCCESS,
            json!("hook agent-role"),
            json!("claude-hook"),
            "none".to_owned()
        )
    );
}

#[test]
fn it_should_record_no_run_outside_a_project() {
    let outside = TempDir::new().expect("the folder is created");
    let data = TempDir::new().expect("the folder is created");
    let pass = bash_call(HOOK_PASS, None);

    for (args, stdin) in [
        (&["list"][..], ""),
        (&["--help"][..], ""),
        (&["hook", "agent-role"][..], pass.as_str()),
    ] {
        let _ = run_cli_at(outside.path(), data.path(), false, args, stdin);
    }

    assert_eq!(
        fs::read_dir(data.path())
            .expect("the folder is read")
            .count(),
        0
    );
}

#[test]
fn it_should_record_nothing_with_the_data_folder_inside_the_project_however_it_is_reached() {
    let project = Project::new("acme");
    let outside = TempDir::new().expect("the folder is created");
    let inside = project.dir().join("data");
    let link = outside.path().join("link");
    // Parte de fora do projeto e volta para dentro dele por `..`.
    let dotted = outside
        .path()
        .join("..")
        .join(project.dir().file_name().expect("the project has a name"))
        .join("data");
    let real_project = fs::canonicalize(project.dir()).expect("the project exists");

    fs::create_dir(&inside).expect("the data folder is created");
    symlink(&inside, &link).expect("the link is created");
    for folder in [&link, &dotted] {
        assert!(
            !folder.starts_with(project.dir()),
            "the path does not read as inside"
        );
        assert!(
            fs::canonicalize(folder)
                .expect("the folder exists")
                .starts_with(&real_project),
            "the folder is inside the project"
        );
    }
    let answer = |data: &Path| run_cli_at(project.dir(), data, false, &["report", "codes"], "");
    let expected = answer(project.xdg());
    let answers = [&inside, &link, &dotted].map(|data| answer(data));

    assert_eq!(expected.0, ExitCode::SUCCESS);
    assert_eq!(answers, [expected.clone(), expected.clone(), expected]);
    assert_eq!(
        runs_of(&project).len(),
        1,
        "only the run with the folder outside"
    );
    assert_eq!(
        fs::read_dir(&inside).expect("the folder is read").count(),
        0,
        "nothing is written inside the project"
    );
}

#[test]
fn it_should_record_with_a_data_folder_that_is_a_link_to_a_folder_outside_the_project() {
    let project = Project::new("acme");
    let outside = TempDir::new().expect("the folder is created");
    let link = project.dir().join("data");

    symlink(outside.path(), &link).expect("the link is created");
    assert!(
        !fs::canonicalize(&link)
            .expect("the link resolves")
            .starts_with(fs::canonicalize(project.dir()).expect("the project exists")),
        "the folder is outside the project"
    );
    let answer = |data: &Path| run_cli_at(project.dir(), data, false, &["report", "codes"], "");
    let expected = answer(project.xdg());
    let linked = answer(&link);

    assert_eq!(linked, expected);
    assert_eq!(
        events_of(&outside.path().join("omhl").join("telemetry.jsonl"))
            .iter()
            .filter(|event| event.name == "omhl.run")
            .count(),
        1
    );
}

#[test]
fn it_should_record_no_run_that_takes_the_database_option() {
    let project = Project::new("acme");
    let db = project.dir().join("given.db");
    let db = db.to_str().expect("the path is UTF-8");

    for args in [
        &["list", "--format", "json"][..],
        &["list", "--no-such-option"],
    ] {
        let mut call = vec!["--db", db];

        call.extend_from_slice(args);
        let _ = run(&project, &call, "");
    }

    assert!(!telemetry(&project).exists());
}

#[test]
fn it_should_carry_the_record_count_only_when_the_run_opened_the_database() {
    let project = Project::new("acme");
    with_a_record(&project);

    let (listed, _) = run(&project, &["list"], "");
    let (coded, _) = run(&project, &["report", "codes"], "");
    let recorded_runs = runs_of(&project);

    assert_eq!(recorded_runs.len(), 2);
    let [list_event, codes_event] = [recorded_runs[0].clone(), recorded_runs[1].clone()];

    assert_eq!((listed, coded), (ExitCode::SUCCESS, ExitCode::SUCCESS));
    assert_eq!(list_event.attrs["omhl.records"], json!("1"));
    assert_eq!(codes_event.attrs["omhl.command"], json!("report codes"));
    assert!(!codes_event.attrs.contains_key("omhl.records"));
}

#[test]
fn it_should_record_who_ran_what_on_which_record_and_how_much_it_wrote() {
    let project = Project::with_git("acme");
    with_a_record(&project);
    let (_, version) = run_as(&project, &["--version"], false, None, None);
    let args = [
        "attest",
        "checks.run-tests",
        "work-items.w1",
        "--outcome",
        "passed",
        "--format",
        "json",
    ];

    let (exit, output) = run_as(&project, &args, true, None, Some(SESSION));
    let line = lines_of(&telemetry(&project))
        .into_iter()
        .rfind(|line| event_of(line).name == "omhl.run")
        .expect("the file has a run line");
    let event = event_of(&line);
    let (read, _) = run_as(
        &project,
        &["get", "work-items.w1"],
        true,
        Some("omhl:verifier"),
        Some(SESSION),
    );
    let by_role = runs_of(&project).pop().expect("the run is recorded");
    let _ = run_as(&project, &["list"], true, None, None);
    let flag_only = runs_of(&project).pop().expect("the run is recorded");

    assert_eq!(exit, ExitCode::SUCCESS, "{}", output.stderr);
    assert_eq!(read, ExitCode::SUCCESS);
    assert_eq!(
        (
            attr(&by_role, "omhl.role"),
            attr(&by_role, "session.id"),
            attr(&by_role, "omhl.work_item"),
            texts(&by_role, "omhl.target"),
        ),
        (
            json!("omhl:verifier"),
            json!(SESSION),
            json!("work-items.w1"),
            vec!["work-items.w1".to_owned()],
        )
    );
    let mut target = texts(&event, "omhl.target");
    target.sort();
    let options = texts(&event, "omhl.options");
    assert_eq!(target, ["checks.run-tests", "work-items.w1"]);
    assert_eq!(
        [
            "omhl.command",
            "omhl.work_item",
            "session.id",
            "omhl.format",
            "omhl.output_bytes",
            "omhl.caller",
            "omhl.claude_code",
        ]
        .map(|key| attr(&event, key)),
        [
            json!("attest"),
            json!("work-items.w1"),
            json!(SESSION),
            json!("json"),
            json!((output.stdout.len() + output.stderr.len()).to_string()),
            json!("agent"),
            json!(true),
        ]
    );
    assert!(
        ["--outcome", "--format"]
            .iter()
            .all(|name| options.iter().any(|option| option == name)),
        "{options:?}"
    );
    assert!(
        options.iter().all(|option| option.starts_with("--")),
        "only option names: {options:?}"
    );
    let value: Value = serde_json::from_str(&line).expect("the line is JSON");
    let service_version = value["resourceLogs"][0]["resource"]["attributes"]
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["key"] == "service.version")
        })
        .and_then(|entry| entry["value"]["stringValue"].as_str())
        .expect("the line names the version");
    assert_eq!(
        version.stdout.trim().strip_prefix("omhl "),
        Some(service_version)
    );
    assert_eq!(
        (
            attr(&flag_only, "omhl.caller"),
            attr(&flag_only, "omhl.claude_code"),
        ),
        (json!("agent"), json!(false))
    );
}

// Duration and its parts

#[test]
fn it_should_give_a_run_that_calls_git_and_writes_a_record_its_parts_within_the_total() {
    let project = Project::with_git("acme");
    with_a_record(&project);

    let (exit, _) = run(
        &project,
        &[
            "attest",
            "checks.run-tests",
            "work-items.w1",
            "--outcome",
            "passed",
        ],
        "",
    );
    let event = runs_of(&project).pop().expect("the run is recorded");

    assert_eq!(exit, ExitCode::SUCCESS, "the attestation is written");
    let number = |name: &str| {
        event
            .attrs
            .get(name)
            .and_then(Value::as_str)
            .and_then(|text| text.parse::<u64>().ok())
            .unwrap_or_else(|| panic!("{name} is a count of microseconds: {:?}", event.attrs))
    };
    let (total, lock, disk) = (
        number("omhl.duration_us"),
        number("omhl.lock_us"),
        number("omhl.disk_us"),
    );
    let git = number("omhl.child_us.git");
    let children: u64 = event
        .attrs
        .keys()
        .filter(|name| name.starts_with("omhl.child_us."))
        .map(|name| number(name))
        .sum();

    assert!(
        git > 0 && disk > 0,
        "git ran and a record was saved: {git} {disk}"
    );
    assert!(
        lock + disk + children <= total,
        "{lock} + {disk} + {children} is not above {total}"
    );
}

// The refusal code of each outcome

#[test]
fn it_should_record_the_refusal_code_and_field_of_a_command_a_hook_and_the_creation_gate() {
    let project = Project::with_workflow(Some(GATE_AND_PROVIDER_ON));
    forge(
        &project,
        support::agent_author(),
        vec![node_item(
            "work-items.w1",
            "work-item",
            work_item_data("Login"),
        )],
    );
    let guard =
        |command: &str| pre_tool_use("Bash", Some(project.dir()), &json!({ "command": command }));
    let dot_git = project.dir().join(".git");

    let cases: [(&[&str], &str, String, &str, &str); 7] = [
        (
            &["append"],
            "append",
            refused_append(),
            "append-invalid",
            "items/body/kind",
        ),
        (
            &["list", "--no-such-option"],
            "list",
            String::new(),
            "usage-error",
            "UnknownArgument",
        ),
        (
            &["hook", "agent-role"],
            "hook agent-role",
            bash_call("omhl list && echo done", Some("oh-my-hexflow:verifier")),
            "compound-command",
            "",
        ),
        (
            &["hook", "spec-lock"],
            "hook spec-lock",
            pre_tool_use(
                "Edit",
                None,
                &json!({ "file_path": dot_git.join(".omhl/specs/w/part-01.md"), "old_string": "a", "new_string": "b" }),
            ),
            "git-dir-protected",
            "",
        ),
        (
            &["hook", "command-guard"],
            "hook command-guard",
            guard(&format!("git switch -c {BRANCH}")),
            "worktree-gate-refused",
            "",
        ),
        (
            &["hook", "command-guard"],
            "hook command-guard",
            guard("gh pr merge 1"),
            "merge-through-omhl",
            "",
        ),
        (
            &["gate-worktree", "--branch", BRANCH],
            "gate-worktree",
            String::new(),
            "worktree-gate-refused",
            "branch",
        ),
    ];

    for (args, command, stdin, code, field) in cases {
        let _ = run(&project, args, &stdin);
        let event = runs_of(&project)
            .pop()
            .unwrap_or_else(|| panic!("{args:?} is recorded"));

        assert_eq!(
            (code_of(&event), event.attrs["omhl.command"].clone()),
            (code.to_owned(), json!(command)),
            "{args:?}"
        );
        assert_eq!(
            event.attrs.get("omhl.field").and_then(Value::as_str),
            (!field.is_empty()).then_some(field),
            "{args:?}"
        );
    }
}

#[test]
fn it_should_record_the_failure_code_of_a_hook_that_only_warns() {
    let project = Project::with_workflow(Some("version = 999\n"));
    let stdin = pre_tool_use(
        "Bash",
        Some(project.dir()),
        &json!({ "command": format!("git switch -c {BRANCH}") }),
    );

    let (exit, run_output) = run(&project, &["hook", "command-guard"], &stdin);
    let event = runs_of(&project).pop().expect("the hook run is recorded");

    assert_eq!(exit, ExitCode::SUCCESS);
    assert!(run_output.stdout.contains("creation-gate-unavailable"));
    assert_eq!(code_of(&event), "invalid-workflow-config");
}

#[test]
fn it_should_record_no_refusal_for_a_hook_that_does_not_refuse_the_call() {
    let (passing, warned) = (
        Project::with_git("acme"),
        Project::with_workflow(Some(PROVIDER_ON)),
    );
    let pass = pre_tool_use(
        "Bash",
        Some(passing.dir()),
        &json!({ "command": "git switch -c feat/wi-x__y" }),
    );
    let warning = pre_tool_use(
        "mcp__github__create_or_update_file",
        Some(warned.dir()),
        &json!({ "owner": "acme", "repo": "widgets", "branch": "main" }),
    );

    let (pass_exit, pass_output) = run(&passing, &["hook", "command-guard"], &pass);
    let (warn_exit, warn_output) = run(&warned, &["hook", "mcp-write-warning"], &warning);
    let events = [&passing, &warned]
        .map(|project| runs_of(project).pop().expect("the hook run is recorded"));

    assert_eq!(
        (pass_exit, pass_output.stdout.as_str()),
        (ExitCode::SUCCESS, "")
    );
    assert_eq!(warn_exit, ExitCode::SUCCESS);
    assert!(warn_output.stdout.contains("protected-branch-push"));
    assert!(
        events
            .iter()
            .all(|event| !event.attrs.contains_key("error.type"))
    );
}

// Nothing typed reaches the file

#[test]
fn it_should_keep_out_of_the_file_a_marker_put_in_every_free_value_of_a_run() {
    let project = Project::with_git("acme");
    let branch = format!("feat/{MARKER}");
    let work_branch = format!("feat/wi-w1__{SLUG_MARKER}");
    let option = format!("--{MARKER}");
    let marker_key = json!({ (MARKER): true, "items": [{ "body": { "id": "work-items.w9", "type": "work-item", "data": { "title": MARKER } } }] });
    let calls: [(&[&str], String); 6] = [
        (&["list", "--type", MARKER], String::new()),
        (&["list", option.as_str()], String::new()),
        (&[MARKER], String::new()),
        (&["append"], marker_key.to_string()),
        (&["gate-delivery", "work-items.w1"], String::new()),
        (
            &["hook", "agent-role"],
            bash_call(&format!("echo {MARKER} && omhl list"), None),
        ),
    ];
    let spec = project
        .dir()
        .join(format!(".omhl/specs/wi-w1__{SLUG_MARKER}/part-01.md"));
    // Chamadas em que a branch ou o caminho dão o work item como alvo.
    let targeted: [(&[&str], String); 3] = [
        (&["gate-worktree", "--branch", &work_branch], String::new()),
        (
            &["hook", "command-guard"],
            pre_tool_use(
                "Bash",
                Some(project.dir()),
                &json!({ "command": format!("git switch -c {work_branch}") }),
            ),
        ),
        (
            &["hook", "spec-lock"],
            pre_tool_use(
                "Edit",
                Some(project.dir()),
                &json!({ "file_path": spec, "old_string": "a", "new_string": "b" }),
            ),
        ),
    ];

    git_ok(project.dir(), &["switch", "-c", &branch]);
    for (args, stdin) in &calls {
        let _ = run(&project, args, stdin);
    }
    let targets: Vec<Vec<String>> = targeted
        .iter()
        .map(|(args, stdin)| {
            let _ = run(&project, args, stdin);
            let event = runs_of(&project).pop().expect("the run is recorded");

            texts(&event, "omhl.target")
        })
        .collect();
    let role = format!("omhl:{SLUG_MARKER}");
    let _ = run_as(&project, &["list"], false, Some(&role), None);
    let with_role = runs_of(&project).pop().expect("the run is recorded");

    let file = fs::read_to_string(telemetry(&project)).expect("the runs were recorded");

    assert_eq!(runs_of(&project).len(), calls.len() + targeted.len() + 1);
    assert_eq!(targets, vec![vec!["work-items.w1".to_owned()]; 3]);
    assert_eq!(
        (
            attr(&with_role, "omhl.role"),
            attr(&with_role, "omhl.caller")
        ),
        (Value::Null, json!("agent"))
    );
    assert!(
        !file.to_lowercase().contains(SLUG_MARKER),
        "the file holds none of the marker"
    );
}

// The lines and a telemetry that fails

fn structural_faults(line: &str) -> Vec<String> {
    let mut faults = Vec::new();
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return vec!["the line is not JSON".to_owned()],
    };
    let name = format!(
        "{}: ",
        value["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0]["eventName"]
            .as_str()
            .unwrap_or("?")
    );
    let (logs, scopes, records) = (
        &value["resourceLogs"],
        &value["resourceLogs"][0]["scopeLogs"],
        &value["resourceLogs"][0]["scopeLogs"][0]["logRecords"],
    );
    let decimal = |slot: &Value| {
        slot.as_str()
            .is_some_and(|text| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
    };

    if [logs, scopes, records].map(|list| list.as_array().map_or(0, Vec::len)) != [1, 1, 1] {
        faults.push(format!("{name}not one resource, one scope and one record"));
    }
    if !KINDS.contains(
        &value["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0]["eventName"]
            .as_str()
            .unwrap_or(""),
    ) {
        faults.push(format!("{name}unknown event name"));
    }
    let resource = |key: &str| {
        value["resourceLogs"][0]["resource"]["attributes"]
            .as_array()
            .and_then(|entries| entries.iter().find(|entry| entry["key"] == key))
            .and_then(|entry| entry["value"]["stringValue"].as_str())
            .unwrap_or("")
            .to_owned()
    };

    if (
        resource("service.name"),
        resource("service.version").is_empty(),
    ) != ("omhl".to_owned(), false)
    {
        faults.push(format!("{name}the service is not named"));
    }
    let record = &value["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0];

    for field in ["timeUnixNano", "observedTimeUnixNano"] {
        if !decimal(&record[field]) {
            faults.push(format!("{name}{field} is not a decimal string"));
        }
    }
    let mut keys: Vec<&str> = Vec::new();

    for entry in record["attributes"].as_array().into_iter().flatten() {
        let key = entry["key"].as_str().unwrap_or("");

        keys.push(key);
        let value = &entry["value"];

        if value.as_object().is_none_or(|kind| kind.len() != 1) {
            faults.push(format!("{name}{key} has not exactly one value"));
        }
        if value.get("intValue").is_some_and(|number| !decimal(number)) {
            faults.push(format!(
                "{name}{key} has an integer that is not a decimal string"
            ));
        }
    }
    keys.sort();
    if keys.windows(2).any(|pair| pair[0] == pair[1]) {
        faults.push(format!("{name}a repeated attribute key"));
    }

    faults
}

/// A file with the four kinds: one old run folded by the cleanup of the next command.
fn file_with_the_four_kinds() -> (Project, Vec<String>) {
    let project = Project::new("acme");

    until_cleaned(&project, || run(&project, &["list"], ""));
    run(
        &project,
        &["hook", "agent-role"],
        &bash_call(HOOK_PASS, None),
    );
    run(&project, &["append"], &refused_append());

    let now = now_ns();
    let mut lines = lines_of(&telemetry(&project));

    lines[0] = at(&lines[0], now - DAY_NS);
    lines[1] = at(&lines[1], now - 40 * DAY_NS);
    write(&telemetry(&project), &lines);

    until_cleaned(&project, || run(&project, &["list"], ""));

    (project, lines)
}

#[test]
fn it_should_write_lines_that_each_parse_alone_as_one_log_of_one_of_the_four_kinds() {
    let (project, _) = file_with_the_four_kinds();

    let lines = lines_of(&telemetry(&project));
    let names: Vec<String> = lines.iter().map(|line| event_of(line).name).collect();
    let faulty: Vec<Vec<String>> = lines
        .iter()
        .map(|line| structural_faults(line))
        .filter(|faults| !faults.is_empty())
        .collect();

    assert_eq!(names.first().map(String::as_str), Some("omhl.head"));
    assert_eq!(names.last().map(String::as_str), Some("omhl.cleanup"));
    assert!(
        KINDS
            .iter()
            .all(|kind| names.iter().any(|name| name == kind)),
        "{names:?}"
    );
    assert_eq!(faulty, Vec::<Vec<String>>::new());
}

#[test]
fn it_should_answer_the_same_with_the_file_locked_as_with_telemetry_off() {
    let (on, off) = (
        Project::with_workflow(Some(NO_TABLE)),
        Project::with_workflow(Some(OFF)),
    );
    let calls: [(&[&str], String); 3] = [
        (&["list", "--format", "json"], String::new()),
        (&["append"], refused_append()),
        (
            &["hook", "agent-role"],
            bash_call("omhl list && echo done", Some("oh-my-hexflow:verifier")),
        ),
    ];

    with_a_record(&on);
    with_a_record(&off);
    run(&on, &["list"], "");
    let path = telemetry(&on);
    let guard = OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("the file is opened");

    guard.lock().expect("the lock is taken");
    let probe = OpenOptions::new().append(true).open(&path);

    assert!(
        match probe {
            Err(_) => true,
            Ok(probe) => probe.try_lock_shared().is_err(),
        },
        "the file is exclusively locked"
    );
    let before = fs::read(&path).expect("the file is read");
    // Em outra thread: uma trava que bloqueasse penduraria a suíte em vez de reprovar.
    let (sender, receiver) = mpsc::channel();
    let pending = calls.clone();
    std::thread::spawn(move || {
        let answers: Vec<(ExitCode, String, String)> = pending
            .iter()
            .map(|(args, stdin)| {
                let (exit, output) = run(&on, args, stdin);

                (exit, output.stdout, output.stderr)
            })
            .collect();

        let _ = sender.send((answers, on));
    });
    let (locked, _on) = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("the runs did not wait");
    let unlocked: Vec<(ExitCode, String, String)> = calls
        .iter()
        .map(|(args, stdin)| {
            let (exit, output) = run(&off, args, stdin);

            (exit, output.stdout, output.stderr)
        })
        .collect();

    assert_eq!(locked, unlocked);
    assert_eq!(
        fs::read(&path).expect("the file is read"),
        before,
        "no line is added"
    );
}

struct Writable(PathBuf);

impl Drop for Writable {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o600));
    }
}

#[test]
fn it_should_answer_the_same_with_an_unwritable_file_as_with_telemetry_off() {
    let (on, off) = (
        Project::with_workflow(Some(NO_TABLE)),
        Project::with_workflow(Some(OFF)),
    );
    let calls: [(&[&str], String); 2] = [
        (&["list"], String::new()),
        (
            &["hook", "agent-role"],
            bash_call("omhl list && echo done", Some("oh-my-hexflow:verifier")),
        ),
    ];

    with_a_record(&on);
    with_a_record(&off);
    run(&on, &["list"], "");
    let path = telemetry(&on);
    let writable = Writable(path.clone());

    fs::set_permissions(&path, fs::Permissions::from_mode(0o400))
        .expect("the file becomes read-only");
    assert!(
        OpenOptions::new().append(true).open(&path).is_err(),
        "the file cannot be opened for writing"
    );
    let before = fs::read(&path).expect("the file is read");
    let refused: Vec<(ExitCode, String, String)> = calls
        .iter()
        .map(|(args, stdin)| {
            let (exit, output) = run(&on, args, stdin);

            (exit, output.stdout, output.stderr)
        })
        .collect();
    let allowed: Vec<(ExitCode, String, String)> = calls
        .iter()
        .map(|(args, stdin)| {
            let (exit, output) = run(&off, args, stdin);

            (exit, output.stdout, output.stderr)
        })
        .collect();

    assert_eq!(refused, allowed);
    assert_eq!(
        fs::read(&path).expect("the file is read"),
        before,
        "no line is added"
    );
    drop(writable);
}

#[test]
fn it_should_keep_every_line_whole_when_many_runs_write_at_the_same_time() {
    let project = Project::with_workflow(Some(NO_TABLE));
    const RUNS: usize = 16;

    until_cleaned(&project, || run(&project, &["list"], ""));
    std::thread::scope(|scope| {
        for _ in 0..RUNS {
            scope.spawn(|| {
                let _ = run(&project, &["list"], "");
            });
        }
    });

    let lines = lines_of(&telemetry(&project));
    let whole: Vec<Event> = lines.iter().map(|line| event_of(line)).collect();
    let names: Vec<String> = whole.iter().map(|event| event.name.clone()).collect();

    assert_eq!(lines.len(), RUNS + 3);
    assert_eq!(
        names
            .iter()
            .filter(|name| name.as_str() == "omhl.run")
            .count(),
        RUNS + 1
    );
}

// The daily cleanup

#[test]
fn it_should_not_rewrite_the_file_when_only_a_hook_runs() {
    let project = Project::with_git("acme");

    for _ in 0..2 {
        run(
            &project,
            &["hook", "agent-role"],
            &bash_call(HOOK_PASS, None),
        );
    }
    let now = now_ns();
    let mut lines = lines_of(&telemetry(&project));

    lines[0] = at(&lines[0], now - DAY_NS);
    write(&telemetry(&project), &lines);

    let (exit, _) = run(
        &project,
        &["hook", "agent-role"],
        &bash_call(HOOK_PASS, None),
    );
    let after = lines_of(&telemetry(&project));

    assert_eq!(exit, ExitCode::SUCCESS);
    assert_eq!(after[0], lines[0], "the head is the one written by hand");
    assert_eq!(
        after.len(),
        lines.len() + 1,
        "the hook only appends its own line"
    );
    assert!(
        !(events_of(&telemetry(&project))
            .iter()
            .any(|event| event.name == "omhl.total"))
    );
}

#[test]
fn it_should_not_rewrite_the_file_when_a_git_hook_runs() {
    let project = Project::with_git("acme");
    until_cleaned(&project, || run(&project, &["list"], ""));
    let now = now_ns();
    let mut lines = lines_of(&telemetry(&project));
    lines[0] = at(&lines[0], now - DAY_NS);
    write(&telemetry(&project), &lines);
    let seen = || {
        (
            lines_of(&telemetry(&project))[0].clone(),
            runs_of(&project)
                .pop()
                .map(|event| attr(&event, "omhl.caller")),
        )
    };

    let _ = run(
        &project,
        &["check", "run", "--event", "before-commit", "--pre-commit"],
        "",
    );
    let after_flag = seen();
    let index = project.dir().join(".git/index");
    let mut env = base_env(project.xdg(), false);
    env.git_index_file = Some(index.as_os_str());
    let (listed, _, listed_stderr) = run_cli_with_env(project.dir(), &env, &["list"], "");
    let after_index = seen();
    until_cleaned(&project, || run(&project, &["list"], ""));
    let after_a_command = events_of(&telemetry(&project));

    let untouched = (lines[0].clone(), Some(json!("git-hook")));
    assert_eq!(listed, ExitCode::SUCCESS, "{listed_stderr}");
    assert_eq!((after_flag, after_index), (untouched.clone(), untouched));
    assert!(
        after_a_command[0].time > now - HALF_DAY_NS,
        "the cleanup was due, and a command does it"
    );
}

#[test]
fn it_should_keep_adding_to_the_totals_of_the_file_on_a_later_cleanup() {
    let project = Project::with_git("acme");
    with_a_record(&project);
    until_cleaned(&project, || run(&project, &["list"], ""));
    run(&project, &["list"], "");
    // Envelhece o cabeçalho e a primeira execução ainda detalhada, e roda um comando.
    let clean_one_old_run = || {
        let now = now_ns();
        let mut lines = lines_of(&telemetry(&project));
        let index = lines
            .iter()
            .position(|line| event_of(line).name == "omhl.run")
            .expect("the file has a run line");
        let duration: u64 = attr(&event_of(&lines[index]), "omhl.duration_us")
            .as_str()
            .and_then(|text| text.parse().ok())
            .expect("the run has a duration");

        lines[0] = at(&lines[0], now - DAY_NS);
        lines[index] = at(&lines[index], now - 40 * DAY_NS);
        write(&telemetry(&project), &lines);
        until_cleaned(&project, || run(&project, &["list"], ""));

        duration
    };
    let total_of = |events: &[Event]| {
        let totals: Vec<&Event> = events
            .iter()
            .filter(|event| event.name == "omhl.total")
            .collect();

        assert_eq!(totals.len(), 1, "the runs of one key share a total");
        totals[0].clone()
    };

    let first = clean_one_old_run();
    let earlier = total_of(&events_of(&telemetry(&project)));
    let second = clean_one_old_run();
    let events = events_of(&telemetry(&project));
    let total = total_of(&events);

    assert!(first > 0 && second > 0, "the runs take time");
    assert_eq!(
        [
            "omhl.runs",
            "omhl.records",
            "omhl.records_runs",
            "omhl.duration_us",
        ]
        .map(|key| attr(&total, key)),
        [
            json!("2"),
            json!("2"),
            json!("2"),
            json!((first + second).to_string()),
        ]
    );
    assert_eq!(total.observed, events[0].time);
    assert!(total.observed != earlier.observed, "the instant is renewed");
}

#[test]
fn it_should_fold_the_old_runs_into_totals_and_keep_the_rest_as_it_was_after_a_cleanup() {
    let project = Project::with_git("acme");
    let garbage = "this line is not a log of omhl";

    with_a_record(&project);
    until_cleaned(&project, || {
        run_as(
            &project,
            &["get", "work-items.w1"],
            true,
            Some("omhl:verifier"),
            Some(SESSION),
        )
    });
    for _ in 0..2 {
        run(
            &project,
            &["hook", "agent-role"],
            &bash_call(HOOK_PASS, None),
        );
    }
    run(&project, &["list"], "");
    run(&project, &["append"], &refused_append());

    let now = now_ns();
    let mut lines = lines_of(&telemetry(&project));
    let run_lines: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| event_of(line).name == "omhl.run")
        .map(|(index, _)| index)
        .collect();

    assert_eq!(run_lines.len(), 5);
    let [old_run, old_pass, recent_pass, recent_list, recent_append] =
        <[usize; 5]>::try_from(run_lines.as_slice()).expect("five run lines");
    let to_fold = event_of(&lines[old_run]);

    assert_eq!(
        ["omhl.records", "omhl.role", "session.id", "omhl.work_item"]
            .map(|key| attr(&to_fold, key)),
        [
            json!("1"),
            json!("omhl:verifier"),
            json!(SESSION),
            json!("work-items.w1"),
        ],
        "the run to fold carries what a total drops"
    );
    assert!(
        !texts(&to_fold, "omhl.target").is_empty(),
        "it has a target"
    );

    lines[0] = at(&lines[0], now - DAY_NS);
    lines[old_run] = at(&lines[old_run], now - 40 * DAY_NS);
    lines[old_pass] = at(&lines[old_pass], now - 40 * DAY_NS);
    lines[recent_pass] = at(&lines[recent_pass], now - 5 * DAY_NS);
    let cleanup = lines
        .iter()
        .find(|line| event_of(line).name == "omhl.cleanup")
        .expect("the file has a cleanup line");
    let old_cleanup = at(cleanup, now - 40 * DAY_NS);
    lines.push(old_cleanup.clone());
    lines.push(garbage.to_owned());
    write(&telemetry(&project), &lines);
    let runs_before = 5;

    let (exit, _) = until_cleaned(&project, || run(&project, &["list"], ""));

    assert_eq!(exit, ExitCode::SUCCESS);
    let after = lines_of(&telemetry(&project));
    let events = events_of(&telemetry(&project));
    let totals: Vec<&Event> = events
        .iter()
        .filter(|event| event.name == "omhl.total")
        .collect();
    let head = &events[0];
    let remaining = events
        .iter()
        .filter(|event| event.name == "omhl.run")
        .count();
    assert_eq!(
        (head.name.as_str(), head.time > now - HALF_DAY_NS),
        ("omhl.head", true)
    );
    let mut folded_totals: Vec<[Value; 5]> = totals
        .iter()
        .map(|total| {
            [
                "omhl.command",
                "omhl.role",
                "omhl.runs",
                "omhl.records",
                "omhl.day",
            ]
            .map(|key| attr(total, key))
        })
        .collect();
    folded_totals.sort_by_key(|total| format!("{total:?}"));
    let pass = |day: Value| {
        [
            json!("hook agent-role"),
            Value::Null,
            json!("1"),
            json!("0"),
            day,
        ]
    };
    let mut expected = vec![
        [
            json!("get"),
            json!("omhl:verifier"),
            json!("1"),
            json!("1"),
            Value::Null,
        ],
        pass(Value::Null),
        pass(json!(day_of(now - 5 * DAY_NS))),
    ];
    expected.sort_by_key(|total| format!("{total:?}"));
    assert_eq!(folded_totals, expected);
    assert!(totals.iter().all(|total| {
        total.observed == head.time
            && ["session.id", "omhl.work_item", "omhl.target"]
                .iter()
                .all(|key| !total.attrs.contains_key(*key))
    }));
    assert!(
        [recent_list, recent_append]
            .iter()
            .all(|index| after.contains(&lines[*index])),
        "the recent runs stay byte by byte"
    );
    assert!(!after.contains(&old_cleanup), "the old cleanup is dropped");
    assert_eq!(
        remaining + totals.len(),
        runs_before + 1,
        "no run is lost or counted twice"
    );
    assert!(
        events
            .iter()
            .filter(|event| event.name == "omhl.run")
            .all(|event| event.time >= now - 30 * DAY_NS),
        "no run older than the retention stays a run"
    );
    assert!(
        [old_run, old_pass, recent_pass]
            .iter()
            .all(|index| !after.contains(&lines[*index])),
        "the old runs are no longer run lines"
    );
    assert!(
        after.contains(&garbage.to_owned()),
        "a line that is not a log stays"
    );
    let cleanups: Vec<&Event> = events
        .iter()
        .filter(|event| event.name == "omhl.cleanup")
        .collect();

    assert_eq!(
        cleanups.len(),
        2,
        "the cleanup of the first run stays, and the new one is appended"
    );
    assert_eq!(
        (
            events
                .last()
                .expect("the cleanup closes the file")
                .name
                .as_str(),
            cleanups[0].attrs.contains_key("omhl.held_ms"),
        ),
        ("omhl.cleanup", true)
    );
}

#[test]
fn it_should_copy_as_it_is_a_line_with_an_unknown_attribute_event_name_or_field() {
    let project = Project::with_git("acme");

    until_cleaned(&project, || run(&project, &["list"], ""));
    let now = now_ns();
    let mut lines = lines_of(&telemetry(&project));
    let old_run = lines
        .iter()
        .find(|line| event_of(line).name == "omhl.run")
        .map(|line| at(line, now - 40 * DAY_NS))
        .expect("the file has a run line");
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut value: Value = serde_json::from_str(&old_run).expect("the line is JSON");

        change(&mut value["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0]);
        value.to_string()
    };
    let unknown = [
        changed(&|record| {
            record["attributes"]
                .as_array_mut()
                .expect("the record has attributes")
                .push(
                    json!({ "key": "omhl.unknown-attribute", "value": { "stringValue": "kept" } }),
                );
        }),
        changed(&|record| record["eventName"] = json!("omhl.unknown-kind")),
        changed(&|record| record["unknownField"] = json!("kept")),
    ];

    lines[0] = at(&lines[0], now - DAY_NS);
    lines.extend(unknown.iter().cloned());
    write(&telemetry(&project), &lines);

    until_cleaned(&project, || run(&project, &["list"], ""));
    let after = lines_of(&telemetry(&project));

    assert!(
        event_of(&after[0]).time > now - HALF_DAY_NS,
        "the file was rewritten"
    );
    assert_eq!(
        unknown.map(|line| after.contains(&line)),
        [true, true, true]
    );
}

/// The UTC day of an instant, as `YYYY-MM-DD` (the civil-from-days algorithm of Howard Hinnant).
fn day_of(ns: u64) -> String {
    let z = (ns / 1_000_000_000 / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };

    format!("{year:04}-{month:02}-{day:02}")
}

// The switch

#[test]
fn it_should_record_with_the_telemetry_table_missing_and_with_nothing_declared() {
    let projects = [
        Project::with_workflow(None),
        Project::with_workflow(Some(NO_TABLE)),
        Project::with_workflow(Some("version = 1\n\n[telemetry]\n")),
    ];

    for project in &projects {
        let (exit, _) = run(project, &["list"], "");

        assert_eq!(exit, ExitCode::SUCCESS);
        assert_eq!(runs_of(project).len(), 1, "{:?}", project.dir());
    }
}

#[test]
fn it_should_record_nothing_with_the_table_off_and_leave_the_lines_in_place() {
    let project = Project::with_workflow(Some(NO_TABLE));

    run(&project, &["list"], "");
    let before = fs::read(telemetry(&project)).expect("the file is read");
    project.write_workflow(OFF);
    run(&project, &["list"], "");

    assert_eq!(
        fs::read(telemetry(&project)).expect("the file is read"),
        before
    );
}

struct Readable(PathBuf);

impl Drop for Readable {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
    }
}

#[test]
fn it_should_record_nothing_when_the_table_cannot_be_read_or_holds_a_wrong_value() {
    let wrong = [
        "version = 1\n\n[telemetry]\nenabled = \"no\"\n",
        "version = 1\n\n[telemetry]\nenabled = false\nunknown = 1\n",
        "version = 1\n\n[telemetry]\nenabled = maybe\n",
    ];
    let unreadable = Project::with_workflow(Some(OFF));
    let workflow = unreadable.dir().join(".omhl/workflow.toml");
    let guard = Readable(workflow.clone());

    fs::set_permissions(&workflow, fs::Permissions::from_mode(0o000))
        .expect("the file becomes unreadable");
    assert!(
        fs::read_to_string(&workflow).is_err(),
        "the file cannot be read"
    );
    let mut projects: Vec<Project> = wrong
        .iter()
        .map(|text| Project::with_workflow(Some(text)))
        .collect();

    projects.insert(0, unreadable);

    for project in &projects {
        let (exit, _) = run(project, &["report", "codes"], "");

        assert_eq!(
            exit,
            ExitCode::SUCCESS,
            "the command is not changed: {:?}",
            project.dir()
        );
    }

    drop(guard);
    assert!(
        projects.iter().all(|project| !telemetry(project).exists()),
        "nothing is recorded in any of them"
    );
}

#[test]
fn it_should_record_when_another_table_of_the_file_is_wrong() {
    let project = Project::with_workflow(Some(
        "version = 1\n\n[telemetry]\nenabled = true\n\n[branch]\nunknown_key = 1\n",
    ));

    let _ = run(&project, &["report", "codes"], "");

    assert_eq!(runs_of(&project).len(), 1);
}

#[test]
fn it_should_let_the_commands_that_load_the_file_accept_the_table_and_refuse_a_wrong_one() {
    let answer = |workflow: &str| {
        let project = Project::with_workflow(Some(workflow));
        let (_, output) = run(
            &project,
            &["spec", "validate", "work-items.w1", "--format", "json"],
            "",
        );
        let error: Value = serde_json::from_str(&output.stderr)
            .unwrap_or_else(|_| panic!("the command is refused: {}", output.stderr));

        error["error"]["code"]
            .as_str()
            .expect("the refusal has a code")
            .to_owned()
    };

    let without_table = answer(NO_TABLE);
    let accepted = answer(OFF);
    let wrong = [
        "version = 1\n\n[telemetry]\nenabled = false\nunknown = 1\n",
        "version = 1\n\n[telemetry]\nenabled = \"no\"\n",
    ]
    .map(answer);

    // Sem spec no projeto, o comando é recusado adiante: a tabela certa não muda essa resposta.
    assert_eq!(accepted, without_table);
    assert_ne!(accepted, "invalid-workflow-config");
    assert_eq!(
        wrong,
        ["invalid-workflow-config", "invalid-workflow-config"]
    );
}

#[test]
fn it_should_obey_the_switch_of_the_main_checkout_from_a_linked_worktree() {
    let main = Project::with_workflow(Some(OFF));
    let linked = TempDir::new().expect("the folder is created");
    let branch = "feat/wi-x__y";

    git_ok(
        main.dir(),
        &[
            "worktree",
            "add",
            linked.path().to_str().expect("the path is UTF-8"),
            "-b",
            branch,
        ],
    );
    assert!(
        linked.path().join(".omhl.toml").is_file(),
        "the linked worktree has the marker"
    );
    let (from_linked, _) = run_at(linked.path(), &main, &["list", "--format", "json"]);

    assert_eq!(from_linked, ExitCode::SUCCESS);
    assert!(
        !telemetry(&main).exists(),
        "the main checkout has the table off"
    );
    main.write_workflow("version = 1\n\n[telemetry]\nenabled = true\n");
    let (from_linked, _) = run_at(linked.path(), &main, &["list", "--format", "json"]);

    assert_eq!(from_linked, ExitCode::SUCCESS);
    assert_eq!(
        runs_of(&main).len(),
        1,
        "the main checkout has the table on"
    );
}

/// `omhl` started in `folder`, with the data folder of `project`.
fn run_at(folder: &Path, project: &Project, args: &[&str]) -> (ExitCode, Run) {
    let (exit, stdout, stderr) = run_cli_at(folder, project.xdg(), false, args, "");

    (exit, Run { stdout, stderr })
}

// Warnings shown by a run

const WARNED_BRANCH: &str = "chore/wi-ledger__work";
const MISSING_ATTR: &str = "omhl.warning.decision-review-missing";

/// A work item of the branch with one decision that has no review yet.
fn with_an_unreviewed_decision(workflow: Option<&str>) -> Project {
    let project = Project::new("acme");
    if let Some(text) = workflow {
        project.write_workflow(text);
    }
    write_source(project.dir(), SOURCE_FILE, SOURCE_TEXT);
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    git_ok(project.dir(), &["config", "user.name", "Test Author"]);
    git_ok(
        project.dir(),
        &["config", "user.email", "author@example.com"],
    );
    commit_all(&project, "base");
    for item in [
        node(
            "work-items.ledger",
            "work-item",
            typed_work_item_data("Ledger"),
        ),
        node("facts.limit", "fact", limit_fact()),
        node("decisions.limit", "decision", decision(&["facts.limit"])),
    ] {
        accept(&project, Who::Claude, &[item]);
    }

    project
}

fn last_line(project: &Project) -> String {
    lines_of(&telemetry(project))
        .pop()
        .expect("the run was recorded")
}

fn warnings_of(event: &Event) -> Vec<(String, Value)> {
    event
        .attrs
        .iter()
        .filter(|(key, _)| key.starts_with("omhl.warning."))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn assert_holds_no_content(line: &str) {
    for content in [
        "decisions.limit",
        "ledger.rs",
        "Keep the limit",
        "let limit",
    ] {
        assert!(!line.contains(content), "{content}: {line}");
    }
}

#[test]
fn it_should_record_the_code_and_count_of_a_warning_a_command_showed() {
    let project = with_an_unreviewed_decision(None);

    let (exit, output) = run(&project, &["gate-worktree", "--branch", WARNED_BRANCH], "");

    assert_eq!(exit, ExitCode::SUCCESS, "{}", output.stderr);
    let line = last_line(&project);
    assert_eq!(
        warnings_of(&event_of(&line)),
        [(MISSING_ATTR.to_owned(), json!("1"))]
    );
    assert_holds_no_content(&line);
}

#[test]
fn it_should_record_the_code_and_count_of_a_warning_a_hook_showed() {
    let project =
        with_an_unreviewed_decision(Some("version = 1\n\n[creation_gate]\nenabled = true\n"));
    let payload = pre_tool_use(
        "Bash",
        Some(project.dir()),
        &json!({ "command": format!("git switch -c {WARNED_BRANCH}") }),
    );

    let (exit, output) = run(&project, &["hook", "command-guard"], &payload);

    assert_eq!(exit, ExitCode::SUCCESS, "{}", output.stderr);
    assert!(
        output.stdout.contains("decision-review-missing"),
        "{}",
        output.stdout
    );
    let line = last_line(&project);
    assert_eq!(
        warnings_of(&event_of(&line)),
        [(MISSING_ATTR.to_owned(), json!("1"))]
    );
    assert_holds_no_content(&line);
}

#[test]
fn it_should_record_the_code_and_count_of_a_wrong_line_warning() {
    let project = with_an_unreviewed_decision(None);
    let wrong_line = fact("code", &format!("{SOURCE_FILE}:4"), Some("let limit = 10;"));

    accept(
        &project,
        Who::Claude,
        &[node("facts.wrong", "fact", wrong_line)],
    );

    let line = last_line(&project);
    assert_eq!(
        warnings_of(&event_of(&line)),
        [("omhl.warning.excerpt-line-differs".to_owned(), json!("1"))]
    );
    assert_holds_no_content(&line);
}

#[test]
fn it_should_record_no_warning_for_a_run_that_showed_none() {
    let project = with_an_unreviewed_decision(None);

    run(&project, &["get", "decisions.limit"], "");

    let event = event_of(&last_line(&project));
    assert_eq!(warnings_of(&event), Vec::<(String, Value)>::new());
}

#[test]
fn it_should_keep_the_warning_counts_in_the_totals_of_a_cleanup() {
    let project = with_an_unreviewed_decision(None);
    until_cleaned(&project, || run(&project, &["list"], ""));
    for _ in 0..2 {
        run(&project, &["gate-worktree", "--branch", WARNED_BRANCH], "");
    }
    let mut lines = lines_of(&telemetry(&project));
    let now = now_ns();
    for line in lines.iter_mut().skip(1) {
        *line = at(line, now - 40 * DAY_NS);
    }
    lines[0] = at(&lines[0], now - DAY_NS);
    write(&telemetry(&project), &lines);

    until_cleaned(&project, || run(&project, &["list"], ""));

    let counts: Vec<Value> = events_of(&telemetry(&project))
        .iter()
        .filter(|event| event.name == "omhl.total")
        .filter_map(|event| event.attrs.get(MISSING_ATTR).cloned())
        .collect();
    assert_eq!(counts, [json!("2")]);
}
