//! Work item aninhado: o pai dividido, cuja branch recebe a entrega dos filhos.

use hexlog::AppendItem;
use serde_json::{Value, json};
use std::process::Command;

use super::agent_author;
use super::forge::forge;
use super::git::git_ok;
use super::omhl::{node_item, work_item_data};
use super::project::Project;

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
