use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crate::support;
use hexlog::Snapshot;
use omhl::app::App;
use omhl::app::action::{Action, Caller, CheckTarget};
use omhl::app::retry::RetryPolicy;
use omhl::facade::{Omhl, OmhlDeps};
use omhl::ports::blob::BlobStore;
use omhl::probe::{HeadFacts, NativeResolver, ProbeError, ProbeOutcome, SnapshotProbe, TreeSource};
use omhl::runner::{CommandRunner, RunError, RunReport, RunSpec};
use serde_json::{Value, json};
use support::checks::run_check_with_parent;
use support::ext::write_check_file;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::omhl::{
    acme, attestation_data, attestation_id_for, check_data, closed_with_gate, node_item,
    work_item_data,
};
use support::project::Project;
use support::raw::RawHarness;
use support::runner::FakeRunner;
use support::{FakeNative, FakeProbe, agent_author, loader_author, snap, wi_head_facts};
use tempfile::TempDir;

const WORK_ITEM: &str = "work-items.w1";
const BRANCH: &str = "feat/wi-w1__x";

struct AppendFailingProbe<'a> {
    inner: FakeProbe,
    ran: &'a AtomicBool,
    post_run_probes: AtomicUsize,
}

impl<'a> AppendFailingProbe<'a> {
    fn new(snapshot: Snapshot, ran: &'a AtomicBool) -> AppendFailingProbe<'a> {
        AppendFailingProbe {
            inner: FakeProbe::clean(snapshot).with_head_facts(wi_head_facts()),
            ran,
            post_run_probes: AtomicUsize::new(0),
        }
    }
}

impl SnapshotProbe for AppendFailingProbe<'_> {
    fn probe(&self) -> Result<ProbeOutcome, ProbeError> {
        if self.ran.load(Ordering::SeqCst)
            && self.post_run_probes.fetch_add(1, Ordering::SeqCst) >= 1
        {
            return Err(ProbeError {
                message: "git vanished after run".to_owned(),
            });
        }
        self.inner.probe()
    }

    fn probe_tree(&self, source: TreeSource) -> Result<ProbeOutcome, ProbeError> {
        self.inner.probe_tree(source)
    }

    fn tree_dirty(&self) -> Result<bool, ProbeError> {
        self.inner.tree_dirty()
    }

    fn head_facts(&self) -> Result<HeadFacts, ProbeError> {
        self.inner.head_facts()
    }
}

struct ClosingRunner<'a> {
    raw: &'a RawHarness,
    snapshot: Snapshot,
}

impl CommandRunner for ClosingRunner<'_> {
    fn run(&self, _spec: &RunSpec) -> Result<RunReport, RunError> {
        let native = omhl::native::NativeBase;
        let catalog = omhl::graphs::catalog().expect("catalog builds");
        let mut hexlog = self.raw.hexlog(catalog, &native);
        let existing = hexlog
            .get(&acme(), &support::sid(WORK_ITEM))
            .expect("get succeeds")
            .expect("work item exists");
        let mut closed = closed_with_gate(work_item_data("Payroll"));
        closed["gate"]["snapshot"] = json!({ "kind": "git-commit", "id": self.snapshot.id() });
        let item = hexlog::AppendItem {
            body: hexlog::ItemBody::Node {
                id: support::sid(WORK_ITEM),
                type_name: support::tname("work-item"),
                data: closed,
            },
            base: Some(existing.record_id),
            snapshot: None,
            external_id: None,
        };
        hexlog
            .append(&hexlog::AppendRequest {
                tenant: acme(),
                author: agent_author(),
                key: None,
                items: vec![item],
            })
            .expect("work item closes during run");

        Ok(RunReport {
            exit_code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
            timed_out: false,
            truncated: false,
            duration: Duration::from_millis(10),
        })
    }
}

struct SignalingRunner<'a> {
    ran: &'a AtomicBool,
}

impl CommandRunner for SignalingRunner<'_> {
    fn run(&self, _spec: &RunSpec) -> Result<RunReport, RunError> {
        self.ran.store(true, Ordering::SeqCst);
        Ok(ok_run_report(Some(0)))
    }
}

fn ok_run_report(exit_code: Option<i32>) -> RunReport {
    RunReport {
        exit_code,
        stdout: Vec::new(),
        stderr: Vec::new(),
        timed_out: false,
        truncated: false,
        duration: Duration::from_millis(10),
    }
}

fn assert_refusal(error: &omhl::app::error::AppError, top_code: &str, detail_code: &str) {
    assert_eq!(error.code(), top_code);
    assert_eq!(
        error.to_json()["error"]["details"][0]["code"],
        json!(detail_code)
    );
}

fn seed_lint_check(raw: &RawHarness, root: &Path, mut check: Value) {
    check["timeout_secs"] = json!(60);
    if check.get("expect").is_none() {
        check["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    }
    write_check_file(root, "checks.lint", &check);
    let probe = FakeProbe::clean(snap('a'));
    let deps = OmhlDeps {
        clock: &raw.clock,
        ids: &raw.ids,
        probe: &probe,
        session: &support::NO_SESSION,
    };
    let mut omhl = Omhl::open(&raw.config(), deps).expect("omhl opens");
    omhl.ensure_tenant(&acme()).expect("tenant exists");
    omhl.append(&hexlog::AppendRequest {
        tenant: acme(),
        author: agent_author(),
        key: None,
        items: vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    })
    .expect("work item opens");
    omhl.append(&hexlog::AppendRequest {
        tenant: acme(),
        author: loader_author(),
        key: None,
        items: vec![node_item("checks.lint", "check", check)],
    })
    .expect("check loads");
}

fn run_before_push(
    raw: &RawHarness,
    root: &Path,
    probe: &dyn SnapshotProbe,
    runner: &dyn CommandRunner,
) -> Result<Value, omhl::app::error::AppError> {
    let native: &dyn NativeResolver = &FakeNative::enabling(&[]);
    let blobs = BlobStore::new(&raw.db_path(), &acme());
    let deps = OmhlDeps {
        clock: &raw.clock,
        ids: &raw.ids,
        probe,
        session: &support::NO_SESSION,
    };
    let mut app = App::open(&raw.db_path(), &acme(), deps, &RetryPolicy::default())
        .expect("app opens")
        .with_project_root(root)
        .with_exec(runner, &blobs)
        .with_native_resolver(native);

    app.dispatch(
        &Caller::cli(),
        &Action::CheckRun {
            target: CheckTarget::Event("before-push".to_owned()),
            pre_commit: false,
            pre_push: None,
        },
    )
}

#[test]
fn it_should_remove_the_sixteen_git_hook_variables_and_keep_rust_toolchain_variables() {
    let raw = RawHarness::new();
    let root = TempDir::new().expect("root is created");
    git_ok(root.path(), &["init", "-q"]);
    let mut check = check_data("before-push", "run lint", true);
    check["run"] = json!(["cargo", "clippy"]);
    seed_lint_check(&raw, root.path(), check);
    let (runner, specs) = FakeRunner::new(vec![(
        vec!["cargo".to_owned(), "clippy".to_owned()],
        Ok(ok_run_report(Some(0))),
    )]);
    let probe = FakeProbe::clean(snap('a')).with_head_facts(wi_head_facts());

    run_before_push(&raw, root.path(), &probe, &runner).expect("check run succeeds");

    let spec = specs.try_recv().expect("runner received spec");
    assert_eq!(spec.argv, vec!["cargo", "clippy"]);
    assert_eq!(spec.env_set, Vec::<(String, String)>::new());
    assert!(
        !spec
            .env_remove
            .iter()
            .any(|name| name == "RUSTFLAGS" || name == "RUSTC_WRAPPER")
    );
    assert_eq!(
        spec.env_remove,
        vec![
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_CONFIG",
            "GIT_CONFIG_PARAMETERS",
            "GIT_CONFIG_COUNT",
            "GIT_OBJECT_DIRECTORY",
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_IMPLICIT_WORK_TREE",
            "GIT_GRAFT_FILE",
            "GIT_INDEX_FILE",
            "GIT_NO_REPLACE_OBJECTS",
            "GIT_REPLACE_REF_BASE",
            "GIT_PREFIX",
            "GIT_SHALLOW_FILE",
            "GIT_COMMON_DIR",
            "GIT_QUARANTINE_PATH",
        ]
    );
}

#[test]
fn it_should_set_omhl_run_id_in_the_command_environment() {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["checkout", "-q", "-b", BRANCH]);
    let mut check = check_data("before-push", "check env", true);
    check["run"] = json!(["sh", "-c", "test -n \"$OMHL_RUN_ID\""]);
    check["timeout_secs"] = json!(60);
    check["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    write_check_file(project.dir(), "checks.env", &check);
    forge(
        &project,
        loader_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            node_item("checks.env", "check", check),
        ],
    );

    let (code, stdout, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        None,
        None,
        &["--format", "json", "check", "run", "--event", "before-push"],
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let report = json_line(&stdout);
    assert_eq!(report["results"][0]["outcome"], json!("passed"));
}

#[test]
fn it_should_record_failed_when_the_process_is_killed_by_a_signal_without_exit_code() {
    let raw = RawHarness::new();
    let root = TempDir::new().expect("root is created");
    git_ok(root.path(), &["init", "-q"]);
    let mut check = check_data("before-push", "run lint", true);
    check["run"] = json!(["cargo", "clippy"]);
    seed_lint_check(&raw, root.path(), check);
    let (runner, _specs) = FakeRunner::new(vec![(
        vec!["cargo".to_owned(), "clippy".to_owned()],
        Ok(ok_run_report(None)),
    )]);
    let probe = FakeProbe::clean(snap('a')).with_head_facts(wi_head_facts());

    let error = run_before_push(&raw, root.path(), &probe, &runner)
        .expect_err("signal without exit code fails the check");

    assert_refusal(&error, "checks-failed", "failed");
}

#[test]
fn it_should_let_the_first_matching_expect_rule_decide_the_outcome() {
    let raw = RawHarness::new();
    let root = TempDir::new().expect("root is created");
    git_ok(root.path(), &["init", "-q"]);
    let mut check = check_data("before-push", "run lint", true);
    check["run"] = json!(["cargo", "clippy"]);
    check["expect"] = json!([
        { "exit": 0, "stdout": "warn", "outcome": "passed_with_warning" },
        { "exit": 0, "outcome": "passed" },
    ]);
    seed_lint_check(&raw, root.path(), check);
    let probe = FakeProbe::clean(snap('a')).with_head_facts(wi_head_facts());
    let (runner, _specs) = FakeRunner::new(vec![(
        vec!["cargo".to_owned(), "clippy".to_owned()],
        Ok(RunReport {
            stdout: b"warn: unused import\n".to_vec(),
            ..ok_run_report(Some(0))
        }),
    )]);

    let report = run_before_push(&raw, root.path(), &probe, &runner).expect("check run succeeds");

    assert_eq!(
        report["results"][0]["outcome"],
        json!("passed_with_warning")
    );
}

#[test]
fn it_should_emit_output_stored_warning_naming_omhl_byproduct_on_passed_with_warning() {
    let raw = RawHarness::new();
    let root = TempDir::new().expect("root is created");
    git_ok(root.path(), &["init", "-q"]);
    let mut check = check_data("before-push", "run lint", true);
    check["run"] = json!(["cargo", "clippy"]);
    check["expect"] = json!([{ "exit": 0, "outcome": "passed_with_warning" }]);
    seed_lint_check(&raw, root.path(), check);
    let probe = FakeProbe::clean(snap('a')).with_head_facts(wi_head_facts());
    let (runner, _specs) = FakeRunner::new(vec![(
        vec!["cargo".to_owned(), "clippy".to_owned()],
        Ok(RunReport {
            stdout: b"warning output\n".to_vec(),
            ..ok_run_report(Some(0))
        }),
    )]);

    let report = run_before_push(&raw, root.path(), &probe, &runner).expect("check run succeeds");

    assert_eq!(
        report["warnings"],
        json!([{
            "code": "output-stored",
            "check": "checks.lint",
            "work_item": WORK_ITEM,
            "hint": "a check that passed with a warning keeps its output stored; read it with `omhl byproduct <check> <work-item> --tail 40`",
        }])
    );
}

#[test]
fn it_should_refuse_attestation_with_work_item_closed_when_work_item_is_closed_after_run() {
    let raw = RawHarness::new();
    let root = TempDir::new().expect("root is created");
    git_ok(root.path(), &["init", "-q"]);
    let mut check = check_data("before-push", "run lint", true);
    check["run"] = json!(["cargo", "clippy"]);
    seed_lint_check(&raw, root.path(), check);
    let runner = ClosingRunner {
        raw: &raw,
        snapshot: snap('a'),
    };
    let probe = FakeProbe::clean(snap('a')).with_head_facts(wi_head_facts());

    let error = run_before_push(&raw, root.path(), &probe, &runner)
        .expect_err("closing the work item mid-run refuses the attestation");

    assert_refusal(&error, "attestation-refused", "work-item-closed");
}

#[test]
fn it_should_refuse_attestation_with_probe_failed_when_probe_fails_after_run() {
    let raw = RawHarness::new();
    let root = TempDir::new().expect("root is created");
    git_ok(root.path(), &["init", "-q"]);
    let mut check = check_data("before-push", "run lint", true);
    check["run"] = json!(["cargo", "clippy"]);
    seed_lint_check(&raw, root.path(), check);
    let ran = AtomicBool::new(false);
    let runner = SignalingRunner { ran: &ran };
    let probe = AppendFailingProbe::new(snap('a'), &ran);

    let error = run_before_push(&raw, root.path(), &probe, &runner)
        .expect_err("probe failure during append refuses the attestation");

    assert_refusal(&error, "attestation-refused", "probe-failed");
}

#[test]
fn it_should_refuse_to_revise_a_hand_made_failed_attestation_with_outcome_immutable() {
    let raw = RawHarness::new();
    let root = TempDir::new().expect("root is created");
    git_ok(root.path(), &["init", "-q"]);
    let mut check = check_data("before-push", "run lint", true);
    check["run"] = json!(["cargo", "clippy"]);
    seed_lint_check(&raw, root.path(), check);
    let probe = FakeProbe::clean(snap('a')).with_head_facts(wi_head_facts());
    let native = omhl::native::NativeBase;
    let mut hexlog = raw.hexlog(omhl::graphs::catalog().expect("catalog builds"), &native);
    let head = snap('a');
    let att_id = attestation_id_for(&head, "checks.lint", WORK_ITEM);
    hexlog
        .append(&hexlog::AppendRequest {
            tenant: acme(),
            author: agent_author(),
            key: None,
            items: vec![hexlog::AppendItem {
                body: hexlog::ItemBody::Node {
                    id: support::sid(&att_id),
                    type_name: support::tname("attestation"),
                    data: attestation_data("checks.lint", WORK_ITEM, "failed", false),
                },
                base: None,
                snapshot: Some(head),
                external_id: None,
            }],
        })
        .expect("hand-made failed attestation is recorded");
    let (runner, _specs) = FakeRunner::new(vec![(
        vec!["cargo".to_owned(), "clippy".to_owned()],
        Ok(ok_run_report(Some(0))),
    )]);

    let error = run_before_push(&raw, root.path(), &probe, &runner)
        .expect_err("hand-made failed attestation stays immutable");

    assert_eq!(error.code(), "attestation-refused");
    assert_eq!(
        error.to_json()["error"]["details"][0]["code"],
        json!("outcome-immutable")
    );
    assert_eq!(
        error.to_json()["error"]["details"][0]["context"]["stored"],
        json!("failed")
    );
}
