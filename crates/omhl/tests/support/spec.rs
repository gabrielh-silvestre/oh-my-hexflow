use std::fs;

use super::project::Project;

pub const VALID_PART: &str = "## Objective\n\nAllow login.\n\n## Applicable directives and premises\n\n- premises.login-rule\n\n## Behaviors\n\n- CMP-001: authenticates user.\n\n## Acceptance criteria\n\n- CA-001: valid login returns session.\n\n## Out of scope\n\nLogout.\n";

pub fn write_valid_spec(project: &Project, folder: &str) {
    let dir = project.dir().join(".omhl/specs").join(folder);
    fs::create_dir_all(&dir).expect("spec folder is created");
    fs::write(dir.join("part-01.md"), VALID_PART).expect("part-01.md is written");
}
