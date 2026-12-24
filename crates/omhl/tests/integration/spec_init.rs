use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::support;
use serde_json::{Value, json};
use support::agent_author;
use support::forge::forge;
use support::git::git_ok;
use support::hook::json_line;
use support::inproc::run_cli_at;
use support::omhl::{closed_with_gate, node_item, work_item_data};
use support::project::Project;
use support::unreadable::Unreadable;
use tempfile::TempDir;

const WORK_ITEM: &str = "work-items.w1";
const SLUG: &str = "login";
const BRANCH: &str = "feat/wi-w1__login";
const DEFAULT_SPECS: &str = ".omhl/specs";
const PART_DIR: &str = "wi-w1__login";
const GITIGNORE_CONTENT: &str = "# omhl: generated file, do not edit\n*\n";
const FIRST_PART_HEADINGS: &str = "## Objective\n\n## Applicable directives and premises\n\n## Behaviors\n\n## Acceptance criteria\n\n## Out of scope\n";

struct SpecInitFixture {
    project: Project,
    _scratch: TempDir,
    linked: PathBuf,
}

impl SpecInitFixture {
    fn new() -> SpecInitFixture {
        SpecInitFixture::with_items(
            None,
            vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
        )
    }

    fn with_items(workflow: Option<&str>, items: Vec<hexcore::AppendItem>) -> SpecInitFixture {
        let project = Project::with_workflow(workflow);
        let scratch = TempDir::new().expect("scratch directory is created");
        let linked = scratch.path().join("wt");
        git_ok(
            project.dir(),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                BRANCH,
                &linked.to_string_lossy(),
            ],
        );
        forge(&project, agent_author(), items);

        SpecInitFixture {
            project,
            _scratch: scratch,
            linked,
        }
    }

    fn main_dir(&self) -> &Path {
        self.project.dir()
    }

    fn run(&self, args: &[&str]) -> (ExitCode, String, String) {
        run_cli_at(&self.linked, self.project.xdg(), false, args, "")
    }

    fn seed_entries(&self, count: usize) {
        let dir = self.main_dir().join(DEFAULT_SPECS);
        fs::create_dir_all(&dir).expect("specs directory is created");
        for index in 0..count {
            fs::write(dir.join(format!("e{index:05}.txt")), "").expect("seed entry is written");
        }
    }
}

fn assert_invalid_slug(slug: &str) {
    let fixture = SpecInitFixture::new();

    let (code, stdout, stderr) = fixture.run(&["spec", "init", "--", WORK_ITEM, slug]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-slug-invalid · the slug must have 1 to 64 characters of a-z, 0-9 and -, and not start with -
  - /slug
"
    );
    assert!(!stderr.contains(slug), "{stderr}");
    assert!(!fixture.main_dir().join(DEFAULT_SPECS).exists());
}

#[test]
fn it_should_create_the_first_part_in_the_main_dir_when_run_from_a_linked_worktree() {
    let fixture = SpecInitFixture::new();
    let expected_dir = fixture.main_dir().join(DEFAULT_SPECS).join(PART_DIR);
    let expected_path = expected_dir.join("part-01.md");

    let (code, stdout, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        stdout,
        format!(
            "✔ spec init · {WORK_ITEM} · {SLUG}\n  dir: {}\n  path: {}\nNext: fill in the five sections of the part file, then run omhl spec validate {WORK_ITEM}.\n",
            expected_dir.display(),
            expected_path.display()
        )
    );
    assert_eq!(
        fs::read_to_string(&expected_path).expect("part-01.md is written"),
        FIRST_PART_HEADINGS
    );
    assert!(!fixture.linked.join(DEFAULT_SPECS).exists());
}

#[test]
fn it_should_print_one_json_line_with_work_item_slug_dir_and_path() {
    let fixture = SpecInitFixture::new();
    let expected_dir = fixture.main_dir().join(DEFAULT_SPECS).join(PART_DIR);
    let expected_path = expected_dir.join("part-01.md");

    let (code, stdout, stderr) =
        fixture.run(&["--format", "json", "spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(stdout.lines().count(), 1);
    let parsed: Value = serde_json::from_str(stdout.trim_end()).expect("stdout is valid JSON");
    assert_eq!(
        parsed,
        json!({
            "work_item": WORK_ITEM,
            "slug": SLUG,
            "dir": expected_dir.to_string_lossy(),
            "path": expected_path.to_string_lossy(),
        })
    );
}

#[test]
fn it_should_write_gitignore_and_keep_main_and_worktree_clean() {
    let fixture = SpecInitFixture::new();

    let (code, _, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        fs::read_to_string(fixture.main_dir().join(DEFAULT_SPECS).join(".gitignore"))
            .expect(".gitignore is written"),
        GITIGNORE_CONTENT
    );
    assert_eq!(git_ok(fixture.main_dir(), &["status", "--porcelain"]), "");
    assert_eq!(git_ok(&fixture.linked, &["status", "--porcelain"]), "");
}

#[test]
fn it_should_keep_an_existing_specs_gitignore_unchanged() {
    let fixture = SpecInitFixture::new();
    let specs_dir = fixture.main_dir().join(DEFAULT_SPECS);
    fs::create_dir_all(&specs_dir).expect("specs dir is created");
    let gitignore = specs_dir.join(".gitignore");
    fs::write(&gitignore, "custom\n").expect("custom .gitignore is written");

    let (code, _, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert_eq!(
        fs::read_to_string(&gitignore).expect(".gitignore is readable"),
        "custom\n"
    );
}

#[test]
fn it_should_create_the_part_in_the_configured_specs_dir_and_keep_tree_clean() {
    let fixture = SpecInitFixture::with_items(
        Some("version = 1\n\n[specs]\ndir = \"docs/team-specs\"\n"),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    );

    let (code, _, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(
        fixture
            .main_dir()
            .join("docs/team-specs")
            .join(PART_DIR)
            .join("part-01.md")
            .is_file()
    );
    assert!(!fixture.main_dir().join(DEFAULT_SPECS).exists());
    assert_eq!(git_ok(fixture.main_dir(), &["status", "--porcelain"]), "");
}

#[test]
fn it_should_accept_a_sixty_four_character_slug() {
    let fixture = SpecInitFixture::new();
    let slug = "a".repeat(64);

    let (code, _, stderr) = fixture.run(&["spec", "init", WORK_ITEM, &slug]);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(
        fixture
            .main_dir()
            .join(DEFAULT_SPECS)
            .join(format!("wi-w1__{slug}"))
            .join("part-01.md")
            .is_file()
    );
}

#[test]
fn it_should_refuse_an_uppercase_or_underscore_slug_without_echoing_it() {
    assert_invalid_slug("Bad_Slug");
}

#[test]
fn it_should_refuse_an_empty_slug() {
    let fixture = SpecInitFixture::new();

    let (code, stdout, stderr) = fixture.run(&["spec", "init", "--", WORK_ITEM, ""]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-slug-invalid · the slug must have 1 to 64 characters of a-z, 0-9 and -, and not start with -
  - /slug
"
    );
    assert!(!fixture.main_dir().join(DEFAULT_SPECS).exists());
}

#[test]
fn it_should_refuse_a_sixty_five_character_slug_without_echoing_it() {
    assert_invalid_slug(&"a".repeat(65));
}

#[test]
fn it_should_refuse_a_slug_starting_with_a_hyphen_without_echoing_it() {
    assert_invalid_slug("-bad");
}

#[test]
fn it_should_refuse_a_slug_with_a_character_outside_lowercase_alphanumeric_and_hyphen() {
    assert_invalid_slug("bad.slug");
}

#[test]
fn it_should_refuse_spec_init_when_the_work_item_is_not_in_the_database() {
    let fixture = SpecInitFixture::new();

    let (code, stdout, stderr) = fixture.run(&["spec", "init", "work-items.missing", SLUG]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ work-item-not-found · work-item-not-found at /work_item
  - /work_item · work-item-not-found
"
    );
    assert!(!fixture.main_dir().join(DEFAULT_SPECS).exists());
}

#[test]
fn it_should_refuse_spec_init_for_a_closed_work_item() {
    let fixture = SpecInitFixture::with_items(
        None,
        vec![node_item(
            "work-items.closed",
            "work-item",
            closed_with_gate(work_item_data("Closed")),
        )],
    );

    let (code, stdout, stderr) = fixture.run(&["spec", "init", "work-items.closed", SLUG]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ work-item-closed · work-item-closed at /work_item
  - /work_item · work-item-closed
"
    );
    assert!(!fixture.main_dir().join(DEFAULT_SPECS).exists());
}

#[test]
fn it_should_refuse_spec_init_when_the_work_item_already_has_a_spec_folder() {
    let fixture = SpecInitFixture::new();
    let existing_part = fixture
        .main_dir()
        .join(DEFAULT_SPECS)
        .join("wi-w1__old")
        .join("part-01.md");
    fs::create_dir_all(existing_part.parent().expect("parent exists"))
        .expect("existing spec dir is created");
    fs::write(&existing_part, "kept\n").expect("existing part is written");

    let (code, stdout, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-exists · a spec folder of this work item already exists
  - /work_item
"
    );
    assert_eq!(
        fs::read_to_string(&existing_part).expect("existing part is readable"),
        "kept\n"
    );
    assert!(
        !fixture
            .main_dir()
            .join(DEFAULT_SPECS)
            .join(PART_DIR)
            .exists()
    );
}

#[test]
fn it_should_init_when_the_specs_folder_has_ten_thousand_entries() {
    let fixture = SpecInitFixture::new();
    fixture.seed_entries(10_000);

    let (code, _, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stderr, "");
    assert!(
        fixture
            .main_dir()
            .join(DEFAULT_SPECS)
            .join(PART_DIR)
            .join("part-01.md")
            .is_file()
    );
}

#[test]
fn it_should_refuse_spec_init_when_the_specs_folder_has_10001_entries() {
    let fixture = SpecInitFixture::new();
    fixture.seed_entries(10_001);

    let (code, stdout, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-store-unusable · the specs folder has too many entries
  - /work_item
"
    );
}

#[test]
fn it_should_refuse_spec_init_when_the_work_item_has_two_spec_folders() {
    let fixture = SpecInitFixture::new();
    fs::create_dir_all(fixture.main_dir().join(DEFAULT_SPECS).join("wi-w1__first"))
        .expect("first folder is created");
    fs::create_dir_all(fixture.main_dir().join(DEFAULT_SPECS).join("wi-w1__second"))
        .expect("second folder is created");

    let (code, stdout, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-store-unusable · the work item has more than one spec folder
  - /work_item
"
    );
}

#[test]
fn it_should_refuse_spec_init_when_the_specs_folder_is_unreadable() {
    let fixture = SpecInitFixture::new();
    fixture.seed_entries(1);
    let specs = fixture.main_dir().join(DEFAULT_SPECS);
    let _unreadable = Unreadable::new(&specs);

    let (code, stdout, stderr) = fixture.run(&["spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "✘ spec-store-unusable · the specs folder cannot be read
  - /work_item
"
    );
}

#[test]
fn it_should_refuse_spec_init_when_specs_dir_is_dot() {
    let fixture = SpecInitFixture::with_items(
        Some("version = 1\n\n[specs]\ndir = \".\"\n"),
        vec![node_item(WORK_ITEM, "work-item", work_item_data("Payroll"))],
    );
    let expected_message = format!(
        "{}/.omhl/workflow.toml: specs.dir must be a relative folder inside the main directory, outside .git and the reserved .omhl subtrees at line 4, column 7",
        fixture.main_dir().display()
    );

    let (code, stdout, stderr) =
        fixture.run(&["--format", "json", "spec", "init", WORK_ITEM, SLUG]);

    assert_eq!(code, ExitCode::from(1));
    assert_eq!(stdout, "");
    assert_eq!(
        json_line(&stderr),
        json!({
            "error": {
                "code": "invalid-workflow-config",
                "message": expected_message,
                "details": [],
            }
        })
    );
    assert!(!fixture.main_dir().join(PART_DIR).exists());
    assert!(!fixture.main_dir().join(".gitignore").exists());
}
