use crate::support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output as GitOutput;

use serde_json::{Value, json};
use support::child::{Output, omhl_json};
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
    let repo = FixRepo::new();
    let (check_sh, fix_sh) = write_bad_word_scripts(repo.scratch(), None);
    repo.write_fmt_check("fmt", &check_sh, &fix_sh);
    ExtTree::at(repo.dir()).file(
        ".omhl/workflow.toml",
        "version = 1\n\n[[branch.exception]]\npattern = \"chore/*\"\nmode = \"dry-run\"\n",
    );
    fs::write(repo.dir().join("a.txt"), "clean\n").expect("a.txt written");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "init"]);
    repo.omhl(&["load"]);
    repo.omhl(&["hooks", "install"]);
    repo.git(&["switch", "-c", "chore/cleanup"]);
    fs::write(repo.dir().join("a.txt"), "BAD\n").expect("a.txt dirty");
    repo.git(&["add", "a.txt"]);

    let commit = repo.git_hooked_at(repo.dir(), &["commit", "-m", "chore"]);

    assert_eq!(
        commit.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&commit.stderr)
    );
    assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "GOOD\n");
    assert!(repo.attestations().is_empty());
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
