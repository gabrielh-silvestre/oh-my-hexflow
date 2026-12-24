use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::support::git::{git_ok, write_executable};
use crate::support::setup::{
    Machine, REQUEST_PATH, TENANT, done, error, error_code, request, tree, write,
};

const CONFIGURED: &str =
    "this project is already set up; its records live on the machine that ran the setup";

fn init(folder: &Path, branch: &str) {
    fs::create_dir_all(folder).expect("create the folder");
    git_ok(folder, &["init", "-q", "-b", branch]);
}

fn commit_one_file(folder: &Path) {
    write(folder, "README.md", "hello\n");
    git_ok(folder, &["add", "-A"]);
    git_ok(folder, &["commit", "-q", "-m", "first"]);
}

type Build = fn(&Path);
type Arrange = fn(&Machine, &Path);

#[test]
fn it_should_answer_new_for_a_missing_folder_and_create_nothing() {
    let machine = Machine::new();
    let folder = machine.folder("p");

    let answers = [
        done(&machine.check(&folder, TENANT)),
        done(&machine.check(&folder, TENANT)),
    ];

    let expected = json!({
        "state": "new",
        "folder": folder,
        "tenant": TENANT,
        "user_name": "Ana",
        "gitignore": false,
        "hidden": [],
    });
    assert_eq!(answers, [expected.clone(), expected]);
    assert!(!folder.exists());
    assert!(!machine.database().exists());
}

#[test]
fn it_should_not_create_the_tenant_in_an_existing_database() {
    let machine = Machine::new();
    machine.set_up(&machine.folder("other"), &request());

    let first = done(&machine.check(&machine.folder("p"), "second"));
    let second = done(&machine.check(&machine.folder("p"), "second"));

    assert_eq!(first["state"], "new");
    assert_eq!(second["state"], "new");
}

#[test]
fn it_should_refuse_a_folder_whose_parent_is_missing() {
    let machine = Machine::new();
    let folder = machine.folder("missing").join("p");

    let outputs = [
        machine.check(&folder, TENANT),
        machine.setup(&folder, &request().to_string()),
    ];

    for output in &outputs {
        assert_eq!(error_code(output), "setup-parent-missing");
    }
    assert!(!machine.folder("missing").exists());
    assert!(!machine.database().exists());
}

#[test]
fn it_should_report_the_hidden_entries_and_the_gitignore_of_a_new_folder() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    for name in [
        ".gitignore",
        ".gitattributes",
        "README.md",
        "LICENSE",
        ".env",
    ] {
        write(&folder, name, "x\n");
    }
    write(&folder, ".omc/state.json", "{}");
    init(&folder, "main");

    let mut answer = done(&machine.check(&folder, TENANT));

    let hidden = answer["hidden"].as_array_mut().expect("hidden is a list");
    hidden.sort_by_key(|entry| entry.to_string());
    assert_eq!(answer["state"], "new");
    assert_eq!(answer["gitignore"], true);
    assert_eq!(answer["hidden"], json!([".env", ".omc"]));
}

#[test]
fn it_should_accept_every_folder_that_holds_nothing_of_a_project() {
    let builds: [(&str, Build); 8] = [
        ("empty", |folder| {
            fs::create_dir(folder).expect("create");
        }),
        ("allowed files", |folder| {
            for name in [
                "README",
                "README.md",
                "LICENSE-MIT",
                ".gitignore",
                ".gitattributes",
            ] {
                write(folder, name, "x\n");
            }
        }),
        ("hidden entries only", |folder| {
            write(folder, ".omc/x", "x");
            write(folder, ".claude/settings.json", "{}");
        }),
        ("repository without commits", |folder| init(folder, "trunk")),
        ("repository with commits on main", |folder| {
            init(folder, "main");
            commit_one_file(folder);
        }),
        ("notes folder with a gitignore", |folder| {
            write(folder, ".omhl/notes/.gitignore", "anything at all\n");
        }),
        ("empty notes folder", |folder| {
            fs::create_dir_all(folder.join(".omhl/notes")).expect("create");
        }),
        ("notes folder with temporary files", |folder| {
            write(folder, ".omhl/notes/.gitignore", "*\n");
            write(
                folder,
                ".omhl/notes/.omhl-4242-1798087815821322047.tmp",
                "{\"ten",
            );
            write(folder, ".omhl/notes/.omhl-4242-1798087815869737482.tmp", "");
        }),
    ];

    for (name, build) in builds {
        let machine = Machine::new();
        let folder = machine.folder("p");
        build(&folder);
        let before = tree(&folder);

        let answer = done(&machine.check(&folder, TENANT));

        assert_eq!(answer["state"], "new", "{name}");
        assert_eq!(tree(&folder), before, "{name}");
    }
}

#[test]
fn it_should_refuse_a_folder_that_is_not_new_and_name_what_it_found() {
    let builds: [(&str, Build, &str); 8] = [
        (
            "source file",
            |folder| write(folder, "main.rs", "fn main() {}"),
            "main.rs",
        ),
        (
            "source folder",
            |folder| write(folder, "src/lib.rs", ""),
            "src",
        ),
        (
            "foreign omhl folder",
            |folder| write(folder, ".omhl/workflow.toml", "version = 1\n"),
            ".omhl",
        ),
        (
            "extra file in the notes",
            |folder| write(folder, ".omhl/notes/todo.md", "x"),
            ".omhl",
        ),
        (
            "commits on another branch",
            |folder| {
                init(folder, "trunk");
                commit_one_file(folder);
            },
            "trunk",
        ),
        (
            "detached head",
            |folder| {
                init(folder, "main");
                commit_one_file(folder);
                git_ok(folder, &["checkout", "-q", "--detach"]);
            },
            "detached",
        ),
        (
            "not a folder",
            |folder| fs::write(folder, "x").expect("write"),
            "",
        ),
        (
            "allowed and forbidden together",
            |folder| {
                write(folder, "README.md", "x");
                write(folder, "notes.txt", "x");
            },
            "notes.txt",
        ),
    ];

    for (name, build, found) in builds {
        let machine = Machine::new();
        let folder = machine.folder("p");
        build(&folder);
        let before = tree(&folder);

        let outputs = [
            machine.check(&folder, TENANT),
            machine.setup(&folder, &request().to_string()),
        ];

        for output in &outputs {
            let refusal = error(output);
            assert_eq!(refusal["code"], "setup-folder-not-new", "{name}");
            let listed = refusal["details"][0]["context"]["found"].to_string();
            assert!(listed.contains(found), "{name}: {listed}");
        }
        assert_eq!(tree(&folder), before, "{name}");
        assert!(!machine.database().exists(), "{name}");
    }
}

/// A repository of someone else, with one commit on main.
fn repository(outside: &Path) {
    init(outside, "main");
    commit_one_file(outside);
}

fn store_request(folder: &Path) {
    write(folder, ".omhl/notes/.gitignore", "*\n");
    write(folder, REQUEST_PATH, &request().to_string());
}

#[test]
fn it_should_refuse_a_link_or_a_redirected_git_without_touching_what_is_outside() {
    type Plant = fn(&Path, &Path);
    let builds: [(&str, Plant, &str); 5] = [
        (
            "omhl folder is a link",
            |folder, outside| {
                write(outside, "notes/setup-request.json", &request().to_string());
                symlink(outside, folder.join(".omhl")).expect("link");
            },
            ".omhl",
        ),
        (
            "notes folder is a link",
            |folder, outside| {
                write(outside, "setup-request.json", &request().to_string());
                fs::create_dir(folder.join(".omhl")).expect("create");
                symlink(outside, folder.join(".omhl/notes")).expect("link");
            },
            ".omhl/notes",
        ),
        (
            "plans folder is a link",
            |folder, outside| {
                store_request(folder);
                symlink(outside, folder.join(".omhl/plans")).expect("link");
            },
            ".omhl/plans",
        ),
        (
            "git is a link",
            |folder, outside| {
                repository(outside);
                symlink(outside.join(".git"), folder.join(".git")).expect("link");
            },
            ".git",
        ),
        (
            "git points elsewhere",
            |folder, outside| {
                repository(outside);
                let pointer = format!("gitdir: {}\n", outside.join(".git").display());
                write(folder, ".git", &pointer);
            },
            ".git",
        ),
    ];

    for (name, plant, found) in builds {
        let machine = Machine::new();
        let folder = machine.folder("p");
        let outside = machine.folder("outside");
        fs::create_dir(&folder).expect("create");
        fs::create_dir(&outside).expect("create");
        plant(&folder, &outside);
        let before = tree(&machine.work());

        let outputs = [
            machine.check(&folder, TENANT),
            machine.setup(&folder, &request().to_string()),
            machine.setup(&folder, ""),
        ];

        for output in &outputs {
            let refusal = error(output);
            assert_eq!(refusal["code"], "setup-folder-not-new", "{name}");
            assert_eq!(
                refusal["details"][0]["context"]["found"],
                json!([found]),
                "{name}"
            );
        }
        assert_eq!(tree(&machine.work()), before, "{name}");
        assert!(!machine.database().exists(), "{name}");
    }
}

#[test]
fn it_should_refuse_a_file_given_with_a_trailing_slash() {
    let machine = Machine::new();
    let file = machine.folder("p");
    fs::write(&file, "x").expect("write");
    let given = file.join("");
    assert!(given.to_str().expect("utf-8").ends_with('/'));

    let outputs = [
        machine.check(&given, TENANT),
        machine.setup(&given, &request().to_string()),
    ];

    for output in &outputs {
        let refusal = error(output);
        assert_eq!(refusal["code"], "setup-folder-not-new");
        assert_eq!(
            refusal["details"][0]["context"]["found"],
            json!(["the path is not a folder"])
        );
    }
    assert_eq!(fs::read_to_string(&file).expect("read"), "x");
    assert!(!machine.database().exists());
}

#[test]
fn it_should_answer_resume_without_looking_at_the_name_or_the_content() {
    let machine = Machine::new();
    machine.set_up(&machine.folder("other"), &request());
    let folder = machine.folder("p");
    write(&folder, REQUEST_PATH, &request().to_string());
    write(&folder, "main.rs", "");

    let answer = done(&machine.check(&folder, TENANT));

    assert_eq!(answer, json!({ "state": "resume", "folder": folder }));
}

#[test]
fn it_should_answer_configured_for_a_finished_project_and_its_clone_changing_nothing() {
    let machine = Machine::new();
    let finished = machine.folder("p");
    machine.set_up(&finished, &request());
    let clone = machine.folder("clone");
    git_ok(
        &machine.work(),
        &["clone", "-q", finished.to_str().expect("utf-8"), "clone"],
    );
    let records = machine.records(&finished);

    for folder in [&finished, &clone] {
        let before = tree(folder);

        let answers = [
            done(&machine.check(folder, TENANT)),
            done(&machine.setup(folder, "")),
            done(&machine.setup(folder, &request().to_string())),
            done(&machine.setup(folder, "not even json")),
        ];

        let expected = json!({ "state": "configured", "folder": folder, "message": CONFIGURED });
        assert_eq!(
            answers,
            [
                expected.clone(),
                expected.clone(),
                expected.clone(),
                expected
            ]
        );
        assert_eq!(tree(folder), before);
    }
    assert_eq!(machine.records(&finished), records);
}

#[test]
fn it_should_not_take_the_marker_of_a_parent_folder_as_configured() {
    let machine = Machine::new();
    write(
        &machine.work(),
        ".omhl.toml",
        "version = 1\ntenant = \"outer\"\n",
    );

    let answer = done(&machine.check(&machine.folder("p"), TENANT));

    assert_eq!(answer["state"], "new");
}

#[test]
fn it_should_refuse_a_taken_tenant_and_keep_its_records() {
    let machine = Machine::new();
    let first = machine.folder("first");
    machine.set_up(&first, &request());
    let records = machine.records(&first);
    let folder = machine.folder("p");

    let outputs = [
        machine.check(&folder, TENANT),
        machine.setup(&folder, &request().to_string()),
    ];

    for output in &outputs {
        assert_eq!(error_code(output), "setup-tenant-taken");
    }
    assert!(!folder.exists());
    assert_eq!(machine.records(&first), records);
}

#[test]
fn it_should_refuse_a_name_the_marker_would_not_accept() {
    let long = "a".repeat(64);
    let names = [
        "My-Project",
        "my project",
        "-project",
        "a_b",
        "",
        long.as_str(),
    ];
    let machine = Machine::new();
    let folder = machine.folder("p");

    for name in names {
        let mut asked = request();
        asked["tenant"] = Value::from(name);

        let outputs = [
            machine.check(&folder, name),
            machine.setup(&folder, &asked.to_string()),
        ];

        for output in &outputs {
            assert_eq!(error_code(output), "setup-tenant-invalid", "{name:?}");
        }
        assert!(!folder.exists(), "{name:?}");
    }
    assert!(!machine.database().exists());
}

#[test]
fn it_should_not_count_a_tenant_it_cannot_read_as_free() {
    let machine = Machine::new();
    write(
        &machine.data(),
        "omhl/omhl.db",
        &"not a database ".repeat(100),
    );

    let output = machine.check(&machine.folder("p"), TENANT);

    assert_eq!(error_code(&output), "STORE_ERROR");
}

#[test]
fn it_should_read_the_tenant_from_the_database_of_the_db_option() {
    let machine = Machine::new();
    let database = machine.home().join("elsewhere.db");
    let database = database.to_str().expect("utf-8");
    let first = machine.folder("first");
    done(
        &machine
            .omhl(&[
                "--db",
                database,
                "--format",
                "json",
                "setup",
                first.to_str().expect("utf-8"),
            ])
            .stdin(request().to_string())
            .run(),
    );
    let folder = machine.folder("p");
    let flag = format!("--check={TENANT}");

    let there = machine
        .omhl(&[
            "setup",
            folder.to_str().expect("utf-8"),
            &flag,
            "--db",
            database,
            "--format",
            "json",
        ])
        .run();
    let here = done(&machine.check(&folder, TENANT));

    assert_eq!(error_code(&there), "setup-tenant-taken");
    assert_eq!(here["state"], "new");
}

/// What makes the machine or the folder refuse a setup, and the code it refuses with.
fn refusals() -> [(&'static str, Arrange, &'static str); 6] {
    fn hooks_folder(machine: &Machine) -> PathBuf {
        machine.home().join("my-hooks")
    }

    [
        (
            "no user.name",
            |machine, _| machine.write_gitconfig("[user]\n\temail = a@b.c\n"),
            "setup-identity-missing",
        ),
        (
            "no user.email",
            |machine, _| machine.write_gitconfig("[user]\n\tname = Ana\n"),
            "setup-identity-missing",
        ),
        (
            "global hooks path",
            |machine, _| {
                let hooks = hooks_folder(machine);
                machine.add_gitconfig(&format!("[core]\n\thooksPath = {}\n", hooks.display()));
            },
            "hooks-path-conflict",
        ),
        (
            "local hooks path",
            |machine, folder| {
                init(folder, "main");
                let hooks = hooks_folder(machine);
                git_ok(
                    folder,
                    &["config", "core.hooksPath", hooks.to_str().expect("utf-8")],
                );
            },
            "hooks-path-conflict",
        ),
        (
            "foreign hook",
            |_, folder| {
                init(folder, "main");
                write_executable(&folder.join(".git/hooks/pre-commit"), "#!/bin/sh\nexit 0\n");
            },
            "hooks-existing",
        ),
        (
            "foreign hook before push",
            |_, folder| {
                init(folder, "main");
                write_executable(&folder.join(".git/hooks/pre-push"), "#!/bin/sh\nexit 0\n");
            },
            "hooks-existing",
        ),
    ]
}

#[test]
fn it_should_refuse_identity_and_foreign_hooks_before_the_first_write() {
    for has_database in [false, true] {
        for (name, arrange, code) in refusals() {
            let machine = Machine::new();
            if has_database {
                let mut other = request();
                other["tenant"] = Value::from("another");
                machine.set_up(&machine.folder("other"), &other);
            }
            let folder = machine.folder("p");
            fs::create_dir(&folder).expect("create");
            arrange(&machine, &folder);
            let before = tree(&folder);
            let data = tree(&machine.data());

            let outputs = [
                machine.check(&folder, TENANT),
                machine.setup(&folder, &request().to_string()),
            ];

            for output in &outputs {
                assert_eq!(error_code(output), code, "{name}, database {has_database}");
            }
            assert_eq!(tree(&folder), before, "{name}");
            assert_eq!(machine.database().exists(), has_database, "{name}");
            if !has_database {
                assert_eq!(tree(&machine.data()).len(), data.len(), "{name}");
            }
            let free = machine.folder("free");
            machine.write_gitconfig("[user]\n\tname = Ana\n\temail = a@b.c\n");
            assert_eq!(
                done(&machine.check(&free, TENANT))["state"],
                "new",
                "{name}"
            );
        }
    }
}

#[test]
fn it_should_refuse_when_git_cannot_be_run() {
    let machine = Machine::new();
    let empty = machine.home().join("no-git");
    fs::create_dir(&empty).expect("create");
    let folder = machine.folder("p");
    let flag = format!("--check={TENANT}");

    let output = machine
        .omhl(&[
            "--format",
            "json",
            "setup",
            folder.to_str().expect("utf-8"),
            &flag,
        ])
        .env("PATH", &empty)
        .run();

    assert_eq!(error_code(&output), "probe-failed");
}

#[test]
fn it_should_read_identity_and_hooks_outside_the_parent_repository() {
    let machine = Machine::new();
    let parent = machine.folder("parent");
    init(&parent, "main");
    write_executable(&parent.join(".git/hooks/pre-commit"), "#!/bin/sh\nexit 1\n");
    git_ok(&parent, &["config", "core.hooksPath", "/nowhere"]);
    let folder = parent.join("p");

    let answer = done(&machine.check(&folder, TENANT));

    assert_eq!(answer["state"], "new");
}

#[test]
fn it_should_not_take_the_identity_of_the_parent_repository() {
    let machine = Machine::new();
    machine.write_gitconfig("");
    let parent = machine.folder("parent");
    init(&parent, "main");
    git_ok(&parent, &["config", "user.name", "Parent"]);
    git_ok(&parent, &["config", "user.email", "parent@example.com"]);
    let folder = parent.join("p");
    let before = tree(&parent);

    let outputs = [
        machine.check(&folder, TENANT),
        machine.setup(&folder, &request().to_string()),
    ];

    for output in &outputs {
        assert_eq!(error_code(output), "setup-identity-missing");
    }
    assert_eq!(tree(&parent), before);
    assert!(!machine.database().exists());
}
