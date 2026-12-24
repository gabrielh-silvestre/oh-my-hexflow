//! A jornada pelo binário: o mesmo bloco no `render` e no hook `session-start`.

use std::path::Path;

use crate::support;
use serde_json::{Value, json};
use support::child::{omhl, omhl_json};
use support::git::git_ok;
use support::project::Project;
use tempfile::TempDir;

fn json_line(text: &str) -> Value {
    serde_json::from_str(text.trim_end()).expect("the line is JSON")
}

fn rendered(project: &Project, dir: &Path) -> String {
    let output = omhl_json(&["render"]).cwd(dir).xdg(project.xdg()).run();
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);

    json_line(&output.stdout)["text"]
        .as_str()
        .expect("the render has a text")
        .to_owned()
}

fn hooked(project: &Project, dir: &Path) -> String {
    let stdin = json!({ "cwd": dir }).to_string();
    let output = omhl(&["hook", "session-start"])
        .cwd(dir)
        .xdg(project.xdg())
        .stdin(stdin.as_bytes())
        .run();
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);

    json_line(&output.stdout)["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext is a string")
        .to_owned()
}

#[test]
fn it_should_carry_the_same_block_in_render_and_session_start_from_the_integration_branch_to_a_worktree()
 {
    let project = Project::with_workflow(Some("version = 1\n\n[branch]\nintegration = \"main\"\n"));
    let append = json!({ "items": [{ "body": {
        "kind": "node",
        "id": "work-items.w1",
        "type": "work-item",
        "data": { "title": "Payroll rollout", "status": "open" },
    } }] })
    .to_string();
    let appended = omhl_json(&["append"])
        .cwd(project.dir())
        .xdg(project.xdg())
        .stdin(append.as_bytes())
        .run();
    assert_eq!(appended.code, Some(0), "stderr: {}", appended.stderr);

    let on_main = rendered(&project, project.dir());

    assert!(
        on_main.contains("## Open work items\n- work-items.w1 · Payroll rollout\n"),
        "{on_main}"
    );
    assert!(hooked(&project, project.dir()).starts_with(&on_main));

    let scratch = TempDir::new().expect("scratch dir is created");
    let linked = scratch.path().join("wt");
    git_ok(
        project.dir(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/wi-w1__payroll",
            &linked.to_string_lossy(),
        ],
    );

    let in_worktree = rendered(&project, &linked);

    assert!(
        in_worktree.contains("## Work item\n- id: work-items.w1\n"),
        "{in_worktree}"
    );
    assert!(hooked(&project, &linked).starts_with(&in_worktree));
}
