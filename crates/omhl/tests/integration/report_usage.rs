use crate::support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use support::inproc::run_cli_at;
use support::project::{Project, database_exists};
use support::run::{Run, run_omhl_with_session};
use tempfile::TempDir;

const DAY_NS: u64 = 86_400 * 1_000_000_000;
const SECOND_NS: u64 = 1_000_000_000;
const VERSION: &str = "0.5.0";
const OLDER: &str = "0.4.0";

fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos() as u64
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

// Lines of the file

fn text_of(value: &str) -> Value {
    json!({ "stringValue": value })
}

fn int_of(value: u64) -> Value {
    json!({ "intValue": value.to_string() })
}

fn list_of(values: &[&str]) -> Value {
    let values: Vec<Value> = values.iter().map(|value| text_of(value)).collect();

    json!({ "arrayValue": { "values": values } })
}

/// One `LogsData` line with one record; `time` and `observed` are in nanoseconds.
fn line(event: &str, version: &str, time: u64, observed: u64, attrs: &[(String, Value)]) -> String {
    let attributes: Vec<Value> = attrs
        .iter()
        .map(|(key, value)| json!({ "key": key, "value": value }))
        .collect();

    json!({ "resourceLogs": [{
        "resource": { "attributes": [
            { "key": "service.name", "value": text_of("omhl") },
            { "key": "service.version", "value": text_of(version) },
        ] },
        "scopeLogs": [{ "logRecords": [{
            "timeUnixNano": time.to_string(),
            "observedTimeUnixNano": observed.to_string(),
            "eventName": event,
            "attributes": attributes,
        }] }],
    }] })
    .to_string()
}

fn set(attrs: &mut Vec<(String, Value)>, key: &str, value: Value) {
    attrs.retain(|(of, _)| of != key);
    attrs.push((key.to_owned(), value));
}

/// An `omhl.run` line: by default a successful agent run of `acme` inside Claude Code.
#[derive(Clone)]
struct Seed {
    version: String,
    at: u64,
    attrs: Vec<(String, Value)>,
}

impl Seed {
    fn new(command: &str, at: u64) -> Seed {
        let mut seed = Seed {
            version: VERSION.to_owned(),
            at,
            attrs: Vec::new(),
        };
        for key in [
            "omhl.duration_us",
            "omhl.lock_us",
            "omhl.disk_us",
            "omhl.output_bytes",
        ] {
            set(&mut seed.attrs, key, int_of(0));
        }

        seed.with("omhl.command", text_of(command))
            .with("omhl.project", text_of("acme"))
            .with("omhl.caller", text_of("agent"))
            .with("omhl.claude_code", json!({ "boolValue": true }))
    }

    fn with(mut self, key: &str, value: Value) -> Seed {
        set(&mut self.attrs, key, value);
        self
    }

    fn version(mut self, version: &str) -> Seed {
        self.version = version.to_owned();
        self
    }

    fn by(self, caller: &str) -> Seed {
        self.with("omhl.caller", text_of(caller))
    }

    fn of(self, project: &str) -> Seed {
        self.with("omhl.project", text_of(project))
    }

    fn outside(self) -> Seed {
        self.with("omhl.claude_code", json!({ "boolValue": false }))
    }

    fn session(self, session: &str) -> Seed {
        self.with("session.id", text_of(session))
    }

    fn on(self, targets: &[&str]) -> Seed {
        self.with("omhl.target", list_of(targets))
    }

    fn options(self, options: &[&str]) -> Seed {
        self.with("omhl.options", list_of(options))
    }

    fn refused(self, code: &str) -> Seed {
        self.with("error.type", text_of(code))
    }

    fn field(self, field: &str) -> Seed {
        self.with("omhl.field", text_of(field))
    }

    fn int(self, key: &str, value: u64) -> Seed {
        self.with(key, int_of(value))
    }

    fn line(&self) -> String {
        line("omhl.run", &self.version, self.at, 0, &self.attrs)
    }
}

/// An `omhl.total` line of `acme`.
#[derive(Clone)]
struct Folded {
    version: String,
    attrs: Vec<(String, Value)>,
}

impl Folded {
    fn new(command: &str, runs: u64) -> Folded {
        let mut folded = Folded {
            version: VERSION.to_owned(),
            attrs: Vec::new(),
        };
        for key in [
            "omhl.duration_us",
            "omhl.lock_us",
            "omhl.disk_us",
            "omhl.output_bytes",
            "omhl.records",
            "omhl.records_runs",
        ] {
            set(&mut folded.attrs, key, int_of(0));
        }

        folded
            .with("omhl.command", text_of(command))
            .with("omhl.project", text_of("acme"))
            .int("omhl.runs", runs)
    }

    fn with(mut self, key: &str, value: Value) -> Folded {
        set(&mut self.attrs, key, value);
        self
    }

    fn int(self, key: &str, value: u64) -> Folded {
        self.with(key, int_of(value))
    }

    fn version(mut self, version: &str) -> Folded {
        self.version = version.to_owned();
        self
    }

    fn day(self, day: &str) -> Folded {
        self.with("omhl.day", text_of(day))
    }

    fn line(&self) -> String {
        line("omhl.total", &self.version, 0, now_ns(), &self.attrs)
    }
}

fn head() -> String {
    line("omhl.head", VERSION, now_ns(), 0, &[])
}

fn cleanup(at: u64, held_ms: u64) -> String {
    let held = [("omhl.held_ms".to_owned(), int_of(held_ms))];

    line("omhl.cleanup", VERSION, at, 0, &held)
}

/// A head of today, so that no run of the test cleans the file, and the lines given.
fn file_of(runs: &[Seed], totals: &[Folded], others: &[String]) -> Vec<String> {
    std::iter::once(head())
        .chain(totals.iter().map(Folded::line))
        .chain(runs.iter().map(Seed::line))
        .chain(others.iter().cloned())
        .collect()
}

// Running the report

fn telemetry(project: &Project) -> PathBuf {
    project.xdg().join("omhl").join("telemetry.jsonl")
}

fn seed(project: &Project, lines: &[String]) {
    let path = telemetry(project);
    fs::create_dir_all(path.parent().expect("the file has a folder")).expect("the folder exists");
    fs::write(&path, format!("{}\n", lines.join("\n"))).expect("the telemetry file is written");
}

fn invoke(project: &Project, args: &[&str]) -> (ExitCode, Run) {
    run_omhl_with_session(project, args, "", false, None, None)
}

/// The report over `lines`, seeded anew: each report appends its own run to the file.
fn text_report(project: &Project, lines: &[String], flags: &[&str]) -> Vec<String> {
    seed(project, lines);
    let args: Vec<&str> = ["report", "usage"].iter().chain(flags).copied().collect();

    let (exit, run) = invoke(project, &args);

    assert_eq!(exit, ExitCode::SUCCESS, "{}", run.stderr);
    // As colunas são alinhadas pelo nome mais longo; o que se confere é o conteúdo.
    run.stdout
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

fn json_report(project: &Project, lines: &[String], flags: &[&str]) -> Value {
    seed(project, lines);
    let args: Vec<&str> = ["--format", "json", "report", "usage"]
        .iter()
        .chain(flags)
        .copied()
        .collect();

    let (exit, run) = invoke(project, &args);

    assert_eq!(exit, ExitCode::SUCCESS, "{}", run.stderr);
    serde_json::from_str(&run.stdout).expect("the output is JSON")
}

fn starting<'a>(lines: &'a [String], prefix: &str) -> &'a str {
    lines
        .iter()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("no line starts with {prefix:?}: {lines:#?}"))
}

fn position(lines: &[String], prefix: &str) -> usize {
    lines
        .iter()
        .position(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("no line starts with {prefix:?}: {lines:#?}"))
}

fn entry<'a>(list: &'a Value, key: &str, of: &str) -> &'a Value {
    list.as_array()
        .expect("a list")
        .iter()
        .find(|entry| entry[key] == of)
        .unwrap_or_else(|| panic!("no entry with {key} {of:?}: {list:#}"))
}

/// The values of one key, in the order of the list.
fn column(list: &Value, key: &str) -> Vec<String> {
    list.as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry[key].as_str().unwrap_or_default().to_owned())
        .collect()
}

// No data, and a file that cannot be read

#[test]
fn it_should_answer_no_data_without_a_file_and_none_without_a_run() {
    let project = Project::new("acme");

    let (exit, run) = invoke(&project, &["report", "usage"]);
    fs::remove_file(telemetry(&project)).expect("the run of the report left the file");
    let (json_exit, json_run) = invoke(&project, &["--format", "json", "report", "usage"]);

    assert_eq!((exit, json_exit), (ExitCode::SUCCESS, ExitCode::SUCCESS));
    assert_eq!(
        run.stdout.trim_end(),
        "✔ report usage · project acme · no data"
    );
    let report: Value = serde_json::from_str(&json_run.stdout).expect("the output is JSON");
    assert_eq!(
        report,
        json!({ "all_projects": false, "project": "acme", "window_days": 30, "data": false })
    );
    let quiet = text_report(&project, &file_of(&[], &[], &[]), &[]);
    assert_eq!(
        starting(&quiet, "commands and hooks by total time"),
        "commands and hooks by total time: none"
    );
}

struct Restored(PathBuf);

impl Drop for Restored {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o600));
    }
}

#[test]
fn it_should_refuse_a_telemetry_file_that_cannot_be_read() {
    let project = Project::new("acme");
    seed(&project, &[head()]);
    fs::set_permissions(telemetry(&project), fs::Permissions::from_mode(0o000))
        .expect("the file is closed");
    let _restored = Restored(telemetry(&project));

    for format in ["agent", "json"] {
        let (exit, run) = invoke(&project, &["--format", format, "report", "usage"]);

        assert_eq!(exit, ExitCode::FAILURE);
        assert!(run.stderr.contains("STORE_ERROR"), "{}", run.stderr);
        assert_eq!(run.stdout, "");
    }
}

// The current project and all of them

#[test]
fn it_should_show_another_project_only_with_all_projects_and_open_no_database() {
    let project = Project::new("acme");
    let at = now_ns() - DAY_NS;
    let lines = file_of(
        &[
            Seed::new("get", at).int("omhl.records", 7),
            Seed::new("verify", at + SECOND_NS)
                .of("beta")
                .int("omhl.records", 9),
        ],
        &[],
        &[],
    );

    let own = json_report(&project, &lines, &[]);
    let all = json_report(&project, &lines, &["--all-projects"]);
    let own_text = text_report(&project, &lines, &[]);
    let all_text = text_report(&project, &lines, &["--all-projects"]);

    assert_eq!(column(&own["commands"], "command"), ["get"]);
    assert_eq!(
        (own["runs"].as_u64(), own["records"].as_u64()),
        (Some(1), Some(7))
    );
    assert!(column(&all["commands"], "command").contains(&"verify".to_owned()));
    assert_eq!((all["runs"].as_u64(), all.get("records")), (Some(2), None));
    assert_eq!(all.get("project"), None);
    assert_eq!(
        own_text[0],
        "✔ report usage · project acme · last 30 days · 1 run · 7 records"
    );
    assert_eq!(
        all_text[0],
        "✔ report usage · all projects · last 30 days · 2 runs"
    );
    assert!(
        !database_exists(project.xdg()),
        "the report reads no database"
    );
}

#[test]
fn it_should_need_a_project_only_without_all_projects() {
    let project = Project::new("acme");
    let bare = TempDir::new().expect("the folder is created");
    seed(
        &project,
        &file_of(&[Seed::new("get", now_ns() - DAY_NS)], &[], &[]),
    );
    let outside = |args: &[&str]| run_cli_at(bare.path(), project.xdg(), false, args, "");

    let refused = outside(&["report", "usage"]);
    let all = outside(&["report", "usage", "--all-projects"]);

    let (refused_exit, _, refused_stderr) = refused;
    let (all_exit, all_stdout, all_stderr) = all;
    assert_eq!(refused_exit, ExitCode::FAILURE);
    assert!(refused_stderr.contains("no-marker"), "{refused_stderr}");
    assert_eq!(all_exit, ExitCode::SUCCESS, "{all_stderr}");
    assert!(all_stdout.contains("all projects"), "{all_stdout}");
}

// Most used, never used and callers

fn callers_file(now: u64) -> Vec<String> {
    let recent = now - DAY_NS;

    file_of(
        &[
            Seed::new("get", now - 10 * DAY_NS),
            Seed::new("get", recent),
            Seed::new("get", recent + SECOND_NS).by("unmarked"),
            Seed::new("list", recent + 2 * SECOND_NS),
            Seed::new("list", recent + 3 * SECOND_NS).by("unmarked"),
            Seed::new("check run", recent + 4 * SECOND_NS).by("git-hook"),
            Seed::new("hook agent-role", recent + 5 * SECOND_NS).by("claude-hook"),
        ],
        &[
            Folded::new("hook agent-role", 4).day(&day_of(now - 5 * DAY_NS)),
            Folded::new("render", 2),
        ],
        &[],
    )
}

#[test]
fn it_should_report_most_used_never_used_and_the_runs_by_caller_in_text() {
    let project = Project::new("acme");
    let now = now_ns();

    let lines = text_report(&project, &callers_file(now), &[]);

    assert_eq!(
        lines[0],
        "✔ report usage · project acme · last 30 days · 11 runs"
    );
    assert_eq!(
        starting(&lines, "oldest detailed event:"),
        format!("oldest detailed event: {}", day_of(now - 10 * DAY_NS))
    );
    assert_eq!(
        starting(&lines, "most used:"),
        "most used: get 3 · list 2 · check run 1"
    );
    let never = starting(&lines, "never used:");
    let never: Vec<&str> = never["never used: ".len()..].split(", ").collect();
    assert!(
        never.contains(&"merge") && never.contains(&"report retro"),
        "{never:?}"
    );
    assert!(
        ["get", "list", "check run", "render"]
            .iter()
            .all(|used| !never.contains(used)),
        "{never:?}"
    );
    assert!(
        never.iter().all(|command| !command.starts_with("hook ")),
        "{never:?}"
    );
    for prefix in [
        "get 3 runs · agent 2 · automatic 0 · unidentified 1 ·",
        "list 2 runs · agent 1 · automatic 0 · unidentified 1 ·",
        "check run 1 run · agent 0 · automatic 1 · unidentified 0 ·",
        "hook agent-role 5 runs · agent 5 · automatic 0 · unidentified 0 ·",
    ] {
        starting(&lines, prefix);
    }
}

#[test]
fn it_should_report_most_used_never_used_and_the_runs_by_caller_in_json() {
    let project = Project::new("acme");
    let now = now_ns();

    let report = json_report(&project, &callers_file(now), &[]);

    assert_eq!(report["runs"], 11);
    assert_eq!(report["oldest_detailed_event"], day_of(now - 10 * DAY_NS));
    assert_eq!(
        report["most_used"],
        json!([
            { "command": "get", "runs": 3 },
            { "command": "list", "runs": 2 },
            { "command": "check run", "runs": 1 },
        ])
    );
    let never = report["never_used"].as_array().expect("a list");
    assert!(never.contains(&json!("merge")), "{never:?}");
    assert!(!never.contains(&json!("render")), "a total counts as use");
    let split = |command| {
        let of = entry(&report["commands"], "command", command);
        ["runs", "agent", "automatic", "unidentified"].map(|key| of[key].as_u64().unwrap_or(99))
    };
    assert_eq!(split("get"), [3, 2, 0, 1]);
    assert_eq!(split("list"), [2, 1, 0, 1]);
    assert_eq!(split("check run"), [1, 0, 1, 0]);
    assert_eq!(split("hook agent-role"), [5, 5, 0, 0]);
}

// Chains

fn chains_file(now: u64) -> Vec<String> {
    let start = now - DAY_NS;
    let at = |second: u64| start + second * SECOND_NS;
    let session = |command, second| Seed::new(command, at(second)).session("s1");

    file_of(
        &[
            // Fora da ordem de início, e mais de 10 minutos depois do `get` da mesma sessão.
            session("append", 700),
            session("list", 0),
            session("hook agent-role", 1).by("claude-hook"),
            session("list", 2).options(&["--type"]),
            session("check run", 3).by("git-hook"),
            session("list", 4),
            session("get", 5),
            session("get", 6),
            // Com cursor, mas sem `list` antes: não é paginação.
            session("list", 701).options(&["--after-seq"]),
            session("list", 702).options(&["--after-seq"]),
            Seed::new("get", at(100)),
            Seed::new("list", at(101)),
            Seed::new("check run", at(102)).by("git-hook"),
            Seed::new("list", at(103)),
        ],
        &[],
        &[],
    )
}

#[test]
fn it_should_report_repeats_sequences_and_paging_in_text() {
    let project = Project::new("acme");

    let lines = text_report(&project, &chains_file(now_ns()), &[]);

    assert_eq!(
        starting(&lines, "repeated:"),
        "repeated: list 2 (longest 3) · get 1 (longest 2) approximate (no session): list 1 (longest 2)"
    );
    let sequences = starting(&lines, "sequences:");
    let (exact, approximate) = sequences
        .split_once(" approximate (no session): ")
        .expect("sessionless pairs are apart");
    let mut exact: Vec<&str> = exact["sequences: ".len()..].split(" · ").collect();
    exact.sort_unstable();
    assert_eq!(exact, ["append > list 1", "get > append 1", "list > get 1"]);
    assert_eq!(approximate, "get > list 1");
    assert_eq!(starting(&lines, "paging:"), "paging: list 1");
}

#[test]
fn it_should_report_repeats_sequences_and_paging_in_json() {
    let project = Project::new("acme");

    let report = json_report(&project, &chains_file(now_ns()), &[]);

    assert_eq!(
        report["chains"]["repeated"],
        json!([
            { "command": "list", "repeats": 2, "longest": 3 },
            { "command": "get", "repeats": 1, "longest": 2 },
        ])
    );
    let pairs = report["chains"]["sequences"].as_array().expect("a list");
    assert_eq!(pairs.len(), 3);
    for (first, then) in [("list", "get"), ("get", "append"), ("append", "list")] {
        assert!(
            pairs.contains(&json!({ "first": first, "then": then, "count": 1 })),
            "{first} > {then}: {pairs:?}"
        );
    }
    assert_eq!(report["chains"]["paging"], 1);
    assert_eq!(
        report["approximate_chains"],
        json!({
            "repeated": [{ "command": "list", "repeats": 1, "longest": 2 }],
            "sequences": [{ "first": "get", "then": "list", "count": 1 }],
            "paging": 0,
        })
    );
}

// Refusals

fn refusals_file(now: u64) -> Vec<String> {
    let start = now - DAY_NS;
    let session =
        |command, second: u64| Seed::new(command, start + second * SECOND_NS).session("s1");
    let confirmation = |second, target: &str| {
        session("append", second)
            .on(&[target])
            .refused("confirmation-required")
            .field("body/data/confirmed_by")
    };
    let hook = |second| {
        session("hook command-guard", second)
            .by("claude-hook")
            .refused("compound-command")
    };
    let usage = |second| {
        session("list", second)
            .refused("usage-error")
            .field("UnknownArgument")
    };
    let mut no_command = session("list", 40)
        .refused("usage-error")
        .field("InvalidSubcommand");
    no_command.attrs.retain(|(key, _)| key != "omhl.command");

    file_of(
        &[
            // confirmation-required: 2 and 1 attempts on one target, no success on the other.
            confirmation(0, "a"),
            confirmation(1, "a"),
            session("append", 2).on(&["a"]),
            confirmation(3, "b"),
            // Linhas sem sucesso e com uma recusa cada: empatam, e o arquivo vai fora da ordem.
            session("verify", 58).on(&["i"]).refused("compound-command"),
            session("close", 59).on(&["h"]).refused("kind-missing"),
            // Mesmo código e campo noutro comando: linha própria.
            session("close", 60)
                .on(&["e", "f"])
                .refused("confirmation-required")
                .field("body/data/confirmed_by"),
            // Só o primeiro alvo da recusa vale: estes sucessos não a resolvem.
            session("close", 61).on(&["f"]),
            session("close", 62).on(&["f", "e"]),
            // Mesmo comando e código com outro campo: outra linha.
            session("close", 63)
                .on(&["g"])
                .refused("confirmation-required")
                .field("body/data/answer"),
            // role-assignment: 3 attempts.
            session("attest", 4).on(&["c"]).refused("role-assignment"),
            session("attest", 5).on(&["c"]).refused("made-up-code"),
            session("attest", 6).on(&["c"]).refused("made-up-code"),
            session("attest", 7).on(&["c"]),
            session("get", 8).on(&["d"]).refused("BUSY"),
            session("get", 9).on(&["d"]),
            hook(20),
            hook(21),
            session("check run", 22)
                .by("git-hook")
                .refused("checks-failed"),
            session("check run", 23).by("git-hook"),
            usage(30),
            usage(31),
            no_command,
            Seed::new("tree", start + 50 * SECOND_NS)
                .refused("kind-missing")
                .field("body/data/kind"),
            Seed::new("tree", start + 51 * SECOND_NS),
        ],
        &[],
        &[],
    )
}

#[test]
fn it_should_report_the_refusals_with_the_attempts_that_followed_in_text() {
    let project = Project::new("acme");

    let lines = text_report(&project, &refusals_file(now_ns()), &[]);

    let confirmation = "protection append confirmation-required body/data/confirmed_by 3 · later success 2 (1.5 attempts) · no later success 1";
    let assignment =
        "protection attest role-assignment 1 · later success 1 (3.0 attempts) · no later success 0";
    starting(&lines, confirmation);
    starting(&lines, assignment);
    let close = "protection close confirmation-required body/data/confirmed_by 1 · later success 0 · no later success 1";
    let answer = "protection close confirmation-required body/data/answer 1 · later success 0 · no later success 1";
    assert!(
        position(&lines, answer) < position(&lines, close),
        "a tie goes by field"
    );
    assert!(
        position(&lines, assignment) < position(&lines, confirmation),
        "more attempts come first"
    );
    starting(
        &lines,
        "omhl-failure get BUSY 1 · later success 1 (1.0 attempts) · no later success 0",
    );
    assert_eq!(
        starting(&lines, "no group"),
        "no group attest made-up-code 2"
    );
    let apart = position(&lines, "approximate (no session)");
    let sessionless = "friction tree kind-missing body/data/kind 1 · later success 1 (1.0 attempts) · no later success 0";
    assert!(apart < position(&lines, sessionless));
    let counted = &lines[position(&lines, "counted, not followed")..position(&lines, "versions (")];
    let counted = counted.join("\n");
    for part in [
        "hook command-guard compound-command 2 (hook)",
        "list usage-error UnknownArgument 2",
        "(no command) usage-error InvalidSubcommand 1",
        "check run checks-failed 1 (git hook)",
    ] {
        assert!(counted.contains(part), "{part}: {counted}");
    }
    assert!(!counted.contains("later success"), "{counted}");
}

#[test]
fn it_should_report_the_refusals_with_the_attempts_that_followed_in_json() {
    let project = Project::new("acme");

    let report = json_report(&project, &refusals_file(now_ns()), &[]);

    let refusals = &report["refusals"];
    let commands = column(refusals, "command");
    let entries = refusals.as_array().expect("a list");
    assert_eq!(
        entry(refusals, "command", "append"),
        &json!({
            "command": "append", "code": "confirmation-required",
            "field": "body/data/confirmed_by", "group": "protection", "count": 3,
            "later_success": 2, "no_later_success": 1, "average_attempts": 1.5,
        })
    );
    let tied: Vec<[&Value; 3]> = entries
        .iter()
        .filter(|entry| entry["count"] == 1 && entry["later_success"] == 0)
        .map(|entry| [&entry["command"], &entry["code"], &entry["field"]])
        .collect();
    assert_eq!(
        json!(tied),
        json!([
            ["close", "confirmation-required", "body/data/answer"],
            ["close", "confirmation-required", "body/data/confirmed_by"],
            ["close", "kind-missing", null],
            ["verify", "compound-command", null],
        ]),
        "a tie goes by command, then code, then field"
    );
    let assignment = entry(refusals, "code", "role-assignment");
    assert_eq!(
        (&assignment["command"], &assignment["average_attempts"]),
        (&json!("attest"), &json!(3.0))
    );
    let place = |command: &str| commands.iter().position(|of| of == command);
    assert!(place("append") < place("close"), "{commands:?}");
    let busy = entry(refusals, "code", "BUSY");
    assert_eq!(
        (&busy["command"], &busy["group"]),
        (&json!("get"), &json!("omhl-failure"))
    );
    assert_eq!(
        entry(refusals, "code", "made-up-code"),
        &json!({ "command": "attest", "code": "made-up-code", "count": 2 })
    );
    assert_eq!(
        commands.len(),
        8,
        "hooks and usage errors are not followed: {commands:?}"
    );
    assert_eq!(
        report["approximate_refusals"],
        json!([{
            "command": "tree", "code": "kind-missing", "field": "body/data/kind",
            "group": "friction", "count": 1, "later_success": 1, "no_later_success": 0,
            "average_attempts": 1.0,
        }])
    );
    let counted = &report["counted_refusals"];
    let of = |code: &str, field: Value| {
        counted
            .as_array()
            .expect("a list")
            .iter()
            .find(|entry| entry["code"] == code && entry["field"] == field)
            .unwrap_or_else(|| panic!("no counted {code} {field}: {counted:#}"))
    };
    let named = |entry: &Value| (entry.get("command").cloned(), entry["count"].clone());
    assert_eq!(counted.as_array().map(Vec::len), Some(4));
    assert_eq!(
        [
            named(of("compound-command", Value::Null)),
            named(of("checks-failed", Value::Null)),
            named(of("usage-error", json!("UnknownArgument"))),
            named(of("usage-error", json!("InvalidSubcommand"))),
        ],
        [
            (Some(json!("hook command-guard")), json!(2)),
            (Some(json!("check run")), json!(1)),
            (Some(json!("list")), json!(2)),
            (None, json!(1)),
        ]
    );
}

// Time

fn times_file(now: u64) -> Vec<String> {
    let recent = now - DAY_NS;
    let append = |second: u64| {
        Seed::new("append", recent + second * SECOND_NS)
            .int("omhl.duration_us", 3_000_000)
            .int("omhl.lock_us", 200_000)
            .int("omhl.child_us.git", 1_000_000)
            .int("omhl.disk_us", 500_000)
            .int("omhl.output_bytes", 105_000)
            .int("omhl.records", 40 + second)
    };
    let pass = |runs, us| Folded::new("hook agent-role", runs).int("omhl.duration_us", us);

    file_of(
        &[
            append(0),
            append(1),
            Seed::new("list", recent + 2 * SECOND_NS)
                .int("omhl.duration_us", 4_000_000)
                .int("omhl.child_us.gh", 100_000)
                .int("omhl.output_bytes", 1_900_000),
            Seed::new("hook agent-role", recent + 3 * SECOND_NS)
                .by("claude-hook")
                .int("omhl.duration_us", 1_000_000),
        ],
        &[
            pass(3, 6_000_000).day(&day_of(now - 5 * DAY_NS)),
            pass(100, 500_000_000).day(&day_of(now - 40 * DAY_NS)),
        ],
        &[],
    )
}

#[test]
fn it_should_list_commands_and_hooks_by_total_time_in_text() {
    let project = Project::new("acme");

    let lines = text_report(&project, &times_file(now_ns()), &[]);

    assert_eq!(
        lines[0],
        "✔ report usage · project acme · last 30 days · 7 runs · 41 records"
    );
    let title = position(&lines, "commands and hooks by total time");
    let order = &lines[title + 1..title + 4];
    assert!(
        order[0].starts_with("hook agent-role 4 runs ·"),
        "{order:?}"
    );
    assert!(order[1].starts_with("append 2 runs ·"), "{order:?}");
    assert!(order[2].starts_with("list 1 run ·"), "{order:?}");
    for (line, parts) in [
        (&order[0], &["· 7.0 s ·", "other 7.0"][..]),
        (
            &order[1],
            &[
                "· 6.0 s ·",
                "lock 0.4",
                "git 2.0",
                "gh 0.0",
                "disk 1.0",
                "other 2.6",
                "210 KB",
            ][..],
        ),
        (
            &order[2],
            &[
                "· 4.0 s ·",
                "lock 0.0",
                "git 0.0",
                "gh 0.1",
                "disk 0.0",
                "other 3.9",
                "1.9 MB",
            ][..],
        ),
    ] {
        for part in parts {
            assert!(line.contains(part), "{part}: {line}");
        }
    }
}

#[test]
fn it_should_list_commands_and_hooks_by_total_time_in_json() {
    let project = Project::new("acme");

    let report = json_report(&project, &times_file(now_ns()), &[]);

    assert_eq!(
        (report["runs"].as_u64(), report["records"].as_u64()),
        (Some(7), Some(41))
    );
    assert_eq!(
        column(&report["commands"], "command"),
        ["hook agent-role", "append", "list"]
    );
    let append = entry(&report["commands"], "command", "append");
    assert_eq!(append["total_us"], 6_000_000);
    assert_eq!(append["lock_us"], 400_000);
    assert_eq!(append["child_us"], json!({ "gh": 0, "git": 2_000_000 }));
    assert_eq!(append["disk_us"], 1_000_000);
    assert_eq!(append["other_us"], 2_600_000);
    assert_eq!(append["output_bytes"], 210_000);
    let hook = entry(&report["commands"], "command", "hook agent-role");
    assert_eq!(
        (&hook["runs"], &hook["total_us"]),
        (&json!(4), &json!(7_000_000))
    );
    let list = entry(&report["commands"], "command", "list");
    assert_eq!(list["other_us"], 3_900_000);
}

// Versions

fn versions_file(now: u64) -> Vec<String> {
    let recent = now - DAY_NS;
    let at = |second: u64| recent + second * SECOND_NS;
    let list = |second, us, records| {
        Seed::new("list", at(second))
            .int("omhl.duration_us", us)
            .int("omhl.records", records)
    };
    let total = |command, runs, us| {
        Folded::new(command, runs)
            .version(OLDER)
            .int("omhl.duration_us", us)
    };

    file_of(
        &[
            list(0, 40_000, 10),
            list(1, 60_000, 30),
            Seed::new("list", now - 40 * DAY_NS)
                .version(OLDER)
                .int("omhl.duration_us", 300_000)
                .int("omhl.records", 30),
            Seed::new("append", at(2)).int("omhl.duration_us", 8_000),
            Seed::new("get", at(3)),
            Seed::new("verify", at(4)).refused("BUSY"),
            Seed::new("list", at(5)).refused("usage-error"),
            Seed::new("hook command-guard", at(6))
                .by("claude-hook")
                .refused("compound-command"),
        ],
        &[
            total("list", 4, 200_000)
                .int("omhl.records", 20)
                .int("omhl.records_runs", 4),
            Folded::new("list", 2).int("omhl.duration_us", 100_000),
            total("append", 1, 6_000),
            total("tree", 2, 0).with("error.type", text_of("confirmation-required")),
            total("tree", 3, 0).with("error.type", text_of("kind-missing")),
        ],
        &[],
    )
}

#[test]
fn it_should_compare_the_versions_over_totals_and_detail_of_all_time_in_text() {
    let project = Project::new("acme");

    let lines = text_report(&project, &versions_file(now_ns()), &[]);

    let title = position(&lines, "versions (all time)");
    assert_eq!(
        &lines[title + 1..title + 4],
        [
            "list 0.5.0 4 runs · 50 ms · 20 records 0.4.0 5 runs · 100 ms · 10 records",
            "append 0.5.0 1 run · 8 ms 0.4.0 1 run · 6 ms",
            "refusals 0.5.0 friction 2 · protection 0 · omhl-failure 1 0.4.0 friction 3 · protection 2 · omhl-failure 0",
        ]
    );
    assert!(
        lines[title + 4].starts_with("cleanups:"),
        "{:?}",
        lines[title + 4]
    );
}

#[test]
fn it_should_compare_the_versions_over_totals_and_detail_of_all_time_in_json() {
    let project = Project::new("acme");

    let report = json_report(&project, &versions_file(now_ns()), &[]);

    assert_eq!(
        report["versions"],
        json!({
            "scope": "all time",
            "commands": [
                { "command": "list", "versions": [
                    { "version": "0.5.0", "runs": 4, "mean_us": 50_000, "mean_records": 20 },
                    { "version": "0.4.0", "runs": 5, "mean_us": 100_000, "mean_records": 10 },
                ] },
                { "command": "append", "versions": [
                    { "version": "0.5.0", "runs": 1, "mean_us": 8_000 },
                    { "version": "0.4.0", "runs": 1, "mean_us": 6_000 },
                ] },
            ],
            "refusals": [
                { "version": "0.5.0", "friction": 2, "protection": 0, "omhl_failure": 1, "no_group": 0 },
                { "version": "0.4.0", "friction": 3, "protection": 2, "omhl_failure": 0, "no_group": 0 },
            ],
        })
    );
}

// Inside and outside Claude Code

#[test]
fn it_should_split_the_runs_inside_and_outside_claude_code() {
    let project = Project::new("acme");
    let now = now_ns();
    let lines = file_of(
        &[
            Seed::new("get", now - DAY_NS),
            Seed::new("get", now - DAY_NS + SECOND_NS).outside(),
            Seed::new("get", now - 40 * DAY_NS).outside(),
        ],
        &[Folded::new("hook agent-role", 3).day(&day_of(now - 5 * DAY_NS))],
        &[],
    );

    let report = json_report(&project, &lines, &[]);
    let text = text_report(&project, &lines, &[]);

    assert_eq!(report["inside_claude_code"], 4);
    assert_eq!(report["outside_claude_code"], 1);
    assert_eq!(report["hooks_collected"], true);
    assert_eq!(report["hooks_not_collected_outside"], true);
    assert_eq!(
        starting(&text, "inside Claude Code:"),
        "inside Claude Code: 4 runs · outside: 1 run (hook runs and hook refusals are not collected outside)"
    );
    assert!(!text.contains(&"hooks: not collected".to_owned()));
}

#[test]
fn it_should_count_an_agent_with_a_role_and_no_session_as_outside_and_as_agent() {
    let project = Project::new("acme");

    run_omhl_with_session(&project, &["list"], "", true, Some("omhl:verifier"), None);
    let (exit, run) = invoke(&project, &["--format", "json", "report", "usage"]);

    assert_eq!(exit, ExitCode::SUCCESS, "{}", run.stderr);
    let report: Value = serde_json::from_str(&run.stdout).expect("the output is JSON");
    assert_eq!(
        (
            &report["inside_claude_code"],
            &report["outside_claude_code"]
        ),
        (&json!(0), &json!(1))
    );
    let list = entry(&report["commands"], "command", "list");
    assert_eq!(
        (&list["agent"], &list["unidentified"]),
        (&json!(1), &json!(0))
    );
}

#[test]
fn it_should_say_that_hooks_were_not_collected_when_every_run_is_outside() {
    let project = Project::new("acme");
    let lines = file_of(&[Seed::new("get", now_ns() - DAY_NS).outside()], &[], &[]);

    let report = json_report(&project, &lines, &[]);
    let text = text_report(&project, &lines, &[]);

    assert_eq!(report["hooks_collected"], false);
    starting(&text, "hooks: not collected");
    assert!(
        !text.iter().any(|line| line.starts_with("hook ")),
        "{text:#?}"
    );
}

// Cleanups and unreadable lines

const NOT_OBSERVABLE: &str = "not observable: write errors, runs that do not return, missing binary, interrupted cleanup, unreadable workflow.toml";

#[test]
fn it_should_report_the_cleanups_of_the_window_and_the_unreadable_lines() {
    let project = Project::new("acme");
    let now = now_ns();
    let lines = file_of(
        &[Seed::new("get", now - DAY_NS)],
        &[],
        &[
            cleanup(now - 40 * DAY_NS, 9_000),
            cleanup(now - 2 * DAY_NS, 1_200),
            "a broken line".to_owned(),
            cleanup(now - DAY_NS, 2_300),
        ],
    );

    let report = json_report(&project, &lines, &[]);
    let text = text_report(&project, &lines, &[]);

    assert_eq!(
        report["cleanups"],
        json!({ "count": 2, "held_ms": 3_500, "events_may_be_lost": true })
    );
    assert_eq!(report["unreadable_lines"], 1);
    assert_eq!(report["runs"], 1);
    assert_eq!(
        starting(&text, "cleanups:"),
        "cleanups: 2, 3.5 s in total; events of those intervals may have been lost · unreadable lines: 1"
    );
    assert_eq!(starting(&text, "not observable:"), NOT_OBSERVABLE);
}

#[test]
fn it_should_count_as_unreadable_a_line_that_is_no_log_of_a_known_event_with_its_values() {
    let project = Project::new("acme");
    let at = now_ns() - DAY_NS;
    let mut incomplete = Seed::new("get", at);
    incomplete.attrs.retain(|(key, _)| key != "omhl.project");
    let lines = file_of(
        &[Seed::new("get", at), incomplete],
        &[],
        &[
            r#"{"k":"run","cmd":"get"}"#.to_owned(),
            line("omhl.unknown-kind", VERSION, at, 0, &[]),
        ],
    );

    let report = json_report(&project, &lines, &[]);

    assert_eq!(report["unreadable_lines"], 3);
    assert_eq!(report["runs"], 1);
}

#[test]
fn it_should_ignore_an_attribute_it_does_not_know_and_still_count_the_run() {
    let project = Project::new("acme");
    let newer = Seed::new("get", now_ns() - DAY_NS).with("omhl.added_later", text_of("x"));

    let report = json_report(&project, &file_of(&[newer], &[], &[]), &[]);

    assert_eq!(
        (&report["runs"], &report["unreadable_lines"]),
        (&json!(1), &json!(0))
    );
}
