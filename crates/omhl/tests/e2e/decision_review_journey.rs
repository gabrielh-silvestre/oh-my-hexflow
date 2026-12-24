//! A jornada da revisão de decisões pela CLI real: fato conferido, opção descartada, parecer de
//! outro autor, avisos que não seguram a entrega e o relatório.

use serde_json::{Value, json};

use crate::support::child::{Output, omhl};
use crate::support::git::git_ok;
use crate::support::knowledge::{
    SOURCE_FILE, SOURCE_TEXT, WORK_ITEM, decision, fact, legacy_decision, node, review, revision,
    write_source,
};
use crate::support::nesting::commit_all;
use crate::support::omhl::typed_work_item_data;
use crate::support::project::Project;

const BRANCH: &str = "chore/wi-ledger__work";
const FACT: &str = "facts.limit";
const DECISION: &str = "decisions.limit";
const EXCERPT: &str = "let limit = 10;";

/// Quem roda: a sessão do Claude Code escreve como `claude`, o terminal como `user`.
#[derive(Clone, Copy)]
enum By {
    Claude,
    User,
}

fn run(project: &Project, by: By, args: &[&str], stdin: &str) -> Output {
    let command = omhl(args)
        .cwd(project.dir())
        .xdg(project.xdg())
        .stdin(stdin);

    match by {
        By::Claude => command.env("CLAUDECODE", "1").run(),
        By::User => command.run(),
    }
}

fn read(project: &Project, args: &[&str]) -> (Option<i32>, Value) {
    let args: Vec<&str> = ["--format", "json"].iter().chain(args).copied().collect();
    let output = run(project, By::User, &args, "");

    (
        output.code,
        serde_json::from_str(output.stdout.trim_end()).expect(&output.stderr),
    )
}

fn append(project: &Project, by: By, item: &Value) -> Output {
    let request = json!({ "items": [item] }).to_string();

    run(project, by, &["--format", "json", "append"], &request)
}

fn accept(project: &Project, by: By, item: &Value) -> Value {
    let output = append(project, by, item);
    assert_eq!(output.code, Some(0), "{}", output.stderr);

    serde_json::from_str(output.stdout.trim_end()).expect("the output is JSON")
}

fn refusal_code(project: &Project, by: By, item: &Value) -> String {
    let output = append(project, by, item);
    assert_eq!(output.code, Some(1), "{}", output.stdout);
    let error: Value = serde_json::from_str(output.stderr.trim_end()).expect("the refusal is JSON");

    error["error"]["code"]
        .as_str()
        .expect("the refusal has a code")
        .to_owned()
}

fn record_count(project: &Project) -> Value {
    read(project, &["verify"]).1["total_records"].clone()
}

fn warned(output: &Value) -> Vec<(String, String)> {
    output["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            (
                entry["code"].as_str().unwrap_or_default().to_owned(),
                entry["decision"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

fn repository() -> Project {
    let project = Project::new("acme");
    write_source(project.dir(), SOURCE_FILE, SOURCE_TEXT);
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);
    git_ok(project.dir(), &["config", "user.name", "Test Author"]);
    git_ok(
        project.dir(),
        &["config", "user.email", "author@example.com"],
    );
    commit_all(&project, "base");
    accept(
        &project,
        By::Claude,
        &node(WORK_ITEM, "work-item", typed_work_item_data("Ledger")),
    );

    project
}

#[test]
fn it_should_check_the_sources_review_the_decision_and_report_without_holding_the_delivery() {
    let project = repository();
    let source = format!("{SOURCE_FILE}:4");

    // um trecho inventado é recusado e nada é gravado
    let before = record_count(&project);
    let invented = node(FACT, "fact", fact("code", &source, Some("let limit = 99;")));
    assert_eq!(
        refusal_code(&project, By::Claude, &invented),
        "excerpt-not-found"
    );
    assert_eq!(record_count(&project), before);

    // uma linha errada é gravada e o aviso mostra a certa
    let wrong_line = node(FACT, "fact", fact("code", &source, Some(EXCERPT)));
    let recorded = accept(&project, By::Claude, &wrong_line);
    assert_eq!(
        (
            &recorded["warnings"][0]["code"],
            &recorded["warnings"][0]["line"],
        ),
        (&json!("excerpt-line-differs"), &json!(2))
    );

    // uma decisão sem a opção descartada é recusada
    let undiscarded = node(DECISION, "decision", legacy_decision(&[FACT]));
    assert_eq!(
        refusal_code(&project, By::Claude, &undiscarded),
        "discarded-option-required"
    );
    accept(
        &project,
        By::Claude,
        &node(DECISION, "decision", decision(&[FACT])),
    );

    // o parecer reprovado aparece na branch e no portão de entrega, sem segurar nada
    accept(
        &project,
        By::User,
        &node(
            "decision-reviews.bad",
            "decision-review",
            review(DECISION, "unsupported", &[FACT]),
        ),
    );
    let unsupported = [(
        "decision-review-unsupported".to_owned(),
        DECISION.to_owned(),
    )];
    let (code, worktree) = read(&project, &["gate-worktree", "--branch", BRANCH]);
    assert_eq!(
        (code, &worktree["allowed"], warned(&worktree)),
        (Some(0), &json!(true), unsupported.to_vec())
    );
    let (code_with, delivery_with) = read(&project, &["gate-delivery", WORK_ITEM]);
    assert_eq!(warned(&delivery_with), unsupported);

    // corrigida e aprovada de novo, o portão de entrega responde o mesmo sem o aviso
    let base = read(&project, &["get", DECISION]).1["node"]["record_id"]
        .as_str()
        .expect("the decision exists")
        .to_owned();
    let mut corrected = decision(&[FACT]);
    corrected["text"] = json!("Keep the limit at eleven");
    accept(
        &project,
        By::Claude,
        &revision(DECISION, "decision", corrected, &base),
    );
    accept(
        &project,
        By::User,
        &node(
            "decision-reviews.ok",
            "decision-review",
            review(DECISION, "supported", &[]),
        ),
    );
    let (code_without, delivery_without) = read(&project, &["gate-delivery", WORK_ITEM]);
    assert_eq!(warned(&delivery_without), []);
    assert_eq!(
        (code_with, &delivery_with["passed"]),
        (code_without, &delivery_without["passed"])
    );

    // o autor não revisa a própria decisão
    accept(
        &project,
        By::User,
        &node("decisions.own", "decision", decision(&[FACT])),
    );
    let own = node(
        "decision-reviews.own",
        "decision-review",
        review("decisions.own", "supported", &[]),
    );
    assert_eq!(
        refusal_code(&project, By::User, &own),
        "review-author-forbidden"
    );

    // o relatório conta, mostra a decisão avisada como tratada e o que foi mostrado
    let (_, report) = read(&project, &["report", "decision-reviews"]);
    let totals = &report["totals"];
    assert_eq!(
        [
            "decisions",
            "supported",
            "unsupported",
            "missing",
            "facts",
            "judged_sources",
            "failed_sources",
            "warnings",
        ]
        .map(|key| totals[key].clone()),
        [2, 1, 0, 1, 1, 1, 1, 1].map(|count| json!(count))
    );
    assert_eq!(
        totals["handled"],
        json!({ "corrected": 1, "retired": 0, "taken_to_owner": 0 })
    );
    assert!(
        totals["shown"]["decision-review-unsupported"]
            .as_u64()
            .is_some_and(|times| times > 0),
        "{totals}"
    );
}
