use crate::support;

use std::fs;
use std::path::Path;
use std::process::Command;

use ::omhl::delivery_gate::REQUIRED_EVENTS;
use ::omhl::mechanical::plan::{CheckNode, plan_run};
use ::omhl::mechanical::spec::snapshot_for;
use ::omhl::workflow::config::parse_workflow;
use hexlog::SnapshotKind;
use serde_json::{Value, json};
use support::child::{Output, omhl_json};
use support::delivery_gate::{CI_GREEN, CONFIG_LOOSENING_REVIEW, VERIFY_ANCHORING};
use support::git::{GitRepo, commit_marker, git_ok, write_executable};
use support::omhl::typed_work_item_data;
use support::project::Project;
use support::repo_checks::repo_root;
use support::sid;
use tempfile::TempDir;

const WORKFLOW_FILE: &str = ".omhl/workflow.toml";
const WORK_ITEM: &str = "work-items.w1";
const GATE_BASE_LABELS: [&str; 3] = [
    "no-open-contradiction",
    "decisions-anchored",
    "anchors-confirmed",
];

/// Roda `omhl` na raiz do repositório com o banco em `xdg`.
fn load(args: &[&str], xdg: &Path) -> Output {
    omhl_json(args).cwd(&repo_root()).xdg(xdg).run()
}

fn json_line(text: &str) -> Value {
    serde_json::from_str(text.trim_end()).expect("the line is JSON")
}

fn ok_json(output: &Output) -> Value {
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);

    json_line(&output.stdout)
}

/// Os `items` de `omhl list --type check` no banco de `xdg`.
fn checks(xdg: &Path) -> Vec<Value> {
    let listed = ok_json(&load(&["list", "--type", "check"], xdg));

    listed["items"]
        .as_array()
        .expect("items is an array")
        .clone()
}

/// Carrega os checks do repositório num banco temporário: o relatório do `load` e os checks gravados.
fn loaded_repo() -> (Value, Vec<Value>) {
    let xdg = TempDir::new().expect("data directory is created");

    let report = ok_json(&load(&["load"], xdg.path()));

    (report, checks(xdg.path()))
}

fn item_id(item: &Value) -> &str {
    item["id"].as_str().expect("the check has an id")
}

fn text_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("the value is an array")
        .iter()
        .map(|item| item.as_str().expect("the item is text").to_owned())
        .collect()
}

/// Cada arquivo TOML de uma pasta de `.omhl`, com o id formado pelo nome do arquivo.
fn folder_files(folder: &str) -> Vec<(String, toml::Table)> {
    let mut files: Vec<(String, toml::Table)> =
        fs::read_dir(repo_root().join(".omhl").join(folder))
            .expect("the folder is readable")
            .map(|entry| entry.expect("the entry is readable").path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "toml")
            })
            .map(|path| {
                let text = fs::read_to_string(&path).expect("the file is readable");
                let id = format!(
                    "{folder}.{}",
                    path.file_stem().expect("a stem").to_string_lossy()
                );

                (id, toml::from_str(&text).expect("the file is TOML"))
            })
            .collect();
    files.sort_by(|first, second| first.0.cmp(&second.0));

    assert!(!files.is_empty(), ".omhl/{folder} declares no file");

    files
}

fn folder_ids(folder: &str) -> Vec<String> {
    folder_files(folder).into_iter().map(|(id, _)| id).collect()
}

/// Só entram no plano os checks do evento que têm `run`.
fn runnable_check_ids_of_event(event: &str) -> Vec<String> {
    folder_files("checks")
        .into_iter()
        .filter(|(_, check)| {
            check["when"]["event"].as_str() == Some(event) && check.contains_key("run")
        })
        .map(|(id, _)| id)
        .collect()
}

/// Cada `after` dos arquivos de check, como o par que o `load` grava.
fn declared_after_relations() -> Vec<(String, String)> {
    let mut relations: Vec<(String, String)> = folder_files("checks")
        .into_iter()
        .flat_map(|(id, check)| {
            let after = check.get("after").and_then(toml::Value::as_array);
            let targets: Vec<String> = after
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .map(|target| target.as_str().expect("after names a check").to_owned())
                .collect();

            targets
                .into_iter()
                .map(move |target| (id.clone(), target))
                .collect::<Vec<_>>()
        })
        .collect();
    relations.sort();

    relations
}

// load e dry-run

#[test]
fn it_should_load_the_repository_checks_without_errors() {
    let xdg = TempDir::new().expect("data directory is created");

    let output = load(&["load"], xdg.path());

    let report = ok_json(&output);
    assert_eq!(output.stderr, "");
    assert_eq!(report["tenant"], json!("oh-my-hexflow"));
    assert_eq!(report["dry_run"], json!(false));
    assert_eq!(report["skipped"], json!([]));
    assert_eq!(report["warnings"], json!([]));
    assert_eq!(report["orphans"], json!([]));
    assert_eq!(report["orphan_relations"], json!([]));
}

#[test]
fn it_should_list_the_checks_and_the_guidelines_in_the_dry_run() {
    let mut expected: Vec<String> = folder_ids("checks")
        .into_iter()
        .chain(folder_ids("guidelines"))
        .collect();
    expected.sort_unstable();
    let xdg = TempDir::new().expect("data directory is created");

    let output = load(&["load", "--dry-run"], xdg.path());
    let listed = checks(xdg.path());

    let report = ok_json(&output);
    let mut created = text_list(&report["created"]);
    created.sort_unstable();

    assert_eq!(report["dry_run"], json!(true));
    assert_eq!(created, expected);
    assert_eq!(report["revised"], json!([]));
    assert_eq!(listed, Vec::<Value>::new());
}

#[test]
fn it_should_record_the_after_relations_declared_by_the_check_files() {
    let xdg = TempDir::new().expect("data directory is created");

    let report = ok_json(&load(&["load", "--dry-run"], xdg.path()));

    let mut recorded: Vec<(String, String)> = report["relations_created"]
        .as_array()
        .expect("relations_created is an array")
        .iter()
        .map(|pair| {
            (
                pair["from"].as_str().expect("from is text").to_owned(),
                pair["to"].as_str().expect("to is text").to_owned(),
            )
        })
        .collect();
    recorded.sort();

    assert_eq!(recorded, declared_after_relations());
}

// Plano e campos dos checks

#[test]
fn it_should_order_lint_after_fmt_in_the_repository_plan() {
    let (report, items) = loaded_repo();
    let nodes: Vec<CheckNode> = items
        .iter()
        .map(|item| CheckNode {
            id: sid(item_id(item)),
            data: item["data"].clone(),
            shadowed: false,
        })
        .collect();
    let after: Vec<_> = report["relations_created"]
        .as_array()
        .expect("relations_created is an array")
        .iter()
        .map(|pair| {
            (
                sid(pair["from"].as_str().expect("from is text")),
                sid(pair["to"].as_str().expect("to is text")),
            )
        })
        .collect();

    let plan = plan_run("before-commit", &nodes, &after);

    let planned: Vec<_> = plan.iter().map(|check| check.id.clone()).collect();
    let mut before_commit = runnable_check_ids_of_event("before-commit");
    before_commit.sort_unstable();
    let expected: Vec<_> = before_commit.iter().map(|id| sid(id)).collect();
    let position = |id: &str| {
        planned
            .iter()
            .position(|check| *check == sid(id))
            .expect("the check is planned")
    };

    assert_eq!(planned.len(), expected.len(), "{planned:?}");
    assert!(
        expected.iter().all(|id| planned.contains(id)),
        "{planned:?}"
    );
    assert!(
        position("checks.fmt") < position("checks.lint"),
        "{planned:?}"
    );
}

#[test]
fn it_should_store_the_event_that_each_check_file_declares() {
    let (_, items) = loaded_repo();

    let mut stored: Vec<(String, String)> = items
        .iter()
        .map(|item| {
            let event = item["data"]["when"]["event"]
                .as_str()
                .expect("the stored check has an event");

            (item_id(item).to_owned(), event.to_owned())
        })
        .collect();
    stored.sort();

    let mut declared: Vec<(String, String)> = folder_files("checks")
        .into_iter()
        .map(|(id, check)| {
            let event = check["when"]["event"]
                .as_str()
                .expect("the check file declares an event");

            (id, event.to_owned())
        })
        .collect();
    declared.sort();

    assert_eq!(stored, declared);
}

#[test]
fn it_should_declare_a_timeout_for_every_repository_check_that_runs_a_command() {
    let (_, items) = loaded_repo();

    let mut ids: Vec<&str> = items.iter().map(item_id).collect();
    ids.sort_unstable();
    let below_floor: Vec<&str> = items
        .iter()
        .filter(|item| item["data"].get("run").is_some())
        .filter(|item| {
            !item["data"]["timeout_secs"]
                .as_u64()
                .is_some_and(|n| n >= 10)
        })
        .map(item_id)
        .collect();

    assert_eq!(ids, folder_ids("checks"));
    assert_eq!(below_floor, Vec::<&str>::new());
}

#[test]
fn it_should_derive_git_tree_only_for_the_before_commit_checks() {
    let (_, items) = loaded_repo();

    let mut kinds: Vec<(&str, SnapshotKind)> = items
        .iter()
        .map(|item| (item_id(item), snapshot_for(&item["data"])))
        .collect();
    kinds.sort_unstable_by_key(|(id, _)| *id);

    let mut expected: Vec<(String, SnapshotKind)> = folder_files("checks")
        .into_iter()
        .map(|(id, check)| {
            let before_commit = check["when"]["event"].as_str() == Some("before-commit");
            let kind = if before_commit && check.contains_key("run") {
                SnapshotKind::GitTree
            } else {
                SnapshotKind::GitCommit
            };

            (id, kind)
        })
        .collect();
    expected.sort_by(|first, second| first.0.cmp(&second.0));
    let expected: Vec<(&str, SnapshotKind)> = expected
        .iter()
        .map(|(id, kind)| (id.as_str(), *kind))
        .collect();

    assert_eq!(kinds, expected);
}

#[test]
fn it_should_declare_fix_only_for_fmt_lint_and_panel_style() {
    let expected = vec![
        (
            "checks.fmt",
            json!([
                "env",
                "-u",
                "RUSTFLAGS",
                "-u",
                "RUSTC_WRAPPER",
                "-u",
                "RUSTC_WORKSPACE_WRAPPER",
                "-u",
                "CARGO_ENCODED_RUSTFLAGS",
                "-u",
                "CARGO_BUILD_RUSTFLAGS",
                "cargo",
                "fmt",
                "--all",
            ]),
        ),
        (
            "checks.lint",
            json!([
                "env",
                "-u",
                "RUSTFLAGS",
                "-u",
                "RUSTC_WRAPPER",
                "-u",
                "RUSTC_WORKSPACE_WRAPPER",
                "-u",
                "CARGO_ENCODED_RUSTFLAGS",
                "-u",
                "CARGO_BUILD_RUSTFLAGS",
                "cargo",
                "clippy",
                "--fix",
                "--allow-staged",
                "--allow-dirty",
                "--workspace",
                "--all-targets",
                "--profile",
                "checks",
                "--locked",
                "--",
                "-D",
                "warnings",
            ]),
        ),
        (
            "checks.panel-style",
            json!(["bash", "panel/scripts/commit-check.sh", "--fix"]),
        ),
    ];

    let (_, items) = loaded_repo();

    let mut actual: Vec<(&str, Value)> = items
        .iter()
        .filter_map(|item| {
            item["data"]
                .get("fix")
                .map(|fix| (item_id(item), fix.clone()))
        })
        .collect();
    actual.sort_unstable_by_key(|(id, _)| *id);
    assert_eq!(actual, expected);
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("the target directory is created");
    for entry in fs::read_dir(from).expect("the source directory is readable") {
        let entry = entry.expect("the entry is readable");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("the file is copied");
        }
    }
}

/// Projeto git temporário com a cópia do `.omhl/` deste repositório carregada: o diretório principal do repositório real só ganha o `workflow.toml` com o merge.
fn project_with_repo_config() -> Project {
    let project = Project::new("oh-my-hexflow");
    copy_dir(&repo_root().join(".omhl"), &project.dir().join(".omhl"));
    commit_marker(project.dir());
    // O workflow.toml do repositório declara a develop como integração, e o gate lê a ref local dela.
    git_ok(project.dir(), &["branch", "develop"]);
    project_output(&project, &["load"], "");

    project
}

fn project_output(project: &Project, args: &[&str], stdin: &str) -> Value {
    let output = omhl_json(args)
        .cwd(project.dir())
        .xdg(project.xdg())
        .stdin(stdin)
        .run();

    ok_json(&output)
}

/// Os ids dos checks bloqueantes de `.omhl/checks/` num evento que o gate cobra.
fn blocking_repo_check_ids() -> Vec<String> {
    folder_files("checks")
        .into_iter()
        .filter(|(_, check)| {
            let covered = check["when"]["event"]
                .as_str()
                .is_some_and(|event| REQUIRED_EVENTS.contains(&event));

            check.get("blocking") == Some(&toml::Value::Boolean(true)) && covered
        })
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn it_should_enable_ci_green_and_the_loosening_review_in_the_repository_workflow() {
    let path = repo_root().join(WORKFLOW_FILE);
    let bytes = fs::read(&path).expect("the repository workflow file is readable");

    let config = parse_workflow(&path, &bytes).expect("the repository workflow file is accepted");

    assert_eq!(
        config.native.checks.into_iter().collect::<Vec<_>>(),
        [CI_GREEN, CONFIG_LOOSENING_REVIEW]
    );
}

#[test]
fn it_should_render_the_repository_with_ci_green_without_anchoring_or_run_tests() {
    let project = project_with_repo_config();

    let render = project_output(&project, &["render"], "");

    let text = render["text"].as_str().expect("the render has a text");
    assert!(text.contains(&format!("### {CI_GREEN}\n")), "{text}");
    assert!(
        !text.contains(&format!("### {VERIFY_ANCHORING}\n")),
        "{text}"
    );
    assert!(!text.contains("checks.run-tests"), "{text}");
}

#[test]
fn it_should_require_ci_green_and_the_blocking_repository_checks_in_the_gate() {
    let project = project_with_repo_config();
    let work_item = json!({ "items": [{ "body": {
        "kind": "node", "id": WORK_ITEM, "type": "work-item", "data": typed_work_item_data("t"),
    } }] });
    project_output(&project, &["append"], &work_item.to_string());

    let gate = project_output(&project, &["gate-delivery", WORK_ITEM], "");

    let mut required: Vec<&str> = gate["questions"]
        .as_array()
        .expect("the gate lists its questions")
        .iter()
        .map(|question| question["label"].as_str().expect("a label"))
        .filter(|label| !GATE_BASE_LABELS.contains(label))
        .filter(|label| !label.starts_with("spec-digest-match:"))
        .collect();
    required.sort_unstable();
    let mut expected = blocking_repo_check_ids();
    expected.push(CI_GREEN.to_owned());
    // Without --base the review counts as required.
    expected.push(CONFIG_LOOSENING_REVIEW.to_owned());
    expected.sort_unstable();
    assert_eq!(required, expected);
}

#[test]
fn it_should_run_panel_commit_check_script_according_to_mode_and_changes() {
    #[derive(Clone, Copy)]
    enum Case {
        FixWithPanelChange,
        FixFirstFails,
        FixSecondFails,
        FixThirdFails,
        FixNoPanelChange,
        DefaultCheckMode,
        UnknownArgument,
    }

    let script_path = repo_root().join("panel/scripts/commit-check.sh");
    for case in [
        Case::FixWithPanelChange,
        Case::FixFirstFails,
        Case::FixSecondFails,
        Case::FixThirdFails,
        Case::FixNoPanelChange,
        Case::DefaultCheckMode,
        Case::UnknownArgument,
    ] {
        let repo = GitRepo::init();
        repo.write("panel/.node-version", "22.14.0\n");
        fs::create_dir_all(repo.path().join("panel/node_modules")).expect("node_modules dir");
        repo.write("panel/node_modules/.keep", "");
        repo.commit_all("init panel");
        let bin_dir = TempDir::new().expect("fake bin dir");
        write_executable(
            &bin_dir.path().join("node"),
            "#!/bin/sh\nif [ \"$1\" = \"-p\" ]; then printf '22.14.0\\n'; exit 0; fi\nexit 1\n",
        );
        write_executable(
            &bin_dir.path().join("npm"),
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$FAKE_LOG\"\nif [ -n \"${FAKE_FAIL_ON:-}\" ] && printf '%s' \"$*\" | grep -q -- \"$FAKE_FAIL_ON\"; then\n  printf 'edited-before-fail\\n' > panel/src/app.ts\n  exit 1\nfi\nexit 0\n",
        );
        let log_path = bin_dir.path().join("npm.log");
        match case {
            Case::FixWithPanelChange
            | Case::FixFirstFails
            | Case::FixSecondFails
            | Case::FixThirdFails
            | Case::DefaultCheckMode => {
                repo.write("panel/src/app.ts", "export const x = 1;\n");
            }
            Case::FixNoPanelChange => {
                repo.write("other.txt", "outside panel\n");
            }
            Case::UnknownArgument => {}
        }
        let path_env = format!(
            "{}:{}",
            bin_dir.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut cmd = Command::new("bash");
        cmd.arg(&script_path)
            .current_dir(repo.path())
            .env("PATH", path_env)
            .env("FAKE_LOG", &log_path);
        match case {
            Case::FixWithPanelChange | Case::FixNoPanelChange => {
                cmd.arg("--fix");
            }
            Case::FixFirstFails => {
                cmd.arg("--fix").env("FAKE_FAIL_ON", "run lint -- --fix");
            }
            Case::FixSecondFails => {
                cmd.arg("--fix").env("FAKE_FAIL_ON", "lint:css");
            }
            Case::FixThirdFails => {
                cmd.arg("--fix").env("FAKE_FAIL_ON", "run format");
            }
            Case::DefaultCheckMode => {}
            Case::UnknownArgument => {
                cmd.arg("--bogus");
            }
        }

        let output = cmd.output().expect("commit-check.sh runs");

        let logged = fs::read_to_string(&log_path).unwrap_or_default();
        let lines: Vec<&str> = logged.lines().collect();
        match case {
            Case::FixWithPanelChange => {
                assert_eq!(
                    output.status.code(),
                    Some(0),
                    "stderr: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(
                    lines,
                    vec![
                        "--prefix panel run lint -- --fix",
                        "--prefix panel run lint:css -- --fix",
                        "--prefix panel run format",
                    ]
                );
            }
            Case::FixFirstFails => {
                assert_eq!(output.status.code(), Some(1));
                assert_eq!(lines, vec!["--prefix panel run lint -- --fix"]);
                assert_eq!(
                    fs::read_to_string(repo.path().join("panel/src/app.ts")).expect("app.ts read"),
                    "edited-before-fail\n"
                );
            }
            Case::FixSecondFails => {
                assert_eq!(output.status.code(), Some(1));
                assert_eq!(
                    lines,
                    vec![
                        "--prefix panel run lint -- --fix",
                        "--prefix panel run lint:css -- --fix",
                    ]
                );
                assert_eq!(
                    fs::read_to_string(repo.path().join("panel/src/app.ts")).expect("app.ts read"),
                    "edited-before-fail\n"
                );
            }
            Case::FixThirdFails => {
                assert_eq!(output.status.code(), Some(1));
                assert_eq!(
                    lines,
                    vec![
                        "--prefix panel run lint -- --fix",
                        "--prefix panel run lint:css -- --fix",
                        "--prefix panel run format",
                    ]
                );
                assert_eq!(
                    fs::read_to_string(repo.path().join("panel/src/app.ts")).expect("app.ts read"),
                    "edited-before-fail\n"
                );
            }
            Case::FixNoPanelChange => {
                assert_eq!(output.status.code(), Some(0));
                assert!(lines.is_empty(), "unexpected npm calls: {lines:?}");
            }
            Case::DefaultCheckMode => {
                assert_eq!(output.status.code(), Some(0));
                assert_eq!(lines, vec!["--prefix panel run check"]);
            }
            Case::UnknownArgument => {
                assert_eq!(output.status.code(), Some(2));
                assert!(lines.is_empty(), "unexpected npm calls: {lines:?}");
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert!(stderr.contains("Unknown argument: --bogus"), "{stderr}");
            }
        }
    }
}
