use std::path::Path;
use std::process::Command;

use serde_json::json;

use crate::support::git::git_ok;
use crate::support::setup::{
    GUIDELINE, Machine, PRODUCT, STACK, TENANT, WORK_ITEM, assert_set_up, done, request, text,
    write,
};

/// `git` as the owner runs it: the configuration of the machine and the hooks of the project.
fn owner_git(machine: &Machine, folder: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").expect("PATH"))
        .env("HOME", machine.home())
        .env("XDG_DATA_HOME", machine.data())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()
        .expect("run git")
}

#[test]
fn it_should_take_a_new_folder_to_an_active_project() {
    let machine = Machine::new();
    let folder = machine.folder("p");

    let checked = done(&machine.check(&folder, TENANT));
    let answer = machine.set_up(&folder, &request());

    assert_eq!(checked["state"], "new");
    assert_eq!(answer["state"], "done");
    assert_set_up(&machine, &folder, &request());

    for id in [GUIDELINE, PRODUCT, STACK] {
        let node = done(
            &machine
                .omhl(&["--format", "json", "get", id])
                .cwd(&folder)
                .run(),
        );
        assert_eq!(
            node["node"]["data"]["confirmed_by"],
            request()["confirmed_by"],
            "{id}"
        );
    }
    let checks = done(
        &machine
            .omhl(&["--format", "json", "list", "--type", "check"])
            .cwd(&folder)
            .run(),
    );
    assert_eq!(checks["items"], json!([]));

    let branch = format!(
        "chore/wi-{}__tooling",
        WORK_ITEM.trim_start_matches("work-items.")
    );
    let gate = machine
        .omhl(&["gate-worktree", "--branch", &branch])
        .cwd(&folder)
        .run();
    assert_eq!(gate.code, Some(0), "{}{}", gate.stdout, gate.stderr);

    write(&folder, "main.rs", "fn main() {}\n");
    git_ok(&folder, &["add", "main.rs"]);
    let head = git_ok(&folder, &["rev-parse", "HEAD"]);
    let refused = owner_git(&machine, &folder, &["commit", "-m", "direct on main"]);
    assert!(!refused.status.success(), "{}", text(&folder));
    assert_eq!(git_ok(&folder, &["rev-parse", "HEAD"]), head);

    let switched = owner_git(&machine, &folder, &["switch", "-q", "-c", &branch]);
    assert!(switched.status.success());
    let accepted = owner_git(&machine, &folder, &["commit", "-m", "chore: add main"]);
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
}
