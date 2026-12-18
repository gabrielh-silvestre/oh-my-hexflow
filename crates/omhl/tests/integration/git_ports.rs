use crate::support;

use std::fs;
use std::path::{Path, PathBuf};

use ::omhl::ports::git::GitProbe;
use ::omhl::ports::hooks::GitHooks;
use support::git::GitRepo;
use tempfile::TempDir;

const WITH_WORKTREE: &str = "feat/with-wt";
const WITHOUT_WORKTREE: &str = "feat/no-wt";

struct Fixture {
    repo: GitRepo,
    _scratch: TempDir,
    linked: PathBuf,
}

/// `main` (principal), `feat/with-wt` (worktree ligada) e `feat/no-wt` (branch sem worktree).
fn fixture() -> Fixture {
    let repo = GitRepo::init();
    repo.write("tracked.txt", "one\n");
    repo.commit_all("initial");
    repo.git(&["branch", WITHOUT_WORKTREE]);
    let scratch = TempDir::new().expect("temp dir");
    let linked = scratch.path().join("wt");
    repo.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        WITH_WORKTREE,
        &linked.to_string_lossy(),
    ]);

    Fixture {
        repo,
        _scratch: scratch,
        linked,
    }
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).expect("the path exists")
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

// main_dir

#[test]
fn it_should_resolve_the_main_dir_from_inside_the_main_worktree() {
    let fixture = fixture();

    let main_dir = GitProbe::new(fixture.repo.path()).main_dir();

    assert_eq!(
        main_dir.map(|dir: PathBuf| canonical(&dir)),
        Ok(canonical(fixture.repo.path()))
    );
}

#[test]
fn it_should_resolve_the_same_main_dir_from_inside_a_linked_worktree() {
    let fixture = fixture();

    let main_dir = GitProbe::new(&fixture.linked).main_dir();

    assert_eq!(
        main_dir.map(|dir: PathBuf| canonical(&dir)),
        Ok(canonical(fixture.repo.path()))
    );
}

#[test]
fn it_should_resolve_the_same_main_dir_from_a_subdirectory_of_a_linked_worktree() {
    let fixture = fixture();
    let nested = fixture.linked.join("deep/er");
    fs::create_dir_all(&nested).expect("create the subdirectory");

    let main_dir = GitProbe::new(&nested).main_dir();

    assert_eq!(
        main_dir.map(|dir: PathBuf| canonical(&dir)),
        Ok(canonical(fixture.repo.path()))
    );
}

#[test]
fn it_should_fail_to_resolve_the_main_dir_outside_a_git_repository() {
    let outside = TempDir::new().expect("temp dir");

    let main_dir = GitProbe::new(outside.path()).main_dir();

    assert!(main_dir.is_err(), "expected an error, got {main_dir:?}");
}

// worktree_branches

#[test]
fn it_should_list_the_branches_that_have_a_worktree_sorted() {
    let fixture = fixture();

    let branches = GitProbe::new(fixture.repo.path()).worktree_branches();

    assert_eq!(branches, Ok(names(&[WITH_WORKTREE, "main"])));
}

#[test]
fn it_should_not_list_an_existing_branch_that_has_no_worktree() {
    let fixture = fixture();

    let branches = GitProbe::new(fixture.repo.path())
        .worktree_branches()
        .expect("the worktrees are listed");

    assert!(
        !branches.iter().any(|name| name == WITHOUT_WORKTREE),
        "{WITHOUT_WORKTREE} has no worktree but was listed: {branches:?}"
    );
}

#[test]
fn it_should_list_the_same_worktree_branches_from_inside_a_linked_worktree() {
    let fixture = fixture();

    let branches = GitProbe::new(&fixture.linked).worktree_branches();

    assert_eq!(branches, Ok(names(&[WITH_WORKTREE, "main"])));
}

#[test]
fn it_should_not_list_a_detached_worktree_as_a_branch() {
    let fixture = fixture();
    let scratch = TempDir::new().expect("temp dir");
    let detached = scratch.path().join("detached");
    fixture.repo.git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        &detached.to_string_lossy(),
    ]);

    let branches = GitProbe::new(fixture.repo.path()).worktree_branches();

    assert_eq!(branches, Ok(names(&[WITH_WORKTREE, "main"])));
}

// local_branches

#[test]
fn it_should_list_every_local_branch_sorted() {
    let fixture = fixture();

    let branches = GitProbe::new(fixture.repo.path()).local_branches();

    assert_eq!(
        branches,
        Ok(names(&[WITHOUT_WORKTREE, WITH_WORKTREE, "main"]))
    );
}

#[test]
fn it_should_not_list_tags_or_remote_branches_as_local_branches() {
    let fixture = fixture();
    fixture.repo.git(&["tag", "only-a-tag"]);
    fixture
        .repo
        .git(&["update-ref", "refs/remotes/origin/remote-only", "HEAD"]);

    let branches = GitProbe::new(fixture.repo.path()).local_branches();

    assert_eq!(
        branches,
        Ok(names(&[WITHOUT_WORKTREE, WITH_WORKTREE, "main"]))
    );
}

#[test]
fn it_should_list_the_local_branches_the_same_from_inside_a_linked_worktree() {
    let fixture = fixture();

    let branches = GitProbe::new(&fixture.linked).local_branches();

    assert_eq!(
        branches,
        Ok(names(&[WITHOUT_WORKTREE, WITH_WORKTREE, "main"]))
    );
}

// write_scripts

#[test]
fn it_should_remove_the_temp_file_when_the_script_cannot_be_put_in_place() {
    let scratch = TempDir::new().expect("temp dir");
    let blocked = scratch.path().join("pre-commit");
    fs::create_dir_all(blocked.join("occupied")).expect("directory in the script's place");

    let written = GitHooks::new(scratch.path())
        .write_scripts(scratch.path(), &[("pre-commit", "#!/bin/sh\n".to_owned())]);

    let leftovers: Vec<_> = fs::read_dir(scratch.path())
        .expect("read dir")
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp-"))
        .collect();
    assert!(written.is_err());
    assert!(leftovers.is_empty());
}

// in_cargo_build_dir

#[test]
fn it_should_detect_the_build_dir_through_a_symlink_outside_any_tagged_folder() {
    let scratch = TempDir::new().expect("temp dir");
    let build = scratch.path().join("build");
    fs::create_dir_all(&build).expect("the build folder is created");
    fs::write(build.join("CACHEDIR.TAG"), support::cycle::CARGO_TAG).expect("the tag is written");
    fs::write(build.join("omhl"), "binary").expect("the binary is written");
    let link = scratch.path().join("bin").join("omhl");
    fs::create_dir_all(link.parent().expect("the link has a folder")).expect("bin folder");
    std::os::unix::fs::symlink(build.join("omhl"), &link).expect("the link is created");

    let found = GitHooks::new(scratch.path()).in_cargo_build_dir(&link);

    assert!(found);
}

// Ambiente repassado ao git

/// Roda `call` com um `git` falso que grava o ambiente que recebeu e devolve o que ele viu.
/// A variável da sessão é uma que o `cargo test` põe no processo: o teste não pode criar uma
/// (`set_var` é `unsafe` e o código inseguro é proibido).
fn environment_seen_by_git(call: impl FnOnce(&Path, &Path)) -> String {
    assert!(
        std::env::var_os(SESSION_VARIABLE).is_some(),
        "the test needs {SESSION_VARIABLE} in the session"
    );
    let tools = TempDir::new().expect("temp dir");
    let seen = tools.path().join("seen-env");
    let program =
        support::git::fake_program(tools.path(), &format!("env > '{}'\nexit 1", seen.display()));
    call(tools.path(), &program);

    fs::read_to_string(seen).expect("the fake git recorded its environment")
}

const SESSION_VARIABLE: &str = "CARGO_MANIFEST_DIR";

fn assert_session_stays_out(seen: &str) {
    assert!(
        !seen.contains(&format!("{SESSION_VARIABLE}=")),
        "the session variable reached git:\n{seen}"
    );
    assert!(seen.contains("PATH="), "git must keep PATH:\n{seen}");
    assert!(seen.contains("HOME="), "git must keep HOME:\n{seen}");
}

#[test]
fn it_should_not_pass_the_session_environment_to_the_probe_git() {
    let seen = environment_seen_by_git(|dir, program| {
        let _ = GitProbe::new(dir).with_program(program).show_prefix();
    });

    assert_session_stays_out(&seen);
}

#[test]
fn it_should_not_pass_the_session_environment_to_the_hooks_git() {
    let seen = environment_seen_by_git(|dir, program| {
        let _ = GitHooks::new(dir)
            .with_program(program)
            .configured_hooks_path();
    });

    assert_session_stays_out(&seen);
}

#[test]
fn it_should_not_pass_the_session_environment_to_the_test_support_git() {
    let seen = environment_seen_by_git(|dir, program| {
        let _ = support::git::git_in_program(program, dir, &["status"]);
    });

    assert_session_stays_out(&seen);
}
