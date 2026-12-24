use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::support::child::Output;
use crate::support::setup::{
    GUIDELINE, Machine, PLAN_PATH, PRODUCT, REQUEST_PATH, STACK, TENANT, WORK_ITEM, done, error,
    request, set_mode, text, write,
};

/// A command of one refusal, ready to run again in either format.
struct Refusal {
    machine: Machine,
    folder: PathBuf,
    check: Option<&'static str>,
    input: String,
}

impl Refusal {
    fn run(&self, format: &str) -> Output {
        let mut args = vec!["--format", format, "setup", text(&self.folder)];
        let flag;
        if let Some(tenant) = self.check {
            flag = format!("--check={tenant}");
            args.push(&flag);
        }

        self.machine.omhl(&args).stdin(&self.input).run()
    }
}

fn refusal(arrange: impl FnOnce(&Machine, &mut Refusal)) -> Refusal {
    let machine = Machine::new();
    let folder = machine.folder("p");
    let mut refusal = Refusal {
        machine: Machine::new(),
        folder,
        check: None,
        input: request().to_string(),
    };
    arrange(&machine, &mut refusal);
    refusal.machine = machine;

    refusal
}

fn assert_message(refusal: &Refusal, code: &str, message: &str) {
    let json = error(&refusal.run("json"));
    let shown = refusal.run("agent");

    assert_eq!(json["code"], code);
    let full = json["message"].as_str().expect("message");
    assert!(full.starts_with(message), "{code}: {full}");
    assert_eq!(shown.code, Some(1), "{code}");
    assert!(
        shown.stderr.starts_with(&format!("✘ {code} · {message}")),
        "{}",
        shown.stderr
    );
    assert!(shown.stderr.contains("\nNext: "), "{}", shown.stderr);
}

#[test]
fn it_should_tell_each_refusal_in_plain_words_and_by_its_code() {
    let cases = [
        (
            "setup-parent-missing",
            "the parent folder does not exist; the setup creates only the last folder",
            refusal(|_, case| case.folder = case.folder.join("deeper")),
        ),
        (
            "setup-folder-not-new",
            "this folder is not a new project",
            refusal(|_, case| write(&case.folder, "main.rs", "")),
        ),
        (
            "setup-tenant-taken",
            "this name is already used by another project on this machine",
            refusal(|machine, case| {
                machine.set_up(&machine.folder("first"), &request());
                case.check = Some(TENANT);
            }),
        ),
        (
            "setup-tenant-invalid",
            "a project name has 1 to 63 characters of a-z, 0-9 and -, and does not start with -",
            refusal(|_, case| case.check = Some("Not Valid")),
        ),
        (
            "setup-identity-missing",
            "git does not know who you are; set user.name and user.email",
            refusal(|machine, _| machine.write_gitconfig("")),
        ),
        (
            "setup-request-missing",
            "this folder is new and no request came on stdin",
            refusal(|_, case| case.input = String::new()),
        ),
        (
            "setup-request-invalid",
            "the request is invalid: ",
            refusal(|_, case| case.input = "{}".to_owned()),
        ),
        (
            "setup-request-differs",
            "a setup of this folder is half done; run it with no input to finish it",
            refusal(|_, case| {
                write(&case.folder, REQUEST_PATH, &request().to_string());
                case.input = "{}".to_owned();
            }),
        ),
        (
            "setup-git-refused",
            "git refused a step of the setup: ",
            refusal(|machine, _| {
                machine.sign_with_fake_program();
                machine.refuse_signing();
            }),
        ),
        (
            "setup-write-failed",
            "cannot write ",
            refusal(|_, case| {
                fs::create_dir(&case.folder).expect("create");
                set_mode(&case.folder, 0o555);
            }),
        ),
    ];

    for (code, message, case) in &cases {
        assert_message(case, code, message);

        if *code == "setup-write-failed" {
            set_mode(&case.folder, 0o755);
        }
    }
}

#[test]
fn it_should_print_each_state_of_the_check_as_text() {
    let machine = Machine::new();
    let fresh = machine.folder("fresh");
    let half = machine.folder("half");
    write(&half, REQUEST_PATH, &request().to_string());
    let finished = machine.folder("finished");
    write(&finished, ".omhl.toml", "version = 1\ntenant = \"x\"\n");
    let flag = format!("--check={TENANT}");
    let show = |folder: &PathBuf| {
        let output = machine.omhl(&["setup", text(folder), &flag]).run();
        assert_eq!(output.code, Some(0), "{}", output.stderr);
        output.stdout
    };

    let shown = [show(&fresh), show(&half), show(&finished)];

    assert_eq!(
        shown,
        [
            format!(
                "✔ setup · new\n  folder: {}\n  tenant: my-project\n  git user.name: Ana\n  .gitignore: missing\n  hidden entries: none\n",
                fresh.display()
            ),
            format!(
                "✔ setup · resume\n  folder: {}\nNext: run omhl setup on this folder with no input.\n",
                half.display()
            ),
            format!(
                "✔ setup · configured\n  folder: {}\n  note: this project is already set up; its records live on the machine that ran the setup\n",
                finished.display()
            ),
        ]
    );
}

fn summary(folder: &Path, untracked: &str) -> String {
    format!(
        "  folder: {}\n  tenant: {TENANT}\n  work item: {WORK_ITEM}\n  plan: {PLAN_PATH}\n  guidelines active: {GUIDELINE}\n  premises active: {PRODUCT}, {STACK}\n  git hooks: on\n  creation gate: on\n  GitHub: off\n  untracked: {untracked}\n",
        folder.display()
    )
}

#[test]
fn it_should_print_everything_it_did_as_json() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    write(&folder, ".env", "SECRET=1\n");
    let mut asked = request();
    asked["gitignore"] = json!("target/\n");

    let mut answer = machine.set_up(&folder, &asked);

    // o binário do teste mora na pasta de build do cargo, e o aviso disso varia com a máquina
    let warnings = answer
        .as_object_mut()
        .expect("an object")
        .remove("warnings")
        .expect("the build folder is warned about");
    let codes: Vec<&Value> = warnings
        .as_array()
        .expect("a list")
        .iter()
        .map(|warning| &warning["code"])
        .collect();
    assert!(codes.contains(&&json!("binary-in-build-dir")), "{warnings}");
    assert_eq!(
        answer,
        json!({
            "state": "done",
            "resumed": false,
            "folder": folder,
            "tenant": TENANT,
            "work_item": WORK_ITEM,
            "plan": PLAN_PATH,
            "guidelines": [GUIDELINE],
            "premises": [PRODUCT, STACK],
            "git_hooks": true,
            "creation_gate": true,
            "github": false,
            "untracked": [".env"],
        })
    );
}

#[test]
fn it_should_print_everything_it_did_as_text() {
    let machine = Machine::new();
    let folder = machine.folder("p");

    let output = machine
        .omhl(&["setup", text(&folder)])
        .stdin(request().to_string())
        .run();

    assert_eq!(output.code, Some(0), "{}", output.stderr);
    let expected = format!("⚠ setup · done\n{}", summary(&folder, "none"));
    assert!(output.stdout.starts_with(&expected), "{}", output.stdout);
    assert!(
        output.stdout.contains("- warning · binary-in-build-dir · "),
        "{}",
        output.stdout
    );
}

#[test]
fn it_should_say_that_it_resumed() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.stopped_at_commit(&folder, &request());
    let other = Machine::new();
    let second = other.folder("p");
    other.stopped_at_commit(&second, &request());

    let shown = machine.omhl(&["setup", text(&folder)]).run();
    let json = done(&other.setup(&second, ""));

    assert_eq!(shown.code, Some(0), "{}", shown.stderr);
    let expected = format!("⚠ setup · done · resumed\n{}", summary(&folder, "none"));
    assert!(shown.stdout.starts_with(&expected), "{}", shown.stdout);
    assert_eq!(json["resumed"], true);
}
