use crate::support;

use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use serde_json::{Value, json};
use support::child::{Cmd, Output, omhl_json};
use support::directives_flow_e2e::BRANCH;
use support::git::{git_in, publish_origin_main};
use support::guideline_retire::REASON;
use support::project::Project;
use tempfile::TempDir;

const W1: &str = "work-items.w1";
const SPEC_FOLDER: &str = "wi-w1__login";
const BUSINESS_PREMISE: &str = "premises.login-rule";
const DIVERGENCE: &str = "divergences.login-cmp-001";
const GAP: &str = "gaps.session-storage";
const GAP_ANSWER: &str = "premises.session-in-cookie";
const DECISION: &str = "decisions.cookie-session";
const BUSINESS_GUIDELINE: &str = "guidelines.pay-upfront";
const ARCHITECTURE_GUIDELINE: &str = "guidelines.hexagonal";
const NEW_BUSINESS_GUIDELINE: &str = "guidelines.pay-monthly";

// Repositório git temporário; o `PATH` do filho tem só o `omhl` do teste e o `git`.
// Sem `node`: é a prova do AC 15.

struct Flow {
    project: Project,
    bin: TempDir,
    repo: PathBuf,
}

impl Flow {
    fn new() -> Flow {
        let project = Project::new("acme");
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.name", "Test Author"],
            &["config", "user.email", "author@example.com"],
            &["add", "-A"],
            &["commit", "-m", "add marker"],
        ] {
            let output = git_in(project.dir(), args);
            assert!(output.status.success(), "git {args:?} failed");
        }
        let repo = fs::canonicalize(project.dir()).expect("the repository exists");
        let bin = TempDir::new().expect("bin directory is created");
        symlink(env!("CARGO_BIN_EXE_omhl"), bin.path().join("omhl")).expect("omhl is linked");
        symlink(find_in_path("git"), bin.path().join("git")).expect("git is linked");

        Flow { project, bin, repo }
    }

    fn command(&self, args: &[&str]) -> Cmd {
        let db = self.project.db_path();
        let db = db.to_str().expect("the path is UTF-8");
        let mut all = vec!["--db", db];
        all.extend_from_slice(args);

        omhl_json(&all).cwd(&self.repo).env("PATH", self.bin.path())
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).run()
    }

    fn run_ok(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);

        json_line(&output.stdout)
    }

    fn append(&self, items: &[Value]) {
        let request = json!({ "items": items });
        let appended = self.command(&["append"]).stdin(request.to_string()).run();

        assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);
    }

    fn gate_worktree(&self) -> Output {
        self.run(&["gate-worktree", "--branch", BRANCH])
    }

    fn spec_dir(&self) -> PathBuf {
        self.repo.join(".omhl/specs").join(SPEC_FOLDER)
    }

    /// Entrega ao hook `spec-lock` o evento `PreToolUse` do Claude Code, pelo stdin.
    fn spec_lock(&self, tool: &str, file: &str) -> Output {
        let event = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": tool,
            "tool_input": { "file_path": self.spec_dir().join(file) },
            "cwd": self.repo,
        });

        self.command(&["hook", "spec-lock"])
            .stdin(event.to_string())
            .run()
    }

    fn open_work_item(&self) {
        self.append(&[node(
            W1,
            "work-item",
            json!({ "title": "login", "status": "open" }),
        )]);
    }

    fn confirm_business_premise(&self) {
        self.append(&[node(BUSINESS_PREMISE, "premise", business_premise_data())]);
    }

    fn write_valid_spec(&self) {
        let init = self.run_ok(&["spec", "init", W1, "login"]);
        assert_eq!(init["slug"], json!("login"));
        fs::write(self.spec_dir().join("part-01.md"), VALID_PART).expect("the part is written");
    }

    fn create_branch(&self) {
        let output = git_in(&self.repo, &["branch", BRANCH]);
        assert!(output.status.success(), "git branch failed");
    }

    /// Como `open_work_item`, `confirm_business_premise` e `write_valid_spec`, e a branch criada.
    fn with_frozen_spec() -> Flow {
        let flow = Flow::new();
        flow.open_work_item();
        flow.confirm_business_premise();
        flow.write_valid_spec();
        flow.create_branch();

        flow
    }

    /// Gap técnico respondido por uma premissa do agente, sem diretiva que a ampare.
    fn answer_a_technical_gap(&self) {
        let gap = json!({ "question": "Where is the session kept?", "context": "login", "work_item": W1 });
        let answer = json!({
            "text": "keep the session in a cookie",
            "kind": "technical",
            "work_item": W1,
            "status": "assumed",
        });
        self.append(&[node(GAP, "gap", gap), node(GAP_ANSWER, "premise", answer)]);
        self.append(&[relation("answers", GAP_ANSWER, GAP)]);
    }

    /// Decisão do work item sem `rests-on`.
    fn record_a_decision(&self) {
        self.append(&[node(DECISION, "decision", decision_payload())]);
    }

    /// Apoia a decisão na premissa de negócio confirmada.
    fn rest_the_decision_on_the_business_premise(&self) {
        self.append(&[relation("rests-on", DECISION, BUSINESS_PREMISE)]);
    }

    fn write_guideline(&self, slug: &str, kind: &str) {
        let dir = self.repo.join(".omhl/guidelines");
        fs::create_dir_all(&dir).expect("the guidelines folder is created");
        let toml = format!("kind = \"{kind}\"\ntext = \"rule {slug}\"\n");
        fs::write(dir.join(format!("{slug}.toml")), toml).expect("the guideline is written");
    }

    /// O gate do PR exige a árvore limpa.
    fn commit_everything(&self) {
        for args in [&["add", "-A"][..], &["commit", "-m", "add guidelines"]] {
            let output = git_in(&self.repo, args);
            assert!(output.status.success(), "git {args:?} failed");
        }
    }

    fn rest_on(&self, from: &str, to: &str) {
        self.append(&[relation("rests-on", from, to)]);
    }

    /// Diretrizes de negócio e de arquitetura carregadas, a segunda apoiada na primeira.
    fn with_guideline_chain() -> Flow {
        let flow = Flow::with_frozen_spec();
        flow.write_guideline("pay-upfront", "business");
        flow.write_guideline("hexagonal", "architecture");
        flow.run_ok(&["load"]);
        flow.commit_everything();
        flow.attest_the_required_checks();
        flow.rest_on(ARCHITECTURE_GUIDELINE, BUSINESS_GUIDELINE);

        flow
    }

    /// Carrega a nova diretriz de negócio e apaga o arquivo da antiga, que fica órfã.
    fn orphan_the_business_guideline(&self) {
        self.write_guideline("pay-monthly", "business");
        self.run_ok(&["load"]);
        fs::remove_file(self.repo.join(".omhl/guidelines/pay-upfront.toml"))
            .expect("the guideline file is removed");
        publish_origin_main(&self.repo);
    }

    fn retire_the_business_guideline(&self) -> Value {
        self.run_ok(&[
            "guideline",
            "retire",
            BUSINESS_GUIDELINE,
            "--by",
            NEW_BUSINESS_GUIDELINE,
            "--reason",
            REASON,
        ])
    }

    fn open_a_divergence(&self) {
        self.append(&[node(DIVERGENCE, "divergence", divergence_data())]);
    }

    fn write_amendment(&self) {
        fs::write(self.spec_dir().join("amendment-01.md"), amendment_text())
            .expect("the amendment is written");
    }

    /// Revisão `spec-stale` da divergência: append-only, com `base` na revisão corrente.
    fn approve_the_amendment(&self) {
        let current = self.run_ok(&["get", DIVERGENCE]);
        let mut data = divergence_data();
        data["resolution"] = json!("spec-stale");
        data["amendment"] = json!("amendment-01");
        data["confirmed_by"] = confirmed_by("Approve amendment-01?", "Yes, approved.");
        let mut revision = node(DIVERGENCE, "divergence", data);
        revision["base"] = current["node"]["record_id"].clone();

        self.append(&[revision]);
    }

    /// Os dois checks nativos que o gate do PR exige.
    fn attest_the_required_checks(&self) {
        for check in ["checks.run-tests", "checks.ci-green-before-merge"] {
            self.run_ok(&["attest", check, W1, "--outcome", "passed"]);
        }
    }

    /// A árvore precisa estar limpa para o `close`.
    fn close(&self) -> Value {
        self.run_ok(&["close", W1])
    }
}

// O `PATH` do filho é só esta pasta: procura o `git` no `PATH` do teste.
fn find_in_path(program: &str) -> PathBuf {
    let path = env::var_os("PATH").expect("the test has a PATH");

    env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("{program} is not on the PATH"))
}

fn json_line(text: &str) -> Value {
    serde_json::from_str(text.trim_end()).expect("the line is JSON")
}

fn node(id: &str, type_name: &str, data: Value) -> Value {
    let mut item = json!({ "body": { "kind": "node", "id": id, "type": type_name } });
    item["body"]["data"] = data;

    item
}

fn relation(relation_type: &str, from: &str, to: &str) -> Value {
    json!({ "body": { "kind": "relation", "relation_type": relation_type, "from": from, "to": to } })
}

fn business_premise_data() -> Value {
    json!({
        "text": "users must log in before using the app",
        "kind": "business",
        "work_item": W1,
        "status": "confirmed",
        "confirmed_by": confirmed_by("Is this premise right?", "Yes, it is."),
    })
}

fn decision_payload() -> Value {
    json!({
        "text": "keep the session in a cookie",
        "work_item": W1,
        "evidence": [{ "source": "docs", "summary": "the docs recommend cookies" }],
        "discarded": crate::support::omhl::discarded_option(),
    })
}

fn confirmed_by(question: &str, answer: &str) -> Value {
    json!({ "by": "person:ana", "question": question, "answer": answer })
}

fn divergence_data() -> Value {
    json!({
        "source_ref": "CMP-001",
        "kind": "partial",
        "text": "the code records the access and the spec does not say so",
        "evidence": [{ "source": "src/login.rs", "summary": "login records the access" }],
        "resolution": "open",
        "work_item": W1,
    })
}

const VALID_PART: &str = "## Objetivo

Permitir o login.

## Diretivas e premissas aplicáveis

- premises.login-rule

## Comportamentos

- CMP-001: o sistema autentica o usuário.

## Critérios de aceitação

- CA-001: login válido devolve sessão.

## Fora de escopo

Logout.
";

fn amendment_text() -> String {
    format!(
        "## Divergência

{DIVERGENCE}

## Correções

- EMD-001 CMP-001: o sistema autentica o usuário e registra o acesso.

## Motivo

A spec omitia o registro de acesso.
"
    )
}

fn error_code(output: &Output) -> Value {
    json_line(&output.stderr)["error"]["code"].clone()
}

fn missing_atoms(output: &Output) -> Value {
    json_line(&output.stderr)["error"]["details"][0]["context"]["missing"].clone()
}

/// A pergunta do relatório do gate com o `label` dado.
fn gate_question(gate: &Value, label: &str) -> Value {
    gate["questions"]
        .as_array()
        .expect("the gate lists its questions")
        .iter()
        .find(|question| question["label"] == label)
        .unwrap_or_else(|| panic!("the gate asks {label}: {gate}"))
        .clone()
}

fn decision(output: &Output) -> Value {
    json_line(&output.stdout)["hookSpecificOutput"]["permissionDecision"].clone()
}

// O ciclo do AC 16, passo a passo, pela CLI

#[test]
fn it_should_refuse_the_worktree_when_there_is_no_confirmed_premise() {
    let flow = Flow::new();
    flow.open_work_item();

    let gate = flow.gate_worktree();

    assert_eq!(
        (gate.code, error_code(&gate), missing_atoms(&gate)),
        (
            Some(1),
            json!("worktree-gate-refused"),
            json!(["business-premise", "spec"])
        )
    );
}

#[test]
fn it_should_refuse_the_worktree_when_the_premise_is_confirmed_and_there_is_no_spec() {
    let flow = Flow::new();
    flow.open_work_item();
    flow.confirm_business_premise();

    let gate = flow.gate_worktree();

    assert_eq!(
        (gate.code, error_code(&gate), missing_atoms(&gate)),
        (Some(1), json!("worktree-gate-refused"), json!(["spec"]))
    );
}

#[test]
fn it_should_validate_the_spec_the_agent_wrote() {
    let flow = Flow::new();
    flow.open_work_item();
    flow.confirm_business_premise();
    flow.write_valid_spec();

    let validated = flow.run_ok(&["spec", "validate", W1]);

    assert_eq!(
        validated,
        json!({ "ok": true, "parts": ["part-01.md"], "amendments": [] })
    );
}

#[test]
fn it_should_allow_the_worktree_once_the_premise_is_confirmed_and_the_spec_is_valid() {
    let flow = Flow::new();
    flow.open_work_item();
    flow.confirm_business_premise();
    flow.write_valid_spec();

    let allowed = flow.run_ok(&["gate-worktree", "--branch", BRANCH]);

    assert_eq!(
        allowed,
        json!({ "allowed": true, "branch": BRANCH, "reason": "matrix-satisfied" })
    );
}

// A sessão principal sob o Claude Code e um papel do plugin, no mesmo repositório

impl Flow {
    /// O comando com `CLAUDECODE=1`; com `OMHL_ROLE` quando `role` é dado.
    fn session_command(&self, role: Option<&str>, args: &[&str]) -> Cmd {
        let command = self.command(args).env("CLAUDECODE", "1");

        match role {
            Some(role) => command.env("OMHL_ROLE", role),
            None => command,
        }
    }

    fn session_ok(&self, role: Option<&str>, args: &[&str]) -> Value {
        let output = self.session_command(role, args).run();
        assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);

        json_line(&output.stdout)
    }

    fn session_append(&self, role: Option<&str>, items: &[Value]) -> Value {
        let request = json!({ "items": items });
        let output = self
            .session_command(role, &["append"])
            .stdin(request.to_string())
            .run();
        assert_eq!(
            output.code,
            Some(0),
            "{items:?} as {role:?}: {}",
            output.stderr
        );

        json_line(&output.stdout)
    }
}

const TECHNICAL_PREMISE: &str = "premises.session-cookie";

/// O `w1` `feat` no fluxo `solo` com a premissa de negócio do dono, a premissa técnica confirmada
/// por `solo`, a decisão apoiada nela e a spec válida, tudo gravado pela sessão principal.
fn solo_delivery() -> Flow {
    let flow = Flow::new();
    let work_item = json!({ "title": "login", "status": "open", "type": "feat", "flow": "solo" });
    flow.session_append(None, &[node(W1, "work-item", work_item)]);
    flow.session_append(
        None,
        &[node(BUSINESS_PREMISE, "premise", business_premise_data())],
    );
    let technical = json!({
        "text": "the session is kept in a signed cookie",
        "kind": "technical",
        "work_item": W1,
        "status": "confirmed",
        "confirmed_by": {
            "by": "solo",
            "question": "Where is the session kept?",
            "answer": "In a signed cookie, as src/login.rs does.",
        },
    });
    flow.session_append(None, &[node(TECHNICAL_PREMISE, "premise", technical)]);
    flow.session_append(None, &[node(DECISION, "decision", decision_payload())]);
    flow.session_append(None, &[relation("rests-on", DECISION, TECHNICAL_PREMISE)]);
    flow.write_valid_spec();
    let technical = flow.run_ok(&["get", TECHNICAL_PREMISE]);
    assert_eq!(technical["node"]["author"]["agent"], json!("omhl:solo"));

    flow
}

#[test]
fn it_should_deliver_a_solo_work_item_from_the_worktree_to_the_close_keeping_its_flow() {
    let flow = solo_delivery();
    let allowed = flow.gate_worktree();
    assert_eq!(allowed.code, Some(0), "stderr: {}", allowed.stderr);
    flow.create_branch();
    let switched = git_in(&flow.repo, &["switch", "-q", BRANCH]);
    assert!(switched.status.success(), "git switch failed");

    let opened = flow.session_append(
        Some("omhl:verifier"),
        &[node(DIVERGENCE, "divergence", divergence_data())],
    );
    let open_divergence = flow.run_ok(&["get", DIVERGENCE]);
    assert_eq!(open_divergence["node"]["data"]["resolution"], json!("open"));

    let new_evidence = json!({ "source": "src/login.rs", "summary": "fixed in the last commit" });
    let mut fixed = divergence_data();
    fixed["resolution"] = json!("code-fixed");
    fixed["evidence"]
        .as_array_mut()
        .expect("evidence is a list")
        .push(new_evidence.clone());
    let mut revision = node(DIVERGENCE, "divergence", fixed);
    revision["base"] = opened["records"][0]["id"].clone();
    flow.session_append(Some("omhl:verifier"), &[revision]);
    let fixed_divergence = flow.run_ok(&["get", DIVERGENCE]);
    assert_eq!(
        fixed_divergence["node"]["data"]["resolution"],
        json!("code-fixed")
    );
    assert_eq!(
        fixed_divergence["node"]["author"]["agent"],
        json!("omhl:verifier")
    );
    assert!(
        fixed_divergence["node"]["data"]["evidence"]
            .as_array()
            .expect("evidence is a list")
            .contains(&new_evidence),
        "new evidence is stored: {}",
        fixed_divergence["node"]["data"]["evidence"]
    );

    let gate = flow.session_command(None, &["gate-delivery", W1]).run();

    assert_eq!(gate.code, Some(0), "stderr: {}", gate.stderr);
    flow.session_ok(None, &["close", W1]);
    let closed = flow.run_ok(&["get", W1]);
    assert_eq!(closed["node"]["data"]["status"], json!("closed"));
    assert_eq!(closed["node"]["data"]["flow"], json!("solo"));
}

#[test]
fn it_should_follow_the_work_item_flow_through_the_cli_when_switching_roles_to_solo_and_back() {
    let flow = Flow::new();
    let roles_work_item = json!({ "title": "login", "status": "open", "flow": "roles" });
    let created = flow.session_append(None, &[node(W1, "work-item", roles_work_item)]);
    let assumed_business = flow.session_append(
        Some("omhl:analyst"),
        &[node(
            BUSINESS_PREMISE,
            "premise",
            json!({
                "text": "users must log in before using the app",
                "kind": "business",
                "origin": "late",
                "work_item": W1,
                "status": "assumed",
            }),
        )],
    );
    flow.session_append(
        Some("omhl:architect"),
        &[node(DECISION, "decision", decision_payload())],
    );

    let mut to_solo = node(
        W1,
        "work-item",
        json!({ "title": "login", "status": "open", "flow": "solo" }),
    );
    to_solo["base"] = created["records"][0]["id"].clone();
    let moved_to_solo = flow.session_append(None, &[to_solo]);
    let mut confirmed_data = business_premise_data();
    confirmed_data["origin"] = json!("late");
    let mut confirmed_business = node(BUSINESS_PREMISE, "premise", confirmed_data);
    confirmed_business["base"] = assumed_business["records"][0]["id"].clone();
    flow.session_append(None, &[confirmed_business]);
    let premise = json!({
        "text": "the session is kept in a signed cookie",
        "kind": "technical",
        "work_item": W1,
        "status": "assumed",
    });
    flow.session_append(None, &[node(TECHNICAL_PREMISE, "premise", premise)]);
    let opened_divergence = flow.session_append(
        Some("omhl:verifier"),
        &[node(DIVERGENCE, "divergence", divergence_data())],
    );
    let mut accepted_data = divergence_data();
    accepted_data["resolution"] = json!("accepted");
    let new_evidence = json!({ "source": "docs/login.md", "summary": "accepted as intentional" });
    accepted_data["evidence"]
        .as_array_mut()
        .expect("evidence is an array")
        .push(new_evidence.clone());
    let mut accepted_divergence = node(DIVERGENCE, "divergence", accepted_data);
    accepted_divergence["base"] = opened_divergence["records"][0]["id"].clone();
    flow.session_append(None, &[accepted_divergence]);

    let mut back_to_roles = node(
        W1,
        "work-item",
        json!({ "title": "login", "status": "open", "flow": "roles" }),
    );
    back_to_roles["base"] = moved_to_solo["records"][0]["id"].clone();
    flow.session_append(None, &[back_to_roles]);
    let next_decision = "decisions.next-cookie";
    flow.session_append(None, &[node(next_decision, "decision", decision_payload())]);

    let first_decision = flow.session_command(None, &["get", DECISION]).run();
    assert_eq!(
        first_decision.code,
        Some(0),
        "stderr: {}",
        first_decision.stderr
    );
    assert_eq!(
        json_line(&first_decision.stdout)["node"]["author"]["agent"],
        json!("omhl:architect")
    );
    let confirmed = flow.session_ok(None, &["get", BUSINESS_PREMISE]);
    assert_eq!(confirmed["node"]["author"]["agent"], json!("omhl:solo"));
    assert_eq!(confirmed["node"]["data"]["status"], json!("confirmed"));
    assert_eq!(
        flow.session_ok(None, &["get", TECHNICAL_PREMISE])["node"]["author"]["agent"],
        json!("omhl:solo")
    );
    let divergence = flow.session_ok(None, &["get", DIVERGENCE]);
    assert_eq!(divergence["node"]["author"]["agent"], json!("claude"));
    assert_eq!(divergence["node"]["data"]["resolution"], json!("accepted"));
    assert_eq!(
        divergence["node"]["data"]["evidence"],
        json!([divergence_data()["evidence"][0], new_evidence])
    );
    assert_eq!(
        flow.session_ok(None, &["get", next_decision])["node"]["author"]["agent"],
        json!("claude")
    );
}

#[test]
fn it_should_deny_an_edit_of_the_spec_once_the_branch_exists() {
    let flow = Flow::with_frozen_spec();

    let locked = flow.spec_lock("Edit", "part-01.md");

    assert_eq!((locked.code, decision(&locked)), (Some(0), json!("deny")));
}

#[test]
fn it_should_name_the_next_amendment_when_it_denies_an_edit_of_the_spec() {
    let flow = Flow::with_frozen_spec();

    let locked = flow.spec_lock("Edit", "part-01.md");

    let reason = json_line(&locked.stdout)["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .expect("the reason is text")
        .to_owned();
    assert!(
        reason.starts_with("spec-frozen") && reason.contains("amendment-01.md"),
        "reason: {reason}"
    );
}

#[test]
fn it_should_let_the_agent_create_the_next_amendment_once_the_spec_is_frozen() {
    let flow = Flow::with_frozen_spec();

    let allowed = flow.spec_lock("Write", "amendment-01.md");

    assert_eq!(
        (allowed.code, allowed.stdout, allowed.stderr),
        (Some(0), String::new(), String::new())
    );
}

#[test]
fn it_should_list_a_technical_gap_and_its_answer_in_the_answers_report() {
    let flow = Flow::with_frozen_spec();
    flow.answer_a_technical_gap();

    let report = flow.run_ok(&["report", "answers", "--work-item", W1]);

    let gap = &report["gaps"][0];
    assert_eq!(
        (
            &gap["id"],
            &gap["state"],
            &gap["answered_by"],
            &gap["answerer"]
        ),
        (
            &json!(GAP),
            &json!("answered"),
            &json!(GAP_ANSWER),
            &json!("autonomous")
        )
    );
}

#[test]
fn it_should_validate_a_pending_amendment_without_approving_it() {
    let flow = Flow::with_frozen_spec();
    flow.open_a_divergence();
    flow.write_amendment();

    let validated = flow.run_ok(&["spec", "validate", W1]);

    assert_eq!(
        validated["amendments"],
        json!([{ "name": "amendment-01.md", "state": "pending", "violations": [] }])
    );
}

#[test]
fn it_should_validate_the_spec_with_the_amendment_approved() {
    let flow = Flow::with_frozen_spec();
    flow.open_a_divergence();
    flow.write_amendment();
    flow.approve_the_amendment();

    let validated = flow.run_ok(&["spec", "validate", W1]);

    assert_eq!(
        validated,
        json!({
            "ok": true,
            "parts": ["part-01.md"],
            "amendments": [{ "name": "amendment-01.md", "state": "approved", "violations": [] }],
        })
    );
}

#[test]
fn it_should_pass_the_delivery_gate_after_the_cycle() {
    let flow = Flow::with_frozen_spec();
    flow.answer_a_technical_gap();
    flow.open_a_divergence();
    flow.write_amendment();
    flow.approve_the_amendment();
    flow.attest_the_required_checks();

    let gate = flow.run_ok(&["gate-delivery", W1]);

    assert_eq!(gate["passed"], json!(true));
}

#[test]
fn it_should_fail_the_gate_for_an_unanchored_decision_and_pass_once_anchored() {
    let flow = Flow::with_frozen_spec();
    flow.attest_the_required_checks();
    flow.record_a_decision();
    let unanchored = flow.run_ok(&["gate-delivery", W1]);

    flow.rest_the_decision_on_the_business_premise();
    let anchored = flow.run_ok(&["gate-delivery", W1]);

    assert_eq!(
        (unanchored["passed"].clone(), anchored["passed"].clone()),
        (json!(false), json!(true))
    );
}

#[test]
fn it_should_serialize_the_next_step_only_on_a_failing_question() {
    let flow = Flow::with_frozen_spec();
    flow.attest_the_required_checks();
    flow.record_a_decision();

    let gate = flow.run_ok(&["gate-delivery", W1]);

    let failing = gate_question(&gate, "decisions-anchored");
    let passing = gate_question(&gate, "anchors-confirmed");
    assert_eq!(
        (failing["passed"].clone(), failing["next_step"].clone()),
        (
            json!(false),
            json!(
                "if a confirmed guideline or premise genuinely supports the decision, record a rests-on to it; otherwise leave this warning open and report it to the owner"
            )
        )
    );
    assert_eq!(passing.get("next_step"), None);
}

#[test]
fn it_should_fail_the_unanchored_decision_with_a_next_step_when_guidelines_exist() {
    let flow = Flow::with_guideline_chain();
    flow.record_a_decision();

    let gate = flow.run_ok(&["gate-delivery", W1]);

    let question = gate_question(&gate, "decisions-anchored");
    assert_eq!(question["passed"], json!(false));
    assert!(
        question["next_step"]
            .as_str()
            .is_some_and(|step| !step.is_empty()),
        "question: {question}"
    );
}

#[test]
fn it_should_pass_the_anchor_questions_once_the_decision_rests_on_the_architecture_guideline() {
    let flow = Flow::with_guideline_chain();
    flow.record_a_decision();
    flow.rest_on(DECISION, ARCHITECTURE_GUIDELINE);

    let gate = flow.run_ok(&["gate-delivery", W1]);

    assert_eq!(
        (
            gate_question(&gate, "decisions-anchored")["passed"].clone(),
            gate_question(&gate, "anchors-confirmed")["passed"].clone()
        ),
        (json!(true), json!(true))
    );
}

#[test]
fn it_should_report_the_retired_guideline_and_its_successor() {
    let flow = Flow::with_guideline_chain();
    flow.orphan_the_business_guideline();

    let report = flow.retire_the_business_guideline();

    assert_eq!(
        report,
        json!({
            "retired": BUSINESS_GUIDELINE,
            "superseded_by": NEW_BUSINESS_GUIDELINE,
            "reason": REASON,
        })
    );
}

#[test]
fn it_should_drop_the_retired_guideline_from_the_session_context() {
    let flow = Flow::with_guideline_chain();
    flow.orphan_the_business_guideline();
    flow.retire_the_business_guideline();

    let context = flow.run_ok(&["render"]);

    let text = context["text"].as_str().expect("the render has a text");
    assert!(!text.contains(BUSINESS_GUIDELINE), "context: {text}");
    assert!(text.contains(NEW_BUSINESS_GUIDELINE), "context: {text}");
}

#[test]
fn it_should_keep_the_hash_chain_valid_after_retiring_a_guideline() {
    let flow = Flow::with_guideline_chain();
    flow.orphan_the_business_guideline();
    flow.retire_the_business_guideline();

    let verified = flow.run_ok(&["verify"]);

    assert_eq!(verified["ok"], json!(true));
}

#[test]
fn it_should_close_with_a_retro_that_carries_the_approved_amendment() {
    let flow = Flow::with_frozen_spec();
    flow.answer_a_technical_gap();
    flow.open_a_divergence();
    flow.write_amendment();
    flow.approve_the_amendment();
    flow.attest_the_required_checks();

    let closed = flow.close();

    assert_eq!(
        closed["retro"],
        json!({
            "divergences": [{ "kind": "partial", "resolution": "spec-stale", "ids": [DIVERGENCE] }],
            "amendments": {
                "approved": [{ "divergence": DIVERGENCE, "name": "amendment-01.md" }],
                "pending": [],
            },
            "no_criterion": [{ "gap": GAP, "answered_by": GAP_ANSWER }],
            "technical_facts": [],
            "open_gaps": [],
        })
    );
}

#[test]
fn it_should_close_with_a_null_retro_when_there_is_no_divergence_and_no_gap() {
    let flow = Flow::with_frozen_spec();
    flow.attest_the_required_checks();

    let closed = flow.close();

    assert_eq!(closed["retro"], Value::Null);
}
