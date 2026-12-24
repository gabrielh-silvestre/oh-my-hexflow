//! Work item aninhado: o pai dividido, cuja branch recebe a entrega dos filhos.

use hexcore::AppendItem;
use serde_json::{Value, json};
use std::process::Command;

use super::agent_author;
use super::forge::forge;
use super::git::git_ok;
use super::omhl::{closed_with_gate, node_item, work_item_data};
use super::project::Project;
use super::spec::write_valid_spec;

pub const PARENT: &str = "work-items.parent";
pub const PARENT_BRANCH: &str = "feat/wi-parent__epic";
pub const CHILD: &str = "work-items.child";
pub const CHILD_BRANCH: &str = "chore/wi-child__sub";

/// O pai aberto, com a divisão aprovada que entrega `child` na `PARENT_BRANCH`.
pub fn divided_parent(child: &str) -> AppendItem {
    let mut data = work_item_data("Parent");
    data["division"] = json!({
        "branch": PARENT_BRANCH,
        "children": [{ "id": child, "title": "Child", "depends_on": [] }],
        "confirmed_by": { "by": "person:gabriel", "question": "Approve?", "answer": "ok" },
    });
    node_item(PARENT, "work-item", data)
}

/// Os dados do work item `CHILD`, do tipo `chore`, aberto.
pub fn child_data() -> Value {
    json!({ "title": "Child", "status": "open", "type": "chore" })
}

/// O pai dividido e o filho `CHILD` aberto, gravados sem passar pela CLI.
pub fn project_with_child(workflow: Option<&str>) -> Project {
    let project = Project::with_workflow(workflow);
    forge(
        &project,
        agent_author(),
        vec![
            divided_parent(CHILD),
            node_item(CHILD, "work-item", child_data()),
        ],
    );

    project
}

/// `project_with_child` com o filho um commit além da `main`, no checkout da `CHILD_BRANCH`.
pub fn project_with_child_ahead(workflow: Option<&str>) -> Project {
    let project = project_with_child(workflow);
    git_ok(project.dir(), &["switch", "-q", "-c", CHILD_BRANCH]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "child work"],
    );

    project
}

/// A `PARENT_BRANCH` existe no repositório.
pub fn parent_branch_exists(project: &Project) -> bool {
    Command::new("git")
        .args([
            "rev-parse",
            "--verify",
            "-q",
            &format!("refs/heads/{PARENT_BRANCH}"),
        ])
        .current_dir(project.dir())
        .output()
        .expect("git runs")
        .status
        .success()
}

/// A `PARENT_BRANCH` aponta para o `HEAD` do checkout.
pub fn parent_branch_is_at_head(project: &Project) -> bool {
    let at = |reference: &str| {
        git_ok(project.dir(), &["rev-parse", reference])
            .trim()
            .to_owned()
    };

    at(&format!("refs/heads/{PARENT_BRANCH}")) == at("HEAD")
}

pub const SIBLING: &str = "work-items.sibling";
pub const FEAT_CHILD_BRANCH: &str = "feat/wi-child__sub";
pub const NO_ANSWER_MINIMUM: &str = "version = 1\n\n[nesting]\nmin_owner_answers = 0\n";

/// O pai `chore` aberto, com a divisão aprovada em `children` (id e `depends_on`).
pub fn sprint_parent(children: &[(&str, &[&str])]) -> AppendItem {
    let children: Vec<Value> = children
        .iter()
        .map(|(id, depends_on)| json!({ "id": id, "title": "Child", "depends_on": depends_on }))
        .collect();
    let mut data = work_item_data("Parent");
    data["type"] = json!("chore");
    data["division"] = json!({
        "branch": PARENT_BRANCH,
        "children": children,
        "confirmed_by": { "by": "person:gabriel", "question": "Approve?", "answer": "ok" },
    });
    node_item(PARENT, "work-item", data)
}

/// Um filho aberto do tipo `work_type`.
pub fn open_child(id: &str, work_type: &str) -> AppendItem {
    node_item(
        id,
        "work-item",
        json!({ "title": "Child", "status": "open", "type": work_type }),
    )
}

pub fn delivered_child(id: &str) -> AppendItem {
    node_item(
        id,
        "work-item",
        closed_with_gate(work_item_data("Delivered")),
    )
}

pub fn failed_delivery_child(id: &str) -> AppendItem {
    let mut data = closed_with_gate(work_item_data("Failed"));
    data["gate"]["passed"] = json!(false);
    data["delivery_failure"] = json!({
        "note": "authorized by the owner",
        "failed": [{ "label": "checks.ci-green-before-merge", "class": "refuse" }],
        "integration": { "ref": "main", "commit": "b".repeat(40) },
    });
    node_item(id, "work-item", data)
}

/// `count` respostas do dono gravadas para `work_item`.
pub fn owner_answers(work_item: &str, count: usize) -> Vec<AppendItem> {
    (1..=count)
        .map(|index| {
            node_item(
                &format!("interview-answers.a{index}"),
                "interview-answer",
                json!({
                    "work_item": work_item,
                    "confirmed_by": {
                        "by": "person:gabriel",
                        "question": format!("Question {index}?"),
                        "answer": "yes",
                    },
                }),
            )
        })
        .collect()
}

/// A liberação do dono para `work_item` abaixo do mínimo de respostas.
pub fn answer_release(work_item: &str) -> AppendItem {
    node_item(
        "answer-releases.r1",
        "answer-release",
        json!({
            "work_item": work_item,
            "confirmed_by": {
                "by": "person:gabriel",
                "question": "Release minimum owner answers?",
                "answer": "release it",
            },
            "reason": "Remaining questions are clear.",
            "answers": 0,
            "min_owner_answers": 5,
            "ambiguity": 12,
            "ambiguity_limit": 20,
        }),
    )
}

/// A premissa confirmada que a spec do pai cita.
pub fn parent_premise() -> AppendItem {
    node_item(
        "premises.login-rule",
        "premise",
        json!({
            "text": "Users have accounts",
            "kind": "business",
            "work_item": PARENT,
            "status": "confirmed",
            "confirmed_by": { "by": "person:gabriel", "question": "Confirmed?", "answer": "yes" },
        }),
    )
}

/// O pai elegível: a premissa que a spec cita, a spec commitada e a `PARENT_BRANCH` nesse commit.
/// `items` entra no mesmo `forge` que o pai.
pub fn eligible_sprint(
    workflow: Option<&str>,
    children: &[(&str, &[&str])],
    items: Vec<AppendItem>,
) -> Project {
    let project = Project::with_workflow(workflow);
    let mut all = vec![sprint_parent(children), parent_premise()];
    all.extend(items);
    forge(&project, agent_author(), all);
    write_valid_spec(&project, "wi-parent__epic");
    commit_all(&project, "add the parent spec");
    git_ok(project.dir(), &["branch", PARENT_BRANCH]);

    project
}

pub fn commit_all(project: &Project, message: &str) {
    git_ok(project.dir(), &["add", "-A"]);
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", message],
    );
}
