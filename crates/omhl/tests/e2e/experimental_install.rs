use crate::support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;
use support::child::{Output, omhl};
use support::git::{git_ok, write_executable};
use support::project::DEVELOP_WORKFLOW;
use tempfile::TempDir;

const FIRST: &str = "0.5.0-e+aaaaaaa";
const SECOND: &str = "0.5.0-e+bbbbbbb";
const STABLE_VERSION: &str = "omhl stable\n";

fn repo_file(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn text(path: &Path) -> &str {
    path.to_str().expect("the test paths are UTF-8")
}

/// A machine with a stable `omhl`, a published package and a `claude` that only logs its calls.
struct Machine {
    root: TempDir,
}

impl Machine {
    fn new() -> Machine {
        let machine = Machine {
            root: TempDir::new().expect("the machine directory is created"),
        };
        fs::create_dir_all(
            machine
                .launcher()
                .parent()
                .expect("the launcher has a folder"),
        )
        .expect("the stable folder is created");
        write_executable(&machine.launcher(), "#!/bin/sh\necho 'omhl stable'\n");
        fs::create_dir_all(machine.path("bin")).expect("the tools folder is created");
        write_executable(
            &machine.path("bin/claude"),
            &format!(
                "#!/bin/sh\necho \"$PWD: $*\" >> '{}'\n[ \"$2\" != list ] || echo '[{{\"id\":\"oh-my-hexflow@oh-my-hexflow\"}}]'\n",
                text(&machine.path("claude.log"))
            ),
        );
        machine.publish(FIRST);

        machine
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn launcher(&self) -> PathBuf {
        self.path("home/.local/bin/omhl")
    }

    fn data(&self) -> PathBuf {
        self.path("home/.local/share")
    }

    fn publish(&self, version: &str) {
        let status = Command::new("bash")
            .arg(repo_file(".github/scripts/package-experimental.sh"))
            .args([env!("CARGO_BIN_EXE_omhl"), version])
            .arg(self.path("release"))
            .status()
            .expect("bash starts");
        assert!(status.success(), "the package is built");
    }

    fn project(&self, name: &str) -> PathBuf {
        let dir = self.path(name);
        fs::create_dir_all(dir.join("src")).expect("the project is created");
        fs::write(dir.join(".omhl.toml"), "version = 1\ntenant = \"acme\"\n")
            .expect("the marker is written");
        fs::write(dir.join("src/keep"), "").expect("the subfolder has a file");
        git_ok(&dir, &["init", "-q", "-b", "main"]);
        git_ok(&dir, &["add", "-A"]);
        git_ok(&dir, &["commit", "-q", "-m", "init"]);

        dir
    }

    fn run(&self, program: &Path, args: &[&str], cwd: &Path) -> Output {
        let path = std::env::var("PATH").expect("PATH is set");

        omhl(args)
            .program(program)
            .cwd(cwd)
            .env("HOME", self.path("home"))
            .env("PATH", format!("{}:{path}", text(&self.path("bin"))))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "OMHL_EXPERIMENTAL_URL",
                format!("file://{}", text(&self.path("release"))),
            )
            .run()
    }

    fn script(&self, action: &str, project: &Path) -> Output {
        let script = repo_file("scripts/omhl-experimental.sh");

        self.run(Path::new("/bin/sh"), &[text(&script), action], project)
    }

    fn script_ok(&self, action: &str, project: &Path) {
        let output = self.script(action, project);
        assert_eq!(output.code, Some(0), "{action}: {}", output.stderr);
    }

    /// What `omhl --version` answers from this folder.
    fn version_in(&self, dir: &Path) -> String {
        self.run(&self.launcher(), &["--version"], dir).stdout
    }

    fn binary_of(&self, project: &Path) -> String {
        git_ok(
            project,
            &["config", "--local", "--get", "omhl.experimental"],
        )
    }

    fn installed(&self, version: &str) -> String {
        format!("{}/omhl-experimental/{version}/omhl\n", text(&self.data()))
    }

    fn claude_log(&self) -> String {
        fs::read_to_string(self.path("claude.log")).unwrap_or_default()
    }
}

fn experimental_version() -> String {
    format!("omhl {}\n", env!("CARGO_PKG_VERSION"))
}

#[test]
fn it_should_run_the_experimental_only_in_the_project_that_installed_it_and_in_its_worktrees() {
    let machine = Machine::new();
    let project = machine.project("project");
    let other = machine.project("other");
    let worktree = machine.path("worktree");
    git_ok(
        &project,
        &["worktree", "add", "-q", "--detach", text(&worktree)],
    );

    machine.script_ok("install", &worktree);

    for dir in [&project, &project.join("src"), &worktree] {
        assert_eq!(machine.version_in(dir), experimental_version(), "{dir:?}");
    }
    assert_eq!(machine.version_in(&other), STABLE_VERSION);
    let root = text(&project);
    let log = machine.claude_log();
    for call in [
        "plugin install oh-my-hexflow@oh-my-hexflow-e --scope local",
        "plugin disable oh-my-hexflow@oh-my-hexflow --scope local",
    ] {
        assert!(log.contains(&format!("{root}: {call}\n")), "{log}");
    }
}

#[test]
fn it_should_give_the_project_its_own_git_hooks_without_an_outdated_warning() {
    let machine = Machine::new();
    let project = machine.project("project");
    let shared = machine.data().join("omhl/hooks");
    fs::create_dir_all(&shared).expect("the shared hooks folder is created");
    write_executable(
        &shared.join("pre-commit"),
        &format!(
            "#!/bin/sh\nexec \"{}\" --version\n",
            text(&machine.launcher())
        ),
    );
    git_ok(
        &project,
        &["config", "--local", "core.hooksPath", text(&shared)],
    );
    fs::create_dir_all(project.join(".omhl")).expect("the settings folder is created");
    fs::write(
        project.join(".omhl/workflow.toml"),
        format!("{DEVELOP_WORKFLOW}\n[git]\nhooks = true\n"),
    )
    .expect("the workflow is written");

    machine.script_ok("install", &project);

    let hooks = git_ok(&project, &["config", "--local", "--get", "core.hooksPath"]);
    let own_hook = fs::read_to_string(Path::new(hooks.trim_end()).join("pre-commit"))
        .expect("the project has its own hook");
    assert!(
        own_hook.contains(machine.installed(FIRST).trim_end()),
        "{own_hook}"
    );
    let shared_hook = machine.run(&shared.join("pre-commit"), &[], &project);
    assert_eq!(
        (shared_hook.code, shared_hook.stdout.as_str()),
        (Some(0), STABLE_VERSION),
        "{}",
        shared_hook.stderr
    );
    let session = omhl(&["hook", "session-start"])
        .program(Path::new(machine.installed(FIRST).trim_end()))
        .env("HOME", machine.path("home"))
        .stdin(json!({ "cwd": project }).to_string())
        .run();
    assert_eq!(session.code, Some(0), "{}", session.stderr);
    assert!(
        session.stdout.contains("omhl context"),
        "{}",
        session.stdout
    );
    assert!(!session.stdout.contains("git-hooks-"), "{}", session.stdout);
}

#[test]
fn it_should_update_only_the_project_that_installs_again() {
    let machine = Machine::new();
    let updated = machine.project("updated");
    let pinned = machine.project("pinned");
    machine.script_ok("install", &updated);
    machine.script_ok("install", &pinned);
    machine.publish(SECOND);

    machine.script_ok("install", &updated);

    assert_eq!(machine.binary_of(&updated), machine.installed(SECOND));
    assert_eq!(machine.binary_of(&pinned), machine.installed(FIRST));
    assert_eq!(machine.version_in(&pinned), experimental_version());
}

#[test]
fn it_should_put_the_stable_binary_back_when_the_last_project_leaves_the_experimental() {
    let machine = Machine::new();
    let project = machine.project("project");
    let other = machine.project("other");
    let stable = fs::read(machine.launcher()).expect("the stable binary is read");
    machine.script_ok("install", &project);
    machine.script_ok("install", &other);

    machine.script_ok("stable", &project);
    let while_other_stays = (machine.version_in(&project), machine.version_in(&other));
    machine.script_ok("stable", &other);

    assert_eq!(
        while_other_stays,
        (STABLE_VERSION.to_owned(), experimental_version())
    );
    assert_eq!(
        fs::read(machine.launcher()).expect("the binary is read"),
        stable
    );
    let root = text(&project);
    let log = machine.claude_log();
    for call in [
        "plugin uninstall oh-my-hexflow@oh-my-hexflow-e --scope local",
        "plugin enable oh-my-hexflow@oh-my-hexflow --scope local",
    ] {
        assert!(log.contains(&format!("{root}: {call}\n")), "{log}");
    }
}

#[test]
fn it_should_change_nothing_when_the_package_does_not_match_its_checksum() {
    let machine = Machine::new();
    let project = machine.project("project");
    let stable = fs::read(machine.launcher()).expect("the stable binary is read");
    fs::write(
        machine.path("release/omhl-experimental.tar.gz"),
        "not the package",
    )
    .expect("the package is corrupted");

    let output = machine.script("install", &project);

    assert_eq!(output.code, Some(1));
    assert!(output.stderr.contains("checksum"), "{}", output.stderr);
    assert_eq!(
        fs::read(machine.launcher()).expect("the binary is read"),
        stable
    );
    assert_eq!(machine.claude_log(), "");
    assert!(!machine.data().join("omhl-experimental").exists());
}
