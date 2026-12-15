use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{Backing, Finding, Rule, Scanner, defined_identifiers, finding, scan_repo};

fn set(items: &[&str]) -> HashSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn scanner() -> Scanner {
    let backing = Backing::from_code(
        "const WAIT_TIMEOUT: u64 = 250;\nconst MAX_BYTES: usize = 2048;\nlet retries = 30;\n",
    );

    let test_literals = [
        "## Seção guardada",
        "oh-my-hexflow:role-scribe",
        "## Divergência",
        "### A matriz por papel",
    ]
    .map(str::to_owned)
    .to_vec();

    Scanner::new(
        set(&["alpha", "beta", "gamma", "Delta"]),
        backing,
        test_literals,
    )
}

fn rust_rules(source: &str) -> Vec<(usize, Rule)> {
    scanner()
        .rust_findings("a.rs", source)
        .into_iter()
        .map(|found| (found.line, found.rule))
        .collect()
}

fn markdown_rules(source: &str) -> Vec<(usize, Rule)> {
    scanner()
        .markdown_findings("a.md", source)
        .into_iter()
        .map(|found| (found.line, found.rule))
        .collect()
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("a file path has a parent")).expect("create dirs");
    fs::write(path, content).expect("write file");
}

#[test]
fn it_should_reject_a_measure_without_backing() {
    let source = "/// Espera 30 segundos antes de tentar.\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::Measure)]);
}

#[test]
fn it_should_accept_a_measure_whose_number_appears_in_code() {
    let source = "/// Espera 250 ms antes de tentar.\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_not_back_a_time_measure_with_a_size_number() {
    let source = "/// Espera 2048 segundos antes de tentar.\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::Measure)]);
}

#[test]
fn it_should_accept_a_measure_backed_after_unit_conversion() {
    let source = "/// Limite de 2 KiB por linha.\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_check_hours_days_and_milliseconds() {
    let source = "/// A cada 24 horas.\n/// Por 3 dias.\n/// Em 250 milissegundos.\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::Measure), (2, Rule::Measure)]);
}

#[test]
fn it_should_not_back_a_measure_with_a_number_that_only_a_test_fixture_holds() {
    let root = tempfile::tempdir().expect("temp dir");
    write(
        root.path(),
        "crates/c/src/lib.rs",
        "/// Espera 77 segundos.\nfn f() {}\n",
    );
    write(
        root.path(),
        "crates/c/src/tests.rs",
        "const WAIT_SECS: u64 = 77;\n",
    );
    write(
        root.path(),
        "crates/c/tests/it.rs",
        "const WAIT_SECS: u64 = 77;\n",
    );

    let found = scan_repo(root.path());

    let expected = [finding("crates/c/src/lib.rs", 1, Rule::Measure)];
    assert_eq!(found, expected);
}

#[test]
fn it_should_reject_a_count_of_things_the_code_defines() {
    let source = "/// Define três comandos e 12 campos.\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::Count)]);
}

#[test]
fn it_should_accept_a_number_that_counts_nothing_the_code_defines() {
    let source = "/// Lê 3 arquivos e devolve os campos.\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_reject_three_defined_identifiers_on_one_line() {
    let source = "/// Aceita `alpha`, `beta` e `gamma`.\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::CopiedList)]);
}

#[test]
fn it_should_reject_an_enumeration_joined_by_slash_or_pipe() {
    let source = "/// Vale `alpha` / `beta` | `gamma`.\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::CopiedList)]);
}

#[test]
fn it_should_accept_defined_identifiers_mentioned_apart() {
    let source = "/// O `alpha` com `beta` aceita o campo `gamma` (`Delta`).\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_accept_two_defined_identifiers_and_undefined_ones() {
    let source = "/// Aceita `alpha`, `beta`, `omega` e `sigma`.\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_reject_a_contiguous_bullet_list_of_defined_identifiers() {
    let source = "# Título\n\n- `alpha`\n- `beta`;\n- `Delta`.\n\nFim.\n";

    let found = markdown_rules(source);

    assert_eq!(found, [(3, Rule::CopiedList)]);
}

#[test]
fn it_should_accept_bullets_that_only_start_with_an_identifier() {
    let source = "- `alpha`: faz um.\n- `beta`: faz dois.\n- `gamma`: faz três.\n";

    let found = markdown_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_accept_a_list_in_a_section_a_test_cites_by_title() {
    let source = "## Seção guardada\n\nVale `alpha`, `beta` e `gamma`.\n";

    let found = markdown_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_reject_the_same_list_in_a_section_no_test_cites() {
    let source = "## Outra seção\n\nVale `alpha`, `beta` e `gamma`.\n";

    let found = markdown_rules(source);

    assert_eq!(found, [(3, Rule::CopiedList)]);
}

#[test]
fn it_should_guard_the_subsections_of_a_cited_section() {
    let source = "## Seção guardada\n\n### Filha\n\nVale `alpha`, `beta` e `gamma`.\n";

    let found = markdown_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_end_the_guard_at_the_next_heading_of_the_same_level() {
    let source = "## Seção guardada\n\n## Outra seção\n\nVale `alpha`, `beta` e `gamma`.\n";

    let found = markdown_rules(source);

    assert_eq!(found, [(5, Rule::CopiedList)]);
}

#[test]
fn it_should_not_guard_a_single_term_title_that_a_literal_only_contains() {
    let source = "# oh-my-hexflow\n\nVale `alpha`, `beta` e `gamma`.\n";

    let found = markdown_rules(source);

    assert_eq!(found, [(3, Rule::CopiedList)]);
}

#[test]
fn it_should_not_guard_a_heading_of_another_level_than_the_literal() {
    let source = "### Divergência\n\nVale `alpha`, `beta` e `gamma`.\n";

    let found = markdown_rules(source);

    assert_eq!(found, [(3, Rule::CopiedList)]);
}

#[test]
fn it_should_guard_a_section_whose_whole_heading_line_is_a_literal() {
    let source = "### A matriz por papel\n\nVale `alpha`, `beta` e `gamma`.\n";

    let found = markdown_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_guard_by_the_string_literals_of_the_test_files_of_the_repository() {
    let root = tempfile::tempdir().expect("temp dir");
    let list = "Vale `alpha`, `beta` e `gamma`.\n";
    write(
        root.path(),
        "crates/c/src/lib.rs",
        "fn alpha() {}\nfn beta() {}\nfn gamma() {}\n",
    );
    write(
        root.path(),
        "crates/c/tests/page.rs",
        "let _ = \"## Seção citada\";\n// \"Seção comentada\"\n",
    );
    write(
        root.path(),
        "docs/cited.md",
        &format!("## Seção citada\n\n{list}"),
    );
    write(
        root.path(),
        "docs/commented.md",
        &format!("## Seção comentada\n\n{list}"),
    );

    let found = scan_repo(root.path());

    let expected = [finding("docs/commented.md", 3, Rule::CopiedList)];
    assert_eq!(found, expected);
}

#[test]
fn it_should_not_join_bullets_separated_by_a_line() {
    let source = "- `alpha`\n- `beta`\n\n- `gamma`\n";

    let found = markdown_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_reject_a_doc_block_longer_than_three_lines() {
    let source = "/// a\n///\n/// b\n/// c\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::DocBlock)]);
}

#[test]
fn it_should_accept_a_doc_block_of_three_lines() {
    let source = "/// a\n/// b\n/// c\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_count_a_fenced_doctest_inside_the_doc_block_cap() {
    let source = "/// Frase.\n/// ```\n/// let a = 1;\n/// let b = 2;\n/// ```\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::DocBlock)]);
}

#[test]
fn it_should_reject_an_inner_doc_block_of_four_lines() {
    let source = "//! a\n//! b\n//! c\n//! d\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::DocBlock)]);
}

#[test]
fn it_should_give_the_same_findings_with_crlf_line_endings() {
    let source = "/// a\n/// b\n/// c\n/// 30 segundos\nfn f() {}\n";

    let with_crlf = rust_rules(&source.replace('\n', "\r\n"));

    assert_eq!(with_crlf, [(1, Rule::DocBlock), (4, Rule::Measure)]);
}

#[test]
fn it_should_give_the_same_markdown_findings_with_crlf_line_endings() {
    let source = "Espera 30 segundos.\n\n```\nEspera 40 segundos.\n```\n";

    let with_crlf = markdown_rules(&source.replace('\n', "\r\n"));

    assert_eq!(with_crlf, [(1, Rule::Measure)]);
}

#[test]
fn it_should_treat_tilde_and_four_backtick_fences_as_fences() {
    let source = "~~~\nEspera 40 segundos.\n~~~\n\n````\n```\nEspera 50 segundos.\n```\n````\n\nEspera 60 segundos.\n";

    let found = markdown_rules(source);

    assert_eq!(found, [(11, Rule::Measure)]);
}

#[test]
fn it_should_not_let_an_attribute_split_a_doc_block() {
    let source = "/// a\n/// b\n#[expect(\n    dead_code,\n    reason = \"x\"\n)]\n/// c\n/// d\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, [(1, Rule::DocBlock)]);
}

#[test]
fn it_should_not_join_outer_and_inner_doc_lines() {
    let source = "//! a\n//! b\n/// c\n/// d\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_ignore_doc_markers_inside_a_string_literal() {
    let source =
        "const X: &str = \"\n/// 30 segundos\n\";\nconst Y: &str = r#\"\n/// 40 segundos\n\"#;\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_ignore_plain_comments() {
    let source = "// Espera 30 segundos.\nfn f() {}\n";

    let found = rust_rules(source);

    assert_eq!(found, []);
}

fn spec_id_rules(source: &str) -> Vec<(usize, Rule)> {
    scanner()
        .spec_id_findings("a.rs", source)
        .into_iter()
        .map(|found| (found.line, found.rule))
        .collect()
}

#[test]
fn it_should_reject_a_spec_id_in_each_comment_form() {
    let forms = [
        "/// CA-10\nfn f() {}\n",
        "//! CA-10\n",
        "// CA-10\nfn f() {}\n",
        "let n = 1; // CA-10\n",
        "/* CA-10 */\nfn f() {}\n",
        "/** CA-10 */\nfn f() {}\n",
    ];

    for source in forms {
        let found = spec_id_rules(source);

        assert_eq!(found, [(1, Rule::SpecId)], "{source}");
    }
}

#[test]
fn it_should_reject_a_spec_id_in_the_middle_of_a_block_comment() {
    let source = "/*\nsem id\nCMP-045\n*/\n";

    let found = spec_id_rules(source);

    assert_eq!(found, [(3, Rule::SpecId)]);
}

#[test]
fn it_should_reject_each_prefix_of_the_spec_id_grammar() {
    for id in ["CA-10", "CMP-045", "EMD-7"] {
        let found = spec_id_rules(&format!("// vê {id}\n"));

        assert_eq!(found, [(1, Rule::SpecId)], "{id}");
    }
}

#[test]
fn it_should_accept_a_spec_id_glued_to_a_longer_word() {
    for text in ["XCA-10", "CA-10x"] {
        let found = spec_id_rules(&format!("// {text}\n"));

        assert_eq!(found, [], "{text}");
    }
}

#[test]
fn it_should_accept_a_standard_code_that_ends_like_a_spec_id() {
    let source = "// ECMA-262\n";

    let found = spec_id_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_accept_a_spec_id_placeholder() {
    let source = "// EMD-###\n";

    let found = spec_id_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_ignore_a_spec_id_inside_a_string_literal() {
    let source = "const X: &str = \"\n// CA-10\n\";\nconst Y: &str = r#\"\n// CMP-045\n\"#;\n";

    let found = spec_id_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_ignore_a_spec_id_inside_a_cfg_test_item() {
    let source = "// CA-10\n#[cfg(test)]\nmod tests {\n    // CMP-045\n}\n// EMD-7\n#[cfg(test)]\nmod more;\n// CA-10\n";

    let found = spec_id_rules(source);

    assert_eq!(
        found,
        [(1, Rule::SpecId), (6, Rule::SpecId), (9, Rule::SpecId)]
    );
}

#[test]
fn it_should_reject_a_spec_id_in_the_second_comment_of_a_line() {
    let source = "/*note*/ let _n = 1; // CA-043\n";

    let found = spec_id_rules(source);

    assert_eq!(found, [(1, Rule::SpecId)]);
}

#[test]
fn it_should_accept_two_comment_halves_that_together_look_like_a_spec_id() {
    let source = "/*CA-*/ let _n = 1; //043\n";

    let found = spec_id_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_ignore_a_spec_id_inside_a_c_raw_string_literal() {
    let source = "const S: &CStr = cr#\"value \" // CA-043\"#;\n";

    let found = spec_id_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_reject_a_production_comment_right_after_an_inline_cfg_test_item() {
    let source = "#[cfg(test)] mod inline {}\n// CA-043\nfn production() {}\n";

    let found = spec_id_rules(source);

    assert_eq!(found, [(2, Rule::SpecId)]);
}

#[test]
fn it_should_reject_a_production_comment_right_after_a_cfg_test_declaration() {
    let source = "#[cfg(test)] mod inline;\n// CA-043\n";

    let found = spec_id_rules(source);

    assert_eq!(found, [(2, Rule::SpecId)]);
}

#[test]
fn it_should_ignore_a_spec_id_inside_an_item_marked_with_spaces_in_the_attribute() {
    let source = "#[cfg( test )]\nmod inline {\n    // CA-043\n}\n";

    let found = spec_id_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_flag_a_measure_in_markdown_outside_fences_only() {
    let source = "Espera 30 segundos.\n\n```\nEspera 40 segundos.\n```\n";

    let found = markdown_rules(source);

    assert_eq!(found, [(1, Rule::Measure)]);
}

#[test]
fn it_should_not_read_a_section_number_in_a_heading_as_a_measure() {
    let source = "### 3.1 Núcleo: o domínio\n";

    let found = markdown_rules(source);

    assert_eq!(found, []);
}

#[test]
fn it_should_collect_definitions_and_enum_variants() {
    let source = "pub fn run() {}\nconst fn limit() {}\n// fn hidden() {}\nenum Mode {\n    Fast,\n    Slow { n: u8 },\n}\n";

    let names = defined_identifiers(source);

    assert_eq!(names, set(&["run", "limit", "Mode", "Fast", "Slow"]));
}

#[test]
fn it_should_collect_numbers_by_the_unit_family_of_their_line() {
    let source = "const TIMEOUT_SECS: u64 = 1_048;\n// timeout 999\nconst MAX_BYTES: u8 = 7; // 888\nlet n = 5;\n";

    let backing = Backing::from_code(source);

    assert_eq!(backing.time, set(&["1048"]));
    assert_eq!(backing.size, set(&["7"]));
    assert_eq!(backing.parallel, set(&[]));
}

#[test]
fn it_should_skip_the_files_the_sweep_leaves_out() {
    let root = tempfile::tempdir().expect("temp dir");
    let doc = "/// Espera 30 segundos.\nfn f() {}\n";
    write(root.path(), "crates/c/src/lib.rs", doc);
    write(root.path(), "crates/c/src/sub/tests.rs", doc);
    write(root.path(), "crates/c/src/tests/helper.rs", doc);
    write(root.path(), "crates/c/tests/e2e.rs", doc);
    write(root.path(), "crates/omhl/src/adapters/cli.rs", doc);
    write(root.path(), "docs/guide.md", "Espera 30 segundos.\n");
    write(root.path(), "docs/adr/0001.md", "Espera 30 segundos.\n");
    write(
        root.path(),
        "THIRD_PARTY_NOTICES.md",
        "Espera 30 segundos.\n",
    );

    let found = scan_repo(root.path());

    let expected = [
        finding("crates/c/src/lib.rs", 1, Rule::Measure),
        finding("docs/guide.md", 1, Rule::Measure),
    ];
    assert_eq!(found, expected);
}

#[test]
fn it_should_scan_the_contributing_page() {
    let root = tempfile::tempdir().expect("temp dir");
    write(root.path(), "CONTRIBUTING.md", "Espera 30 segundos.\n");

    let found = scan_repo(root.path());

    assert_eq!(found, [finding("CONTRIBUTING.md", 1, Rule::Measure)]);
}

#[test]
fn it_should_ignore_a_spec_id_in_test_files_and_test_support() {
    let root = tempfile::tempdir().expect("temp dir");
    let comment = "// CA-10\n";
    write(root.path(), "crates/c/src/tests.rs", comment);
    write(root.path(), "crates/c/src/tests/helper.rs", comment);
    write(root.path(), "crates/c/tests/e2e.rs", comment);
    write(root.path(), "crates/c/src/test_support/helper.rs", comment);

    let found = scan_repo(root.path());

    assert_eq!(found, []);
}

#[test]
fn it_should_reject_a_spec_id_in_the_cli_file_that_the_other_rules_skip() {
    let root = tempfile::tempdir().expect("temp dir");
    write(root.path(), "crates/omhl/src/adapters/cli.rs", "// CA-10\n");

    let found = scan_repo(root.path());

    assert_eq!(
        found,
        [finding("crates/omhl/src/adapters/cli.rs", 1, Rule::SpecId)]
    );
}

#[test]
fn it_should_not_restate_the_code_in_the_repository_documentation() {
    let found = scan_repo(&repo_root());

    let lines: Vec<String> = found.iter().map(Finding::to_string).collect();
    assert!(
        lines.is_empty(),
        "documentation restates the code ({} findings):\n{}",
        lines.len(),
        lines.join("\n")
    );
}

fn measure_rules_backed_by(code: &str, doc: &str) -> Vec<(usize, Rule)> {
    Scanner::new(set(&[]), Backing::from_code(code), Vec::new())
        .rust_findings("a.rs", doc)
        .into_iter()
        .map(|found| (found.line, found.rule))
        .collect()
}

#[test]
fn it_should_not_back_a_size_measure_with_a_number_typed_usize_or_isize() {
    for code in ["let count: usize = 4096;\n", "let offset: isize = 4096;\n"] {
        let found = measure_rules_backed_by(code, "/// Limite de 4096 bytes.\n");

        assert_eq!(found, [(1, Rule::Measure)], "{code}");
    }
}

#[test]
fn it_should_back_a_size_measure_with_the_size_words_of_the_code() {
    let code = "let max_bytes = 1001;\nconst MAX_SIZE: u64 = 1002;\nlet size_limit = 1003;\nlet capacity = 1004;\n";
    let doc = "/// Limite de 1001 bytes.\nfn a() {}\n/// Limite de 1002 bytes.\nfn b() {}\n/// Limite de 1003 bytes.\nfn c() {}\n/// Limite de 1004 bytes.\n";

    let found = measure_rules_backed_by(code, doc);

    assert_eq!(found, []);
}

#[test]
fn it_should_back_a_time_measure_with_the_value_of_a_literal_product() {
    let code = "const WEEK_SECS: u64 = 7 * 24 * 60 * 60;\n";

    let found = measure_rules_backed_by(
        code,
        "/// Expira em 604800 segundos.\n/// Expira em 7 dias.\n",
    );

    assert_eq!(found, []);
}

#[test]
fn it_should_not_back_a_time_measure_with_a_single_factor_of_a_product() {
    let code = "const WEEK_SECS: u64 = 7 * 24 * 60 * 60;\n";

    let found = measure_rules_backed_by(code, "/// Espera 24 segundos.\n/// Espera 60 segundos.\n");

    assert_eq!(found, [(1, Rule::Measure), (2, Rule::Measure)]);
}

#[test]
fn it_should_back_a_size_measure_with_the_value_of_a_literal_product() {
    let code = "const MAX_BYTES: usize = 4 * 1024 * 1024;\n";

    let found = measure_rules_backed_by(code, "/// Limite de 4 MiB.\n");

    assert_eq!(found, []);
}

#[test]
fn it_should_not_back_a_measure_with_an_sql_placeholder() {
    let code = "const SQL: &str = \"UPDATE jobs SET timeout_secs = ?1, wait_secs = $2\";\n";

    let found = measure_rules_backed_by(code, "/// Espera 1 segundos.\n/// Espera 2 segundos.\n");

    assert_eq!(found, [(1, Rule::Measure), (2, Rule::Measure)]);
}

/// Varre um repositório com a doc `Espera 45 segundos.` e um único arquivo de backing.
fn scan_with_backing_file(relative: &str, content: &str) -> Vec<Finding> {
    let root = tempfile::tempdir().expect("temp dir");
    write(
        root.path(),
        "crates/c/src/lib.rs",
        "/// Espera 45 segundos.\nfn f() {}\n",
    );
    write(root.path(), relative, content);

    scan_repo(root.path())
}

fn unbacked_doc() -> [Finding; 1] {
    [finding("crates/c/src/lib.rs", 1, Rule::Measure)]
}

#[test]
fn it_should_not_back_a_measure_with_a_trailing_comment_of_a_toml_file() {
    let found = scan_with_backing_file("crates/c/config.toml", "timeout_secs = 1 # 45 seconds\n");

    assert_eq!(found, unbacked_doc());
}

#[test]
fn it_should_not_back_a_measure_with_a_trailing_comment_of_a_yaml_file() {
    let found = scan_with_backing_file("crates/c/config.yml", "timeout_secs: 1 # 45 seconds\n");

    assert_eq!(found, unbacked_doc());
}

#[test]
fn it_should_back_a_measure_with_a_quoted_toml_string_that_contains_a_hash() {
    let found = scan_with_backing_file("crates/c/config.toml", "timeout_secs = \"#45\"\n");

    assert_eq!(found, []);
}

#[test]
fn it_should_keep_a_number_after_a_hash_in_a_rust_source() {
    let found = scan_with_backing_file(
        "crates/c/src/wait.rs",
        "let timeout_secs = 1; let wait_secs = 2 # 45;\n",
    );

    assert_eq!(found, []);
}

#[test]
fn it_should_back_a_measure_with_a_toml_string_whose_hash_follows_an_escaped_quote() {
    let found = scan_with_backing_file("crates/c/config.toml", "timeout_secs = \"a\\\"#45\"\n");

    assert_eq!(found, []);
}

#[test]
fn it_should_not_back_a_measure_with_a_yaml_comment_after_an_apostrophe() {
    let found = scan_with_backing_file("crates/c/config.yml", "timeout_secs: don't # 45\n");

    assert_eq!(found, unbacked_doc());
}

#[test]
fn it_should_back_a_measure_with_the_value_of_an_integer_product() {
    let found = measure_rules_backed_by(
        "const WAIT_SECS: u64 = 5 * 2;\n",
        "/// Espera 10 segundos.\n",
    );

    assert_eq!(found, []);
}

#[test]
fn it_should_not_read_the_fraction_of_a_decimal_factor_as_an_integer_factor() {
    // lido como `5 * 2`, o `1.5 * 2` daria 10, como no teste de controle acima
    let found = measure_rules_backed_by(
        "const WAIT_SECS: f64 = 1.5 * 2;\n",
        "/// Espera 10 segundos.\n",
    );

    assert_eq!(found, [(1, Rule::Measure)]);
}
