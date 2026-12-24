use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crate::support;
use hexcore::Snapshot;
use omhl::app::App;
use omhl::app::action::{Action, Caller, CheckTarget};
use omhl::app::retry::RetryPolicy;
use omhl::facade::{Omhl, OmhlDeps};
use omhl::ports::blob::BlobStore;
use omhl::probe::{HeadFacts, NativeResolver, ProbeError, ProbeOutcome, SnapshotProbe, TreeSource};
use omhl::runner::{CommandRunner, RunError, RunReport, RunSpec};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::checks::run_check_with_parent;
use support::ext::write_check_file;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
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
        let mut hexcore = self.raw.hexcore(catalog, &native);
        let existing = hexcore
            .get(&acme(), &support::sid(WORK_ITEM))
            .expect("get succeeds")
            .expect("work item exists");
        let mut closed = closed_with_gate(work_item_data("Payroll"));
        closed["gate"]["snapshot"] = json!({ "kind": "git-commit", "id": self.snapshot.id() });
        let item = hexcore::AppendItem {
            body: hexcore::ItemBody::Node {
                id: support::sid(WORK_ITEM),
                type_name: support::tname("work-item"),
                data: closed,
            },
            base: Some(existing.record_id),
            snapshot: None,
            external_id: None,
        };
        hexcore
            .append(&hexcore::AppendRequest {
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
    omhl.append(&hexcore::AppendRequest {
        tenant: acme(),
        author: agent_author(),
        key: None,
        items: vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    })
    .expect("work item opens");
    omhl.append(&hexcore::AppendRequest {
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
    let mut hexcore = raw.hexcore(omhl::graphs::catalog().expect("catalog builds"), &native);
    let head = snap('a');
    let att_id = attestation_id_for(&head, "checks.lint", WORK_ITEM);
    hexcore
        .append(&hexcore::AppendRequest {
            tenant: acme(),
            author: agent_author(),
            key: None,
            items: vec![hexcore::AppendItem {
                body: hexcore::ItemBody::Node {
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

// Fatos do programa (`program`): o que o check run grava sobre o binário que rodou

/// Um script executável que sai com 0, dentro de `dir`.
fn write_program(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, "#!/bin/sh\nexit 0\n").expect("program is written");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("program is executable");

    path
}

fn sha256_hex(path: &Path) -> String {
    let bytes = fs::read(path).expect("program is read");

    Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Roda pela CLI real um check `before-push` cujo `run[0]` é `program`; devolve o projeto e o id da
/// attestation gravada.
fn run_real_program_check(program: &Path) -> (Project, String) {
    let project = Project::with_git("acme");
    git_ok(project.dir(), &["checkout", "-q", "-b", BRANCH]);
    let mut check = check_data("before-push", "run the program", true);
    check["run"] = json!([program.display().to_string()]);
    check["timeout_secs"] = json!(60);
    check["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    write_check_file(project.dir(), "checks.prog", &check);
    forge(
        &project,
        loader_author(),
        vec![
            node_item(WORK_ITEM, "work-item", work_item_data("Payroll")),
            node_item("checks.prog", "check", check),
        ],
    );

    let (code, _, stderr) = run_check_with_parent(
        project.dir(),
        project.xdg(),
        None,
        None,
        &["--format", "json", "check", "run", "--event", "before-push"],
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let (_, listed, _) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "list", "--type", "attestation"],
        "",
    );
    let id = json_line(&listed)["items"][0]["id"]
        .as_str()
        .expect("the attestation has an id")
        .to_owned();

    (project, id)
}

fn attestation_data_of(project: &Project, id: &str) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", id],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    json_line(&stdout)["node"]["data"].clone()
}

#[test]
fn it_should_record_the_program_with_its_real_path_and_hash_when_the_program_is_a_file() {
    let bin = TempDir::new().expect("bin dir is created");
    let program = write_program(bin.path(), "tool.sh");

    let (project, id) = run_real_program_check(&program);

    let data = attestation_data_of(&project, &id);
    assert_eq!(
        data["program"],
        json!({
            "invoked": program.display().to_string(),
            "resolved": fs::canonicalize(&program).expect("canonical path").display().to_string(),
            "sha256": sha256_hex(&program),
        })
    );
}

#[test]
fn it_should_record_the_link_name_as_invoked_and_the_target_as_resolved_when_the_program_is_a_link()
{
    let bin = TempDir::new().expect("bin dir is created");
    let target = write_program(bin.path(), "real-tool.sh");
    let link = bin.path().join("tool-link");
    symlink(&target, &link).expect("link is created");

    let (project, id) = run_real_program_check(&link);

    let data = attestation_data_of(&project, &id);
    assert_eq!(
        data["program"]["invoked"],
        json!(link.display().to_string())
    );
    assert_eq!(
        data["program"]["resolved"],
        json!(
            fs::canonicalize(&target)
                .expect("canonical path")
                .display()
                .to_string()
        )
    );
    assert_eq!(data["program"]["sha256"], json!(sha256_hex(&target)));
}

#[test]
fn it_should_keep_the_command_program_as_found_without_following_the_link() {
    let bin = TempDir::new().expect("bin dir is created");
    let target = write_program(bin.path(), "real-tool.sh");
    let link = bin.path().join("tool-link");
    symlink(&target, &link).expect("link is created");

    let (project, id) = run_real_program_check(&link);

    let data = attestation_data_of(&project, &id);
    assert_eq!(data["command"], json!([link.display().to_string()]));
}

#[test]
fn it_should_record_only_invoked_and_keep_the_outcome_when_the_runner_gives_no_program_facts() {
    let raw = RawHarness::new();
    let root = TempDir::new().expect("root is created");
    git_ok(root.path(), &["init", "-q"]);
    let mut check = check_data("before-push", "run lint", true);
    check["run"] = json!(["cargo", "clippy"]);
    seed_lint_check(&raw, root.path(), check);
    let (runner, _specs) = FakeRunner::new(vec![(
        vec!["cargo".to_owned(), "clippy".to_owned()],
        Ok(ok_run_report(Some(0))),
    )]);
    let probe = FakeProbe::clean(snap('a')).with_head_facts(wi_head_facts());

    let report = run_before_push(&raw, root.path(), &probe, &runner).expect("check run succeeds");

    assert_eq!(report["results"][0]["outcome"], json!("passed"));
    let id = attestation_id_for(&snap('a'), "checks.lint", WORK_ITEM);
    let data = stored_attestation_data(&raw, &probe, root.path(), &id);
    assert_eq!(data["outcome"], json!("passed"));
    assert_eq!(data["program"], json!({ "invoked": "cargo" }));
    assert!(
        report
            .get("warnings")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty),
        "no program facts adds no warning: {report}"
    );
}

/// Lê os dados de um node pelo `get` do app, com o mesmo banco do `run_before_push`.
fn stored_attestation_data(
    raw: &RawHarness,
    probe: &dyn SnapshotProbe,
    root: &Path,
    id: &str,
) -> Value {
    let deps = OmhlDeps {
        clock: &raw.clock,
        ids: &raw.ids,
        probe,
        session: &support::NO_SESSION,
    };
    let mut app = App::open(&raw.db_path(), &acme(), deps, &RetryPolicy::default())
        .expect("app opens")
        .with_project_root(root);

    app.dispatch(&Caller::cli(), &Action::Get { id: id.to_owned() })
        .expect("get succeeds")["node"]["data"]
        .clone()
}

#[test]
fn it_should_show_the_program_in_the_default_text_output_of_get() {
    let bin = TempDir::new().expect("bin dir is created");
    let program = write_program(bin.path(), "tool.sh");
    let (project, id) = run_real_program_check(&program);

    let (code, stdout, stderr) = run_cli_at(project.dir(), project.xdg(), false, &["get", &id], "");

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert!(stdout.contains("program"), "{stdout}");
    assert!(
        stdout.contains(&format!("invoked: {}", program.display())),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "resolved: {}",
            fs::canonicalize(&program).expect("canonical").display()
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("sha256: {}", sha256_hex(&program))),
        "{stdout}"
    );
}

#[test]
fn it_should_show_the_program_in_the_json_output_of_get() {
    let bin = TempDir::new().expect("bin dir is created");
    let program = write_program(bin.path(), "tool.sh");
    let (project, id) = run_real_program_check(&program);

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", &id],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let node = json_line(&stdout);
    assert_eq!(
        node["node"]["data"]["program"]["invoked"],
        json!(program.display().to_string())
    );
    assert_eq!(
        node["node"]["data"]["program"]["sha256"],
        json!(sha256_hex(&program))
    );
    assert_eq!(
        node["node"]["data"]["program"]["resolved"],
        json!(
            fs::canonicalize(&program)
                .expect("canonical path")
                .display()
                .to_string()
        )
    );
}
