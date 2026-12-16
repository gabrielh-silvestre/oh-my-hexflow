use crate::support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output as GitOutput;

use serde_json::{Value, json};
use support::child::{Output, omhl, omhl_json};
use support::ext::ExtTree;
use support::git::{git_ok, git_with_env, write_executable};
use support::omhl::work_item_data;
use support::project::Project;
use tempfile::TempDir;

const W1: &str = "feat/wi-w1__x";
const WI_W1: &str = "work-items.w1";
const MERGE_HINT: &str =
    "omhl: pre-merge-commit does not auto-fix; conclude the merge with an ordinary commit";

struct FixRepo {
    project: Project,
    home: TempDir,
    scratch: TempDir,
}

impl FixRepo {
    fn new() -> FixRepo {
        let repo = FixRepo {
            project: Project::new("acme"),
            home: TempDir::new().expect("home directory is created"),
            scratch: TempDir::new().expect("scratch directory is created"),
        };
        repo.git(&["init", "-b", "main"]);
        repo.git(&["config", "user.name", "Test Author"]);
        repo.git(&["config", "user.email", "author@example.com"]);
        repo
    }

    fn dir(&self) -> &Path {
        self.project.dir()
    }

    fn xdg(&self) -> &Path {
        self.project.xdg()
    }

    fn scratch(&self) -> &Path {
        self.scratch.path()
    }

    fn git(&self, args: &[&str]) -> String {
        git_ok(self.dir(), args)
    }

    fn git_hooked_at(&self, dir: &Path, args: &[&str]) -> GitOutput {
        git_with_env(dir, self.xdg(), self.home.path(), args)
    }

    fn omhl(&self, args: &[&str]) -> Output {
        let output = omhl_json(args)
            .cwd(self.dir())
            .xdg(self.xdg())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .run();
        assert_eq!(
            output.code,
            Some(0),
            "omhl {args:?} stderr: {}",
            output.stderr
        );
        output
    }

    fn seed_work_item(&self) {
        let item = json!({
            "body": { "kind": "node", "id": WI_W1, "type": "work-item", "data": work_item_data("t") }
        });
        let appended = omhl_json(&["append"])
            .cwd(self.dir())
            .xdg(self.xdg())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(json!({ "items": [item] }).to_string())
            .run();
        assert_eq!(appended.code, Some(0), "append stderr: {}", appended.stderr);
    }

    fn write_fmt_check(&self, slug: &str, run_script: &Path, fix_script: &Path) {
        let toml = format!(
            "blocking = true\nhow = \"Format\"\nrun = [\"{}\"]\nfix = [\"{}\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
            run_script.display(),
            fix_script.display()
        );
        ExtTree::at(self.dir()).check(slug, &toml);
    }

    fn write_fail_check(&self, slug: &str) {
        let toml = "blocking = true\nhow = \"Lint\"\nrun = [\"false\"]\ntimeout_secs = 10\nexpect = [{ exit = 0, outcome = \"passed\" }]\n\n[when]\nevent = \"before-commit\"\n";
        ExtTree::at(self.dir()).check(slug, toml);
    }

    fn attestations(&self) -> Vec<Value> {
        let out = self.omhl(&["list", "--type", "attestation"]);
        let parsed: Value = serde_json::from_str(out.stdout.trim_end()).expect("valid json");
        parsed["items"].as_array().expect("items array").clone()
    }
}

fn write_bad_word_scripts(dir: &Path, marker: Option<&Path>) -> (PathBuf, PathBuf) {
    let check_sh = dir.join("check-fmt.sh");
    write_executable(
        &check_sh,
        "#!/bin/sh\nif grep -q BAD a.txt; then exit 1; fi\nexit 0\n",
    );
    let fix_sh = dir.join("fix-fmt.sh");
    let mark_line = match marker {
        Some(path) => format!("touch \"{}\"\n", path.display()),
        None => String::new(),
    };
    write_executable(
        &fix_sh,
        &format!(
            "#!/bin/sh\n{mark_line}printf 'GOOD\\n' > a.txt\nif [ -f b.txt ]; then printf 'fixed-b\\n' > b.txt; fi\n"
        ),
    );
    (check_sh, fix_sh)
}

#[derive(Clone, Copy)]
enum CommitMode {
    Normal,
    AllFlag,
    LinkedWorktree,
}

#[test]
fn it_should_auto_fix_stage_tracked_changes_and_commit_on_a_work_item_branch() {
    for mode in [
        CommitMode::Normal,
        CommitMode::AllFlag,
        CommitMode::LinkedWorktree,
    ] {
        let repo = FixRepo::new();
        repo.seed_work_item();
        let (check_sh, fix_sh) = write_bad_word_scripts(repo.scratch(), None);
        repo.write_fmt_check("fmt", &check_sh, &fix_sh);
        fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
        fs::write(repo.dir().join("b.txt"), "clean\n").expect("b.txt written");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-m", "init"]);
        repo.omhl(&["load"]);
        repo.omhl(&["hooks", "install"]);

        let work_dir = match mode {
            CommitMode::Normal | CommitMode::AllFlag => {
                repo.git(&["switch", "-c", W1]);
                repo.dir().to_path_buf()
            }
            CommitMode::LinkedWorktree => {
                let wt = repo.scratch().join("wt");
                repo.git(&["worktree", "add", "-b", W1, wt.to_str().expect("utf-8")]);
                wt
            }
        };
        fs::write(work_dir.join("a.txt"), "BAD\n").expect("a.txt dirty");
        if !matches!(mode, CommitMode::AllFlag) {
            git_ok(&work_dir, &["add", "a.txt"]);
        }
        assert_eq!(
            fs::read_to_string(work_dir.join("b.txt")).expect("b.txt read"),
            "clean\n"
        );
        let commit_args: &[&str] = match mode {
            CommitMode::AllFlag => &["commit", "-a", "-m", "auto-fixed"],
            CommitMode::Normal | CommitMode::LinkedWorktree => &["commit", "-m", "auto-fixed"],
        };

        let commit = repo.git_hooked_at(&work_dir, commit_args);

        assert_eq!(
            commit.status.code(),
            Some(0),
            "stderr: {}",
            String::from_utf8_lossy(&commit.stderr)
        );
        assert_eq!(git_ok(&work_dir, &["show", "HEAD:a.txt"]), "GOOD\n");
        assert_eq!(git_ok(&work_dir, &["show", "HEAD:b.txt"]), "fixed-b\n");
        assert_eq!(git_ok(&work_dir, &["status", "--porcelain"]), "");
        let head_tree = git_ok(&work_dir, &["rev-parse", "HEAD^{tree}"])
            .trim()
            .to_owned();
        assert!(repo.attestations().iter().any(|att| {
            att["data"]["check"] == json!("checks.fmt")
                && att["data"]["outcome"] == json!("passed")
                && att["snapshot"]["id"] == json!(head_tree)
        }));
    }
}

#[test]
fn it_should_auto_fix_on_an_exception_branch_and_record_no_attestations() {
    #[derive(Clone, Copy)]
    enum ExceptionKind {
        DryRun,
        DryRunWithMark,
    }

    for kind in [ExceptionKind::DryRun, ExceptionKind::DryRunWithMark] {
        let repo = FixRepo::new();
        let (check_sh, fix_sh) = write_bad_word_scripts(repo.scratch(), None);
        repo.write_fmt_check("fmt", &check_sh, &fix_sh);
        let workflow = match kind {
            ExceptionKind::DryRun => {
                "version = 1\n\n[[branch.exception]]\npattern = \"chore/*\"\nmode = \"dry-run\"\n"
            }
            ExceptionKind::DryRunWithMark => {
                "version = 1\n\n[[branch.exception]]\npattern = \"develop\"\nmode = \"dry-run-with-mark\"\n"
            }
        };
        ExtTree::at(repo.dir()).file(".omhl/workflow.toml", workflow);
        fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-m", "init"]);
        repo.omhl(&["load"]);
        repo.omhl(&["hooks", "install"]);
        let branch = match kind {
            ExceptionKind::DryRun => "chore/cleanup",
            ExceptionKind::DryRunWithMark => "develop",
        };
        repo.git(&["switch", "-c", branch]);
        if matches!(kind, ExceptionKind::DryRunWithMark) {
            fs::write(
                repo.dir().join(".git/omhl-commit-mark"),
                "omhl-commit-mark v1\n",
            )
            .expect("commit mark written");
        }
        fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
        repo.git(&["add", "a.txt"]);

        let commit = repo.git_hooked_at(repo.dir(), &["commit", "-m", "exception"]);

        assert_eq!(
            commit.status.code(),
            Some(0),
            "stderr: {}",
            String::from_utf8_lossy(&commit.stderr)
        );
        assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "GOOD\n");
        assert!(repo.attestations().is_empty());
    }
}

#[test]
fn it_should_not_auto_fix_and_refuse_a_partial_commit_by_path() {
    let repo = FixRepo::new();
    repo.seed_work_item();
    let marker = repo.scratch().join("fix-ran");
    let (check_sh, fix_sh) = write_bad_word_scripts(repo.scratch(), Some(&marker));
    repo.write_fmt_check("fmt", &check_sh, &fix_sh);
    fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
    fs::write(repo.dir().join("b.txt"), "clean\n").expect("b.txt written");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "init"]);
    repo.omhl(&["load"]);
    repo.omhl(&["hooks", "install"]);
    repo.git(&["switch", "-c", W1]);
    fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
    let count_before = repo.git(&["rev-list", "--count", "HEAD"]);

    let commit = repo.git_hooked_at(repo.dir(), &["commit", "-m", "partial", "--", "a.txt"]);

    assert_ne!(commit.status.code(), Some(0));
    assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), count_before);
    assert!(!marker.exists(), "fix must not run on partial commit");
    let stderr = String::from_utf8_lossy(&commit.stderr);
    assert!(stderr.contains("checks.fmt"), "stderr: {stderr}");
    assert!(stderr.contains("exit 1"), "stderr: {stderr}");
    assert_eq!(
        fs::read_to_string(repo.dir().join("a.txt")).expect("a.txt read"),
        "BAD\n"
    );
    assert_eq!(
        fs::read_to_string(repo.dir().join("b.txt")).expect("b.txt read"),
        "clean\n"
    );
}

#[test]
fn it_should_not_auto_fix_and_stop_an_automatic_merge() {
    let repo = FixRepo::new();
    repo.seed_work_item();
    let marker = repo.scratch().join("fix-ran");
    let (check_sh, fix_sh) = write_bad_word_scripts(repo.scratch(), Some(&marker));
    repo.write_fmt_check("fmt", &check_sh, &fix_sh);
    fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "init"]);
    repo.omhl(&["load"]);
    repo.git(&["switch", "-q", "-c", "topic"]);
    fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty on topic");
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-m", "topic"]);
    repo.git(&["switch", "-q", "-c", W1, "main"]);
    fs::write(repo.dir().join("w.txt"), "w\n").expect("w.txt written");
    repo.git(&["add", "w.txt"]);
    repo.git(&["commit", "-m", "w1"]);
    repo.omhl(&["hooks", "install"]);
    let head_before = repo.git(&["rev-parse", "HEAD"]);

    let merge = repo.git_hooked_at(repo.dir(), &["merge", "--no-ff", "topic"]);

    assert_ne!(merge.status.code(), Some(0));
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), head_before);
    assert!(repo.dir().join(".git/MERGE_HEAD").is_file());
    assert!(!marker.exists(), "fix must not run on pre-merge-commit");
    let stderr = String::from_utf8_lossy(&merge.stderr);
    assert!(stderr.contains(MERGE_HINT), "stderr: {stderr}");
}

#[test]
fn it_should_preserve_corrections_on_disk_when_a_subsequent_check_refuses_the_commit() {
    let repo = FixRepo::new();
    repo.seed_work_item();
    let (check_sh, fix_sh) = write_bad_word_scripts(repo.scratch(), None);
    repo.write_fmt_check("01-fmt", &check_sh, &fix_sh);
    repo.write_fail_check("02-lint");
    fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "init"]);
    repo.omhl(&["load"]);
    repo.omhl(&["hooks", "install"]);
    repo.git(&["switch", "-c", W1]);
    fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
    repo.git(&["add", "a.txt"]);
    let count_before = repo.git(&["rev-list", "--count", "HEAD"]);

    let commit = repo.git_hooked_at(repo.dir(), &["commit", "-m", "refused"]);

    assert_ne!(commit.status.code(), Some(0));
    assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), count_before);
    assert_eq!(
        fs::read_to_string(repo.dir().join("a.txt")).expect("a.txt read"),
        "GOOD\n"
    );
    let stderr = String::from_utf8_lossy(&commit.stderr);
    assert!(stderr.contains("checks.01-fmt"), "stderr: {stderr}");
    assert!(stderr.contains("a.txt"), "stderr: {stderr}");
    assert!(stderr.contains("checks.02-lint"), "stderr: {stderr}");
}

#[test]
fn it_should_restart_and_commit_when_fixer_stages_its_own_edits_including_from_non_blocking_last_check()
 {
    #[derive(Clone, Copy)]
    enum SelfStageCase {
        BlockingSelfStager,
        NonBlockingLastSelfStager,
    }

    for case in [
        SelfStageCase::BlockingSelfStager,
        SelfStageCase::NonBlockingLastSelfStager,
    ] {
        let repo = FixRepo::new();
        repo.seed_work_item();
        let first_log = repo.scratch().join("first-runs.log");
        let check_sh = repo.scratch().join("check.sh");
        write_executable(
            &check_sh,
            "#!/bin/sh\nif grep -q BAD a.txt; then exit 1; fi\nexit 0\n",
        );
        let self_stage_fix = repo.scratch().join("self-stage-fix.sh");
        write_executable(
            &self_stage_fix,
            "#!/bin/sh\nprintf 'GOOD\\n' > a.txt\ngit add a.txt\n",
        );
        match case {
            SelfStageCase::BlockingSelfStager => {
                repo.write_fmt_check("01-fmt", &check_sh, &self_stage_fix);
            }
            SelfStageCase::NonBlockingLastSelfStager => {
                let first_sh = repo.scratch().join("first.sh");
                write_executable(
                    &first_sh,
                    &format!("#!/bin/sh\necho run >> \"{}\"\n", first_log.display()),
                );
                let first_toml = format!(
                    "blocking = true\nhow = \"First\"\nrun = [\"{}\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
                    first_sh.display()
                );
                ExtTree::at(repo.dir()).check("01-first", &first_toml);
                let last_toml = format!(
                    "blocking = false\nhow = \"Last\"\nrun = [\"{}\"]\nfix = [\"{}\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
                    check_sh.display(),
                    self_stage_fix.display()
                );
                ExtTree::at(repo.dir()).check("02-last", &last_toml);
            }
        }
        fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-m", "init"]);
        repo.omhl(&["load"]);
        repo.omhl(&["hooks", "install"]);
        repo.git(&["switch", "-c", W1]);
        fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
        repo.git(&["add", "a.txt"]);

        let commit = repo.git_hooked_at(repo.dir(), &["commit", "-m", "self-staged"]);

        assert_eq!(
            commit.status.code(),
            Some(0),
            "stderr: {}",
            String::from_utf8_lossy(&commit.stderr)
        );
        assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "GOOD\n");
        if matches!(case, SelfStageCase::NonBlockingLastSelfStager) {
            let runs = fs::read_to_string(&first_log).expect("first-runs.log exists");
            assert_eq!(runs.lines().count(), 2, "runs: {runs}");
        }
    }
}

#[test]
fn it_should_restore_index_tree_when_self_staging_fixer_is_interrupted() {
    #[derive(Clone, Copy)]
    enum IndexMutationCase {
        SelfStageInterrupted,
        ConflictEndsNormally,
        ConflictInterrupted,
    }

    for case in [
        IndexMutationCase::SelfStageInterrupted,
        IndexMutationCase::ConflictEndsNormally,
        IndexMutationCase::ConflictInterrupted,
    ] {
        let repo = FixRepo::new();
        repo.seed_work_item();
        let check_sh = repo.scratch().join("check.sh");
        write_executable(
            &check_sh,
            "#!/bin/sh\nif grep -q BAD a.txt; then exit 1; fi\nexit 0\n",
        );
        let conflicts_seen = repo.scratch().join("conflicts-seen.txt");
        let fix_sh = repo.scratch().join("index-mutating-fix.sh");
        let fix_body = match case {
            IndexMutationCase::SelfStageInterrupted => {
                "#!/bin/sh\nprintf 'TIMED_OUT\\n' > a.txt\ngit add a.txt\nsleep 30\n".to_owned()
            }
            IndexMutationCase::ConflictEndsNormally => format!(
                "#!/bin/sh\noid=$(git rev-parse :a.txt)\nprintf '100644 %s 1\\ta.txt\\n100644 %s 2\\ta.txt\\n100644 %s 3\\ta.txt\\n' \"$oid\" \"$oid\" \"$oid\" | git update-index --index-info\ngit ls-files -u > \"{}\"\nprintf 'GOOD\\n' > a.txt\n",
                conflicts_seen.display()
            ),
            IndexMutationCase::ConflictInterrupted => format!(
                "#!/bin/sh\noid=$(git rev-parse :a.txt)\nprintf '100644 %s 1\\ta.txt\\n100644 %s 2\\ta.txt\\n100644 %s 3\\ta.txt\\n' \"$oid\" \"$oid\" \"$oid\" | git update-index --index-info\ngit ls-files -u > \"{}\"\nprintf 'TIMED_OUT\\n' > a.txt\nsleep 30\n",
                conflicts_seen.display()
            ),
        };
        write_executable(&fix_sh, &fix_body);
        let toml = format!(
            "blocking = true\nhow = \"Slow\"\nrun = [\"{}\"]\nfix = [\"{}\"]\ntimeout_secs = 1\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
            check_sh.display(),
            fix_sh.display()
        );
        ExtTree::at(repo.dir()).check("fmt", &toml);
        fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-m", "init"]);
        repo.omhl(&["load"]);
        repo.omhl(&["hooks", "install"]);
        repo.git(&["switch", "-c", W1]);
        fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
        repo.git(&["add", "a.txt"]);
        let tree_before = repo.git(&["write-tree"]);

        let commit = repo.git_hooked_at(repo.dir(), &["commit", "-m", "aborted"]);

        match case {
            IndexMutationCase::SelfStageInterrupted => {
                assert_ne!(commit.status.code(), Some(0));
                assert_eq!(repo.git(&["write-tree"]), tree_before);
                assert_eq!(
                    fs::read_to_string(repo.dir().join("a.txt")).expect("a.txt read"),
                    "TIMED_OUT\n"
                );
            }
            IndexMutationCase::ConflictEndsNormally => {
                assert_eq!(
                    commit.status.code(),
                    Some(0),
                    "stderr: {}",
                    String::from_utf8_lossy(&commit.stderr)
                );
                let seen = fs::read_to_string(&conflicts_seen).expect("conflicts-seen.txt");
                assert!(!seen.trim().is_empty(), "expected unmerged entries");
                assert_eq!(repo.git(&["ls-files", "-u"]), "");
                assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "GOOD\n");
            }
            IndexMutationCase::ConflictInterrupted => {
                assert_ne!(commit.status.code(), Some(0));
                let seen = fs::read_to_string(&conflicts_seen).expect("conflicts-seen.txt");
                assert!(!seen.trim().is_empty(), "expected unmerged entries");
                assert_eq!(repo.git(&["ls-files", "-u"]), "");
                assert_eq!(repo.git(&["write-tree"]), tree_before);
                assert_eq!(
                    fs::read_to_string(repo.dir().join("a.txt")).expect("a.txt read"),
                    "TIMED_OUT\n"
                );
            }
        }
    }
}

#[test]
fn it_should_keep_index_tree_unchanged_when_staging_fails_with_add_ignore_errors_enabled() {
    let repo = FixRepo::new();
    repo.seed_work_item();
    let check_sh = repo.scratch().join("check.sh");
    write_executable(
        &check_sh,
        "#!/bin/sh\nif grep -q BAD a.txt; then exit 1; fi\nexit 0\n",
    );
    let fix_sh = repo.scratch().join("fix-chmod.sh");
    write_executable(
        &fix_sh,
        "#!/bin/sh\nprintf 'GOOD\\n' > a.txt\nprintf 'GOOD\\n' > b.txt\nchmod 000 b.txt\n",
    );
    repo.write_fmt_check("fmt", &check_sh, &fix_sh);
    fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
    fs::write(repo.dir().join("b.txt"), "clean\n").expect("b.txt written");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "init"]);
    repo.git(&["config", "add.ignoreErrors", "true"]);
    repo.omhl(&["load"]);
    repo.git(&["switch", "-c", W1]);
    fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
    repo.git(&["add", "a.txt"]);
    let tree_before = repo.git(&["write-tree"]);

    let output = omhl_json(&["check", "run", "--event", "before-commit", "--pre-commit"])
        .cwd(repo.dir())
        .xdg(repo.xdg())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .run();
    let _ = fs::set_permissions(repo.dir().join("b.txt"), fs::Permissions::from_mode(0o644));

    assert_eq!(output.code, Some(1));
    assert_eq!(repo.git(&["write-tree"]), tree_before);
    let err: Value = serde_json::from_str(output.stderr.trim_end()).expect("json error");
    assert_eq!(
        err["error"]["details"][0]["context"]["kind"],
        json!("stage-failed")
    );
}

#[test]
fn it_should_stage_and_recheck_in_real_commit_when_fixer_exits_nonzero() {
    for final_passes in [true, false] {
        let repo = FixRepo::new();
        repo.seed_work_item();
        let check_sh = repo.scratch().join("check.sh");
        write_executable(
            &check_sh,
            "#!/bin/sh\nif grep -q BAD a.txt; then exit 1; fi\nexit 0\n",
        );
        let nonzero_fix = repo.scratch().join("nonzero-fix.sh");
        write_executable(
            &nonzero_fix,
            "#!/bin/sh\nprintf 'GOOD\\n' > a.txt\nexit 2\n",
        );
        repo.write_fmt_check("01-fmt", &check_sh, &nonzero_fix);
        if !final_passes {
            repo.write_fail_check("02-lint");
        }
        fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-m", "init"]);
        repo.omhl(&["load"]);
        repo.omhl(&["hooks", "install"]);
        repo.git(&["switch", "-c", W1]);
        fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
        repo.git(&["add", "a.txt"]);
        let count_before = repo.git(&["rev-list", "--count", "HEAD"]);

        let commit = repo.git_hooked_at(repo.dir(), &["commit", "-m", "nonzero-fix"]);

        if final_passes {
            assert_eq!(
                commit.status.code(),
                Some(0),
                "stderr: {}",
                String::from_utf8_lossy(&commit.stderr)
            );
            assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "GOOD\n");
        } else {
            assert_ne!(commit.status.code(), Some(0));
            assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), count_before);
            assert_eq!(
                fs::read_to_string(repo.dir().join("a.txt")).expect("a.txt read"),
                "GOOD\n"
            );
            assert_eq!(repo.git(&["show", ":a.txt"]), "GOOD\n");
        }
    }
}

#[test]
fn it_should_refuse_in_real_process_on_missing_timeout_signal_and_hide_git_index_file() {
    #[derive(Clone, Copy)]
    enum ProcessCase {
        MissingFixBinary,
        FixTimedOutAndNoGitIndexFile,
        FixSignaled,
        RunTimedOutExitsZeroOnTermGetsNoFix,
    }

    for case in [
        ProcessCase::MissingFixBinary,
        ProcessCase::FixTimedOutAndNoGitIndexFile,
        ProcessCase::FixSignaled,
        ProcessCase::RunTimedOutExitsZeroOnTermGetsNoFix,
    ] {
        let repo = FixRepo::new();
        repo.seed_work_item();
        let env_dump = repo.scratch().join("fix.env");
        let fix_marker = repo.scratch().join("fix-ran");
        let check_sh = repo.scratch().join("check.sh");
        write_executable(&check_sh, "#!/bin/sh\nexit 1\n");
        let toml = match case {
            ProcessCase::MissingFixBinary => {
                format!(
                    "blocking = true\nhow = \"Missing\"\nrun = [\"{}\"]\nfix = [\"/nonexistent/omhl-missing-fix\"]\ntimeout_secs = 1\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
                    check_sh.display()
                )
            }
            ProcessCase::FixTimedOutAndNoGitIndexFile => {
                let fix_sh = repo.scratch().join("fix-timeout.sh");
                write_executable(
                    &fix_sh,
                    &format!(
                        "#!/bin/sh\nenv > \"{}\"\nprintf 'TIMED_OUT\\n' > a.txt\nsleep 30\n",
                        env_dump.display()
                    ),
                );
                format!(
                    "blocking = true\nhow = \"Timeout\"\nrun = [\"{}\"]\nfix = [\"{}\"]\ntimeout_secs = 1\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
                    check_sh.display(),
                    fix_sh.display()
                )
            }
            ProcessCase::FixSignaled => {
                let fix_sh = repo.scratch().join("fix-signal.sh");
                write_executable(
                    &fix_sh,
                    "#!/bin/sh\nprintf 'SIGNALED\\n' > a.txt\nkill -TERM $$\n",
                );
                format!(
                    "blocking = true\nhow = \"Signal\"\nrun = [\"{}\"]\nfix = [\"{}\"]\ntimeout_secs = 10\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
                    check_sh.display(),
                    fix_sh.display()
                )
            }
            ProcessCase::RunTimedOutExitsZeroOnTermGetsNoFix => {
                let run_sh = repo.scratch().join("run-trap.sh");
                write_executable(&run_sh, "#!/bin/sh\ntrap 'exit 0' TERM\nsleep 30\n");
                let fix_sh = repo.scratch().join("fix-mark.sh");
                write_executable(
                    &fix_sh,
                    &format!("#!/bin/sh\ntouch \"{}\"\n", fix_marker.display()),
                );
                format!(
                    "blocking = true\nhow = \"RunTimeout\"\nrun = [\"{}\"]\nfix = [\"{}\"]\ntimeout_secs = 1\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
                    run_sh.display(),
                    fix_sh.display()
                )
            }
        };
        ExtTree::at(repo.dir()).check("fmt", &toml);
        fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-m", "init"]);
        repo.omhl(&["load"]);
        repo.git(&["switch", "-c", W1]);
        fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
        repo.git(&["add", "a.txt"]);
        let tree_before = repo.git(&["write-tree"]);

        let output = omhl_json(&["check", "run", "--event", "before-commit", "--pre-commit"])
            .cwd(repo.dir())
            .xdg(repo.xdg())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_INDEX_FILE", repo.dir().join(".git/index"))
            .run();

        assert_eq!(output.code, Some(1));
        assert_eq!(repo.git(&["write-tree"]), tree_before);
        let err: Value = serde_json::from_str(output.stderr.trim_end()).expect("json error");
        match case {
            ProcessCase::MissingFixBinary => {
                assert_eq!(
                    err["error"]["details"][0]["context"]["kind"],
                    json!("fix-failed")
                );
            }
            ProcessCase::FixTimedOutAndNoGitIndexFile => {
                assert_eq!(
                    err["error"]["details"][0]["context"]["kind"],
                    json!("fix-timed-out")
                );
                assert_eq!(
                    err["error"]["details"][0]["context"]["timeout_secs"],
                    json!(1)
                );
                let env_text = fs::read_to_string(&env_dump).expect("fix.env written");
                assert!(
                    !env_text.lines().any(|l| l.starts_with("GIT_INDEX_FILE=")),
                    "env: {env_text}"
                );
                assert_eq!(
                    fs::read_to_string(repo.dir().join("a.txt")).expect("a.txt"),
                    "TIMED_OUT\n"
                );
            }
            ProcessCase::FixSignaled => {
                assert_eq!(
                    err["error"]["details"][0]["context"]["kind"],
                    json!("fix-signaled")
                );
                assert_eq!(
                    fs::read_to_string(repo.dir().join("a.txt")).expect("a.txt"),
                    "SIGNALED\n"
                );
            }
            ProcessCase::RunTimedOutExitsZeroOnTermGetsNoFix => {
                assert_eq!(
                    err["error"]["details"][0]["context"]["timed_out"],
                    json!(true)
                );
                assert!(!fix_marker.exists(), "fix must not run after timed-out run");
            }
        }
    }
}

#[test]
fn it_should_report_corrections_through_cli_in_agent_human_and_json_formats() {
    #[derive(Clone, Copy)]
    enum CliCase {
        Success,
        LastPassRefusal,
        PostCorrectionIndexDirty,
        AbortedFix,
    }

    for case in [
        CliCase::Success,
        CliCase::LastPassRefusal,
        CliCase::PostCorrectionIndexDirty,
        CliCase::AbortedFix,
    ] {
        for format in ["agent", "human", "json"] {
            let repo = FixRepo::new();
            repo.seed_work_item();
            let (check_sh, fix_sh) = write_bad_word_scripts(repo.scratch(), None);
            if matches!(case, CliCase::AbortedFix) {
                let abort_sh = repo.scratch().join("abort-fix.sh");
                write_executable(
                    &abort_sh,
                    "#!/bin/sh\nprintf 'ABORTED\\n' > a.txt\nsleep 30\n",
                );
                let toml = format!(
                    "blocking = true\nhow = \"Format\"\nrun = [\"{}\"]\nfix = [\"{}\"]\ntimeout_secs = 1\nexpect = [{{ exit = 0, outcome = \"passed\" }}]\n\n[when]\nevent = \"before-commit\"\n",
                    check_sh.display(),
                    abort_sh.display()
                );
                ExtTree::at(repo.dir()).check("01-fmt", &toml);
            } else if matches!(case, CliCase::PostCorrectionIndexDirty) {
                let untracked_fix = repo.scratch().join("untracked-fix.sh");
                write_executable(
                    &untracked_fix,
                    "#!/bin/sh\nprintf 'GOOD\\n' > a.txt\nprintf 'extra\\n' > extra.txt\n",
                );
                repo.write_fmt_check("01-fmt", &check_sh, &untracked_fix);
            } else {
                repo.write_fmt_check("01-fmt", &check_sh, &fix_sh);
            }
            if matches!(case, CliCase::LastPassRefusal) {
                repo.write_fail_check("02-lint");
            }
            fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
            repo.git(&["add", "-A"]);
            repo.git(&["commit", "-m", "init"]);
            repo.omhl(&["load"]);
            repo.git(&["switch", "-c", W1]);
            fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
            repo.git(&["add", "a.txt"]);

            let output = omhl(&[
                "--format",
                format,
                "check",
                "run",
                "--event",
                "before-commit",
                "--pre-commit",
            ])
            .cwd(repo.dir())
            .xdg(repo.xdg())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .run();

            let expected_block = match (case, format) {
                (CliCase::AbortedFix, "agent") => {
                    "  ✘ corrected checks.01-fmt\n    file: a.txt\n    error: fix command timed out after 1s\n"
                }
                (CliCase::AbortedFix, "human") => {
                    "  ✘ corrected  checks.01-fmt\n    file:  a.txt\n    error: fix command timed out after 1s\n"
                }
                (_, "agent") => "  ✔ corrected checks.01-fmt\n    file: a.txt\n",
                (_, "human") => "  ✔ corrected  checks.01-fmt\n    file: a.txt\n",
                _ => "",
            };

            match case {
                CliCase::Success => {
                    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
                    assert_eq!(output.stderr, "");
                    if format == "json" {
                        let parsed: Value =
                            serde_json::from_str(output.stdout.trim_end()).expect("json");
                        assert_eq!(
                            parsed["corrections"],
                            json!([{ "check": "checks.01-fmt", "files": ["a.txt"] }])
                        );
                    } else {
                        assert!(
                            output.stdout.contains(expected_block),
                            "expected block:\n{expected_block}\nstdout:\n{}",
                            output.stdout
                        );
                    }
                }
                CliCase::LastPassRefusal => {
                    assert_eq!(output.code, Some(1));
                    assert_eq!(output.stdout, "");
                    if format == "json" {
                        let parsed: Value =
                            serde_json::from_str(output.stderr.trim_end()).expect("json");
                        assert_eq!(
                            parsed["error"]["corrections"],
                            json!([{ "check": "checks.01-fmt", "files": ["a.txt"] }])
                        );
                        assert_eq!(parsed["error"]["details"][0]["code"], json!("failed"));
                        assert_eq!(
                            parsed["error"]["details"][0]["path"],
                            json!("checks.02-lint")
                        );
                    } else {
                        assert!(
                            output.stderr.contains(expected_block),
                            "expected block:\n{expected_block}\nstderr:\n{}",
                            output.stderr
                        );
                        assert!(
                            output.stderr.contains("checks.02-lint"),
                            "{}",
                            output.stderr
                        );
                    }
                }
                CliCase::PostCorrectionIndexDirty => {
                    assert_eq!(output.code, Some(1));
                    assert_eq!(output.stdout, "");
                    if format == "json" {
                        let parsed: Value =
                            serde_json::from_str(output.stderr.trim_end()).expect("json");
                        assert_eq!(
                            parsed["error"]["code"],
                            json!("worktree-differs-from-index")
                        );
                        assert_eq!(
                            parsed["error"]["corrections"],
                            json!([{ "check": "checks.01-fmt", "files": ["a.txt"] }])
                        );
                    } else {
                        assert!(
                            output.stderr.contains("worktree-differs-from-index"),
                            "{}",
                            output.stderr
                        );
                        assert!(
                            output.stderr.contains(expected_block),
                            "expected block:\n{expected_block}\nstderr:\n{}",
                            output.stderr
                        );
                    }
                }
                CliCase::AbortedFix => {
                    assert_eq!(output.code, Some(1));
                    assert_eq!(output.stdout, "");
                    if format == "json" {
                        let parsed: Value =
                            serde_json::from_str(output.stderr.trim_end()).expect("json");
                        assert_eq!(
                            parsed["error"]["corrections"],
                            json!([{
                                "check": "checks.01-fmt",
                                "files": ["a.txt"],
                                "error": "fix command timed out after 1s"
                            }])
                        );
                    } else {
                        assert!(
                            output.stderr.contains(expected_block),
                            "expected block:\n{expected_block}\nstderr:\n{}",
                            output.stderr
                        );
                    }
                }
            }
        }
    }
}
