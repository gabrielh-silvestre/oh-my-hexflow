use std::process::ExitCode;

use crate::support;

use hexcore::{Config, RecordId};
use omhl::error::{OmhlError, RuleCode};
use omhl::facade::{Omhl, OmhlDeps};
use serde_json::{Value, json};
use support::delivery_gate::relation_item;
use support::forge::forge;
use support::git::git_ok;
use support::guideline_retire::{REASON, no_destination_warning};
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::merge_app::{W1, W1_BRANCH, chore_work_item_data};
use support::omhl::{append_as, node_item, revision_item};
use support::project::Project;
use support::{
    DEFINITIONS, FakeProbe, FixedClock, NO_SESSION, SeqIds, agent_author, loader_author,
};

const LOADER_TARGET: &str = "guidelines.loader-exemption-target";
const ADJ: &str = "harness-adjustments.loader-exemption-adj";
const BASE_POINTER: &str = "/items/0/base";
const CONFIRMED_BY_POINTER: &str = "/items/0/body/data/confirmed_by";
const TRANSPOSITION_POINTER: &str = "/items/0/body/data/transposition";
const RETIREMENT_REASON_POINTER: &str = "/items/0/body/data/retirement_reason";
const INTEGRATION_WORKFLOW: &str = "version = 1\n\n[branch]\nintegration = \"develop\"\n";

const GUIDELINE_RETIRE_CAUSE: &str = "a guideline can only be retired by the retire command";
const GUIDELINE_RETIRE_NEXT: &str = "retire a guideline with omhl guideline retire";
const GUIDELINE_RETIRED_CAUSE: &str =
    "a retired guideline cannot be transposed, anchored or have its transposition changed";
const GUIDELINE_RETIRED_NEXT: &str = "point the record at a guideline in force";
const TRANSPOSITION_TRANSITION_CAUSE: &str =
    "this change of transposition is not allowed through append";
const TRANSPOSITION_TRANSITION_NEXT: &str = "declare transposed only from partially-transposed and revoke only from transposed; the close writes partially-transposed";

struct RevisionOutcomes {
    api: Result<usize, OmhlError>,
    agent: (ExitCode, String, String),
    json: (ExitCode, String, String),
}

fn stored_confirmation() -> Value {
    json!({
        "by": "person:owner",
        "question": "Is transposition complete?",
        "answer": "Yes, it is complete.",
    })
}

fn fresh_confirmation() -> Value {
    json!({
        "by": "person:owner",
        "question": "Confirm the new transposition state?",
        "answer": "Yes, confirmed with a fresh answer.",
    })
}

fn guideline_data(
    force: Option<&str>,
    transposition: Option<&str>,
    transposition_confirmed_by: Option<Value>,
) -> Value {
    guideline_data_with_text(
        "Loader guideline.",
        force,
        transposition,
        transposition_confirmed_by,
    )
}

fn guideline_data_with_text(
    text: &str,
    force: Option<&str>,
    transposition: Option<&str>,
    transposition_confirmed_by: Option<Value>,
) -> Value {
    let mut data = json!({
        "text": text,
        "kind": "business",
    });
    if let Some(force) = force {
        data["force"] = json!(force);
    }
    if let Some(transposition) = transposition {
        data["transposition"] = json!(transposition);
    }
    if let Some(confirmation) = transposition_confirmed_by {
        data["transposition_confirmed_by"] = confirmation;
    }

    data
}

fn get_guideline_node(project: &Project, id: &str) -> Value {
    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &["--format", "json", "get", id],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    json_line(&stdout)["node"].clone()
}

fn revision_request_body(base: &str, revision: &Value) -> String {
    json!({
        "items": [{
            "body": {
                "kind": "node",
                "id": LOADER_TARGET,
                "type": "guideline",
                "base": base,
                "data": revision,
            }
        }]
    })
    .to_string()
}

fn retired_not_transposed_project() -> (Project, String) {
    let project = Project::with_git("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            LOADER_TARGET,
            "guideline",
            guideline_data(Some("in-force"), Some("not-transposed"), None),
        )],
    );

    let (code, _, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "guideline",
            "retire",
            LOADER_TARGET,
            "--reason",
            REASON,
        ],
        "",
    );
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");

    let node = get_guideline_node(&project, LOADER_TARGET);
    assert_eq!(node["data"]["force"], json!("retired"));
    assert_eq!(node["data"]["transposition"], json!("not-transposed"));
    let base = node["record_id"].as_str().expect("record id").to_owned();

    (project, base)
}

fn run_revision_all_paths_with(
    prepare: impl Fn() -> (Project, String),
    revision: &Value,
) -> RevisionOutcomes {
    let (api_project, api_base) = prepare();
    let api_base = RecordId::parse(&api_base).expect("record id");
    let clock = FixedClock::default();
    let ids = SeqIds::new();
    // Skip id 1, which `forge` already used for the initial record in `prepare()`.
    // A escrita que preparou o banco já gastou um id por definição e um pelo registro.
    for _ in 0..=DEFINITIONS {
        let _ = hexcore::IdGenerator::next(&ids);
    }
    let probe = FakeProbe::failing();
    let mut omhl = Omhl::open(
        &Config::new(api_project.db_path()),
        OmhlDeps {
            clock: &clock,
            ids: &ids,
            probe: &probe,
            session: &NO_SESSION,
        },
    )
    .expect("omhl opens");
    let api = append_as(
        &mut omhl,
        agent_author(),
        vec![revision_item(
            LOADER_TARGET,
            "guideline",
            revision.clone(),
            &api_base,
        )],
    )
    .map(|outcome| outcome.records.len());

    let (agent_project, agent_base) = prepare();
    let agent_body = revision_request_body(&agent_base, revision);
    let agent = run_cli_at(
        agent_project.dir(),
        agent_project.xdg(),
        true,
        &["append"],
        &agent_body,
    );

    let (json_project, json_base) = prepare();
    let json_body = revision_request_body(&json_base, revision);
    let json = run_cli_at(
        json_project.dir(),
        json_project.xdg(),
        true,
        &["--format", "json", "append"],
        &json_body,
    );

    RevisionOutcomes { api, agent, json }
}

fn run_revision_all_paths(initial: &Value, revision: &Value) -> RevisionOutcomes {
    run_revision_all_paths_with(
        || {
            let project = Project::new("acme");
            forge(
                &project,
                loader_author(),
                vec![node_item(LOADER_TARGET, "guideline", initial.clone())],
            );
            let base = get_guideline_node(&project, LOADER_TARGET)["record_id"]
                .as_str()
                .expect("record id")
                .to_owned();

            (project, base)
        },
        revision,
    )
}

fn guided_agent_stderr(code: &str, cause: &str, pointer: &str, next_step: &str) -> String {
    format!("✘ {code} · {cause}\n  - {pointer}\nNext: {next_step}.\n")
}

fn guided_rule_json(code: &str, cause: &str, pointer: &str, next_step: &str) -> Value {
    json!({
        "error": {
            "code": code,
            "message": cause,
            "details": [{
                "path": pointer,
                "code": code,
                "message": cause,
                "next_step": next_step,
            }],
        }
    })
}

fn unguided_agent_stderr(code: &str, pointer: &str) -> String {
    format!("✘ {code} · {code} at {pointer}\n  - {pointer} · {code}\n")
}

fn unguided_rule_json(code: &str, pointer: &str) -> Value {
    json!({
        "error": {
            "code": code,
            "message": format!("{code} at {pointer}"),
            "details": [{
                "path": pointer,
                "code": code,
                "message": code,
            }],
        }
    })
}

fn assert_accepted(outcomes: RevisionOutcomes) {
    assert_eq!(outcomes.api, Ok(1));

    let (agent_code, _agent_stdout, agent_stderr) = outcomes.agent;
    assert_eq!(agent_code, ExitCode::SUCCESS, "{agent_stderr}");
    assert_eq!(agent_stderr, "");

    let (json_code, json_stdout, json_stderr) = outcomes.json;
    assert_eq!(json_code, ExitCode::SUCCESS, "{json_stderr}");
    assert_eq!(json_stderr, "");
    assert_eq!(
        json_line(&json_stdout)["records"].as_array().map(Vec::len),
        Some(1)
    );
}

fn assert_unguided_rule(
    outcomes: RevisionOutcomes,
    rule_code: RuleCode,
    code_str: &str,
    pointer: &str,
) {
    assert_eq!(outcomes.api, Err(OmhlError::rule(rule_code, pointer)));

    let (agent_code, agent_stdout, agent_stderr) = outcomes.agent;
    assert_eq!(agent_code, ExitCode::FAILURE);
    assert_eq!(agent_stdout, "");
    assert_eq!(agent_stderr, unguided_agent_stderr(code_str, pointer));

    let (json_code, json_stdout, json_stderr) = outcomes.json;
    assert_eq!(json_code, ExitCode::FAILURE);
    assert_eq!(json_stdout, "");
    assert_eq!(
        json_line(&json_stderr),
        unguided_rule_json(code_str, pointer)
    );
}

fn assert_guided_rule(
    outcomes: RevisionOutcomes,
    rule_code: RuleCode,
    code_str: &str,
    cause: &str,
    pointer: &str,
    next_step: &str,
) {
    assert_eq!(outcomes.api, Err(OmhlError::rule(rule_code, pointer)));

    let (agent_code, agent_stdout, agent_stderr) = outcomes.agent;
    assert_eq!(agent_code, ExitCode::FAILURE);
    assert_eq!(agent_stdout, "");
    assert_eq!(
        agent_stderr,
        guided_agent_stderr(code_str, cause, pointer, next_step)
    );

    let (json_code, json_stdout, json_stderr) = outcomes.json;
    assert_eq!(json_code, ExitCode::FAILURE);
    assert_eq!(json_stdout, "");
    assert_eq!(
        json_line(&json_stderr),
        guided_rule_json(code_str, cause, pointer, next_step)
    );
}

fn project_on_work_branch() -> Project {
    let project = Project::with_workflow(Some(INTEGRATION_WORKFLOW));
    git_ok(project.dir(), &["switch", "-q", "-c", W1_BRANCH]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "delivery"],
    );
    git_ok(project.dir(), &["branch", "develop"]);
    git_ok(project.dir(), &["switch", "-q", W1_BRANCH]);

    project
}

fn head_sha(project: &Project) -> String {
    git_ok(project.dir(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned()
}

fn seed_loader_close_graph(project: &Project, commit: &str) {
    forge(
        project,
        loader_author(),
        vec![
            node_item(W1, "work-item", chore_work_item_data("Close loader")),
            node_item(
                LOADER_TARGET,
                "guideline",
                guideline_data(Some("in-force"), None, None),
            ),
            node_item(
                ADJ,
                "harness-adjustment",
                json!({
                    "text": "Pin the harness change.",
                    "work_item": W1,
                    "commit": commit,
                }),
            ),
            relation_item("transposes", ADJ, LOADER_TARGET),
        ],
    );
}

#[test]
fn it_should_accept_loader_guideline_transposition_from_partially_transposed_to_transposed() {
    let initial = guideline_data(Some("in-force"), Some("partially-transposed"), None);
    let revision = guideline_data(
        Some("in-force"),
        Some("transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_accepted(outcomes);
}

#[test]
fn it_should_accept_loader_guideline_revocation_from_transposed_to_partially_transposed() {
    let initial = guideline_data(
        Some("in-force"),
        Some("transposed"),
        Some(stored_confirmation()),
    );
    let revision = guideline_data(
        Some("in-force"),
        Some("partially-transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_accepted(outcomes);
}

#[test]
fn it_should_require_confirmation_when_adding_fresh_on_not_transposed_loader_guideline() {
    let initial = guideline_data(Some("in-force"), Some("not-transposed"), None);
    let revision = guideline_data(
        Some("in-force"),
        Some("not-transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_unguided_rule(
        outcomes,
        RuleCode::ConfirmationRequired,
        "confirmation-required",
        CONFIRMED_BY_POINTER,
    );
}

#[test]
fn it_should_require_confirmation_when_replacing_stored_confirmation_on_not_transposed_loader_guideline()
 {
    let initial = guideline_data(
        Some("in-force"),
        Some("not-transposed"),
        Some(stored_confirmation()),
    );
    let revision = guideline_data(
        Some("in-force"),
        Some("not-transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_unguided_rule(
        outcomes,
        RuleCode::ConfirmationRequired,
        "confirmation-required",
        CONFIRMED_BY_POINTER,
    );
}

#[test]
fn it_should_require_confirmation_when_revising_partially_transposed_loader_guideline_with_identical_data()
 {
    let initial = guideline_data(Some("in-force"), Some("partially-transposed"), None);
    let revision = guideline_data(Some("in-force"), Some("partially-transposed"), None);

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_unguided_rule(
        outcomes,
        RuleCode::ConfirmationRequired,
        "confirmation-required",
        CONFIRMED_BY_POINTER,
    );
}

#[test]
fn it_should_require_confirmation_when_transposing_loader_guideline_with_changed_text() {
    let initial = guideline_data(Some("in-force"), Some("partially-transposed"), None);
    let revision = guideline_data_with_text(
        "Changed loader guideline.",
        Some("in-force"),
        Some("transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_unguided_rule(
        outcomes,
        RuleCode::ConfirmationRequired,
        "confirmation-required",
        CONFIRMED_BY_POINTER,
    );
}

#[test]
fn it_should_refuse_retiring_transposed_loader_guideline_via_append() {
    let initial = guideline_data(
        Some("in-force"),
        Some("transposed"),
        Some(stored_confirmation()),
    );
    let revision = guideline_data(
        Some("retired"),
        Some("transposed"),
        Some(stored_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::GuidelineRetireByCommand,
        "guideline-retire-by-command",
        GUIDELINE_RETIRE_CAUSE,
        BASE_POINTER,
        GUIDELINE_RETIRE_NEXT,
    );
}

#[test]
fn it_should_refuse_retiring_and_transposing_loader_guideline_via_append() {
    let initial = guideline_data(Some("in-force"), Some("partially-transposed"), None);
    let revision = guideline_data(
        Some("retired"),
        Some("transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::GuidelineRetireByCommand,
        "guideline-retire-by-command",
        GUIDELINE_RETIRE_CAUSE,
        BASE_POINTER,
        GUIDELINE_RETIRE_NEXT,
    );
}

#[test]
fn it_should_refuse_a_retirement_reason_hidden_in_an_exempt_transposition() {
    let initial = guideline_data(Some("in-force"), Some("partially-transposed"), None);
    let mut revision = guideline_data(
        Some("in-force"),
        Some("transposed"),
        Some(fresh_confirmation()),
    );
    revision["retirement_reason"] = json!("written by hand");

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::GuidelineRetireByCommand,
        "guideline-retire-by-command",
        GUIDELINE_RETIRE_CAUSE,
        RETIREMENT_REASON_POINTER,
        GUIDELINE_RETIRE_NEXT,
    );
}

#[test]
fn it_should_refuse_reactivating_retired_transposed_loader_guideline_via_append() {
    let initial = guideline_data(
        Some("retired"),
        Some("transposed"),
        Some(stored_confirmation()),
    );
    let revision = guideline_data(
        Some("in-force"),
        Some("transposed"),
        Some(stored_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_unguided_rule(
        outcomes,
        RuleCode::ReactivationUnsupported,
        "reactivation-unsupported",
        BASE_POINTER,
    );
}

#[test]
fn it_should_refuse_changing_transposition_on_retired_transposed_loader_guideline() {
    let initial = guideline_data(
        Some("retired"),
        Some("transposed"),
        Some(stored_confirmation()),
    );
    let revision = guideline_data(
        Some("retired"),
        Some("partially-transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::GuidelineRetired,
        "guideline-retired",
        GUIDELINE_RETIRED_CAUSE,
        TRANSPOSITION_POINTER,
        GUIDELINE_RETIRED_NEXT,
    );
}

#[test]
fn it_should_retire_transposed_loader_guideline_via_retire_command() {
    let project = Project::with_git("acme");
    forge(
        &project,
        loader_author(),
        vec![node_item(
            LOADER_TARGET,
            "guideline",
            guideline_data(
                Some("in-force"),
                Some("transposed"),
                Some(stored_confirmation()),
            ),
        )],
    );

    let (code, stdout, stderr) = run_cli_at(
        project.dir(),
        project.xdg(),
        false,
        &[
            "--format",
            "json",
            "guideline",
            "retire",
            LOADER_TARGET,
            "--reason",
            REASON,
        ],
        "",
    );

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    assert_eq!(stderr, "");
    assert_eq!(
        json_line(&stdout),
        json!({
            "retired": LOADER_TARGET,
            "superseded_by": null,
            "reason": REASON,
            "warnings": no_destination_warning(),
        })
    );
    let node = get_guideline_node(&project, LOADER_TARGET);
    assert_eq!(node["data"]["force"], json!("retired"));
    assert_eq!(node["data"]["transposition"], json!("transposed"));
}

#[test]
fn it_should_partially_transpose_not_transposed_loader_guideline_via_close_command() {
    let project = project_on_work_branch();
    let commit = head_sha(&project);
    seed_loader_close_graph(&project, &commit);

    let (code, _, stderr) = run_cli_at(project.dir(), project.xdg(), false, &["close", W1], "");

    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    let node = get_guideline_node(&project, LOADER_TARGET);
    assert_eq!(node["data"]["transposition"], json!("partially-transposed"));
    assert!(
        node["data"].get("force").is_none() || node["data"]["force"] == json!("in-force"),
        "expected force to remain in-force, got: {}",
        node["data"]
    );
}

#[test]
fn it_should_refuse_replacing_confirmation_on_partially_transposed_loader_guideline() {
    let initial = guideline_data(
        Some("in-force"),
        Some("partially-transposed"),
        Some(stored_confirmation()),
    );
    let revision = guideline_data(
        Some("in-force"),
        Some("partially-transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::TranspositionTransitionInvalid,
        "transposition-transition-invalid",
        TRANSPOSITION_TRANSITION_CAUSE,
        TRANSPOSITION_POINTER,
        TRANSPOSITION_TRANSITION_NEXT,
    );
}

#[test]
fn it_should_refuse_setting_partially_transposed_on_not_transposed_loader_guideline() {
    let initial = guideline_data(Some("in-force"), Some("not-transposed"), None);
    let revision = guideline_data(
        Some("in-force"),
        Some("partially-transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::TranspositionTransitionInvalid,
        "transposition-transition-invalid",
        TRANSPOSITION_TRANSITION_CAUSE,
        TRANSPOSITION_POINTER,
        TRANSPOSITION_TRANSITION_NEXT,
    );
}

#[test]
fn it_should_refuse_reverting_partially_transposed_loader_guideline_to_not_transposed() {
    let initial = guideline_data(Some("in-force"), Some("partially-transposed"), None);
    let revision = guideline_data(Some("in-force"), Some("not-transposed"), None);

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::TranspositionTransitionInvalid,
        "transposition-transition-invalid",
        TRANSPOSITION_TRANSITION_CAUSE,
        TRANSPOSITION_POINTER,
        TRANSPOSITION_TRANSITION_NEXT,
    );
}

#[test]
fn it_should_refuse_setting_partially_transposed_on_retired_not_transposed_loader_guideline() {
    let revision = guideline_data(
        Some("retired"),
        Some("partially-transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths_with(retired_not_transposed_project, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::TranspositionTransitionInvalid,
        "transposition-transition-invalid",
        TRANSPOSITION_TRANSITION_CAUSE,
        TRANSPOSITION_POINTER,
        TRANSPOSITION_TRANSITION_NEXT,
    );
}

#[test]
fn it_should_refuse_declaring_transposed_directly_from_not_transposed_loader_guideline() {
    let initial = guideline_data(Some("in-force"), Some("not-transposed"), None);
    let revision = guideline_data(
        Some("in-force"),
        Some("transposed"),
        Some(fresh_confirmation()),
    );

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::TranspositionTransitionInvalid,
        "transposition-transition-invalid",
        TRANSPOSITION_TRANSITION_CAUSE,
        TRANSPOSITION_POINTER,
        TRANSPOSITION_TRANSITION_NEXT,
    );
}

#[test]
fn it_should_refuse_reverting_transposed_loader_guideline_directly_to_not_transposed() {
    let initial = guideline_data(
        Some("in-force"),
        Some("transposed"),
        Some(stored_confirmation()),
    );
    let revision = guideline_data(Some("in-force"), Some("not-transposed"), None);

    let outcomes = run_revision_all_paths(&initial, &revision);

    assert_guided_rule(
        outcomes,
        RuleCode::TranspositionTransitionInvalid,
        "transposition-transition-invalid",
        TRANSPOSITION_TRANSITION_CAUSE,
        TRANSPOSITION_POINTER,
        TRANSPOSITION_TRANSITION_NEXT,
    );
}
