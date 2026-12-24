use std::ffi::OsString;
use std::path::PathBuf;
use std::{env, fs};

use serde_json::{Value, json};

use crate::support::git::{git_ok, write_executable};
use crate::support::setup::{
    COMMIT_SUBJECT, COMMITTED, Machine, PLAN_PATH, REQUEST_PATH, assert_set_up, committed, done,
    error, error_code, has_commit, request, set_mode, staged, subjects, tree, write,
};

#[test]
fn it_should_set_up_a_missing_folder() {
    let machine = Machine::new();
    let folder = machine.folder("p");

    let answer = machine.set_up(&folder, &request());

    assert_eq!(answer["resumed"], false);
    assert_set_up(&machine, &folder, &request());
}

#[test]
fn it_should_keep_the_files_of_the_owner_and_commit_the_allowed_ones() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    let owned = [
        ("README.md", "mine\n"),
        ("LICENSE", "MIT\n"),
        (".gitignore", "build/\n.claude/\n.omc/\n"),
        (".gitattributes", "* text=auto\n"),
        (".omc/state.json", "{}"),
        (".claude/settings.json", "{ }"),
        (".env", "SECRET=1\n"),
    ];
    for (name, content) in owned {
        write(&folder, name, content);
    }

    let answer = machine.set_up(&folder, &request());

    for (name, content) in owned {
        let kept = fs::read_to_string(folder.join(name)).expect(name);
        assert_eq!(kept, content, "{name}");
    }
    let mut expected = vec!["LICENSE", "README.md", ".gitattributes"];
    expected.extend(COMMITTED);
    expected.sort_unstable();
    assert_eq!(committed(&folder), expected);
    assert_eq!(answer["untracked"], json!([".env"]));
}

#[test]
fn it_should_complete_a_folder_that_holds_only_tool_folders_and_commit_neither() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    write(&folder, ".omc/state.json", "{}");
    write(&folder, ".claude/settings.json", "{}");

    machine.set_up(&folder, &request());

    assert_eq!(committed(&folder), COMMITTED);
}

#[test]
fn it_should_move_an_unborn_branch_to_main_and_leave_what_was_staged_out_of_the_commit() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    write(&folder, ".env", "SECRET=1\n");
    write(&folder, "README.md", "mine\n");
    git_ok(&folder, &["init", "-q", "-b", "trunk"]);
    git_ok(&folder, &["add", ".env", "README.md"]);
    let mut asked = request();
    asked["gitignore"] = json!("target/\n");

    machine.set_up(&folder, &asked);

    assert_eq!(git_ok(&folder, &["branch", "--show-current"]), "main\n");
    let mut expected = vec!["README.md"];
    expected.extend(COMMITTED);
    expected.sort_unstable();
    assert_eq!(committed(&folder), expected);
    assert_eq!(staged(&folder), [".env"]);
}

#[test]
fn it_should_add_one_commit_on_top_of_the_history_of_main() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    write(&folder, "README.md", "mine\n");
    git_ok(&folder, &["init", "-q", "-b", "main"]);
    git_ok(&folder, &["add", "-A"]);
    git_ok(&folder, &["commit", "-q", "-m", "first"]);

    machine.set_up(&folder, &request());

    assert_eq!(subjects(&folder), [COMMIT_SUBJECT, "first"]);
    assert_eq!(committed(&folder), COMMITTED);
}

#[test]
fn it_should_stop_with_the_message_of_git_when_the_commit_is_refused_and_finish_later() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.sign_with_fake_program();
    machine.refuse_signing();

    let refusal = error(&machine.setup(&folder, &request().to_string()));
    let again = machine.setup(&folder, "");

    assert_eq!(refusal["code"], "setup-git-refused");
    let message = refusal["message"].as_str().expect("message");
    assert!(message.contains("signer is broken"), "{message}");
    assert_eq!(error_code(&again), "setup-git-refused");
    assert!(folder.join(REQUEST_PATH).is_file());
    assert!(!has_commit(&folder));

    machine.allow_signing();
    machine.resume(&folder);

    assert_set_up(&machine, &folder, &request());
}

#[test]
fn it_should_stop_when_git_ignores_a_file_of_the_setup() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    write(&folder, ".gitignore", ".omhl/plans/\n");

    let output = machine.setup(&folder, &request().to_string());

    assert_eq!(error_code(&output), "setup-git-refused");
    assert!(folder.join(REQUEST_PATH).is_file());
    assert!(!has_commit(&folder));
}

#[test]
fn it_should_honor_the_signing_configuration_and_pass_the_signing_variables() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.sign_with_fake_program();

    let output = machine
        .omhl(&["--format", "json", "setup", folder.to_str().expect("utf-8")])
        .env("SSH_AUTH_SOCK", "/run/agent.sock")
        .env("GNUPGHOME", "/home/ana/.gnupg-work")
        .env("GPG_TTY", "/dev/pts/7")
        .stdin(request().to_string())
        .run();

    done(&output);
    let commit = git_ok(&folder, &["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("fake-signature"), "{commit}");
    assert_eq!(
        fs::read_to_string(machine.signer_environment()).expect("read"),
        "/run/agent.sock\n/home/ana/.gnupg-work\n/dev/pts/7\n"
    );
}

#[test]
fn it_should_give_the_signing_variables_to_the_commit_call_of_git_only() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.sign_with_fake_program();
    let (path, calls) = record_git_calls(&machine);

    let output = machine
        .omhl(&["--format", "json", "setup", folder.to_str().expect("utf-8")])
        .env("PATH", path)
        .env("SSH_AUTH_SOCK", "/run/agent.sock")
        .env("GNUPGHOME", "/home/ana/.gnupg-work")
        .env("GPG_TTY", "/dev/pts/7")
        .stdin(request().to_string())
        .run();

    done(&output);
    let recorded = fs::read_to_string(&calls).expect("read the calls");
    for sub in ["init", "add", "commit"] {
        assert!(
            recorded
                .lines()
                .any(|line| line.split(' ').next() == Some(sub)),
            "no {sub} call in:\n{recorded}"
        );
    }
    for line in recorded.lines() {
        let (sub, received) = line.split_once(' ').unwrap_or((line, ""));
        let expected = if sub == "commit" {
            "SSH_AUTH_SOCK GNUPGHOME GPG_TTY"
        } else {
            ""
        };
        assert_eq!(received, expected, "git {sub} in:\n{recorded}");
    }
}

/// Um `git` do teste na frente do PATH: grava o subcomando e quais variáveis de assinatura chegaram,
/// e repassa tudo ao git de verdade. Devolve o PATH novo e o arquivo das chamadas.
fn record_git_calls(machine: &Machine) -> (OsString, PathBuf) {
    let path = env::var_os("PATH").expect("PATH");
    let real = env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|program| program.is_file())
        .expect("git is in PATH");
    let bin = machine.home().join("bin");
    fs::create_dir(&bin).expect("create the folder of the recording git");
    let calls = machine.home().join("git-calls");
    let script = format!(
        r#"#!/bin/sh
sub=
skip=
for arg in "$@"; do
    if [ -n "$skip" ]; then skip=; continue; fi
    case "$arg" in
        -c|-C) skip=1 ;;
        -*) ;;
        *) sub=$arg; break ;;
    esac
done
echo "$sub${{SSH_AUTH_SOCK+ SSH_AUTH_SOCK}}${{GNUPGHOME+ GNUPGHOME}}${{GPG_TTY+ GPG_TTY}}" >> '{calls}'
exec '{real}' "$@"
"#,
        calls = calls.display(),
        real = real.display(),
    );
    write_executable(&bin.join("git"), &script);
    let first =
        env::join_paths(std::iter::once(bin).chain(env::split_paths(&path))).expect("join PATH");

    (first, calls)
}

#[test]
fn it_should_name_the_path_it_cannot_write_and_leave_the_name_free() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    fs::create_dir(&folder).expect("create");
    set_mode(&folder, 0o555);

    let output = machine.setup(&folder, &request().to_string());
    set_mode(&folder, 0o755);

    let refusal = error(&output);
    assert_eq!(refusal["code"], "setup-write-failed");
    let path = refusal["details"][0]["context"]["path"]
        .as_str()
        .expect("the path is named");
    assert!(path.contains(".omhl"), "{path}");
    let other = done(&machine.check(&machine.folder("q"), "my-project"));
    assert_eq!(other["state"], "new");
}

#[test]
fn it_should_keep_the_request_when_a_later_file_cannot_be_written() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.stopped_at_commit(&folder, &request());
    fs::remove_file(folder.join(PLAN_PATH)).expect("remove the plan");
    let plans = folder.join(".omhl/plans");
    set_mode(&plans, 0o555);

    let output = machine.setup(&folder, "");
    set_mode(&plans, 0o755);

    assert_eq!(error_code(&output), "setup-write-failed");
    assert!(folder.join(REQUEST_PATH).is_file());

    machine.resume(&folder);

    assert_set_up(&machine, &folder, &request());
}

#[test]
fn it_should_refuse_a_different_request_on_a_half_done_setup_changing_nothing() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.stopped_at_commit(&folder, &request());
    let mut different = request();
    different["work_item"]["title"] = Value::from("Something else");
    let before = tree(&folder);

    let output = machine.setup(&folder, &different.to_string());

    assert_eq!(error_code(&output), "setup-request-differs");
    assert_eq!(tree(&folder), before);
}

#[test]
fn it_should_accept_the_same_request_written_in_another_way() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.stopped_at_commit(&folder, &request());
    let same = serde_json::to_string_pretty(&request()).expect("serialize");

    let answer = done(&machine.setup(&folder, &same));

    assert_eq!(answer["resumed"], true);
    assert_set_up(&machine, &folder, &request());
}

#[test]
fn it_should_check_again_inside_the_repository_and_finish_once_the_cause_is_gone() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    let extra = machine.home().join("only-inside");
    fs::write(&extra, "[core]\n\thooksPath = /nowhere\n").expect("write");
    machine.add_gitconfig(&format!(
        "[includeIf \"gitdir:{}/\"]\n\tpath = {}\n",
        folder.display(),
        extra.display()
    ));

    let output = machine.setup(&folder, &request().to_string());

    assert_eq!(error_code(&output), "hooks-path-conflict");
    assert!(folder.join(REQUEST_PATH).is_file());
    assert!(!has_commit(&folder));

    fs::write(&extra, "").expect("remove the cause");
    machine.resume(&folder);

    assert_set_up(&machine, &folder, &request());
}

#[test]
fn it_should_commit_as_the_identity_of_the_configuration_the_check_read() {
    let machine = Machine::new();
    let folder = machine.folder("p");
    machine.write_gitconfig("");
    let chosen = machine.home().join("chosen");
    fs::write(&chosen, "[user]\n\tname = Bia\n\temail = bia@example.com\n").expect("write");

    let output = machine
        .omhl(&["--format", "json", "setup", folder.to_str().expect("utf-8")])
        .env("GIT_CONFIG_GLOBAL", &chosen)
        .stdin(request().to_string())
        .run();

    done(&output);
    assert_eq!(
        git_ok(&folder, &["log", "-1", "--format=%an <%ae>"]),
        "Bia <bia@example.com>\n"
    );
}
