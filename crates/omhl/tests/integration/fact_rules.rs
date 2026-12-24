//! O que um `fact` leva e o que `omhl append` confere na fonte dele.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::support::child::omhl;
use crate::support::git::{commit_marker, git_ok};
use crate::support::knowledge::*;
use crate::support::project::Project;

const SOURCE_POINTER: &str = "/items/0/body/data/source";
const EXCERPT_POINTER: &str = "/items/0/body/data/excerpt";
const ONE_MIB: usize = 1024 * 1024;

fn git_ledger_project() -> Project {
    let project = ledger_project();
    commit_marker(project.dir());

    project
}

fn head(dir: &Path) -> String {
    git_ok(dir, &["rev-parse", "HEAD"]).trim().to_owned()
}

fn record_fact(project: &Project, data: Value) -> Value {
    accept(project, Who::Claude, &[node("facts.limit", "fact", data)])
}

fn refused_fact(project: &Project, data: Value) -> Refused {
    refuse(project, Who::Claude, &[node("facts.limit", "fact", data)])
}

fn head_commit_of(project: &Project) -> Value {
    stored(project, "facts.limit")["data"]["head_commit"].clone()
}

fn command_of(source: &str) -> Value {
    fact("measurement", source, None)
}

// ---------------------------------------------------------------- campos

#[test]
fn it_should_refuse_a_fact_missing_a_required_field() {
    let project = ledger_project();

    for field in ["text", "basis", "source", "work_item"] {
        let mut data = limit_fact();
        data.as_object_mut()
            .expect("the data is an object")
            .remove(field);

        let refused = refused_fact(&project, data);

        assert_eq!(
            refused.path,
            format!("/items/0/body/data/{field}"),
            "{refused:?}"
        );
    }
}

#[test]
fn it_should_show_the_fields_of_a_fact_in_text_and_json() {
    let project = ledger_project();

    record_fact(&project, limit_fact());

    assert_eq!(stored(&project, "facts.limit")["data"], limit_fact());
    let text = text_of(&project, "facts.limit");
    for line in [
        "basis: code",
        "excerpt: let limit = 10;",
        "source: src/ledger.rs:2",
        "text: the limit is ten",
        "work_item: work-items.ledger",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

#[test]
fn it_should_fill_head_commit_with_the_head_of_the_project_folder() {
    let project = git_ledger_project();
    let expected = head(project.dir());

    record_fact(&project, limit_fact());

    assert_eq!(head_commit_of(&project), json!(expected));
    assert!(text_of(&project, "facts.limit").contains(&format!("head_commit: {expected}")));
}

#[test]
fn it_should_fill_head_commit_from_the_current_folder_without_project_dir() {
    let project = git_ledger_project();
    let request = json!({ "items": [node("facts.limit", "fact", limit_fact())] });

    let output = omhl(&["append"])
        .cwd(project.dir())
        .xdg(project.xdg())
        .stdin(request.to_string())
        .run();

    assert_eq!(output.code, Some(0), "{}", output.stderr);
    assert_eq!(head_commit_of(&project), json!(head(project.dir())));
}

#[test]
fn it_should_fill_head_commit_again_on_a_revision() {
    let project = git_ledger_project();
    record_fact(&project, limit_fact());
    git_ok(
        project.dir(),
        &["commit", "-q", "--allow-empty", "-m", "next"],
    );
    let base = record_id(&project, "facts.limit");

    accept(
        &project,
        Who::Claude,
        &[revision("facts.limit", "fact", limit_fact(), &base)],
    );

    assert_eq!(head_commit_of(&project), json!(head(project.dir())));
}

#[test]
fn it_should_record_a_fact_without_head_commit_outside_a_repository() {
    let project = ledger_project();
    assert!(!project.dir().join(".git").exists());

    record_fact(&project, limit_fact());

    assert_eq!(head_commit_of(&project), Value::Null);
}

#[test]
fn it_should_record_a_fact_without_head_commit_before_the_first_commit() {
    let project = ledger_project();
    git_ok(project.dir(), &["init", "-q", "-b", "main"]);

    record_fact(&project, limit_fact());

    assert_eq!(head_commit_of(&project), Value::Null);
}

#[test]
fn it_should_refuse_a_head_commit_sent_by_the_caller() {
    let project = git_ledger_project();
    let mut data = limit_fact();
    data["head_commit"] = json!(head(project.dir()));

    let refused = refused_fact(&project, data);

    assert_refused(
        &refused,
        "field-set-by-omhl",
        "/items/0/body/data/head_commit",
    );
}

#[test]
fn it_should_refuse_a_record_snapshot_on_a_fact() {
    let project = git_ledger_project();
    let mut item = node("facts.limit", "fact", limit_fact());
    item["snapshot"] = json!({ "kind": "git-commit", "id": head(project.dir()) });

    let refused = refuse(&project, Who::Claude, &[item]);

    assert_refused(&refused, "snapshot-not-allowed", "/items/0/snapshot");
}

#[test]
fn it_should_accept_a_fact_on_a_file_changed_since_the_commit() {
    let project = git_ledger_project();
    write_source(project.dir(), SOURCE_FILE, "let limit = 11;\n");

    record_fact(&project, fact("code", SOURCE_FILE, Some("let limit = 11;")));

    assert_eq!(
        stored(&project, "facts.limit")["data"]["excerpt"],
        json!("let limit = 11;")
    );
}

#[test]
fn it_should_accept_a_fact_on_an_untracked_file() {
    let project = git_ledger_project();
    write_source(project.dir(), "src/new.rs", "let fee = 2;\n");

    record_fact(&project, fact("code", "src/new.rs:1", Some("let fee = 2;")));

    assert_eq!(
        stored(&project, "facts.limit")["data"]["source"],
        json!("src/new.rs:1")
    );
}

// ---------------------------------------------------------------- fonte

#[test]
fn it_should_require_a_project_file_as_the_source_of_a_code_fact() {
    let project = ledger_project();
    let outside = TempDir::new().expect("the folder is created");
    write_source(outside.path(), "other.rs", SOURCE_TEXT);
    let outside_file = outside.path().join("other.rs").display().to_string();

    for source in ["src/missing.rs", "src", outside_file.as_str()] {
        let refused = refused_fact(&project, fact("code", source, Some("let limit = 10;")));

        assert_refused(&refused, "file-source-required", SOURCE_POINTER);
    }
}

#[test]
fn it_should_require_an_excerpt_from_a_file_source_whatever_the_basis() {
    let project = ledger_project();

    for basis in ["code", "measurement"] {
        let refused = refused_fact(&project, fact(basis, SOURCE_FILE, None));

        assert_refused(&refused, "excerpt-required", EXCERPT_POINTER);
    }
}

#[test]
fn it_should_read_a_script_named_first_in_the_source_as_a_file() {
    let project = ledger_project();
    write_source(project.dir(), "scripts/x.sh", "exit 0\n");

    let refused = refused_fact(&project, command_of("scripts/x.sh --flag"));

    assert_refused(&refused, "excerpt-required", EXCERPT_POINTER);
    assert!(
        refused.text.contains("sh scripts/x.sh --flag"),
        "{}",
        refused.text
    );
}

#[test]
fn it_should_accept_a_command_that_names_a_project_script_after_the_program() {
    let project = ledger_project();
    write_source(project.dir(), "scripts/x.sh", "exit 0\n");

    record_fact(&project, command_of("sh scripts/x.sh --flag"));

    assert_eq!(
        stored(&project, "facts.limit")["data"]["source"],
        json!("sh scripts/x.sh --flag")
    );
}

#[test]
fn it_should_refuse_a_file_source_that_is_not_utf8_or_is_above_one_mib() {
    let project = ledger_project();
    write_source(project.dir(), "latin.txt", [b'a', 0xff, b'\n']);
    write_source(project.dir(), "big.txt", "a".repeat(ONE_MIB + 1));

    for source in ["latin.txt", "big.txt"] {
        let refused = refused_fact(&project, fact("code", source, Some("a")));

        assert_refused(&refused, "file-source-unreadable", SOURCE_POINTER);
        assert!(refused.text.contains("measurement"), "{}", refused.text);
    }
}

#[test]
fn it_should_accept_a_file_source_of_exactly_one_mib() {
    let project = ledger_project();
    write_source(project.dir(), "big.txt", "a".repeat(ONE_MIB));

    record_fact(&project, fact("code", "big.txt", Some("aaa")));

    assert_eq!(
        stored(&project, "facts.limit")["data"]["source"],
        json!("big.txt")
    );
}

#[test]
fn it_should_accept_a_measurement_whose_path_does_not_exist() {
    let project = ledger_project();

    record_fact(&project, command_of("src/gone.rs"));

    assert_eq!(
        stored(&project, "facts.limit")["data"]["source"],
        json!("src/gone.rs")
    );
}

// ---------------------------------------------------------------- work tree

const NESTED: &str = ".worktrees/side";

/// Projeto git com uma work tree aninhada, num commit à frente do principal.
fn project_with_nested_worktree() -> Project {
    let project = git_ledger_project();
    git_ok(
        project.dir(),
        &["worktree", "add", "-q", "-b", "side", NESTED],
    );
    let nested = project.dir().join(NESTED);
    assert!(nested.join(".omhl.toml").is_file());
    assert!(nested.join(SOURCE_FILE).is_file());
    git_ok(&nested, &["commit", "-q", "--allow-empty", "-m", "ahead"]);
    assert_ne!(head(&nested), head(project.dir()));

    project
}

fn assert_work_tree_named(refused: &Refused, work_tree: &Path) {
    assert_refused(refused, "file-source-required", SOURCE_POINTER);
    let work_tree = fs::canonicalize(work_tree).expect("the work tree exists");
    assert!(
        refused.text.contains(&work_tree.display().to_string())
            && refused.text.contains("--project-dir"),
        "{refused:?}"
    );
}

#[test]
fn it_should_name_the_work_tree_when_the_source_path_is_absolute() {
    let project = git_ledger_project();
    let absolute = project.dir().join(SOURCE_FILE).display().to_string();

    let refused = refused_fact(&project, fact("code", &absolute, Some("let limit = 10;")));

    assert_work_tree_named(&refused, project.dir());
}

#[test]
fn it_should_name_the_nested_work_tree_of_a_file_source() {
    let project = project_with_nested_worktree();
    let source = format!("{NESTED}/{SOURCE_FILE}");

    let refused = refused_fact(&project, fact("code", &source, Some("let limit = 10;")));

    assert_work_tree_named(&refused, &project.dir().join(NESTED));
}

#[test]
fn it_should_record_the_head_of_the_work_tree_given_as_project_dir() {
    let project = project_with_nested_worktree();
    let nested = project.dir().join(NESTED);

    accept_in(
        &nested,
        project.xdg(),
        Who::Claude,
        &[node("facts.limit", "fact", limit_fact())],
    );

    assert_eq!(head_commit_of(&project), json!(head(&nested)));
}

#[test]
fn it_should_refuse_a_file_of_a_nested_work_tree_in_the_evidence() {
    let project = project_with_nested_worktree();
    let source = format!("{NESTED}/{SOURCE_FILE}");

    let refused = refuse(
        &project,
        Who::Claude,
        &[node("decisions.limit", "decision", decision(&[&source]))],
    );

    assert_refused(
        &refused,
        "file-source-in-evidence",
        "/items/0/body/data/evidence/0/source",
    );
}

// ---------------------------------------------------------------- trecho e linha

fn cited(line: u32) -> Value {
    fact(
        "code",
        &format!("{SOURCE_FILE}:{line}"),
        Some("let limit = 10;"),
    )
}

#[test]
fn it_should_record_a_wrong_line_and_warn_with_the_right_one() {
    let project = ledger_project();

    let output = record_fact(&project, cited(4));

    assert_eq!(
        output["warnings"],
        json!([{
            "code": "excerpt-line-differs",
            "fact": "facts.limit",
            "source": "src/ledger.rs:4",
            "line": 2,
            "matches": 1,
        }])
    );
    assert_eq!(
        stored(&project, "facts.limit")["data"]["source"],
        json!("src/ledger.rs:4")
    );
}

#[test]
fn it_should_print_the_wrong_line_warning_in_the_text_output() {
    let project = ledger_project();
    let request = json!({ "items": [node("facts.limit", "fact", cited(4))] });

    let (code, stdout, stderr) = run(
        project.dir(),
        project.xdg(),
        Who::Claude,
        &["append"],
        &request.to_string(),
    );

    assert_eq!(code, std::process::ExitCode::SUCCESS, "{stderr}");
    assert!(
        stdout.contains(
            "excerpt-line-differs: facts.limit cites src/ledger.rs:4, but the nearest line where the excerpt starts is 2 (matching lines: 1)."
        ),
        "{stdout}"
    );
}

#[test]
fn it_should_not_warn_when_the_cited_line_is_right_or_absent() {
    let project = ledger_project();

    for (id, source) in [
        ("facts.right", "src/ledger.rs:2"),
        ("facts.none", SOURCE_FILE),
    ] {
        let output = accept(
            &project,
            Who::Claude,
            &[node(
                id,
                "fact",
                fact("code", source, Some("let limit = 10;")),
            )],
        );

        assert!(output.get("warnings").is_none(), "{source}: {output}");
    }
}

#[test]
fn it_should_refuse_the_whole_request_when_an_excerpt_is_not_in_the_file() {
    let project = git_ledger_project();
    let file = fs::canonicalize(project.dir().join(SOURCE_FILE)).expect("the file exists");

    let refused = refuse(
        &project,
        Who::Claude,
        &[
            node("facts.limit", "fact", limit_fact()),
            node(
                "facts.invented",
                "fact",
                fact("code", SOURCE_FILE, Some("let limit = 99;")),
            ),
        ],
    );

    assert_refused(&refused, "excerpt-not-found", "/items/1/body/data/excerpt");
    for named in [
        SOURCE_FILE,
        &file.display().to_string(),
        &head(project.dir()),
        "--project-dir",
        "measurement",
        "git show",
    ] {
        assert!(refused.text.contains(named), "{named}: {}", refused.text);
    }
}

#[test]
fn it_should_accept_the_measurement_that_the_missing_excerpt_message_offers() {
    let project = git_ledger_project();
    let source = format!("git show {}:{SOURCE_FILE}", head(project.dir()));

    record_fact(&project, command_of(&source));

    assert_eq!(
        stored(&project, "facts.limit")["data"]["source"],
        json!(source)
    );
}

#[test]
fn it_should_keep_the_fact_when_a_revision_brings_an_invented_excerpt_or_drops_it() {
    let project = ledger_project();
    record_fact(&project, limit_fact());
    let before = stored(&project, "facts.limit");
    let base = record_id(&project, "facts.limit");

    for (data, code) in [
        (
            fact("code", SOURCE_FILE, Some("let limit = 99;")),
            "excerpt-not-found",
        ),
        (fact("code", SOURCE_FILE, None), "excerpt-required"),
    ] {
        let refused = refuse(
            &project,
            Who::Claude,
            &[revision("facts.limit", "fact", data, &base)],
        );

        assert_refused(&refused, code, EXCERPT_POINTER);
    }
    assert_eq!(stored(&project, "facts.limit"), before);
}

// ---------------------------------------------------------------- listas e pontuação

#[test]
fn it_should_record_a_code_fact_with_every_list_and_punctuation_form_of_a_file_source() {
    let project = ledger_project();

    let outcomes: Vec<(&str, String)> = LIST_AND_PUNCTUATION_FORMS
        .into_iter()
        .enumerate()
        .map(|(case, form)| {
            let data = fact("code", form, Some("let limit = 10;"));
            let items = [node(&format!("facts.case-{case}"), "fact", data)];

            (form, attempt(&project, &items).0)
        })
        .collect();

    let expected = LIST_AND_PUNCTUATION_FORMS.map(|form| (form, "recorded".to_owned()));
    assert_eq!(outcomes, expected);
}

#[test]
fn it_should_require_an_excerpt_from_every_list_and_punctuation_form_of_a_file_source() {
    let project = ledger_project();

    let outcomes: Vec<(&str, String, String)> = LIST_AND_PUNCTUATION_FORMS
        .into_iter()
        .map(|form| {
            let items = [node("facts.limit", "fact", command_of(form))];
            let (code, path, _) = attempt(&project, &items);

            (form, code, path)
        })
        .collect();

    let expected = LIST_AND_PUNCTUATION_FORMS.map(|form| {
        (
            form,
            "excerpt-required".to_owned(),
            EXCERPT_POINTER.to_owned(),
        )
    });
    assert_eq!(outcomes, expected);
}

const MARKS_FILE: &str = "src/marks.rs";

/// Arquivo de 16 linhas em que o trecho `mark` começa só nas linhas 4 e 14.
fn marks_project() -> Project {
    let project = ledger_project();
    let content: String = (1..=16)
        .map(|line| match line {
            4 | 14 => "mark\n",
            _ => "other\n",
        })
        .collect();
    write_source(project.dir(), MARKS_FILE, content);

    project
}

/// Os avisos de um fato de código que cita `lines` do arquivo de `marks_project`.
fn warnings_of(project: &Project, case: usize, lines: &str) -> Value {
    let data = fact("code", &format!("{MARKS_FILE}:{lines}"), Some("mark"));
    let output = accept(
        project,
        Who::Claude,
        &[node(&format!("facts.case-{case}"), "fact", data)],
    );

    output.get("warnings").cloned().unwrap_or(Value::Null)
}

#[test]
fn it_should_not_warn_when_the_excerpt_is_at_any_cited_line_or_range_of_the_list() {
    const LISTS: [&str; 6] = ["1,14", "14,1", "1,4;", "1-2,13-15", "1,3-5", "3-5,9,"];
    let project = marks_project();

    let outcomes: Vec<(&str, Value)> = LISTS
        .into_iter()
        .enumerate()
        .map(|(case, lines)| (lines, warnings_of(&project, case, lines)))
        .collect();

    assert_eq!(outcomes, LISTS.map(|lines| (lines, Value::Null)));
}

#[test]
fn it_should_warn_with_the_occurrence_nearest_to_the_first_cited_line_of_the_list() {
    // Cada lista, menos a de um número só, tem depois do primeiro outro mais perto da outra
    // ocorrência.
    const LISTS: [(&str, u32); 4] = [("12,3", 14), ("6,15", 4), ("6-7,15", 4), ("12;", 14)];
    let project = marks_project();

    let outcomes: Vec<(&str, Value)> = LISTS
        .into_iter()
        .enumerate()
        .map(|(case, (lines, _))| (lines, warnings_of(&project, case, lines)))
        .collect();

    let expected: Vec<(&str, Value)> = LISTS
        .into_iter()
        .enumerate()
        .map(|(case, (lines, line))| {
            let warning = json!([{
                "code": "excerpt-line-differs",
                "fact": format!("facts.case-{case}"),
                "source": format!("{MARKS_FILE}:{lines}"),
                "line": line,
                "matches": 2,
            }]);

            (lines, warning)
        })
        .collect();
    assert_eq!(outcomes, expected);
}
