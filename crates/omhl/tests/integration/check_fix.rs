use crate::support;
use omhl::git_snapshot::SnapshotKind;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use hexcore::Snapshot;
use omhl::adapters::text::{CommandKey, Layout, render_failure, render_success};
use omhl::app::App;
use omhl::app::action::{Action, Caller, CheckTarget};
use omhl::app::error::AppError;
use omhl::app::retry::RetryPolicy;
use omhl::byproduct::{ByproductHash, ByproductStore, decode};
use omhl::facade::OmhlDeps;
use omhl::ports::blob::BlobStore;
use omhl::probe::{HeadFacts, ProbeError, ProbeOutcome, SnapshotProbe, TreeSource};
use omhl::runner::{CommandRunner, RunError, RunErrorKind, RunReport, RunSpec};
use serde_json::{Value, json};
use support::check_run_tree::node_wire;
use support::ext::ExtTree;
use support::git::git_ok;
use support::omhl::{acme, work_item_data};
use support::raw::RawHarness;
use support::{FakeNative, FakeProbe, FixedClock, SeqIds, wi_head_facts};
use tempfile::TempDir;

const W1: &str = "work-items.w1";

fn tree(fill: char) -> Snapshot {
    SnapshotKind::GitTree
        .snapshot(&fill.to_string().repeat(40))
        .expect("valid snapshot")
}

fn tree_label(snapshot: &Snapshot) -> String {
    snapshot.id().chars().take(4).collect()
}

fn ok_report(exit_code: i32) -> RunReport {
    ok_report_with_stdout(exit_code, b"")
}

fn ok_report_with_stdout(exit_code: i32, stdout: &[u8]) -> RunReport {
    RunReport {
        exit_code: Some(exit_code),
        stdout: stdout.to_vec(),
        stderr: Vec::new(),
        duration: Duration::from_millis(2),
        timed_out: false,
        truncated: false,
    }
}

struct ProbeConfig {
    initial: Snapshot,
    trees: Vec<Result<ProbeOutcome, ProbeError>>,
    allows_correction: Result<bool, ProbeError>,
    stage_error: Option<ProbeError>,
    index_snapshot_override: Option<Result<Option<Snapshot>, ProbeError>>,
    restore_error: Option<ProbeError>,
}

impl ProbeConfig {
    fn new(initial: Snapshot) -> ProbeConfig {
        ProbeConfig {
            initial,
            trees: Vec::new(),
            allows_correction: Ok(true),
            stage_error: None,
            index_snapshot_override: None,
            restore_error: None,
        }
    }
}

struct RunnerStep {
    expected_argv: Vec<String>,
    result: Result<RunReport, RunError>,
    edited_files: Vec<String>,
    on_run: Option<Box<dyn FnOnce() + Send>>,
}

fn step(argv: &[&str], result: Result<RunReport, RunError>) -> RunnerStep {
    RunnerStep {
        expected_argv: argv.iter().map(|s| (*s).to_owned()).collect(),
        result,
        edited_files: Vec::new(),
        on_run: None,
    }
}

fn step_editing(argv: &[&str], result: Result<RunReport, RunError>, files: &[&str]) -> RunnerStep {
    RunnerStep {
        expected_argv: argv.iter().map(|s| (*s).to_owned()).collect(),
        result,
        edited_files: files.iter().map(|s| (*s).to_owned()).collect(),
        on_run: None,
    }
}

fn step_editing_with_check(
    argv: &[&str],
    result: Result<RunReport, RunError>,
    files: &[&str],
    on_run: impl FnOnce() + Send + 'static,
) -> RunnerStep {
    RunnerStep {
        expected_argv: argv.iter().map(|s| (*s).to_owned()).collect(),
        result,
        edited_files: files.iter().map(|s| (*s).to_owned()).collect(),
        on_run: Some(Box::new(on_run)),
    }
}

enum Req {
    Probe(mpsc::Sender<Result<ProbeOutcome, ProbeError>>),
    ProbeTree(TreeSource, mpsc::Sender<Result<ProbeOutcome, ProbeError>>),
    TreeDirty(mpsc::Sender<Result<bool, ProbeError>>),
    AllowsCorrection(mpsc::Sender<Result<bool, ProbeError>>),
    ChangedTracked(mpsc::Sender<Result<Vec<String>, ProbeError>>),
    StageTracked(mpsc::Sender<Result<(), ProbeError>>),
    IndexTreeSnapshot(mpsc::Sender<Result<Option<Snapshot>, ProbeError>>),
    RestoreIndexTree(mpsc::Sender<Result<(), ProbeError>>),
    Run(Vec<String>, mpsc::Sender<Result<RunReport, RunError>>),
    GetLog(mpsc::Sender<Vec<String>>),
    GetStageCalls(mpsc::Sender<usize>),
}

struct ScriptedEnv {
    tx: mpsc::Sender<Req>,
}

impl ScriptedEnv {
    fn start(
        config: ProbeConfig,
        steps: Vec<RunnerStep>,
    ) -> (ScriptedEnv, ScriptedProbe, ScriptedRunner) {
        let (tx, rx) = mpsc::channel::<Req>();
        thread::spawn(move || {
            let mut trees = VecDeque::from(config.trees);
            let mut current_tree = Ok(ProbeOutcome::Reproducible(config.initial));
            let mut changed_files: Vec<String> = Vec::new();
            let mut stage_calls: usize = 0;
            let mut log: Vec<String> = Vec::new();
            let mut steps = VecDeque::from(steps);

            while let Ok(req) = rx.recv() {
                match req {
                    Req::Probe(reply) => {
                        let _ = reply.send(current_tree.clone());
                    }
                    Req::ProbeTree(source, reply) => {
                        if matches!(source, TreeSource::Index)
                            && let Ok(ProbeOutcome::Reproducible(snap)) = &current_tree
                        {
                            log.push(format!("tree:{}", tree_label(snap)));
                        }
                        let _ = reply.send(current_tree.clone());
                    }
                    Req::TreeDirty(reply) => {
                        let _ = reply.send(Ok(false));
                    }
                    Req::AllowsCorrection(reply) => {
                        let _ = reply.send(config.allows_correction.clone());
                    }
                    Req::ChangedTracked(reply) => {
                        let _ = reply.send(Ok(changed_files.clone()));
                    }
                    Req::StageTracked(reply) => {
                        stage_calls += 1;
                        if let Some(err) = &config.stage_error {
                            let _ = reply.send(Err(err.clone()));
                            continue;
                        }
                        let before = match &current_tree {
                            Ok(ProbeOutcome::Reproducible(snap)) => tree_label(snap),
                            _ => "other".to_owned(),
                        };
                        if let Some(next) = trees.pop_front() {
                            current_tree = next;
                        }
                        let after = match &current_tree {
                            Ok(ProbeOutcome::Reproducible(snap)) => tree_label(snap),
                            _ => "other".to_owned(),
                        };
                        changed_files.clear();
                        log.push(format!("stage:{before}->{after}"));
                        let _ = reply.send(Ok(()));
                    }
                    Req::IndexTreeSnapshot(reply) => {
                        let resp = match &config.index_snapshot_override {
                            Some(over) => over.clone(),
                            None => Ok(match &current_tree {
                                Ok(ProbeOutcome::Reproducible(snap)) => Some(snap.clone()),
                                _ => None,
                            }),
                        };
                        let _ = reply.send(resp);
                    }
                    Req::RestoreIndexTree(reply) => {
                        let resp = match &config.restore_error {
                            Some(err) => Err(err.clone()),
                            None => Ok(()),
                        };
                        let _ = reply.send(resp);
                    }
                    Req::Run(argv, reply) => {
                        let mut step = steps
                            .pop_front()
                            .unwrap_or_else(|| panic!("unexpected runner call: {argv:?}"));
                        assert_eq!(argv, step.expected_argv, "unexpected argv order");
                        log.push(format!("run:{}", argv.join(" ")));
                        if let Some(on_run) = step.on_run.take() {
                            on_run();
                        }
                        if !step.edited_files.is_empty() {
                            changed_files = step.edited_files;
                        }
                        let _ = reply.send(step.result);
                    }
                    Req::GetLog(reply) => {
                        let _ = reply.send(log.clone());
                    }
                    Req::GetStageCalls(reply) => {
                        let _ = reply.send(stage_calls);
                    }
                }
            }
        });

        let probe = ScriptedProbe {
            tx: tx.clone(),
            head_facts: wi_head_facts(),
        };
        let runner = ScriptedRunner { tx: tx.clone() };
        (ScriptedEnv { tx }, probe, runner)
    }

    fn log(&self) -> Vec<String> {
        let (reply, rx) = mpsc::channel();
        self.tx.send(Req::GetLog(reply)).expect("actor alive");
        rx.recv().expect("reply")
    }

    fn stage_calls(&self) -> usize {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Req::GetStageCalls(reply))
            .expect("actor alive");
        rx.recv().expect("reply")
    }
}

struct ScriptedProbe {
    tx: mpsc::Sender<Req>,
    head_facts: HeadFacts,
}

impl SnapshotProbe for ScriptedProbe {
    fn probe(&self) -> Result<ProbeOutcome, ProbeError> {
        let (reply, rx) = mpsc::channel();
        self.tx.send(Req::Probe(reply)).expect("actor alive");
        rx.recv().expect("reply")
    }

    fn probe_tree(&self, source: TreeSource) -> Result<ProbeOutcome, ProbeError> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Req::ProbeTree(source, reply))
            .expect("actor alive");
        rx.recv().expect("reply")
    }

    fn tree_dirty(&self) -> Result<bool, ProbeError> {
        let (reply, rx) = mpsc::channel();
        self.tx.send(Req::TreeDirty(reply)).expect("actor alive");
        rx.recv().expect("reply")
    }

    fn head_facts(&self) -> Result<HeadFacts, ProbeError> {
        Ok(self.head_facts.clone())
    }

    fn allows_index_correction(&self) -> Result<bool, ProbeError> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Req::AllowsCorrection(reply))
            .expect("actor alive");
        rx.recv().expect("reply")
    }

    fn changed_tracked_files(&self) -> Result<Vec<String>, ProbeError> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Req::ChangedTracked(reply))
            .expect("actor alive");
        rx.recv().expect("reply")
    }

    fn stage_tracked(&self) -> Result<(), ProbeError> {
        let (reply, rx) = mpsc::channel();
        self.tx.send(Req::StageTracked(reply)).expect("actor alive");
        rx.recv().expect("reply")
    }

    fn index_tree_snapshot(&self) -> Result<Option<Snapshot>, ProbeError> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Req::IndexTreeSnapshot(reply))
            .expect("actor alive");
        rx.recv().expect("reply")
    }

    fn restore_index_tree(&self, _tree: &Snapshot) -> Result<(), ProbeError> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Req::RestoreIndexTree(reply))
            .expect("actor alive");
        rx.recv().expect("reply")
    }
}

struct ScriptedRunner {
    tx: mpsc::Sender<Req>,
}

impl CommandRunner for ScriptedRunner {
    fn run(&self, spec: &RunSpec) -> Result<RunReport, RunError> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Req::Run(spec.argv.clone(), reply))
            .expect("actor alive");
        rx.recv().expect("reply")
    }
}

struct Harness {
    raw: RawHarness,
    blobs: BlobStore,
    native: FakeNative,
    project_dir: TempDir,
}

impl Harness {
    fn new() -> Harness {
        let raw = RawHarness::new();
        let blobs = BlobStore::new(&raw.db_path(), &acme());
        let project_dir = TempDir::new().expect("project dir");
        git_ok(project_dir.path(), &["init", "-q"]);
        Harness {
            raw,
            blobs,
            native: FakeNative::all_enabled(),
            project_dir,
        }
    }

    fn root(&self) -> &Path {
        self.project_dir.path()
    }

    fn app<'a>(&'a self, probe: &'a dyn SnapshotProbe, runner: &'a dyn CommandRunner) -> App<'a> {
        let deps = OmhlDeps {
            clock: &self.raw.clock,
            ids: &self.raw.ids,
            probe,
            session: &crate::support::NO_SESSION,
        };
        App::open(&self.raw.db_path(), &acme(), deps, &RetryPolicy::default())
            .expect("app opens")
            .with_project_root(self.root())
            .with_native_resolver(&self.native)
            .with_exec(runner, &self.blobs)
            .with_retry_after_run(RetryPolicy {
                busy_timeout: Duration::from_millis(10),
                pauses: vec![Duration::from_millis(10)],
            })
    }

    fn seed_work_item(&self, app: &mut App<'_>) {
        let item = Action::Append {
            request: node_wire(W1, "work-item", &work_item_data("t")),
        };
        app.dispatch(&Caller::cli(), &item).expect("wi appended");
    }

    fn add_check(
        &self,
        app: &mut App<'_>,
        id: &str,
        run: &[&str],
        fix: Option<&[&str]>,
        blocking: bool,
    ) {
        self.add_check_with_expect(
            app,
            id,
            run,
            fix,
            blocking,
            "[{ exit = 0, outcome = \"passed\" }]",
        );
    }

    fn add_check_with_expect(
        &self,
        app: &mut App<'_>,
        id: &str,
        run: &[&str],
        fix: Option<&[&str]>,
        blocking: bool,
        expect_toml: &str,
    ) {
        let slug = id.strip_prefix("checks.").expect("checks. prefix");
        let run_toml = json!(run).to_string();
        let fix_line = match fix {
            Some(argv) => format!("fix = {}\n", json!(argv)),
            None => String::new(),
        };
        let toml = format!(
            "blocking = {blocking}\nhow = \"run it\"\nrun = {run_toml}\n{fix_line}timeout_secs = 60\nexpect = {expect_toml}\nwhen = {{ event = \"before-commit\" }}\n"
        );
        ExtTree::at(self.root()).check(slug, &toml);
        app.dispatch(&Caller::cli(), &Action::Load { dry_run: false })
            .expect("check loaded");
    }
}

fn run_pre_commit(app: &mut App<'_>, pre_commit: bool) -> Result<Value, AppError> {
    app.dispatch(
        &Caller::cli(),
        &Action::CheckRun {
            target: CheckTarget::Event("before-commit".to_owned()),
            pre_commit,
            pre_push: None,
        },
    )
}

fn list_attestations(app: &mut App<'_>) -> Vec<Value> {
    let out = app
        .dispatch(
            &Caller::cli(),
            &Action::List {
                type_name: Some("attestation".to_owned()),
                id_prefix: None,
                where_eq: Vec::new(),
                limit: None,
                after_seq: None,
            },
        )
        .expect("list attestations");
    out["items"].as_array().expect("items array").clone()
}

fn assert_attestation_exists_in_db(db_path: &Path, check: &str, snap_prefix: &str, outcome: &str) {
    let clock = FixedClock::default();
    let ids = SeqIds::new();
    let probe = FakeProbe::clean(tree('a'));
    let deps = OmhlDeps {
        clock: &clock,
        ids: &ids,
        probe: &probe,
        session: &crate::support::NO_SESSION,
    };
    let mut reader =
        App::open(db_path, &acme(), deps, &RetryPolicy::default()).expect("reader opens");
    let found = list_attestations(&mut reader).into_iter().any(|item| {
        item["data"]["check"] == json!(check)
            && item["snapshot"]["id"]
                .as_str()
                .is_some_and(|id| id.starts_with(snap_prefix))
            && item["data"]["outcome"] == json!(outcome)
    });
    assert!(
        found,
        "expected attestation ({check}, {snap_prefix}, {outcome}) before fix"
    );
}

#[test]
fn it_should_restart_the_plan_record_each_verdict_against_its_tree_and_never_attest_fix() {
    let h = Harness::new();
    let db_for_second = h.raw.db_path();
    let db_for_first = h.raw.db_path();
    let mut cfg = ProbeConfig::new(tree('a'));
    cfg.trees = vec![
        Ok(ProbeOutcome::Reproducible(tree('b'))),
        Ok(ProbeOutcome::Reproducible(tree('c'))),
    ];
    let (env, probe, runner) = ScriptedEnv::start(
        cfg,
        vec![
            step(&["run-first"], Ok(ok_report_with_stdout(0, b"run1-t1\n"))),
            step(&["run-second"], Ok(ok_report_with_stdout(1, b"run2-t1\n"))),
            step_editing_with_check(&["fix-second"], Ok(ok_report(0)), &["b.txt"], move || {
                assert_attestation_exists_in_db(
                    &db_for_second,
                    "checks.02-second",
                    "aaaa",
                    "failed",
                );
            }),
            step(&["run-first"], Ok(ok_report_with_stdout(1, b"run1-t2\n"))),
            step_editing_with_check(&["fix-first"], Ok(ok_report(0)), &["a.txt"], move || {
                assert_attestation_exists_in_db(&db_for_first, "checks.01-first", "bbbb", "failed");
            }),
            step(&["run-first"], Ok(ok_report_with_stdout(0, b"run1-t3\n"))),
            step(&["run-second"], Ok(ok_report_with_stdout(0, b"run2-t3\n"))),
        ],
    );
    let mut app = h.app(&probe, &runner);
    h.seed_work_item(&mut app);
    h.add_check(
        &mut app,
        "checks.01-first",
        &["run-first"],
        Some(&["fix-first"]),
        true,
    );
    h.add_check(
        &mut app,
        "checks.02-second",
        &["run-second"],
        Some(&["fix-second"]),
        true,
    );

    let result = run_pre_commit(&mut app, true).expect("commit passes after fixes");

    assert_eq!(
        result["corrections"],
        json!([
            { "check": "checks.02-second", "files": ["b.txt"] },
            { "check": "checks.01-first", "files": ["a.txt"] }
        ])
    );
    let expected_log = vec![
        "tree:aaaa",
        "run:run-first",
        "tree:aaaa",
        "tree:aaaa",
        "run:run-second",
        "tree:aaaa",
        "run:fix-second",
        "stage:aaaa->bbbb",
        "tree:bbbb",
        "run:run-first",
        "tree:bbbb",
        "run:fix-first",
        "stage:bbbb->cccc",
        "tree:cccc",
        "run:run-first",
        "tree:cccc",
        "tree:cccc",
        "run:run-second",
        "tree:cccc",
    ];
    assert_eq!(env.log(), expected_log);
    let attestations: Vec<(String, String, String, String)> = list_attestations(&mut app)
        .iter()
        .map(|item| {
            let hash = item["data"]["byproduct"].as_str().expect("byproduct hash");
            let raw = h
                .blobs
                .get(&ByproductHash::parse(hash).expect("valid hash"))
                .expect("blob read")
                .expect("blob exists");
            let decoded = decode(&raw).expect("valid byproduct");
            (
                item["data"]["check"].as_str().expect("check").to_owned(),
                item["snapshot"]["id"].as_str().expect("snap")[..4].to_owned(),
                item["data"]["outcome"]
                    .as_str()
                    .expect("outcome")
                    .to_owned(),
                String::from_utf8_lossy(decoded.0).into_owned(),
            )
        })
        .collect();
    assert_eq!(
        attestations,
        vec![
            (
                "checks.01-first".to_owned(),
                "aaaa".to_owned(),
                "passed".to_owned(),
                "run1-t1\n".to_owned()
            ),
            (
                "checks.02-second".to_owned(),
                "aaaa".to_owned(),
                "failed".to_owned(),
                "run2-t1\n".to_owned()
            ),
            (
                "checks.01-first".to_owned(),
                "bbbb".to_owned(),
                "failed".to_owned(),
                "run1-t2\n".to_owned()
            ),
            (
                "checks.01-first".to_owned(),
                "cccc".to_owned(),
                "passed".to_owned(),
                "run1-t3\n".to_owned()
            ),
            (
                "checks.02-second".to_owned(),
                "cccc".to_owned(),
                "passed".to_owned(),
                "run2-t3\n".to_owned()
            ),
        ]
    );
}

#[test]
fn it_should_stage_and_recheck_when_fix_exits_nonzero_and_let_the_last_run_decide() {
    for final_exit in [0, 1] {
        let h = Harness::new();
        let mut cfg = ProbeConfig::new(tree('a'));
        cfg.trees = vec![Ok(ProbeOutcome::Reproducible(tree('b')))];
        let mut steps = vec![
            step(&["run-fmt"], Ok(ok_report(1))),
            step_editing(&["fix-fmt"], Ok(ok_report(2)), &["a.txt"]),
            step(&["run-fmt"], Ok(ok_report(final_exit))),
        ];
        if final_exit != 0 {
            steps.push(step(&["fix-fmt"], Ok(ok_report(1))));
        }
        let (env, probe, runner) = ScriptedEnv::start(cfg, steps);
        let mut app = h.app(&probe, &runner);
        h.seed_work_item(&mut app);
        h.add_check(
            &mut app,
            "checks.01-fmt",
            &["run-fmt"],
            Some(&["fix-fmt"]),
            true,
        );

        let result = run_pre_commit(&mut app, true);

        assert_eq!(env.stage_calls(), 1);
        if final_exit == 0 {
            let value = result.expect("passes on final run");
            assert_eq!(
                value["corrections"],
                json!([{ "check": "checks.01-fmt", "files": ["a.txt"] }])
            );
        } else {
            let err = result.expect_err("refuses on final run failure");
            assert_eq!(err.code(), "checks-failed");
            assert_eq!(
                err.to_json()["error"]["corrections"],
                json!([{ "check": "checks.01-fmt", "files": ["a.txt"] }])
            );
        }
    }
}

#[test]
fn it_should_stop_correcting_a_check_when_its_fix_changes_no_files() {
    let h = Harness::new();
    let (env, probe, runner) = ScriptedEnv::start(
        ProbeConfig::new(tree('a')),
        vec![
            step(&["run-fmt"], Ok(ok_report(1))),
            step(&["fix-fmt"], Ok(ok_report(0))),
        ],
    );
    let mut app = h.app(&probe, &runner);
    h.seed_work_item(&mut app);
    h.add_check(
        &mut app,
        "checks.01-fmt",
        &["run-fmt"],
        Some(&["fix-fmt"]),
        true,
    );

    let err = run_pre_commit(&mut app, true).expect_err("standing failure refuses");

    assert_eq!(err.code(), "checks-failed");
    assert_eq!(env.stage_calls(), 0);
    assert!(err.to_json()["error"].get("corrections").is_none());
}

#[test]
fn it_should_keep_no_op_exhaustion_after_another_check_restarts_the_plan() {
    let h = Harness::new();
    let mut cfg = ProbeConfig::new(tree('a'));
    cfg.trees = vec![Ok(ProbeOutcome::Reproducible(tree('b')))];
    let (_env, probe, runner) = ScriptedEnv::start(
        cfg,
        vec![
            step(&["run-warn"], Ok(ok_report(1))),
            step(&["fix-warn"], Ok(ok_report(0))),
            step(&["run-fmt"], Ok(ok_report(1))),
            step_editing(&["fix-fmt"], Ok(ok_report(0)), &["b.txt"]),
            step(&["run-warn"], Ok(ok_report(1))),
            step(&["run-fmt"], Ok(ok_report(0))),
        ],
    );
    let mut app = h.app(&probe, &runner);
    h.seed_work_item(&mut app);
    h.add_check(
        &mut app,
        "checks.01-warn",
        &["run-warn"],
        Some(&["fix-warn"]),
        false,
    );
    h.add_check(
        &mut app,
        "checks.02-fmt",
        &["run-fmt"],
        Some(&["fix-fmt"]),
        true,
    );

    let value = run_pre_commit(&mut app, true).expect("non-blocking failure does not refuse");

    assert_eq!(
        value["corrections"],
        json!([{ "check": "checks.02-fmt", "files": ["b.txt"] }])
    );
    assert_eq!(value["blocked"], json!([]));
}

#[test]
fn it_should_stop_correcting_a_check_after_two_attempts_on_third_failure() {
    let h = Harness::new();
    let mut cfg = ProbeConfig::new(tree('a'));
    cfg.trees = vec![
        Ok(ProbeOutcome::Reproducible(tree('b'))),
        Ok(ProbeOutcome::Reproducible(tree('c'))),
    ];
    let (env, probe, runner) = ScriptedEnv::start(
        cfg,
        vec![
            step(&["run-fmt"], Ok(ok_report(1))),
            step_editing(&["fix-fmt"], Ok(ok_report(0)), &["a.txt"]),
            step(&["run-fmt"], Ok(ok_report(1))),
            step_editing(&["fix-fmt"], Ok(ok_report(0)), &["a.txt"]),
            step(&["run-fmt"], Ok(ok_report(1))),
        ],
    );
    let mut app = h.app(&probe, &runner);
    h.seed_work_item(&mut app);
    h.add_check(
        &mut app,
        "checks.01-fmt",
        &["run-fmt"],
        Some(&["fix-fmt"]),
        true,
    );

    let err = run_pre_commit(&mut app, true).expect_err("third failure refuses");

    assert_eq!(err.code(), "checks-failed");
    assert_eq!(env.stage_calls(), 2);
    assert_eq!(
        err.to_json()["error"]["corrections"],
        json!([{ "check": "checks.01-fmt", "files": ["a.txt"] }])
    );
}

#[test]
fn it_should_proceed_when_a_non_blocking_check_still_fails_after_fix_exhaustion() {
    let h = Harness::new();
    let mut cfg = ProbeConfig::new(tree('a'));
    cfg.trees = vec![
        Ok(ProbeOutcome::Reproducible(tree('b'))),
        Ok(ProbeOutcome::Reproducible(tree('c'))),
    ];
    let (_env, probe, runner) = ScriptedEnv::start(
        cfg,
        vec![
            step(&["run-warn"], Ok(ok_report(1))),
            step_editing(&["fix-warn"], Ok(ok_report(0)), &["a.txt"]),
            step(&["run-warn"], Ok(ok_report(1))),
            step_editing(&["fix-warn"], Ok(ok_report(0)), &["a.txt"]),
            step(&["run-warn"], Ok(ok_report(1))),
        ],
    );
    let mut app = h.app(&probe, &runner);
    h.seed_work_item(&mut app);
    h.add_check(
        &mut app,
        "checks.01-warn",
        &["run-warn"],
        Some(&["fix-warn"]),
        false,
    );

    let value = run_pre_commit(&mut app, true).expect("non-blocking failure proceeds");

    assert_eq!(value["blocked"], json!([]));
    assert_eq!(value["results"][0]["outcome"], json!("failed"));
    assert_eq!(
        value["corrections"],
        json!([{ "check": "checks.01-warn", "files": ["a.txt"] }])
    );
}

#[test]
fn it_should_not_run_fix_after_timeout_signal_or_unchecked_pattern_of_run() {
    #[derive(Clone, Copy)]
    enum RunFailure {
        TimedOut,
        Signaled,
        PatternUnchecked,
    }

    for kind in [
        RunFailure::TimedOut,
        RunFailure::Signaled,
        RunFailure::PatternUnchecked,
    ] {
        let h = Harness::new();
        let report = match kind {
            RunFailure::TimedOut => RunReport {
                exit_code: None,
                timed_out: true,
                ..ok_report(0)
            },
            RunFailure::Signaled => RunReport {
                exit_code: None,
                timed_out: false,
                ..ok_report(0)
            },
            RunFailure::PatternUnchecked => RunReport {
                exit_code: Some(0),
                truncated: true,
                ..ok_report(0)
            },
        };
        let (env, probe, runner) = ScriptedEnv::start(
            ProbeConfig::new(tree('a')),
            vec![step(&["run-fmt"], Ok(report))],
        );
        let mut app = h.app(&probe, &runner);
        h.seed_work_item(&mut app);
        if matches!(kind, RunFailure::PatternUnchecked) {
            h.add_check_with_expect(
                &mut app,
                "checks.01-fmt",
                &["run-fmt"],
                Some(&["fix-fmt"]),
                true,
                "[{ exit = 0, stdout = \"ok\", outcome = \"passed\" }]",
            );
        } else {
            h.add_check(
                &mut app,
                "checks.01-fmt",
                &["run-fmt"],
                Some(&["fix-fmt"]),
                true,
            );
        }

        let err = run_pre_commit(&mut app, true).expect_err("non-conclusive run refuses");

        assert_eq!(err.code(), "checks-failed");
        assert!(err.to_json()["error"].get("corrections").is_none());
        assert_eq!(env.stage_calls(), 0);
    }
}

#[test]
fn it_should_refuse_with_error_and_edited_files_without_staging_when_fix_or_staging_fails() {
    #[derive(Clone, Copy)]
    enum FixFailure {
        CannotStart,
        TimedOut,
        Signaled,
        StageFailed,
        IndexRestoreFailed,
    }

    for kind in [
        FixFailure::CannotStart,
        FixFailure::TimedOut,
        FixFailure::Signaled,
        FixFailure::StageFailed,
        FixFailure::IndexRestoreFailed,
    ] {
        let h = Harness::new();
        let mut cfg = ProbeConfig::new(tree('a'));
        if matches!(kind, FixFailure::StageFailed) {
            let synthetic_url = format!(
                "https://user:{}{}@example.com/repo.git",
                "fakesecret", "0001"
            );
            cfg.stage_error = Some(ProbeError {
                message: synthetic_url,
            });
        } else if matches!(kind, FixFailure::IndexRestoreFailed) {
            cfg.index_snapshot_override = Some(Err(ProbeError {
                message: "unmerged".to_owned(),
            }));
            cfg.restore_error = Some(ProbeError {
                message: "restore lock".to_owned(),
            });
        }
        let fix_step = match kind {
            FixFailure::CannotStart => step(
                &["fix-fmt"],
                Err(RunError {
                    kind: RunErrorKind::NotFound,
                    message: "not found".to_owned(),
                }),
            ),
            FixFailure::TimedOut => step_editing(
                &["fix-fmt"],
                Ok(RunReport {
                    exit_code: None,
                    timed_out: true,
                    ..ok_report(0)
                }),
                &["a.txt"],
            ),
            FixFailure::Signaled => step_editing(
                &["fix-fmt"],
                Ok(RunReport {
                    exit_code: None,
                    timed_out: false,
                    ..ok_report(0)
                }),
                &["a.txt"],
            ),
            FixFailure::StageFailed | FixFailure::IndexRestoreFailed => {
                step_editing(&["fix-fmt"], Ok(ok_report(0)), &["a.txt"])
            }
        };
        let (env, probe, runner) =
            ScriptedEnv::start(cfg, vec![step(&["run-fmt"], Ok(ok_report(1))), fix_step]);
        let mut app = h.app(&probe, &runner);
        h.seed_work_item(&mut app);
        h.add_check(
            &mut app,
            "checks.01-fmt",
            &["run-fmt"],
            Some(&["fix-fmt"]),
            true,
        );

        let err = run_pre_commit(&mut app, true).expect_err("fix failure refuses");

        let json = err.to_json();
        let (expected_kind, expected_msg) = match kind {
            FixFailure::CannotStart => ("fix-failed", "fix command was not found"),
            FixFailure::TimedOut => ("fix-timed-out", "fix command timed out after 60s"),
            FixFailure::Signaled => ("fix-signaled", "fix command terminated by signal"),
            FixFailure::StageFailed => (
                "stage-failed",
                "git could not stage corrected files; run git add -u to see why",
            ),
            FixFailure::IndexRestoreFailed => (
                "index-restore-failed",
                "git could not restore the index after fix; the index may hold changes from the correction",
            ),
        };
        assert_eq!(
            json["error"]["details"][0]["context"]["kind"],
            json!(expected_kind)
        );
        if matches!(
            kind,
            FixFailure::StageFailed | FixFailure::IndexRestoreFailed
        ) {
            assert!(
                json["error"]["details"][0]["context"]
                    .get("os_error")
                    .is_none()
            );
            assert!(!json.to_string().contains("fakesecret"), "{json}");
            for layout in [Layout::Agent, Layout::Human] {
                let text = render_failure(CommandKey::CheckRun, &json, layout);
                assert!(!text.contains("fakesecret"), "{text}");
                assert!(text.contains(expected_msg), "{text}");
            }
        }
        let expected_files = if matches!(kind, FixFailure::CannotStart) {
            json!([])
        } else {
            json!(["a.txt"])
        };
        assert_eq!(
            json["error"]["corrections"],
            json!([{
                "check": "checks.01-fmt",
                "files": expected_files,
                "error": expected_msg,
            }])
        );
        if matches!(kind, FixFailure::StageFailed) {
            assert_eq!(env.stage_calls(), 1);
        } else {
            assert_eq!(env.stage_calls(), 0);
        }
    }
}

#[test]
fn it_should_not_run_fix_without_pre_commit_or_when_index_disallows_or_errors() {
    #[derive(Clone, Copy)]
    enum ScopeCase {
        WithoutPreCommit,
        IndexDisallows,
        IndexProbeFails,
    }

    for case in [
        ScopeCase::WithoutPreCommit,
        ScopeCase::IndexDisallows,
        ScopeCase::IndexProbeFails,
    ] {
        let h = Harness::new();
        let mut cfg = ProbeConfig::new(tree('a'));
        cfg.allows_correction = match case {
            ScopeCase::WithoutPreCommit => Ok(true),
            ScopeCase::IndexDisallows => Ok(false),
            ScopeCase::IndexProbeFails => Err(ProbeError {
                message: "git failed".to_owned(),
            }),
        };
        let (_env, probe, runner) =
            ScriptedEnv::start(cfg, vec![step(&["run-fmt"], Ok(ok_report(1)))]);
        let mut app = h.app(&probe, &runner);
        h.seed_work_item(&mut app);
        h.add_check(
            &mut app,
            "checks.01-fmt",
            &["run-fmt"],
            Some(&["fix-fmt"]),
            true,
        );
        let pre_commit = !matches!(case, ScopeCase::WithoutPreCommit);

        let err = run_pre_commit(&mut app, pre_commit).expect_err("must refuse without fix");

        assert_eq!(err.code(), "checks-failed");
        assert!(err.to_json()["error"].get("corrections").is_none());
    }
}

#[test]
fn it_should_omit_corrections_from_json_agent_and_human_outputs_when_no_correction_occurred() {
    let h = Harness::new();
    let (_env, probe, runner) = ScriptedEnv::start(
        ProbeConfig::new(tree('a')),
        vec![step(&["run-fmt"], Ok(ok_report(0)))],
    );
    let mut app = h.app(&probe, &runner);
    h.seed_work_item(&mut app);
    h.add_check(
        &mut app,
        "checks.01-fmt",
        &["run-fmt"],
        Some(&["fix-fmt"]),
        true,
    );

    let value = run_pre_commit(&mut app, true).expect("passes cleanly");

    assert!(value.get("corrections").is_none());
    let agent = render_success(CommandKey::CheckRun, &value, Layout::Agent);
    let human = render_success(CommandKey::CheckRun, &value, Layout::Human);
    assert!(!agent.contains("corrected"), "agent: {agent}");
    assert!(!human.contains("corrected"), "human: {human}");
}

#[test]
fn it_should_include_corrections_in_json_agent_and_human_outputs_across_outcomes() {
    #[derive(Clone, Copy)]
    enum OutcomeCase {
        Success,
        LastPassRefusal,
        PostCorrectionIndexDirty,
        PostCorrectionIndexProbeFailed,
        AbortedSecondFixAfterFirstCorrected,
    }

    for case in [
        OutcomeCase::Success,
        OutcomeCase::LastPassRefusal,
        OutcomeCase::PostCorrectionIndexDirty,
        OutcomeCase::PostCorrectionIndexProbeFailed,
        OutcomeCase::AbortedSecondFixAfterFirstCorrected,
    ] {
        let h = Harness::new();
        let mut cfg = ProbeConfig::new(tree('a'));
        cfg.trees = match case {
            OutcomeCase::PostCorrectionIndexDirty => vec![Ok(ProbeOutcome::Dirty)],
            OutcomeCase::PostCorrectionIndexProbeFailed => vec![Err(ProbeError {
                message: "git failed".to_owned(),
            })],
            OutcomeCase::AbortedSecondFixAfterFirstCorrected => vec![
                Ok(ProbeOutcome::Reproducible(tree('b'))),
                Ok(ProbeOutcome::Reproducible(tree('c'))),
            ],
            _ => vec![Ok(ProbeOutcome::Reproducible(tree('b')))],
        };
        let steps = match case {
            OutcomeCase::Success => vec![
                step(&["run-fmt"], Ok(ok_report(1))),
                step_editing(&["fix-fmt"], Ok(ok_report(0)), &["a.txt"]),
                step(&["run-fmt"], Ok(ok_report(0))),
            ],
            OutcomeCase::LastPassRefusal => vec![
                step(&["run-fmt"], Ok(ok_report(1))),
                step_editing(&["fix-fmt"], Ok(ok_report(0)), &["a.txt"]),
                step(&["run-fmt"], Ok(ok_report(0))),
                step(&["run-lint"], Ok(ok_report(1))),
            ],
            OutcomeCase::PostCorrectionIndexDirty | OutcomeCase::PostCorrectionIndexProbeFailed => {
                vec![
                    step(&["run-fmt"], Ok(ok_report(1))),
                    step_editing(&["fix-fmt"], Ok(ok_report(0)), &["a.txt"]),
                    step(&["run-fmt"], Ok(ok_report(0))),
                ]
            }
            OutcomeCase::AbortedSecondFixAfterFirstCorrected => vec![
                step(&["run-fmt"], Ok(ok_report(1))),
                step_editing(&["fix-fmt"], Ok(ok_report(0)), &["a.txt"]),
                step(&["run-fmt"], Ok(ok_report(0))),
                step(&["run-lint"], Ok(ok_report(1))),
                step_editing(
                    &["fix-lint"],
                    Ok(RunReport {
                        exit_code: None,
                        timed_out: true,
                        ..ok_report(0)
                    }),
                    &["b.txt"],
                ),
            ],
        };
        let (_env, probe, runner) = ScriptedEnv::start(cfg, steps);
        let mut app = h.app(&probe, &runner);
        h.seed_work_item(&mut app);
        h.add_check(
            &mut app,
            "checks.01-fmt",
            &["run-fmt"],
            Some(&["fix-fmt"]),
            true,
        );
        if matches!(case, OutcomeCase::LastPassRefusal) {
            h.add_check(&mut app, "checks.02-lint", &["run-lint"], None, true);
        } else if matches!(case, OutcomeCase::AbortedSecondFixAfterFirstCorrected) {
            h.add_check(
                &mut app,
                "checks.02-lint",
                &["run-lint"],
                Some(&["fix-lint"]),
                true,
            );
        }

        let result = run_pre_commit(&mut app, true);

        match case {
            OutcomeCase::Success => {
                let value = result.expect("success");
                assert_eq!(
                    value["corrections"],
                    json!([{ "check": "checks.01-fmt", "files": ["a.txt"] }])
                );
                for layout in [Layout::Agent, Layout::Human] {
                    let text = render_success(CommandKey::CheckRun, &value, layout);
                    assert!(text.contains("checks.01-fmt"), "{text}");
                    assert!(text.contains("a.txt"), "{text}");
                    assert!(text.contains("corrected"), "{text}");
                }
            }
            OutcomeCase::LastPassRefusal
            | OutcomeCase::PostCorrectionIndexDirty
            | OutcomeCase::PostCorrectionIndexProbeFailed
            | OutcomeCase::AbortedSecondFixAfterFirstCorrected => {
                let err = result.expect_err("refusal");
                let json = err.to_json();
                match case {
                    OutcomeCase::PostCorrectionIndexDirty => {
                        assert_eq!(json["error"]["code"], json!("worktree-differs-from-index"));
                    }
                    OutcomeCase::PostCorrectionIndexProbeFailed => {
                        assert_eq!(json["error"]["code"], json!("check-not-run"));
                        assert_eq!(
                            json["error"]["details"][0]["context"]["kind"],
                            json!("probe-failed")
                        );
                    }
                    _ => {}
                }
                let expected = if matches!(case, OutcomeCase::AbortedSecondFixAfterFirstCorrected) {
                    json!([
                        { "check": "checks.01-fmt", "files": ["a.txt"] },
                        {
                            "check": "checks.02-lint",
                            "files": ["b.txt"],
                            "error": "fix command timed out after 60s"
                        }
                    ])
                } else {
                    json!([{ "check": "checks.01-fmt", "files": ["a.txt"] }])
                };
                assert_eq!(json["error"]["corrections"], expected);
                for layout in [Layout::Agent, Layout::Human] {
                    let text = render_failure(CommandKey::CheckRun, &json, layout);
                    assert!(text.contains("checks.01-fmt"), "{text}");
                    assert!(text.contains("a.txt"), "{text}");
                    assert!(text.contains("corrected"), "{text}");
                    if matches!(case, OutcomeCase::AbortedSecondFixAfterFirstCorrected) {
                        assert!(text.contains("checks.02-lint"), "{text}");
                        assert!(text.contains("b.txt"), "{text}");
                        assert!(text.contains("fix command timed out after 60s"), "{text}");
                    }
                    if matches!(case, OutcomeCase::LastPassRefusal) {
                        assert!(text.contains("checks.02-lint"), "{text}");
                    }
                }
            }
        }
    }
}

#[test]
fn it_should_redact_secrets_from_aborted_fix_output_in_json_and_text() {
    let h = Harness::new();
    let secret = format!("db_token={}{}", "fakesecret", "000000001");
    let (_env, probe, runner) = ScriptedEnv::start(
        ProbeConfig::new(tree('a')),
        vec![
            step(&["run-fmt"], Ok(ok_report(1))),
            step_editing(
                &["fix-fmt"],
                Ok(RunReport {
                    exit_code: None,
                    stdout: format!("{secret}\n").into_bytes(),
                    stderr: format!("{secret}\n").into_bytes(),
                    timed_out: true,
                    ..ok_report(0)
                }),
                &["a.txt"],
            ),
        ],
    );
    let mut app = h.app(&probe, &runner);
    h.seed_work_item(&mut app);
    h.add_check(
        &mut app,
        "checks.01-fmt",
        &["run-fmt"],
        Some(&["fix-fmt"]),
        true,
    );

    let err = run_pre_commit(&mut app, true).expect_err("timed-out fix refuses");

    let json = err.to_json();
    let json_text = json.to_string();
    assert!(!json_text.contains("fakesecret"), "{json_text}");
    assert_eq!(
        json["error"]["details"][0]["context"]["output_tail"]["stdout"],
        json!(["db_token=[REDACTED]"])
    );
    for layout in [Layout::Agent, Layout::Human] {
        let text = render_failure(CommandKey::CheckRun, &json, layout);
        assert!(!text.contains("fakesecret"), "{text}");
        assert!(text.contains("db_token=[REDACTED]"), "{text}");
    }
}
