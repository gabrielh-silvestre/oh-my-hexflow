use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::ExitCode;

use ::omhl::project::Env;
use serde_json::json;
use tempfile::TempDir;

use crate::support::hook::json_line;
use crate::support::inproc::{base_env, run_cli_at, run_cli_with_env};
use crate::support::project::{Project, database_exists};

#[test]
fn it_should_walk_up_from_project_dir_subdir_to_find_the_marker() {
    let project = Project::new("acme");
    let subdir = project.dir().join("nested").join("deep");
    fs::create_dir_all(&subdir).expect("create subdir");

    let (code, stdout, stderr) = run_cli_at(
        &subdir,
        project.xdg(),
        false,
        &["list", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(json_line(&stdout), json!({ "items": [] }));
    assert!(database_exists(project.xdg()));
}

#[test]
fn it_should_refuse_a_missing_project_dir_without_creating_the_database() {
    let temp = TempDir::new().expect("create tempdir");
    let parent = temp.path().join("parent");
    fs::create_dir_all(&parent).expect("create parent");
    let missing = parent.join("does-not-exist");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) =
        run_cli_at(&missing, &xdg, false, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-project-dir",
                "message": "the project directory does not exist",
                "details": [],
            }
        })
    );
    assert!(!database_exists(&xdg));
    assert_eq!(fs::read_dir(&parent).expect("read parent").count(), 0);
}

#[test]
fn it_should_refuse_project_dir_pointing_to_a_file() {
    let temp = TempDir::new().expect("create tempdir");
    let file = temp.path().join("regular-file");
    fs::write(&file, "content").expect("write file");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) = run_cli_at(&file, &xdg, false, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    let payload = json_line(&stderr);
    assert_eq!(payload["error"]["code"], json!("invalid-marker"));
    assert_eq!(payload["error"]["details"], json!([]));
    assert!(
        payload["error"]["message"]
            .as_str()
            .expect("error message")
            .starts_with(&format!("{}: ", file.join(".omhl.toml").display()))
    );
    assert!(!database_exists(&xdg));
}

#[test]
fn it_should_refuse_project_dir_below_a_regular_file() {
    let temp = TempDir::new().expect("create tempdir");
    let file = temp.path().join("regular-file");
    fs::write(&file, "content").expect("write file");
    let below = file.join("child");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) = run_cli_at(&below, &xdg, false, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    let payload = json_line(&stderr);
    assert_eq!(payload["error"]["code"], json!("invalid-marker"));
    assert_eq!(payload["error"]["details"], json!([]));
    assert!(
        payload["error"]["message"]
            .as_str()
            .expect("error message")
            .starts_with(&format!("{}: ", below.join(".omhl.toml").display()))
    );
    assert!(!database_exists(&xdg));
}

#[test]
fn it_should_refuse_when_no_marker_exists_in_project_dir_or_ancestors() {
    let temp = TempDir::new().expect("create tempdir");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) =
        run_cli_at(temp.path(), &xdg, false, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "no-marker",
                "message": "no .omhl.toml found in the project directory or any parent; a branch older than the marker needs a rebase onto main",
                "details": [],
            }
        })
    );
    assert!(!database_exists(&xdg));
}

#[test]
fn it_should_refuse_a_marker_that_is_a_symlink() {
    let temp = TempDir::new().expect("create tempdir");
    let target = temp.path().join("real-marker.toml");
    fs::write(&target, "version = 1\ntenant = \"acme\"\n").expect("write target");
    let marker = temp.path().join(".omhl.toml");
    symlink(&target, &marker).expect("create symlink marker");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) =
        run_cli_at(temp.path(), &xdg, false, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-marker",
                "message": format!("{}: marker is not a regular file", marker.display()),
                "details": [],
            }
        })
    );
    assert!(!database_exists(&xdg));
}

#[test]
fn it_should_refuse_a_marker_with_an_unknown_key_as_invalid_marker() {
    let temp = TempDir::new().expect("create tempdir");
    let marker = temp.path().join(".omhl.toml");
    fs::write(&marker, "version = 1\ntenant = \"acme\"\nextra = true\n")
        .expect("write invalid marker");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) =
        run_cli_at(temp.path(), &xdg, false, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-marker",
                "message": format!("{}: unknown key `extra`", marker.display()),
                "details": [],
            }
        })
    );
    assert!(!database_exists(&xdg));
}

#[test]
fn it_should_refuse_a_marker_that_is_not_valid_utf8_as_invalid_marker() {
    let temp = TempDir::new().expect("create tempdir");
    let marker = temp.path().join(".omhl.toml");
    fs::write(&marker, [0xff, 0xfe]).expect("write non-utf8 marker");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) =
        run_cli_at(temp.path(), &xdg, false, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-marker",
                "message": format!(
                    "{}: invalid utf-8 sequence of 1 bytes from index 0",
                    marker.display()
                ),
                "details": [],
            }
        })
    );
    assert!(!database_exists(&xdg));
}

#[test]
fn it_should_refuse_a_marker_with_wrong_field_types_as_invalid_marker() {
    let temp = TempDir::new().expect("create tempdir");
    let marker = temp.path().join(".omhl.toml");
    fs::write(&marker, "version = \"1\"\ntenant = \"acme\"\n").expect("write mistyped marker");
    let xdg = temp.path().join("xdg");

    let (code, stdout, stderr) =
        run_cli_at(temp.path(), &xdg, false, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-marker",
                "message": format!(
                    "{}: needs an integer version and a string tenant",
                    marker.display()
                ),
                "details": [],
            }
        })
    );
    assert!(!database_exists(&xdg));
}

#[test]
fn it_should_resolve_db_under_home_when_xdg_data_home_is_relative() {
    let project = Project::new("acme");
    let home = TempDir::new().expect("create home");
    let env = Env {
        xdg_data_home: Some(std::ffi::OsStr::new("relative/xdg")),
        home: Some(home.path().as_os_str()),
        ..base_env(project.xdg(), false)
    };

    let (code, _stdout, stderr) =
        run_cli_with_env(project.dir(), &env, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(home.path().join(".local/share/omhl/omhl.db").exists());
}

#[test]
fn it_should_refuse_when_neither_xdg_data_home_nor_home_is_set() {
    let project = Project::new("acme");
    let env = Env {
        xdg_data_home: None,
        home: None,
        ..base_env(project.xdg(), false)
    };

    let (code, stdout, stderr) =
        run_cli_with_env(project.dir(), &env, &["list", "--format", "json"], "");

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "no-database-path",
                "message": "cannot locate the database: set HOME or XDG_DATA_HOME, or pass --db",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_direct_db_flag_inside_the_project() {
    let project = Project::new("acme");
    let inner_db = project.dir().join(".omhl").join("omhl.db");
    let inner_db_str = inner_db.to_string_lossy().into_owned();

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--db", &inner_db_str, "list", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "db-inside-project",
                "message": "the database folder is inside the project; its blobs/ folder would dirty the attested tree",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_refuse_db_pointing_to_an_existing_directory() {
    let project = Project::new("acme");
    let temp = TempDir::new().expect("create tempdir");
    let db_dir = temp.path().join("existing-dir");
    fs::create_dir_all(&db_dir).expect("create db dir");
    let db_dir_str = db_dir.to_string_lossy().into_owned();

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--db", &db_dir_str, "list", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    let payload = json_line(&stderr);
    assert_eq!(payload["error"]["code"], json!("database-file"));
    assert_eq!(payload["error"]["details"], json!([]));
    assert!(
        payload["error"]["message"]
            .as_str()
            .expect("error message")
            .starts_with(&format!("{}: ", db_dir.display()))
    );
}

#[test]
fn it_should_refuse_db_with_an_uncreatable_parent_directory() {
    let project = Project::new("acme");
    let temp = TempDir::new().expect("create tempdir");
    let blocker = temp.path().join("not-a-dir");
    fs::write(&blocker, "blocker").expect("write blocker file");
    let db_path = blocker.join("omhl.db");
    let db_str = db_path.to_string_lossy().into_owned();

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--db", &db_str, "list", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "database-file",
                "message": "the database path cannot be resolved",
                "details": [],
            }
        })
    );
}

#[test]
fn it_should_create_the_db_file_with_0600_inside_a_0700_parent() {
    let project = Project::new("acme");

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["list", "--format", "json"],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    let parent_mode = fs::metadata(project.xdg().join("omhl"))
        .expect("parent metadata")
        .permissions()
        .mode()
        & 0o777;
    let db_mode = fs::metadata(project.xdg().join("omhl/omhl.db"))
        .expect("db metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(parent_mode, 0o700);
    assert_eq!(db_mode, 0o600);
}
