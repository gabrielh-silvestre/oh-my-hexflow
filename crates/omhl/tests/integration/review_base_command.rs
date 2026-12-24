use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::support;
use omhl::app::action::{Action, Caller};
use omhl::provider::Strategy;
use serde_json::{Value, json};
use support::gh_mock::GhMock;
use support::git::git_ok;
use support::merge::PROVIDER_ON;
use support::merge_app::{
    ORIGIN, W1, W1_BRANCH, chore_work_item_data, dispatch_with_git, project_with_origin,
};
use support::omhl::{attestation_data, attestation_id_for, node_item};
use support::project::Project;
use support::{agent_author, forge::forge, sid};
use tempfile::TempDir;

const WORKFLOW: &str = ".omhl/workflow.toml";
const REVIEW_CHECK: &str = "checks.config-loosening-review";
const REVIEW_DISABLED_WORKFLOW: &str = "version = 1\n\n[native]\nchecks = []\n";
const REVIEW_ENABLED_WORKFLOW: &str =
    "version = 1\n\n[native]\nchecks = [\"checks.config-loosening-review\"]\n";
const INTEGRATION_REVIEW_WORKFLOW: &str = "version = 1\n\n[native]\nchecks = [\"checks.config-loosening-review\"]\n\n[branch]\nintegration = \"develop\"\n";
const INTEGRATION_WORKFLOW: &str = "version = 1\n\n[branch]\nintegration = \"develop\"\n";

struct ReviewRepo {
    project: Project,
    work_dir: Option<PathBuf>,
    _wt: Option<TempDir>,
}

impl ReviewRepo {
    fn new(workflow: Option<&str>) -> ReviewRepo {
        let project = Project::with_workflow(workflow);
        forge(
            &project,
            agent_author(),
            vec![node_item(W1, "work-item", chore_work_item_data("Chore"))],
        );

        ReviewRepo {
            project,
            work_dir: None,
            _wt: None,
        }
    }

    fn cwd(&self) -> &Path {
        self.work_dir
            .as_deref()
            .unwrap_or_else(|| self.project.dir())
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.project.dir().join(rel);
        fs::create_dir_all(path.parent().expect("relative path has a parent"))
            .expect("parent dir is created");
        fs::write(path, text).expect("file is written");
    }

    fn commit(&self, rel: &str, text: &str, msg: &str) -> String {
        self.write(rel, text);
        git_ok(self.project.dir(), &["add", "-A"]);
        git_ok(self.project.dir(), &["commit", "-q", "-m", msg]);
        self.head()
    }

    fn head(&self) -> String {
        git_ok(self.cwd(), &["rev-parse", "HEAD"]).trim().to_owned()
    }

    fn gate(&self, base: Option<&str>) -> Result<Value, Value> {
        self.run(&Action::GateDelivery {
            work_item: W1.to_owned(),
            base: base.map(str::to_owned),
        })
    }

    fn close(&self, base: Option<&str>) -> Result<Value, Value> {
        self.run(&Action::Close {
            work_item: W1.to_owned(),
            note: None,
            base: base.map(str::to_owned),
        })
    }

    fn run(&self, action: &Action) -> Result<Value, Value> {
        dispatch_with_git(&self.project, self.cwd(), action, None)
    }

    fn attest_review(&self) {
        let head = self.head();
        let snapshot = omhl::git_snapshot::SnapshotKind::GitCommit
            .snapshot(&head)
            .expect("valid snapshot");
        let id = attestation_id_for(&snapshot, REVIEW_CHECK, W1);
        let dir = self.cwd();
        let native = omhl::ports::git::GitProbe::new(dir);
        let probe = omhl::ports::git::GitProbe::new(dir);
        let clock = support::FixedClock::at(support::DEFAULT_INSTANT);
        let ids = omhl::ports::ids::V7Ids;
        let deps = omhl::facade::OmhlDeps {
            clock: &clock,
            ids: &ids,
            probe: &probe,
            session: &crate::support::NO_SESSION,
        };
        let mut app = omhl::app::App::open(
            &self.project.db_path(),
            &support::omhl::acme(),
            deps,
            &omhl::app::retry::RetryPolicy::default(),
        )
        .expect("app opens")
        .with_native_resolver(&native)
        .with_project_root(dir.to_path_buf());
        app.dispatch(
            &Caller::executor(),
            &Action::Append {
                request: json!({
                    "items": [{
                        "body": {
                            "kind": "node",
                            "id": id,
                            "type": "attestation",
                            "data": attestation_data(REVIEW_CHECK, W1, "passed", true),
                        },
                        "snapshot": { "kind": "git-commit", "id": head },
                    }]
                }),
            },
        )
        .expect("review attestation is appended");
    }
}

fn base_questions() -> Vec<Value> {
    vec![
        json!({ "failing": [], "kind": "no-open-contradiction", "label": "no-open-contradiction", "matched": 0, "omitted": 0, "passed": true }),
        json!({ "failing": [], "kind": "anchored", "label": "decisions-anchored", "matched": 0, "omitted": 0, "passed": true }),
        json!({ "failing": [], "kind": "anchored", "label": "anchors-confirmed", "matched": 0, "omitted": 0, "passed": true }),
    ]
}

fn questions_with_review() -> Value {
    let mut questions = vec![json!({
        "class": "refuse",
        "failing": [],
        "kind": "occurred",
        "label": REVIEW_CHECK,
        "matched": 0,
        "omitted": 0,
        "next_step": "have oh-my-hexflow:code-reviewer (flow with roles) or oh-my-hexflow:verifier (self-contained flow) review every loosening of a check or gate configuration in .omhl/workflow.toml or .omhl/checks/ in the diff, fix the findings and let the human attest it before opening the PR",
        "passed": false,
    })];
    questions.extend(base_questions());
    Value::Array(questions)
}

fn review_base_refusal(cause: &str, next_step: &str) -> Value {
    json!({
        "error": {
            "code": "review-base-invalid",
            "message": cause,
            "details": [{
                "path": "/base",
                "code": "review-base-invalid",
                "message": cause,
                "next_step": next_step,
            }],
        }
    })
}

fn repair_fallback_refusal(repo: &ReviewRepo) -> Value {
    let full = format!(
        "{}: not a valid workflow file at line 1, column 12",
        repo.project.dir().join(WORKFLOW).display()
    );
    json!({
        "error": {
            "code": "invalid-workflow-config",
            "message": full,
            "details": [{
                "path": "/workflow",
                "code": "invalid-workflow-config",
                "message": full,
                "next_step": "fix the workflow file named in the message; `omhl load --dry-run` details the problem",
            }],
        }
    })
}

fn repair_repo_with(prepare_head: impl FnOnce(&Path)) -> ReviewRepo {
    let mut repo = ReviewRepo::new(None);
    let base = repo.head();
    git_ok(repo.project.dir(), &["branch", "base-good", &base]);
    let wt = TempDir::new().expect("temp dir");
    let linked = wt.path().join("linked");
    git_ok(
        repo.project.dir(),
        &[
            "worktree",
            "add",
            "-b",
            W1_BRANCH,
            linked.to_str().expect("utf-8 path"),
        ],
    );
    fs::create_dir_all(linked.join(".omhl")).expect(".omhl dir");
    prepare_head(&linked);
    git_ok(&linked, &["add", "-A"]);
    git_ok(&linked, &["commit", "-q", "-m", "head workflow"]);
    repo.write(WORKFLOW, "version = [\n");
    repo.work_dir = Some(linked);
    repo._wt = Some(wt);

    repo
}

#[test]
fn it_should_report_no_base_given_and_require_review_when_no_integration_and_no_base() {
    let repo = ReviewRepo::new(Some(REVIEW_ENABLED_WORKFLOW));

    let report = repo.gate(None).expect("gate evaluates");

    assert_eq!(
        report["review_base"],
        json!({ "base": null, "note": "no base was given" })
    );
    assert_eq!(report["questions"], questions_with_review());
}

#[test]
fn it_should_omit_review_base_when_review_check_is_disabled_and_no_base_is_given() {
    let repo = ReviewRepo::new(Some(REVIEW_DISABLED_WORKFLOW));

    let report = repo.gate(None).expect("gate evaluates");

    assert!(report.get("review_base").is_none(), "{report}");
}

#[test]
fn it_should_require_review_when_base_diff_touches_a_trigger_path_and_check_is_enabled() {
    let repo = ReviewRepo::new(Some(REVIEW_ENABLED_WORKFLOW));
    let base = repo.head();
    let merge_base = base.clone();
    repo.commit(".omhl/checks/x.toml", "a = 1\n", "add check");

    let report = repo.gate(Some(&base)).expect("gate evaluates");

    assert_eq!(
        report["review_base"],
        json!({
            "base": base,
            "merge_base": merge_base,
            "paths": [".omhl/checks/x.toml"],
            "origin": "caller --base",
        })
    );
    assert_eq!(report["questions"], questions_with_review());
}

#[test]
fn it_should_not_require_review_when_base_diff_has_no_trigger_paths() {
    let repo = ReviewRepo::new(Some(REVIEW_ENABLED_WORKFLOW));
    let base = repo.head();
    repo.commit("src/lib.rs", "pub fn f() {}\n", "code change");

    let report = repo.gate(Some(&base)).expect("gate evaluates");

    assert_eq!(
        report["review_base"],
        json!({
            "base": base,
            "merge_base": base,
            "paths": [],
            "origin": "caller --base",
        })
    );
    assert_eq!(report["questions"], Value::Array(base_questions()));
}

#[test]
fn it_should_not_require_review_when_base_diff_touches_a_trigger_path_and_check_is_disabled() {
    let repo = ReviewRepo::new(Some(REVIEW_DISABLED_WORKFLOW));
    let base = repo.head();
    repo.commit(".omhl/checks/x.toml", "a = 1\n", "add check");

    let report = repo.gate(Some(&base)).expect("gate evaluates");

    assert_eq!(
        report["review_base"],
        json!({
            "base": base,
            "merge_base": base,
            "paths": [".omhl/checks/x.toml"],
            "origin": "caller --base",
        })
    );
    assert_eq!(report["questions"], Value::Array(base_questions()));
}

#[test]
fn it_should_refuse_gate_delivery_with_review_base_invalid_when_base_does_not_resolve() {
    let repo = ReviewRepo::new(None);

    let error = repo
        .gate(Some("no-such-ref"))
        .expect_err("unresolved base is refused");

    assert_eq!(
        error,
        review_base_refusal(
            "--base does not name a commit, or it is the same commit as HEAD, so there is no range to review",
            "pass --base with the merge-base of the pull request with its integration branch",
        )
    );
}

#[test]
fn it_should_refuse_gate_delivery_with_review_base_invalid_when_base_does_not_resolve_and_review_is_off()
 {
    let repo = ReviewRepo::new(Some(REVIEW_DISABLED_WORKFLOW));

    let error = repo
        .gate(Some("no-such-ref"))
        .expect_err("unresolved base is refused even with review off");

    assert_eq!(
        error,
        review_base_refusal(
            "--base does not name a commit, or it is the same commit as HEAD, so there is no range to review",
            "pass --base with the merge-base of the pull request with its integration branch",
        )
    );
}

#[test]
fn it_should_refuse_gate_delivery_with_review_base_invalid_when_base_equals_head() {
    let repo = ReviewRepo::new(None);
    let head = repo.head();

    let error = repo
        .gate(Some(&head))
        .expect_err("empty range base==HEAD is refused");

    assert_eq!(
        error,
        review_base_refusal(
            "--base does not name a commit, or it is the same commit as HEAD, so there is no range to review",
            "pass --base with the merge-base of the pull request with its integration branch",
        )
    );
}

#[test]
fn it_should_refuse_gate_delivery_with_review_base_invalid_when_declared_integration_has_no_local_ref()
 {
    let repo = ReviewRepo::new(Some(INTEGRATION_WORKFLOW));

    let error = repo
        .gate(None)
        .expect_err("missing local integration ref is refused");

    assert_eq!(
        error,
        review_base_refusal(
            "the target branch develop has no local ref",
            "create or fetch the local branch develop, or fix branch.integration",
        )
    );
}

#[test]
fn it_should_report_integration_contains_head_note_when_no_base_is_given() {
    let repo = ReviewRepo::new(Some(INTEGRATION_REVIEW_WORKFLOW));
    git_ok(repo.project.dir(), &["branch", "develop"]);

    let report = repo.gate(None).expect("gate evaluates");

    assert_eq!(
        report["review_base"],
        json!({
            "base": null,
            "note": "integration branch develop contains HEAD and no base was given",
        })
    );
}

#[test]
fn it_should_use_caller_base_when_integration_contains_head_and_base_is_its_ancestor() {
    let repo = ReviewRepo::new(Some(INTEGRATION_WORKFLOW));
    let base = repo.head();
    repo.commit("src/a.rs", "pub fn a() {}\n", "second commit");
    git_ok(repo.project.dir(), &["branch", "develop"]);

    let report = repo.gate(Some(&base)).expect("gate evaluates");

    assert_eq!(
        report["review_base"],
        json!({
            "base": base,
            "merge_base": base,
            "paths": [],
            "origin": "caller --base; integration branch develop contains HEAD",
        })
    );
}

#[test]
fn it_should_refuse_gate_delivery_with_review_base_invalid_when_base_is_not_an_ancestor_of_integration()
 {
    let repo = ReviewRepo::new(Some(INTEGRATION_WORKFLOW));
    git_ok(repo.project.dir(), &["branch", "develop"]);
    git_ok(repo.project.dir(), &["checkout", "-q", "-b", "other"]);
    let other_commit = repo.commit("src/other.rs", "x\n", "other branch");
    git_ok(repo.project.dir(), &["checkout", "-q", "main"]);

    let error = repo
        .gate(Some(&other_commit))
        .expect_err("non-ancestor base is refused");

    assert_eq!(
        error,
        review_base_refusal(
            "--base is not an ancestor of the declared integration branch",
            "pass --base with the merge-base that gate-delivery printed before the merge",
        )
    );
}

#[test]
fn it_should_refuse_gate_delivery_with_review_base_invalid_when_base_gives_another_merge_base() {
    let repo = ReviewRepo::new(Some(INTEGRATION_WORKFLOW));
    let old_base = repo.head();
    repo.commit("src/on_main.rs", "m\n", "advance main");
    git_ok(repo.project.dir(), &["branch", "develop"]);
    repo.commit("src/on_topic.rs", "t\n", "advance topic");

    let error = repo
        .gate(Some(&old_base))
        .expect_err("different merge-base is refused");

    assert_eq!(
        error,
        review_base_refusal(
            "--base gives another merge-base with HEAD than the declared integration branch",
            "drop --base, or pass a --base whose merge-base with HEAD is the one of the integration branch",
        )
    );
}

#[test]
fn it_should_use_declared_integration_as_base_when_it_does_not_contain_head() {
    let repo = ReviewRepo::new(Some(INTEGRATION_WORKFLOW));
    let merge_base = repo.head();
    git_ok(repo.project.dir(), &["branch", "develop"]);
    repo.commit("src/topic.rs", "t\n", "topic commit");

    let report = repo.gate(None).expect("gate evaluates");

    assert_eq!(
        report["review_base"],
        json!({
            "base": "develop",
            "merge_base": merge_base,
            "paths": [],
            "origin": "integration branch develop",
        })
    );
}

#[test]
fn it_should_evaluate_a_repair_pr_with_head_workflow_and_warning() {
    let repo = repair_repo_with(|root| {
        fs::write(root.join(WORKFLOW), "version = 1\n").expect("valid head workflow");
    });

    let gate = repo
        .gate(Some("base-good"))
        .expect("repair PR gate evaluates");

    assert_eq!(
        gate["review_base"]["warning"],
        json!(
            "the main workflow file is not accepted; this pull request repairs it, so its HEAD version was used and the review is required"
        )
    );
    assert_eq!(gate["questions"], questions_with_review());
}

#[test]
fn it_should_close_a_repair_pr_once_review_is_attested() {
    let repo = repair_repo_with(|root| {
        fs::write(root.join(WORKFLOW), "version = 1\n").expect("valid head workflow");
    });
    repo.attest_review();

    let closed = repo
        .close(Some("base-good"))
        .expect("repair PR closes after review");

    assert_eq!(closed["report"]["passed"], json!(true));
    assert_eq!(
        closed["review_base"]["warning"],
        json!(
            "the main workflow file is not accepted; this pull request repairs it, so its HEAD version was used and the review is required"
        )
    );
}

#[test]
fn it_should_refuse_repair_pr_when_head_workflow_is_a_symlink() {
    let repo = repair_repo_with(|root| {
        symlink("/etc/passwd", root.join(WORKFLOW)).expect("symlink workflow");
    });

    let error = repo
        .gate(Some("base-good"))
        .expect_err("symlink head workflow is refused");

    assert_eq!(error, repair_fallback_refusal(&repo));
}

#[test]
fn it_should_refuse_repair_pr_when_head_workflow_is_too_large() {
    let repo = repair_repo_with(|root| {
        let huge = format!("version = 1\n# {}\n", "a".repeat(70_000));
        fs::write(root.join(WORKFLOW), huge).expect("oversized workflow");
    });

    let error = repo
        .gate(Some("base-good"))
        .expect_err("too large head workflow is refused");

    assert_eq!(error, repair_fallback_refusal(&repo));
}

#[test]
fn it_should_refuse_repair_pr_when_head_workflow_is_not_utf8() {
    let repo = repair_repo_with(|root| {
        fs::write(root.join(WORKFLOW), [0xff, 0xfe, 0xfd]).expect("non-utf8 workflow");
    });

    let error = repo
        .gate(Some("base-good"))
        .expect_err("non-utf8 head workflow is refused");

    assert_eq!(error, repair_fallback_refusal(&repo));
}

#[test]
fn it_should_refuse_repair_pr_when_head_workflow_is_unparsable() {
    let repo = repair_repo_with(|root| {
        fs::write(root.join(WORKFLOW), "version = [\n").expect("unparsable workflow");
    });

    let error = repo
        .gate(Some("base-good"))
        .expect_err("unparsable head workflow is refused");

    assert_eq!(error, repair_fallback_refusal(&repo));
}

#[test]
fn it_should_refuse_repair_pr_when_head_workflow_names_a_missing_test_rule_file() {
    let repo = repair_repo_with(|root| {
        fs::write(
            root.join(WORKFLOW),
            "version = 1\n\n[tests]\nunit = \".omhl/missing-rules.md\"\n",
        )
        .expect("workflow with missing test rule");
    });

    let error = repo
        .gate(Some("base-good"))
        .expect_err("missing test rule file is refused");

    assert_eq!(error, repair_fallback_refusal(&repo));
}

#[test]
fn it_should_use_base_in_the_merge_gate_step_and_refuse_with_review_base_invalid() {
    let project = project_with_origin(Some(PROVIDER_ON), ORIGIN);
    git_ok(project.dir(), &["switch", "-q", "-c", W1_BRANCH]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "work"],
    );
    let head = git_ok(project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    forge(
        &project,
        agent_author(),
        vec![node_item(W1, "work-item", chore_work_item_data("Chore"))],
    );
    let (runner, _rx) = GhMock::new(&head);

    let error = dispatch_with_git(
        &project,
        project.dir(),
        &Action::Merge {
            work_item: sid(W1),
            strategy: Strategy::Merge,
            force_note: None,
            base: Some("no-such-ref".to_owned()),
        },
        Some((&runner, Duration::from_secs(5))),
    )
    .expect_err("merge with unresolved base is refused");

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "review-base-invalid",
                "message": "--base does not name a commit, or it is the same commit as HEAD, so there is no range to review",
                "details": [{
                    "path": "/base",
                    "code": "review-base-invalid",
                    "message": "--base does not name a commit, or it is the same commit as HEAD, so there is no range to review",
                    "next_step": "pass --base with the merge-base of the pull request with its integration branch",
                }],
                "context": {
                    "next": "pass --base with the merge-base of the pull request with its integration branch",
                    "steps": [
                        { "step": "lookup", "result": "done" },
                        { "step": "head", "result": "done" },
                        { "step": "base", "result": "done", "expected": "main", "actual": "main" },
                        { "step": "checks", "result": "done" },
                        { "step": "ci", "result": "passed_with_warning", "forced": [] },
                        { "step": "gate" },
                    ],
                },
            }
        })
    );
}
