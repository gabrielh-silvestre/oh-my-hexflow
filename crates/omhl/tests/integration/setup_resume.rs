use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::support::git::git_ok;
use crate::support::setup::{
    GUIDELINE, Machine, PLAN_PATH, PRODUCT, REQUEST_PATH, STACK, WORK_ITEM, assert_set_up,
    committed, done, error, error_code, has_commit, local_hooks_path, request, set_mode, staged,
    tree, write,
};

type Build = fn(&Path);

/// Stops a run at the commit and removes the results of the steps after the one kept.
struct Stopped {
    machine: Machine,
    folder: PathBuf,
}

impl Stopped {
    fn at_commit() -> Stopped {
        let machine = Machine::new();
        let folder = machine.folder("p");
        machine.stopped_at_commit(&folder, &request());

        Stopped { machine, folder }
    }

    fn remove(&self, results: &[&str]) {
        for result in results {
            let path = self.folder.join(result);
            if path.is_dir() {
                fs::remove_dir_all(&path).expect(result);
            } else {
                fs::remove_file(&path).expect(result);
            }
        }
    }

    fn exists(&self, rel: &str) -> bool {
        self.folder.join(rel).exists()
    }

    fn assert_resumes_to_the_end(&self) {
        assert!(self.exists(REQUEST_PATH), "the request is stored");

        let answer = done(&self.machine.setup(&self.folder, " \n"));

        assert_eq!(answer["resumed"], true);
        assert_set_up(&self.machine, &self.folder, &request());
    }
}

#[test]
fn it_should_resume_after_storing_the_request_without_a_tenant() {
    let stopped = Stopped::at_commit();
    stopped.remove(&[
        ".omhl.toml",
        ".omhl/workflow.toml",
        ".gitignore",
        ".omhl/plans",
        ".git",
    ]);
    fs::remove_dir_all(stopped.machine.data()).expect("remove the database");
    fs::create_dir(stopped.machine.data()).expect("create");
    assert!(!stopped.machine.database().exists());
    assert!(!stopped.exists(".omhl.toml"));

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_resume_after_creating_the_tenant() {
    let stopped = Stopped::at_commit();
    stopped.remove(&[
        ".omhl.toml",
        ".omhl/workflow.toml",
        ".gitignore",
        ".omhl/plans",
        ".git",
    ]);
    assert!(stopped.machine.database().exists());
    assert!(!stopped.exists(".omhl.toml"));

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_resume_after_writing_the_marker() {
    let stopped = Stopped::at_commit();
    stopped.remove(&[".omhl/workflow.toml", ".gitignore", ".omhl/plans", ".git"]);
    assert!(stopped.exists(".omhl.toml"));
    assert!(!stopped.exists(".omhl/workflow.toml"));

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_resume_after_writing_the_workflow() {
    let stopped = Stopped::at_commit();
    stopped.remove(&[".gitignore", ".omhl/plans", ".git"]);
    assert!(stopped.exists(".omhl/workflow.toml"));
    assert!(!stopped.exists(".gitignore"));

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_resume_after_writing_the_gitignore() {
    let stopped = Stopped::at_commit();
    stopped.remove(&[".omhl/plans", ".git"]);
    assert!(stopped.exists(".gitignore"));
    assert!(!stopped.exists(PLAN_PATH));

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_resume_after_writing_the_plan() {
    let stopped = Stopped::at_commit();
    stopped.remove(&[".git"]);
    assert!(stopped.exists(PLAN_PATH));
    assert!(!stopped.exists(".git"));

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_resume_after_creating_the_repository() {
    let stopped = Stopped::at_commit();
    stopped.remove(&[".git/index"]);
    assert_eq!(staged(&stopped.folder), Vec::<String>::new());
    assert!(!has_commit(&stopped.folder));

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_commit_files_that_were_staged_and_never_committed() {
    let stopped = Stopped::at_commit();
    assert!(staged(&stopped.folder).contains(&".omhl.toml".to_owned()));
    assert!(!has_commit(&stopped.folder));

    stopped.assert_resumes_to_the_end();
}

/// A commit made and no hooks: the hooks folder of the user is a file, so the install fails.
fn stopped_after_commit() -> Stopped {
    let stopped = Stopped::at_commit();
    let hooks = stopped.machine.data().join("omhl/hooks");
    write(&stopped.machine.data(), "omhl/hooks", "not a folder");

    let output = stopped.machine.setup(&stopped.folder, "");

    assert_eq!(error_code(&output), "hooks-dir-unwritable");
    fs::remove_file(hooks).expect("remove the blocker");
    assert!(has_commit(&stopped.folder));
    assert_eq!(local_hooks_path(&stopped.folder), None);
    assert_eq!(
        stopped.machine.record_ids(&stopped.folder),
        Vec::<String>::new()
    );

    stopped
}

#[test]
fn it_should_resume_after_the_initial_commit() {
    stopped_after_commit().assert_resumes_to_the_end();
}

#[test]
fn it_should_resume_after_installing_the_hooks() {
    let stopped = stopped_after_commit();
    done(
        &stopped
            .machine
            .omhl(&["--format", "json", "hooks", "install"])
            .cwd(&stopped.folder)
            .run(),
    );
    assert!(local_hooks_path(&stopped.folder).is_some());
    assert_eq!(
        stopped.machine.record_ids(&stopped.folder),
        Vec::<String>::new()
    );

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_record_only_the_missing_batch_when_the_first_one_is_recorded() {
    let stopped = Stopped::at_commit();
    let asked = request();
    let node = |id: &str, type_name: &str, data: Value| json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } });
    let first_batch = json!({
        "key": "project-setup-work-item",
        "items": [
            node(WORK_ITEM, "work-item", json!({
                "title": asked["work_item"]["title"], "status": "open", "type": "chore",
            })),
            node(GUIDELINE, "guideline", json!({
                "kind": asked["guidelines"][0]["kind"],
                "text": asked["guidelines"][0]["text"],
                "confirmed_by": asked["confirmed_by"],
            })),
        ],
    });
    done(
        &stopped
            .machine
            .omhl(&["--format", "json", "append"])
            .cwd(&stopped.folder)
            .stdin(first_batch.to_string())
            .run(),
    );
    assert_eq!(
        stopped.machine.record_ids(&stopped.folder),
        [WORK_ITEM, GUIDELINE]
    );

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_record_nothing_twice_when_only_the_request_was_left_behind() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.set_up(&folder, &request());
    write(&folder, REQUEST_PATH, &request().to_string());
    assert_eq!(
        machine.record_ids(&folder),
        [WORK_ITEM, GUIDELINE, PRODUCT, STACK]
    );
    let stopped = Stopped { machine, folder };

    stopped.assert_resumes_to_the_end();
}

#[test]
fn it_should_complete_a_half_made_repository_without_touching_the_parent_one() {
    let machine = Machine::new();
    let parent = machine.folder("parent");
    write(&parent, "theirs.txt", "theirs\n");
    git_ok(&parent, &["init", "-q", "-b", "main"]);
    git_ok(&parent, &["add", "-A"]);
    git_ok(&parent, &["commit", "-q", "-m", "theirs"]);
    let folder = parent.join("p");
    machine.stopped_at_commit(&folder, &request());
    fs::remove_dir_all(folder.join(".git")).expect("remove the repository");
    fs::create_dir_all(folder.join(".git/objects")).expect("create");
    let top = git_ok(&folder, &["rev-parse", "--show-toplevel"]);
    assert_eq!(Path::new(top.trim()), parent);
    let before = tree(&parent.join(".git"));

    machine.resume(&folder);

    assert_eq!(tree(&parent.join(".git")), before);
    assert_set_up(&machine, &folder, &request());
}

#[test]
fn it_should_start_over_from_a_half_made_notes_folder_without_showing_the_request_to_git() {
    let builds: [(&str, Build); 3] = [
        ("no gitignore", |folder| {
            fs::create_dir_all(folder.join(".omhl/notes")).expect("create");
        }),
        ("a gitignore that hides nothing", |folder| {
            write(folder, ".omhl/notes/.gitignore", "");
        }),
        ("a half written request", |folder| {
            write(folder, ".omhl/notes/.gitignore", "*\n");
            write(
                folder,
                ".omhl/notes/.omhl-4242-1798087815821322047.tmp",
                "{\"ten",
            );
        }),
    ];

    for (name, build) in builds {
        let machine = Machine::new();
        let folder = machine.folder("p");
        build(&folder);
        assert!(!folder.join(REQUEST_PATH).exists(), "{name}");
        machine.stopped_at_commit(&folder, &request());

        let status = git_ok(&folder, &["status", "--porcelain", "--untracked-files=all"]);
        machine.resume(&folder);

        assert!(!status.contains(".omhl/notes"), "{name}: {status}");
        let committed = committed(&folder);
        assert!(
            !committed.iter().any(|file| file.contains("notes")),
            "{name}"
        );
        assert!(!folder.join(REQUEST_PATH).exists(), "{name}");
    }
}

#[test]
fn it_should_find_the_folder_new_again_when_storing_the_request_fails() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    write(&folder, ".omhl/notes/.gitignore", "*\n");
    let notes = folder.join(".omhl/notes");
    set_mode(&notes, 0o555);

    let output = machine.setup(&folder, &request().to_string());
    set_mode(&notes, 0o755);

    assert_eq!(error_code(&output), "setup-write-failed");
    assert!(!folder.join(REQUEST_PATH).exists());
    assert_eq!(done(&machine.check(&folder, "my-project"))["state"], "new");

    machine.set_up(&folder, &request());

    assert_set_up(&machine, &folder, &request());
}

/// A folder that holds only `stored` as its request is refused by that file, and nothing under the
/// place of the projects changes.
fn assert_stored_request_refused(stored: &str, reason: &str) {
    let machine = Machine::new();
    let folder = machine.folder("p");
    write(&folder, ".omhl/notes/.gitignore", "*\n");
    write(&folder, REQUEST_PATH, stored);
    fs::create_dir(machine.folder("out")).expect("create");
    let before = tree(&machine.work());

    let refusal = error(&machine.setup(&folder, ""));

    assert_eq!(refusal["code"], "setup-request-invalid", "{stored}");
    let message = refusal["message"].as_str().expect("message");
    let named = format!(
        "the stored request {} cannot be used: ",
        folder.join(REQUEST_PATH).display()
    );
    assert!(message.starts_with(&named), "{message}");
    assert!(message.contains(reason), "{message}");
    assert_eq!(tree(&machine.work()), before, "{stored}");
    assert!(!machine.database().exists(), "{stored}");
}

#[test]
fn it_should_refuse_a_stored_request_whose_work_item_climbs_out_of_the_folder() {
    let mut planted = request();
    planted["work_item"]["id"] = json!("../../../out/planted");

    assert_stored_request_refused(&planted.to_string(), "invalid semantic id");
}

#[test]
fn it_should_refuse_a_stored_request_that_cannot_be_read_as_a_request() {
    let cases = [
        ("{bad", "not valid JSON"),
        (r#"{"tenant":"a"}"#, "/confirmed_by: missing field"),
    ];

    for (stored, reason) in cases {
        assert_stored_request_refused(stored, reason);
    }
}

#[test]
fn it_should_resume_in_a_repository_that_the_git_template_filled_with_a_link() {
    let machine = Machine::new();
    let template = machine.home().join("template");
    fs::create_dir(&template).expect("create");
    write(&machine.home(), "shared-description", "shared\n");
    symlink(
        machine.home().join("shared-description"),
        template.join("description"),
    )
    .expect("link");
    machine.add_gitconfig(&format!("[init]\n\ttemplateDir = {}\n", template.display()));
    let folder = machine.folder("p");
    machine.stopped_at_commit(&folder, &request());
    assert!(folder.join(".git/description").is_symlink());

    Stopped { machine, folder }.assert_resumes_to_the_end();
}
