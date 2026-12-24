use crate::support;

use std::collections::BTreeMap;
use std::fs;
use std::process::{Command, ExitCode};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use hexcore::ChainHead;
use omhl::ports::git::GitProbe;
use omhl::ports::specs::{FreezeMarkWrite, SpecStore};
use serde_json::{Value, json};
use support::agent_author;
use support::appfx::AppFixture;
use support::check_run_tree::node_wire;
use support::forge::forge;
use support::git::{GitRepo, commit_marker};
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{acme, decision_data, node_item, work_item_data};
use support::project::Project;
use tempfile::TempDir;

const FOLDER: &str = "wi-w1__login";
const W1: &str = "work-items.w1";
const W2: &str = "work-items.w2";
const BUSINESS_PREMISE: &str = "premises.login-rule";
const DIVERGENCE: &str = "divergences.login-cmp-001";
const OTHER_DIVERGENCE: &str = "divergences.login-cmp-002";
const CANARY: &str = "CANARY-8f3a1c";
const RESOLUTION_PATH: &str = "/items/0/body/data/resolution";
const WORK_ITEM_PATH: &str = "/items/0/body/data/work_item";

// O FIFO nasce aqui porque `src/` não cria processo nem usa `nix` fora da porta de processo.
#[test]
fn it_should_report_already_for_a_mark_that_is_a_fifo() {
    let dir = TempDir::new().expect("temporary directory is created");
    fs::create_dir(dir.path().join(FOLDER)).expect("spec folder is created");
    let made = Command::new("mkfifo")
        .arg(dir.path().join(FOLDER).join(".frozen"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let store = SpecStore::new(dir.path().to_path_buf());
    let (sender, receiver) = mpsc::channel();
    // Abrir um FIFO sem escritor bloqueia para sempre, então a gravação roda fora da thread do teste.
    thread::spawn(move || {
        let _ = sender.send(store.write_freeze_mark(FOLDER));
    });

    let write = receiver.recv_timeout(Duration::from_secs(5));

    assert_eq!(write, Ok(Ok(FreezeMarkWrite::AlreadyMarked)));
}

struct AmendmentFixture {
    repo: GitRepo,
    app: AppFixture,
    divergence_base: String,
}

impl AmendmentFixture {
    fn new() -> AmendmentFixture {
        let repo = GitRepo::init();
        repo.write("tracked.txt", "one\n");
        repo.commit_all("initial");
        let app = AppFixture::new()
            .with_project_root(repo.path())
            .with_native(GitProbe::new(repo.path()));
        let confirmed_by =
            json!({ "by": "person:ana", "question": "Is it right?", "answer": "Yes, it is." });
        let premise = json!({
            "text": "t",
            "kind": "business",
            "work_item": W1,
            "status": "confirmed",
            "confirmed_by": confirmed_by,
        });
        let divergence = divergence_data("open");
        app.append_as_user(node_wire(W1, "work-item", &work_item_data("t")))
            .expect("work item is appended");
        app.append_as_user(node_wire(BUSINESS_PREMISE, "premise", &premise))
            .expect("premise is appended");
        let seeded = app
            .append_as_user(node_wire(DIVERGENCE, "divergence", &divergence))
            .expect("divergence is appended");
        let divergence_base = seeded["records"][0]["id"]
            .as_str()
            .expect("the response carries a record id")
            .to_owned();
        let fixture = AmendmentFixture {
            repo,
            app,
            divergence_base,
        };
        fixture.write(
            "parte-01.md",
            &[
                "## Objetivo",
                "",
                "Permitir o login.",
                "",
                "## Diretivas e premissas aplicáveis",
                "",
                "- premises.login-rule",
                "",
                "## Comportamentos",
                "",
                "- CMP-001: o sistema autentica o usuário.",
                "",
                "## Critérios de aceitação",
                "",
                "- CA-001: login válido devolve sessão.",
                "",
                "## Fora de escopo",
                "",
                "Logout.",
            ],
        );
        fixture.write("emenda-01.md", &amendment_for(DIVERGENCE));

        fixture
    }

    fn write(&self, name: &str, lines: &[impl AsRef<str>]) {
        let dir = self.repo.path().join(".omhl/specs").join(FOLDER);
        fs::create_dir_all(&dir).expect("spec directory is created");
        let body = lines
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(dir.join(name), format!("{body}\n")).expect("spec file is written");
    }

    fn approval(&self, amendment: &str) -> Value {
        json!({
            "body": {
                "kind": "node",
                "id": DIVERGENCE,
                "type": "divergence",
                "data": spec_stale_data(amendment),
            },
            "base": self.divergence_base,
        })
    }

    fn head(&self) -> ChainHead {
        self.app
            .omhl()
            .chain_head(&acme())
            .expect("the chain head is read")
    }

    fn spec_files(&self) -> BTreeMap<String, Vec<u8>> {
        let dir = self.repo.path().join(".omhl/specs").join(FOLDER);
        fs::read_dir(&dir)
            .expect("spec directory is readable")
            .map(|entry| {
                let entry = entry.expect("spec directory entry is readable");
                let name = entry.file_name().to_string_lossy().into_owned();
                let bytes = fs::read(entry.path()).expect("spec file is readable");
                (name, bytes)
            })
            .collect()
    }
}

fn divergence_data(resolution: &str) -> Value {
    json!({
        "source_ref": "CMP-001",
        "kind": "partial",
        "text": "the code logs access and the spec does not",
        "evidence": [{ "source": "docs", "summary": "the docs say so" }],
        "resolution": resolution,
        "work_item": W1,
    })
}

fn spec_stale_data(amendment: &str) -> Value {
    let mut data = divergence_data("spec-stale");
    data["confirmed_by"] =
        json!({ "by": "person:ana", "question": "Is the amendment right?", "answer": "Yes." });
    data["amendment"] = json!(amendment);

    data
}

fn amendment_for(divergence: &str) -> Vec<String> {
    vec![
        "## Divergência".to_owned(),
        String::new(),
        divergence.to_owned(),
        String::new(),
        "## Correções".to_owned(),
        String::new(),
        "- EMD-001 CMP-001: o sistema autentica o usuário e registra o acesso.".to_owned(),
        String::new(),
        "## Motivo".to_owned(),
        String::new(),
        "A spec omitia o registro de acesso.".to_owned(),
    ]
}

#[test]
fn it_should_refuse_an_amendment_approval_of_a_divergence_born_spec_stale() {
    let fixture = AmendmentFixture::new();
    let before = fixture.head();

    let error = fixture
        .app
        .append_as_user(node_wire(
            OTHER_DIVERGENCE,
            "divergence",
            &spec_stale_data("emenda-01"),
        ))
        .expect_err("a divergence born spec-stale is refused");
    let after = fixture.head();

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "amendment-divergence-not-open",
                "message": "only an open divergence can be approved with an amendment",
                "details": [{
                    "path": RESOLUTION_PATH,
                    "code": "amendment-divergence-not-open",
                    "message": "only an open divergence can be approved with an amendment",
                }],
            }
        })
    );
    assert_eq!(after, before);
}

#[test]
fn it_should_refuse_an_amendment_approval_of_a_divergence_that_is_already_spec_stale() {
    let fixture = AmendmentFixture::new();
    fixture
        .app
        .append_as_user(json!({ "items": [fixture.approval("emenda-01")] }))
        .expect("first approval succeeds");
    let before = fixture.head();

    let error = fixture
        .app
        .append_as_user(json!({ "items": [fixture.approval("emenda-01")] }))
        .expect_err("approving an already spec-stale divergence is refused");
    let after = fixture.head();

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "amendment-divergence-not-open",
                "message": "only an open divergence can be approved with an amendment",
                "details": [{
                    "path": RESOLUTION_PATH,
                    "code": "amendment-divergence-not-open",
                    "message": "only an open divergence can be approved with an amendment",
                }],
            }
        })
    );
    assert_eq!(after, before);
}

#[test]
fn it_should_refuse_an_amendment_approval_that_moves_the_divergence_to_another_work_item() {
    let fixture = AmendmentFixture::new();
    fixture
        .app
        .append_as_user(node_wire(W2, "work-item", &work_item_data("t")))
        .expect("second work item is appended");
    let mut moved = fixture.approval("emenda-01");
    moved["body"]["data"]["work_item"] = json!(W2);
    let before = fixture.head();

    let error = fixture
        .app
        .append_as_user(json!({ "items": [moved] }))
        .expect_err("moving the divergence work_item is refused");
    let after = fixture.head();

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "amendment-invalid",
                "message": "the amendment is invalid: 1 violation(s) shown, 0 omitted",
                "details": [{
                    "path": WORK_ITEM_PATH,
                    "code": "amendment-work-item-mismatch",
                    "message": "the amendment breaks the rule amendment-work-item-mismatch",
                }],
            }
        })
    );
    assert_eq!(after, before);
}

#[test]
fn it_should_refuse_an_amendment_approval_when_the_amendment_file_is_missing() {
    let fixture = AmendmentFixture::new();
    let leading_decision = json!({
        "body": {
            "kind": "node",
            "id": "decisions.d1",
            "type": "decision",
            "data": decision_data("Use WAL", None),
        }
    });
    let before = fixture.head();

    let error = fixture
        .app
        .append_as_user(json!({ "items": [leading_decision, fixture.approval("emenda-02")] }))
        .expect_err("missing amendment file is refused");
    let after = fixture.head();

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "amendment-invalid",
                "message": "the amendment file does not exist in the spec folder of the work item",
                "details": [{
                    "path": "/items/1/body/data/amendment",
                    "code": "amendment-not-found",
                    "message": "the amendment file does not exist in the spec folder of the work item",
                }],
            }
        })
    );
    assert_eq!(after, before);
}

#[test]
fn it_should_refuse_an_amendment_approval_when_the_amendment_is_invalid_without_echoing_its_text() {
    let fixture = AmendmentFixture::new();
    let invalid_amendment = [
        "## Divergência",
        "",
        DIVERGENCE,
        "",
        "## Correções",
        "",
        &format!("- EMD-001 CMP-999: {CANARY}"),
        "",
        "## Motivo",
        "",
        &format!("Motivo {CANARY}"),
    ];
    fixture.write("emenda-01.md", &invalid_amendment);
    let before = fixture.head();

    let error = fixture
        .app
        .append_as_user(json!({ "items": [fixture.approval("emenda-01")] }))
        .expect_err("invalid amendment is refused");
    let after = fixture.head();

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "amendment-invalid",
                "message": "the amendment is invalid: 2 violation(s) shown, 0 omitted",
                "details": [
                    {
                        "path": "emenda-01.md:3",
                        "code": "amendment-correction-missing",
                        "message": "the amendment breaks the rule amendment-correction-missing",
                    },
                    {
                        "path": "emenda-01.md:7",
                        "code": "correction-target-unknown",
                        "message": "the amendment breaks the rule correction-target-unknown",
                    },
                ],
            }
        })
    );
    assert!(!error.to_string().contains(CANARY));
    assert_eq!(after, before);
}

#[test]
fn it_should_refuse_an_amendment_approval_when_the_amendment_cites_another_divergence() {
    let fixture = AmendmentFixture::new();
    fixture
        .app
        .append_as_user(node_wire(
            OTHER_DIVERGENCE,
            "divergence",
            &divergence_data("open"),
        ))
        .expect("other divergence is appended");
    fixture.write("emenda-01.md", &amendment_for(OTHER_DIVERGENCE));
    let before = fixture.head();

    let error = fixture
        .app
        .append_as_user(json!({ "items": [fixture.approval("emenda-01")] }))
        .expect_err("amendment citing another divergence is refused");
    let after = fixture.head();

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "amendment-invalid",
                "message": "the amendment is invalid: 1 violation(s) shown, 0 omitted",
                "details": [{
                    "path": "emenda-01.md:3",
                    "code": "amendment-divergence-mismatch",
                    "message": "the amendment breaks the rule amendment-divergence-mismatch",
                }],
            }
        })
    );
    assert_eq!(after, before);
}

#[test]
fn it_should_accept_a_spec_stale_amendment_approval_and_leave_a_frozen_spec_unchanged() {
    let fixture = AmendmentFixture::new();
    fixture.repo.git(&["branch", "feat/wi-w1__login"]);
    let before_files = fixture.spec_files();

    let response = fixture
        .app
        .append_as_user(json!({ "items": [fixture.approval("emenda-01")] }));

    let accepted = response.expect("amendment approval is accepted");
    assert_eq!(accepted["records"].as_array().map(Vec::len), Some(1));
    assert_eq!(fixture.spec_files(), before_files);
}

#[test]
fn it_should_show_the_approved_amendment_in_spec_validate_after_a_spec_stale_approval() {
    let project = Project::new("acme");
    commit_marker(project.dir());
    let premise = json!({
        "text": "t",
        "kind": "business",
        "work_item": W1,
        "status": "confirmed",
        "confirmed_by": {
            "by": "person:ana",
            "question": "Is it right?",
            "answer": "Yes, it is.",
        },
    });
    forge(
        &project,
        agent_author(),
        vec![
            node_item(W1, "work-item", work_item_data("t")),
            node_item(BUSINESS_PREMISE, "premise", premise),
            node_item(DIVERGENCE, "divergence", spec_stale_data("emenda-01")),
        ],
    );
    let spec_dir = project.dir().join(".omhl/specs").join(FOLDER);
    fs::create_dir_all(&spec_dir).expect("spec dir is created");
    fs::write(
        spec_dir.join("parte-01.md"),
        [
            "## Objetivo",
            "",
            "Permitir o login.",
            "",
            "## Diretivas e premissas aplicáveis",
            "",
            "- premises.login-rule",
            "",
            "## Comportamentos",
            "",
            "- CMP-001: o sistema autentica o usuário.",
            "",
            "## Critérios de aceitação",
            "",
            "- CA-001: login válido devolve sessão.",
            "",
            "## Fora de escopo",
            "",
            "Logout.",
            "",
        ]
        .join("\n"),
    )
    .expect("parte-01.md is written");
    fs::write(
        spec_dir.join("emenda-01.md"),
        format!("{}\n", amendment_for(DIVERGENCE).join("\n")),
    )
    .expect("emenda-01.md is written");

    let (code, out, err) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "spec", "validate", W1],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(err, "");
    assert_eq!(
        json_line(&out),
        json!({
            "ok": true,
            "parts": ["parte-01.md"],
            "amendments": [{
                "name": "emenda-01.md",
                "state": "approved",
                "violations": [],
            }],
        })
    );
}

#[test]
fn it_should_refuse_an_amendment_approval_when_the_spec_folder_is_missing() {
    let fixture = AmendmentFixture::new();
    fs::remove_dir_all(fixture.repo.path().join(".omhl/specs").join(FOLDER))
        .expect("spec folder is removed");
    let before = fixture.head();

    let error = fixture
        .app
        .append_as_user(json!({ "items": [fixture.approval("emenda-01")] }))
        .expect_err("missing spec folder is refused");
    let after = fixture.head();

    assert_eq!(
        error,
        json!({
            "error": {
                "code": "amendment-invalid",
                "message": "the amendment file does not exist in the spec folder of the work item",
                "details": [{
                    "path": "/items/0/body/data/amendment",
                    "code": "amendment-not-found",
                    "message": "the amendment file does not exist in the spec folder of the work item",
                }],
            }
        })
    );
    assert_eq!(after, before);
}
