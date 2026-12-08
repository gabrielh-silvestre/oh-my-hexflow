use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use ::omhl::adapters::cli;
use ::omhl::project::Env;

use super::project::Project;
use super::run::Run;

/// Roda o `omhl` pela CLI real no mesmo processo, em `project` (`--project-dir` e dados XDG dele).
pub fn run_inproc(project: &Project, args: &[&str], stdin: &str) -> Run {
    run_inproc_at(project.dir(), project.xdg(), args, stdin)
}

/// Como `run_inproc`, para quem monta a pasta do projeto à mão (sem marcador, inexistente).
pub fn run_inproc_at(project_dir: &Path, xdg: &Path, args: &[&str], stdin: &str) -> Run {
    let (_, stdout, stderr) = run_cli_at(project_dir, xdg, false, args, stdin);
    Run { stdout, stderr }
}

/// Builds the base `Env` used by `run_cli_at` so callers can override individual fields.
pub fn base_env(xdg: &Path, claude_code: bool) -> Env<'_> {
    Env {
        xdg_data_home: Some(xdg.as_os_str()),
        home: None,
        git_index_file: None,
        parent_pid: 1,
        claude_code,
        role: None,
        plugin_root: None,
        claude: Default::default(),
        session: None,
        gh_repo: None,
    }
}

/// Runs `omhl` in process via `cli::run` with a caller-provided `Env`.
pub fn run_cli_with_env(
    project_dir: &Path,
    env: &Env<'_>,
    args: &[&str],
    stdin: &str,
) -> (ExitCode, String, String) {
    let argv = ["omhl", "--project-dir"]
        .into_iter()
        .map(OsString::from)
        .chain([project_dir.as_os_str().to_owned()])
        .chain(args.iter().map(OsString::from));
    let (mut out, mut err) = (Vec::new(), Vec::new());

    let code = cli::run(argv, &mut stdin.as_bytes(), &mut out, &mut err, env);

    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

/// Runs `omhl` in process via `cli::run` and returns `(exit_code, stdout, stderr)`.
pub fn run_cli_at(
    project_dir: &Path,
    xdg: &Path,
    claude_code: bool,
    args: &[&str],
    stdin: &str,
) -> (ExitCode, String, String) {
    run_cli_with_env(project_dir, &base_env(xdg, claude_code), args, stdin)
}

/// The hook takes the project from the cwd of the event on stdin, never from --project-dir.
pub fn hook_env() -> Env<'static> {
    let mut env = base_env(Path::new("/"), true);
    env.xdg_data_home = None;
    env
}
