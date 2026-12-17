use crate::support;

use serde_json::{Value, json};
use support::agent_author;
use support::child::{Cmd, Output, omhl};
use support::forge::forge;
use support::omhl::{closed_with_gate, node_item, work_item_data};
use support::project::Project;

const SPRINT: &str = "work-items.sprint-export";
const CHILD: &str = "work-items.export-csv";
const DONE: &str = "work-items.export-pdf";

fn sprint_project() -> Project {
    let project = Project::with_workflow(None);
    let mut parent = work_item_data("Export");
    parent["division"] = json!({
        "branch": "feat/wi-sprint-export__export",
        "children": [
            { "id": CHILD, "title": "Export CSV", "depends_on": [] },
            { "id": DONE, "title": "Export PDF", "depends_on": [] },
        ],
        "confirmed_by": {
            "by": "person:gabriel",
            "question": "Approve this division?",
            "answer": "ok",
        }
    });

    forge(
        &project,
        agent_author(),
        vec![
            node_item(SPRINT, "work-item", parent),
            node_item(CHILD, "work-item", work_item_data("Export CSV")),
            node_item(
                DONE,
                "work-item",
                closed_with_gate(work_item_data("Export PDF")),
            ),
        ],
    );

    project
}

fn at(project: &Project, args: &[&str]) -> Cmd {
    omhl(args).cwd(project.dir()).xdg(project.xdg()).stdin("")
}

fn assert_success(output: Output) -> Output {
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);

    output
}

#[test]
fn it_should_list_the_sprints_and_show_the_tree_of_a_sprint_through_the_binary() {
    let project = sprint_project();

    let listed = assert_success(at(&project, &["tree"]).run());

    assert!(listed.stdout.contains(SPRINT), "{}", listed.stdout);
    assert!(listed.stdout.contains("1/2 delivered"), "{}", listed.stdout);

    let agent = assert_success(at(&project, &["tree", SPRINT]).run());
    let human = assert_success(at(&project, &["--format", "human", "tree", SPRINT]).run());

    for text in [&agent.stdout, &human.stdout] {
        assert!(
            text.find("1/2 delivered").expect("the summary") < text.find(CHILD).expect("the tree"),
            "{text}"
        );
        assert!(text.contains(CHILD), "{text}");
        assert!(text.contains(DONE), "{text}");
        assert!(text.contains("delivered"), "{text}");
        assert!(text.contains("open"), "{text}");
        assert!(
            text.contains("answers, notices, CI, and review are not checked"),
            "{text}"
        );
        assert!(
            text.contains("omhl gate-delivery work-items.sprint-export"),
            "{text}"
        );
    }

    let payload: Value = serde_json::from_str(
        &at(&project, &["--format", "json", "tree", SPRINT])
            .run()
            .stdout,
    )
    .expect("the output is one JSON value");

    assert_eq!(payload["path"], json!([SPRINT]));
    assert_eq!(payload["summary"]["delivered"], json!(1));

    let conflict = at(&project, &["tree", "--all", SPRINT]).run();

    assert_eq!(conflict.code, Some(2), "stdout: {}", conflict.stdout);
    assert!(
        conflict.stderr.contains("cannot be used with"),
        "{}",
        conflict.stderr
    );
    assert_eq!(conflict.stdout, "");
}
