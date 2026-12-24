use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::child::{Cmd, Output, omhl};
use super::git::{git_in, git_ok, write_executable};
use super::hook::json_line;

pub const TENANT: &str = "my-project";
pub const WORK_ITEM: &str = "work-items.first-item";
pub const GUIDELINE: &str = "guidelines.no-secrets";
pub const PRODUCT: &str = "premises.product";
pub const STACK: &str = "premises.stack";
pub const PLAN_PATH: &str = ".omhl/plans/work-items.first-item.md";
pub const REQUEST_PATH: &str = ".omhl/notes/setup-request.json";
pub const COMMIT_SUBJECT: &str = "chore: set up the project";
pub const WORKFLOW: &str =
    "version = 1\n\n[git]\nhooks = true\n\n[creation_gate]\nenabled = true\n";

/// Os tipos padrão que o primeiro write grava antes dos registros do projeto.
const TYPE_DEFINITIONS: u64 = 19;

pub const COMMITTED: [&str; 4] = [".gitignore", ".omhl.toml", PLAN_PATH, ".omhl/workflow.toml"];

/// A machine of its own: HOME with the git configuration, data folder, temporary folder and the
/// place where the projects go.
pub struct Machine {
    root: TempDir,
}

impl Machine {
    pub fn new() -> Machine {
        let machine = Machine {
            root: TempDir::new().expect("temp dir"),
        };
        for name in ["home", "data", "tmp", "work"] {
            fs::create_dir(machine.path(name)).expect("create the machine folder");
        }
        machine.write_gitconfig("[user]\n\tname = Ana\n\temail = ana@example.com\n");

        machine
    }

    /// The canonical form, because the command reports absolute paths.
    fn path(&self, name: &str) -> PathBuf {
        fs::canonicalize(self.root.path())
            .expect("the root resolves")
            .join(name)
    }

    pub fn home(&self) -> PathBuf {
        self.path("home")
    }

    pub fn data(&self) -> PathBuf {
        self.path("data")
    }

    pub fn tmp(&self) -> PathBuf {
        self.path("tmp")
    }

    pub fn work(&self) -> PathBuf {
        self.path("work")
    }

    pub fn folder(&self, name: &str) -> PathBuf {
        self.work().join(name)
    }

    pub fn database(&self) -> PathBuf {
        self.data().join("omhl").join("omhl.db")
    }

    pub fn write_gitconfig(&self, text: &str) {
        fs::write(self.home().join(".gitconfig"), text).expect("write the git configuration");
    }

    pub fn add_gitconfig(&self, text: &str) {
        fs::OpenOptions::new()
            .append(true)
            .open(self.home().join(".gitconfig"))
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .expect("extend the git configuration");
    }

    pub fn omhl(&self, args: &[&str]) -> Cmd {
        omhl(args)
            .cwd(&self.work())
            .env("HOME", self.home())
            .env("XDG_DATA_HOME", self.data())
            .env("TMPDIR", self.tmp())
            .env("GIT_CONFIG_NOSYSTEM", "1")
    }

    pub fn check(&self, folder: &Path, tenant: &str) -> Output {
        let flag = format!("--check={tenant}");

        self.omhl(&["--format", "json", "setup", text(folder), &flag])
            .run()
    }

    pub fn setup(&self, folder: &Path, input: &str) -> Output {
        self.omhl(&["--format", "json", "setup", text(folder)])
            .stdin(input)
            .run()
    }

    pub fn set_up(&self, folder: &Path, request: &Value) -> Value {
        done(&self.setup(folder, &request.to_string()))
    }

    pub fn resume(&self, folder: &Path) -> Value {
        done(&self.setup(folder, ""))
    }

    /// The records of the project in `folder`, which has a marker.
    pub fn records(&self, folder: &Path) -> Vec<Value> {
        let output = self
            .omhl(&["--format", "json", "list", "--limit", "200"])
            .cwd(folder)
            .run();

        done(&output)["items"]
            .as_array()
            .expect("list has items")
            .clone()
    }

    pub fn record_ids(&self, folder: &Path) -> Vec<String> {
        self.records(folder)
            .iter()
            .map(|node| node["id"].as_str().expect("id").to_owned())
            .collect()
    }

    /// A signing program of the test, on in the global configuration. While `refuse_signing` is in
    /// force it fails; otherwise it signs and records the variables it received.
    pub fn sign_with_fake_program(&self) {
        let program = self.home().join("signer");
        let script = format!(
            "#!/bin/sh\ncat >/dev/null\n[ -e '{flag}' ] && {{ echo 'signer is broken' >&2; exit 1; }}\nprintf '%s\\n' \"$SSH_AUTH_SOCK\" \"$GNUPGHOME\" \"$GPG_TTY\" > '{seen}'\nprintf '\\n[GNUPG:] SIG_CREATED D 1 8 00 1 ABC\\n' >&2\nprintf -- '-----BEGIN PGP SIGNATURE-----\\n\\nfake-signature\\n-----END PGP SIGNATURE-----\\n'\n",
            flag = self.home().join("signer-refuses").display(),
            seen = self.signer_environment().display(),
        );
        write_executable(&program, &script);
        self.add_gitconfig(&format!(
            "[commit]\n\tgpgsign = true\n[gpg]\n\tprogram = {}\n",
            program.display()
        ));
    }

    pub fn signer_environment(&self) -> PathBuf {
        self.home().join("signer-environment")
    }

    pub fn refuse_signing(&self) {
        fs::write(self.home().join("signer-refuses"), "").expect("write the flag");
    }

    pub fn allow_signing(&self) {
        fs::remove_file(self.home().join("signer-refuses")).expect("remove the flag");
    }

    /// A first run stopped by the signing program: everything before the commit is done, the files
    /// are staged, and the signing works again when this returns.
    pub fn stopped_at_commit(&self, folder: &Path, request: &Value) {
        self.sign_with_fake_program();
        self.refuse_signing();

        let output = self.setup(folder, &request.to_string());

        assert_eq!(
            error_code(&output),
            "setup-git-refused",
            "{}",
            output.stderr
        );
        assert!(folder.join(REQUEST_PATH).is_file(), "the request is stored");
        assert!(!has_commit(folder), "nothing is committed");
        assert!(!staged(folder).is_empty(), "the files are staged");
        self.allow_signing();
    }
}

impl Default for Machine {
    fn default() -> Machine {
        Machine::new()
    }
}

pub fn text(path: &Path) -> &str {
    path.to_str().expect("the test paths are UTF-8")
}

pub fn request() -> Value {
    json!({
        "tenant": TENANT,
        "confirmed_by": {
            "by": "person:ana",
            "question": "Approve this summary?",
            "answer": "Yes, go ahead.",
        },
        "guidelines": [
            { "id": GUIDELINE, "kind": "architecture", "text": "No secret is versioned." },
        ],
        "premises": [
            { "id": PRODUCT, "kind": "business", "text": "A tool for one person." },
            { "id": STACK, "kind": "technical", "text": "Rust, stable toolchain." },
        ],
        "work_item": { "id": WORK_ITEM, "title": "Set up the tooling" },
        "plan": "# Plan\n\n- add the formatter\n",
        "gitignore": "target/\n.env\n.omc/\n.claude/\n",
    })
}

pub fn done(output: &Output) -> Value {
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);

    json_line(&output.stdout)
}

pub fn error(output: &Output) -> Value {
    assert_eq!(output.code, Some(1), "stdout: {}", output.stdout);
    assert_eq!(output.stdout, "");

    json_line(&output.stderr)["error"].clone()
}

pub fn error_code(output: &Output) -> String {
    error(output)["code"].as_str().expect("code").to_owned()
}

pub fn has_commit(folder: &Path) -> bool {
    git_in(folder, &["rev-parse", "--verify", "-q", "HEAD"])
        .status
        .success()
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

pub fn staged(folder: &Path) -> Vec<String> {
    lines(&git_ok(folder, &["diff", "--cached", "--name-only"]))
}

pub fn committed(folder: &Path) -> Vec<String> {
    let mut files = lines(&git_ok(
        folder,
        &["show", "--name-only", "--format=", "HEAD"],
    ));
    files.sort();

    files
}

pub fn subjects(folder: &Path) -> Vec<String> {
    lines(&git_ok(folder, &["log", "--format=%s"]))
}

pub fn local_hooks_path(folder: &Path) -> Option<String> {
    let output = git_in(folder, &["config", "--local", "core.hooksPath"]);

    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Every entry under `dir`, with the bytes of each file.
pub fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(metadata) = fs::symlink_metadata(&next) else {
            continue;
        };
        if metadata.is_symlink() {
            let target = fs::read_link(&next).expect("read the link");
            found.insert(next, target.into_os_string().into_encoded_bytes());
        } else if metadata.is_dir() {
            found.insert(next.clone(), Vec::new());
            for entry in fs::read_dir(&next).expect("read the folder") {
                pending.push(entry.expect("read the entry").path());
            }
        } else {
            found.insert(next.clone(), fs::read(&next).expect("read the file"));
        }
    }

    found
}

pub fn write(folder: &Path, rel: &str, content: &str) {
    let target = folder.join(rel);
    fs::create_dir_all(target.parent().expect("parent")).expect("create the folders");
    fs::write(target, content).expect("write the file");
}

pub fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set the permissions");
}

/// The state a finished setup of `request()` leaves, whatever stops it went through.
pub fn assert_set_up(machine: &Machine, folder: &Path, request: &Value) {
    let read = |rel: &str| fs::read_to_string(folder.join(rel)).expect(rel);
    assert_eq!(
        read(".omhl.toml"),
        format!("version = 1\ntenant = \"{TENANT}\"\n")
    );
    assert_eq!(read(".omhl/workflow.toml"), WORKFLOW);
    assert_eq!(read(PLAN_PATH), request["plan"].as_str().expect("plan"));

    assert_eq!(git_ok(folder, &["branch", "--show-current"]), "main\n");
    assert_eq!(subjects(folder), [COMMIT_SUBJECT]);
    assert_eq!(committed(folder), COMMITTED);
    assert_eq!(staged(folder), Vec::<String>::new());
    assert_eq!(
        git_ok(folder, &["status", "--porcelain", "--untracked-files=all"]),
        ""
    );

    assert!(
        !folder.join(REQUEST_PATH).exists(),
        "the request is removed"
    );
    assert_eq!(
        local_hooks_path(folder),
        Some(text(&machine.data().join("omhl/hooks")).to_owned())
    );

    assert_records(machine, folder, request);
}

pub fn assert_records(machine: &Machine, folder: &Path, request: &Value) {
    let records = machine.records(folder);
    let found: Vec<(&str, &str, u64)> = records
        .iter()
        .map(|node| {
            (
                node["id"].as_str().expect("id"),
                node["type"].as_str().expect("type"),
                node["seq"].as_u64().expect("seq"),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (WORK_ITEM, "work-item", TYPE_DEFINITIONS + 1),
            (GUIDELINE, "guideline", TYPE_DEFINITIONS + 2),
            (PRODUCT, "premise", TYPE_DEFINITIONS + 3),
            (STACK, "premise", TYPE_DEFINITIONS + 4),
        ]
    );

    let report = done(
        &machine
            .omhl(&["--format", "json", "verify"])
            .cwd(folder)
            .run(),
    );
    assert_eq!(
        (&report["total_records"], &report["type_definitions"]),
        (&json!(TYPE_DEFINITIONS + 4), &json!(TYPE_DEFINITIONS))
    );

    assert_eq!(
        records[0]["data"],
        json!({ "title": "Set up the tooling", "status": "open", "type": "chore" })
    );
    let approved = [
        &request["guidelines"][0],
        &request["premises"][0],
        &request["premises"][1],
    ];
    for (node, item) in records[1..].iter().zip(approved) {
        assert_eq!(node["data"]["text"], item["text"]);
        assert_eq!(node["data"]["kind"], item["kind"]);
        assert_eq!(node["data"]["confirmed_by"], request["confirmed_by"]);
    }
    for premise in &records[2..] {
        assert_eq!(premise["data"]["status"], "confirmed");
        assert_eq!(premise["data"]["work_item"], WORK_ITEM);
    }
}
