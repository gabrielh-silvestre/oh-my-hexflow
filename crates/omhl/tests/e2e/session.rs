use crate::support;

use serde_json::json;
use support::child::omhl;
use support::omhl::premise_data;
use support::project::Project;
use support::session::{Stamp, stamps};

const SESSION: &str = "5b1c0f3e-77a2-4c1e-9d0b-2f6a8e41c9aa";
const PREMISE: &str = "premises.p1";

#[test]
fn it_should_record_the_session_the_real_binary_reads_from_its_environment() {
    let project = Project::new("acme");
    let request = json!({ "items": [{ "body": {
        "kind": "node", "id": PREMISE, "type": "premise",
        "data": premise_data("SQLite is fast", None),
    } }] });

    let output = omhl(&["append"])
        .cwd(project.dir())
        .xdg(project.xdg())
        .env("CLAUDE_CODE_SESSION_ID", SESSION)
        .stdin(request.to_string())
        .run();

    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);
    assert_eq!(
        stamps(&project.db_path()),
        [Stamp::new(PREMISE, false, SESSION)]
    );
}
