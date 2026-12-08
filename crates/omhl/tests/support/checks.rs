//! Shared helpers and fixtures for the checks and load integration test suites.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use omhl::byproduct::{ByproductHash, ByproductStore, encode};
use omhl::ports::blob::BlobStore;
use serde_json::{Value, json};

use super::inproc::{base_env, run_cli_at, run_cli_with_env};
use super::omhl::{acme, check_data};
use super::project::Project;

pub const EVENT_COMMIT: &str = "when = { vocabulary = \"closed\", event = \"before-commit\" }\n";
pub const CHECK_TOML_MINIMAL: &str = "when = { vocabulary = \"closed\", event = \"before-commit\" }\nhow = \"Run lint.\"\nblocking = true\n";

/// Writes raw TOML `body` to `.omhl/checks/<slug>.toml` inside `project`.
pub fn write_check(project: &Project, slug: &str, body: &str) {
    let dir = project.dir().join(".omhl/checks");
    fs::create_dir_all(&dir).expect("checks dir created");
    fs::write(dir.join(format!("{slug}.toml")), body).expect("check toml written");
}

/// Runs `omhl --format json load` (with optional `--dry-run`) in process.
pub fn run_load(project: &Project, dry_run: bool) -> (ExitCode, String, String) {
    let args: &[&str] = if dry_run {
        &["--format", "json", "load", "--dry-run"]
    } else {
        &["--format", "json", "load"]
    };
    run_cli_at(project.dir(), project.xdg(), false, args, "")
}

/// Runs `omhl` in process with the real `parent_id()`, optional `git_index_file`, and optional `session`.
pub fn run_check_with_parent(
    project_dir: &Path,
    xdg: &Path,
    git_index_file: Option<&Path>,
    session: Option<&str>,
    args: &[&str],
) -> (ExitCode, String, String) {
    let mut env = base_env(xdg, false);
    env.parent_pid = std::os::unix::process::parent_id();
    env.git_index_file = git_index_file.map(Path::as_os_str);
    env.session = session.map(Into::into);
    run_cli_with_env(project_dir, &env, args, "")
}

/// Builds a mechanical check data payload (`run`, `timeout_secs: 60`, `expect: exit 0 -> passed`).
pub fn mechanical_check_data(event: &str, command: &str) -> Value {
    let mut data = check_data(event, "run check", true);
    data["run"] = json!(["sh", "-c", command]);
    data["timeout_secs"] = json!(60);
    data["expect"] = json!([{ "exit": 0, "outcome": "passed" }]);
    data
}

pub fn store_blob(project: &Project, stdout: &[u8], stderr: &[u8]) -> ByproductHash {
    let store = BlobStore::new(&project.db_path(), &acme());
    store.put(&encode(stdout, stderr)).expect("blob is stored")
}

pub fn blob_path(project: &Project, hash: &str) -> PathBuf {
    project
        .xdg()
        .join("omhl/blobs/by-db/omhl.db/acme")
        .join(&hash[..2])
        .join(hash)
}
