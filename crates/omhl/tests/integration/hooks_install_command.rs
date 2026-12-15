use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::{base_env, run_cli_at, run_cli_with_env};
use support::project::Project;
use tempfile::TempDir;

const UNSTABLE_BINARY_HINT: &str = "install an omhl binary outside any worktree (cargo install or ~/.local/bin) and run omhl hooks install again; every clone shares these hooks";

fn test_binary() -> String {
    std::env::current_exe()
        .expect("current_exe resolves")
        .to_string_lossy()
        .into_owned()
}

fn installed_output(hooks_dir: &Path) -> Value {
    let binary = test_binary();

    json!({
        "hooks_path": hooks_dir.to_string_lossy(),
        "omhl": binary,
        "scripts": ["pre-commit", "pre-merge-commit", "pre-push", "post-commit", "post-merge"],
        "warnings": [{
            "code": "binary-in-build-dir",
            "path": binary,
            "hint": UNSTABLE_BINARY_HINT,
        }],
    })
}

fn install(project: &Project) -> (ExitCode, String, String) {
    run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "hooks", "install"],
        "",
    )
}

fn install_with(project: &Project, extra: &[&str]) -> (ExitCode, String, String) {
    let mut args = vec!["--format", "json", "hooks", "install"];
    args.extend_from_slice(extra);
    run_cli_at(project.dir(), project.xdg(), false, &args, "")
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path)
        .expect("path exists")
        .permissions()
        .mode()
        & 0o777
}

fn expected_script(command: &str) -> String {
    // The path of the test binary has nothing the shell reads inside double quotes, so it goes in as it is.
    let binary = test_binary();

    format!(
        "#!/bin/sh\n[ -x \"{binary}\" ] || {{ printf '%s\n' \"omhl: binary not found at {binary}; run omhl hooks install again\" >&2; exit 1; }}; exec \"{binary}\" {command}\n"
    )
}

fn expected_pre_merge_commit_script(command: &str) -> String {
    let binary = test_binary();
    let hint =
        "omhl: pre-merge-commit does not auto-fix; conclude the merge with an ordinary commit";

    format!(
        "#!/bin/sh\n[ -x \"{binary}\" ] || {{ printf '%s\n' \"omhl: binary not found at {binary}; run omhl hooks install again\" >&2; exit 1; }}; \"{binary}\" {command}; status=$?; if [ \"$status\" -ne 0 ]; then printf '%s\\n' \"{hint}\" >&2; fi; exit \"$status\"\n"
    )
}

#[test]
fn it_should_install_five_executable_scripts_in_xdg_hooks_dir_and_set_local_hooks_path() {
    let project = Project::with_git("acme");
    let hooks_dir = project.xdg().join("omhl/hooks");

    let (code, stdout, stderr) = install(&project);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), installed_output(&hooks_dir));
    assert_eq!(mode_of(&hooks_dir), 0o700);
    for name in [
        "pre-commit",
        "pre-merge-commit",
        "pre-push",
        "post-commit",
        "post-merge",
    ] {
        assert_eq!(mode_of(&hooks_dir.join(name)), 0o755, "{name}");
    }
    assert_eq!(
        git_ok(
            project.dir(),
            &["config", "--local", "--get", "core.hooksPath"]
        )
        .trim(),
        hooks_dir.to_string_lossy()
    );
}

#[test]
fn it_should_fall_back_to_home_local_share_when_xdg_data_home_is_unset() {
    let project = Project::with_git("acme");
    let home = TempDir::new().expect("home dir is created");
    let hooks_dir = home.path().join(".local/share/omhl/hooks");
    let mut env = base_env(project.xdg(), false);
    env.xdg_data_home = None;
    env.home = Some(home.path().as_os_str());

    let (code, stdout, stderr) = run_cli_with_env(
        project.dir(),
        &env,
        &["--format", "json", "hooks", "install"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), installed_output(&hooks_dir));
    assert!(hooks_dir.join("pre-commit").is_file());
}

#[test]
fn it_should_write_the_expected_shell_commands_in_all_five_installed_scripts() {
    let project = Project::with_git("acme");
    let hooks_dir = project.xdg().join("omhl/hooks");

    let (code, _, stderr) = install(&project);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        fs::read_to_string(hooks_dir.join("pre-commit")).expect("pre-commit is readable"),
        expected_script("check run --event before-commit --pre-commit")
    );
    assert_eq!(
        fs::read_to_string(hooks_dir.join("pre-merge-commit"))
            .expect("pre-merge-commit is readable"),
        expected_pre_merge_commit_script("check run --event before-commit")
    );
    assert_eq!(
        fs::read_to_string(hooks_dir.join("pre-push")).expect("pre-push is readable"),
        expected_script("check run --event before-push --pre-push")
    );
    assert_eq!(
        fs::read_to_string(hooks_dir.join("post-commit")).expect("post-commit is readable"),
        expected_script("hooks post-commit >/dev/null")
    );
    assert_eq!(
        fs::read_to_string(hooks_dir.join("post-merge")).expect("post-merge is readable"),
        expected_script("hooks post-merge \"$1\" >/dev/null")
    );
}

#[test]
fn it_should_replace_a_planted_symlink_without_following_it() {
    let project = Project::with_git("acme");
    let hooks_dir = project.xdg().join("omhl/hooks");
    fs::create_dir_all(&hooks_dir).expect("hooks dir is created");
    let script_path = hooks_dir.join("pre-commit");
    let target = project.dir().join("untouched.txt");
    fs::write(&target, "keep me\n").expect("target is written");
    symlink(&target, &script_path).expect("symlink is planted");

    let (code, _, stderr) = install(&project);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(
        !fs::symlink_metadata(&script_path)
            .expect("metadata")
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(&target).expect("target remains intact"),
        "keep me\n"
    );
}

#[test]
fn it_should_rewrite_an_existing_script_to_the_current_content() {
    let project = Project::with_git("acme");
    let hooks_dir = project.xdg().join("omhl/hooks");
    fs::create_dir_all(&hooks_dir).expect("hooks dir is created");
    fs::write(hooks_dir.join("pre-commit"), "#!/bin/sh\nexit 0\n")
        .expect("stale script is written");

    let (code, _, stderr) = install(&project);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        fs::read_to_string(hooks_dir.join("pre-commit")).expect("pre-commit is readable"),
        expected_script("check run --event before-commit --pre-commit")
    );
}

#[test]
fn it_should_refuse_with_hooks_existing_when_git_hooks_has_a_non_sample_file() {
    let project = Project::with_git("acme");
    let foreign = project.dir().join(".git/hooks/pre-commit");
    fs::create_dir_all(foreign.parent().expect("hooks parent")).expect("hooks dir");
    fs::write(&foreign, "#!/bin/sh\nexit 0\n").expect("foreign hook is written");

    let (code, stdout, stderr) = install(&project);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "hooks-existing",
                "message": "the repository already has hooks that would be disabled",
                "details": [{
                    "path": "",
                    "code": "hooks-existing",
                    "message": "the repository already has hooks that would be disabled",
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_with_hooks_path_conflict_when_local_hooks_path_points_elsewhere() {
    let project = Project::with_git("acme");
    git_ok(
        project.dir(),
        &["config", "--local", "core.hooksPath", "/tmp/other-hooks"],
    );

    let (code, stdout, stderr) = install(&project);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "hooks-path-conflict",
                "message": "core.hooksPath already points elsewhere",
                "details": [{
                    "path": "",
                    "code": "hooks-path-conflict",
                    "message": "core.hooksPath already points elsewhere",
                }],
            }
        })
    );
}

#[test]
fn it_should_overwrite_hooks_path_and_install_all_scripts_with_force() {
    let project = Project::with_git("acme");
    let foreign = project.dir().join(".git/hooks/pre-commit");
    fs::create_dir_all(foreign.parent().expect("hooks parent")).expect("hooks dir");
    fs::write(&foreign, "#!/bin/sh\nexit 0\n").expect("foreign hook is written");
    git_ok(
        project.dir(),
        &["config", "--local", "core.hooksPath", "/tmp/other-hooks"],
    );
    let hooks_dir = project.xdg().join("omhl/hooks");

    let (code, stdout, stderr) = install_with(&project, &["--force"]);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), installed_output(&hooks_dir));
    assert_eq!(
        git_ok(
            project.dir(),
            &["config", "--local", "--get", "core.hooksPath"]
        )
        .trim(),
        hooks_dir.to_string_lossy()
    );
    let mut names = fs::read_dir(&hooks_dir)
        .expect("hooks dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(
        names,
        vec![
            "post-commit",
            "post-merge",
            "pre-commit",
            "pre-merge-commit",
            "pre-push",
        ]
    );
}

#[test]
fn it_should_refuse_with_hooks_dir_unwritable_when_a_file_sits_at_the_hooks_folder_path() {
    let project = Project::with_git("acme");
    let omhl_dir = project.xdg().join("omhl");
    fs::create_dir_all(&omhl_dir).expect("omhl dir is created");
    fs::write(omhl_dir.join("hooks"), "").expect("blocking file is written");

    let (code, stdout, stderr) = install(&project);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "hooks-dir-unwritable",
                "message": "the hooks folder cannot be written",
                "details": [{
                    "path": "",
                    "code": "hooks-dir-unwritable",
                    "message": "the hooks folder cannot be written",
                    "context": {
                        "hint": "the hooks folder of the user cannot be written; check XDG_DATA_HOME and permissions",
                    },
                }],
            }
        })
    );
}

#[test]
fn it_should_refuse_hooks_install_with_probe_failed_outside_a_git_repo() {
    let project = Project::new("acme");

    let (code, stdout, stderr) = install(&project);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr)["error"]["details"],
        json!([{
            "path": "/snapshot",
            "code": "probe-failed",
            "message": "probe-failed",
        }])
    );
}

#[test]
fn it_should_refuse_hooks_install_with_probe_failed_when_gitfile_is_broken() {
    let project = Project::with_broken_gitfile("version = 1\n");
    let gitfile = project.dir().join(".git");
    let message = format!(
        "probe-failed at /snapshot: fatal: invalid gitfile format: {}",
        gitfile.display()
    );

    let (code, stdout, stderr) = install(&project);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "probe-failed",
                "message": message,
                "details": [{
                    "path": "/snapshot",
                    "code": "probe-failed",
                    "message": "probe-failed",
                }],
            }
        })
    );
}
