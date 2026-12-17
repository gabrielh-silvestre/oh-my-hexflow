//! Cada código que um comando pode devolver (erro, detalhe, aviso) aparece na página de referência
//! do comando; o catálogo abaixo é a fonte do lado dos testes e é conferido contra os literais dos
//! fontes de produção nos dois sentidos.

use crate::support;

use std::fs;
use std::path::PathBuf;

use clap::CommandFactory;
use omhl::adapters::cli::Cli;

use super::neutral_names::{CODE_SOURCES, code_literals};
use super::skills::coverage::leaf_commands;
use support::repo_checks::repo_root;

struct Command {
    words: &'static str,
    codes: &'static [&'static str],
    /// Códigos que a página do comando não lista, cada um com o motivo ao lado.
    not_on_page: &'static [&'static str],
    /// Avisos documentados na seção `## Output` da página, não em `## Errors`.
    in_output: &'static [&'static str],
}

/// Alcançados por todo comando (checagens de ambiente e `Runtime::discover`): ditos uma vez em
/// errors.md, fora da página de cada comando.
const COMMON: [&str; 8] = [
    "invalid-project-dir",
    "role-unknown",
    "invalid-session-id",
    "no-marker",
    "db-inside-project",
    "invalid-marker",
    "database-file",
    "no-database-path",
];

/// Fontes varridos só por este teste, além de `CODE_SOURCES`.
const LOCAL_SOURCES: [&str; 4] = [
    "crates/omhl/src/project/paths.rs",
    "crates/omhl/src/project/marker.rs",
    "crates/omhl/src/workflow/config.rs",
    "crates/omhl/src/error.rs",
];

/// Literais kebab dos fontes varridos que não são códigos, cada um com o motivo.
const NOT_CODES: [(&str, &str); 13] = [
    ("rests-on", "relation name"),
    ("pre-commit", "git hook name"),
    ("pre-push", "git hook name"),
    ("post-commit", "git hook name"),
    ("post-merge", "git hook name"),
    ("pre-merge-commit", "git hook name"),
    ("before-merge", "stage name"),
    ("not-needed", "merge state name"),
    ("kebab-case", "naming rule in an error message"),
    ("business-premise", "workflow config key"),
    ("technical-premise-confirmed", "workflow config key"),
    ("agent-premise", "workflow config key"),
    ("before-commit", "stage name"),
];

const PAGE_DIRS: [&str; 2] = [
    "plugin/skills/directives-flow/references",
    "plugin/skills/review/references",
];

/// Os comandos `omhl hook *` não têm página: rodam como hooks do agente, não por quem lê a skill.
const NO_PAGE: &[&str] = &["*"];

const CATALOG: &[Command] = &[
    Command {
        words: "list",
        codes: &[
            "invalid-arguments",
            "where-eq-too-many",
            "where-eq-value-too-long",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "get",
        codes: &["action-outside-engine"],
        // Guarda interna: o runtime atende o comando antes do engine, a pessoa nunca a vê.
        not_on_page: &["action-outside-engine"],
        in_output: &[],
    },
    Command {
        words: "tree",
        codes: &["work-item-not-found"],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "append",
        codes: &[
            "amendment-divergence-not-open",
            "amendment-invalid",
            "amendment-not-found",
            "append-invalid",
            "check-loosening-refused",
            "endpoint-not-found",
            "input-invalid-json",
            "input-too-deep",
            "input-too-large",
            "input-unreadable",
            "mixed-authors",
            "check-label-invalid",
            "confirmation-invalid",
            "confirmation-required",
            "adjustment-commit-invalid",
            "guideline-retired",
            "guideline-retire-by-command",
            "transposition-confirmation-required",
            "transposition-confirmation-reused",
            "transposition-transition-invalid",
            "kind-invalid",
            "kind-missing",
            "origin-immutable",
            "origin-invalid",
            "origin-required",
            "rests-on-architecture",
            "rests-on-target-type",
            "role-answer-forbidden",
            "role-record-forbidden",
            "role-retirement-forbidden",
            "role-revision-forbidden",
            "type-change-loosens",
            "use-close-work-item",
            "work-item-closed",
            "work-item-not-found",
            "work-item-immutable",
            "id-namespace",
            "reactivation-unsupported",
            "owner-override",
            "division-invalid",
            "division-confirmation-reused",
            "division-approval-immutable",
            "division-amendment-reserved",
            "division-branch-mismatch",
            "division-frozen",
            "parent-not-eligible",
            "division-amendment-not-approved",
            "division-child-not-abandoned",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "attest",
        codes: &[
            "check-not-found",
            "invalid-arguments",
            "check-run-author",
            "outcome-immutable",
            "probe-failed",
            "snapshot-dirty",
            "work-item-closed",
            "work-item-not-found",
            "attestation-id-mismatch",
            "attestation-id-too-long",
            "attestation-incomplete",
            "snapshot-not-head",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "render",
        codes: &["invalid-workflow-config", "main-dir-unknown"],
        not_on_page: &[],
        in_output: &["invalid-workflow-config", "main-dir-unknown"],
    },
    Command {
        words: "gate-delivery",
        codes: &[
            "invalid-workflow-config",
            "main-dir-unknown",
            "review-base-invalid",
            "probe-failed",
            "snapshot-dirty",
            "work-item-not-found",
            "work-item-type-unknown",
            "gate-inconsistent",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "gate-worktree",
        codes: &[
            "invalid-workflow-config",
            "main-dir-unknown",
            "prefix-not-allowed",
            "spec-store-unusable",
            "worktree-gate-refused",
            "action-outside-engine",
            "work-item-closed",
            "work-item-not-found",
        ],
        // Guarda interna: o runtime atende o comando antes do engine, a pessoa nunca a vê.
        not_on_page: &["action-outside-engine"],
        in_output: &[],
    },
    Command {
        words: "close",
        codes: &[
            "abandon-list-mismatch",
            "abandon-list-too-long",
            "confirmation-invalid",
            "adjustment-commit-missing",
            "adjustment-commit-not-ancestor",
            "close-refused",
            "close-warnings",
            "delivery-not-integrated",
            "delivery-not-on-work-item-branch",
            "failed-delivery-unneeded",
            "invalid-workflow-config",
            "main-dir-unknown",
            "review-base-invalid",
            "spec-store-unusable",
            "invalid-transition",
            "probe-failed",
            "snapshot-dirty",
            "work-item-not-found",
            "work-item-type-unknown",
            "gate-inconsistent",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "merge",
        codes: &[
            "adjustment-commit-missing",
            "adjustment-commit-not-ancestor",
            "branch-not-work-item",
            "ci-not-green",
            "ci-required-missing",
            "ci-running",
            "close-refused",
            "close-warnings",
            "fork-unsupported",
            "head-detached",
            "head-not-pushed",
            "integration-off",
            "invalid-workflow-config",
            "merge-pending",
            "merge-refused",
            "merge-through-omhl",
            "origin-host-mismatch",
            "origin-missing",
            "provider-cli-missing",
            "provider-cli-too-old",
            "provider-not-authenticated",
            "pull-request-ambiguous",
            "pull-request-base-mismatch",
            "pull-request-not-found",
            "pull-request-record-exists",
            "review-base-invalid",
            "runner-unavailable",
            "invalid-transition",
            "snapshot-dirty",
            "work-item-not-found",
        ],
        // Guarda interna que nenhum binário alcança.
        not_on_page: &["runner-unavailable"],
        in_output: &[],
    },
    Command {
        words: "verify",
        codes: &[],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "load",
        codes: &[
            "invalid-workflow-config",
            "check-loosening-refused",
            "extensions-invalid",
            "owner-override",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "project",
        codes: &["no-project-root", "projection-failed"],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "check run",
        codes: &[
            "invalid-workflow-config",
            "attestation-not-recorded",
            "attestation-refused",
            "branch-name-invalid",
            "branch-protected",
            "byproducts-unavailable",
            "check-not-found",
            "check-not-mechanical",
            "check-not-run",
            "checks-failed",
            "commit-mark-missing",
            "commit-mark-unavailable",
            "head-ambiguous",
            "input-unreadable",
            "push-input-invalid",
            "push-ref-not-checked-out",
            "runner-unavailable",
            "spec-invalid",
            "worktree-differs-from-index",
            "worktree-dirty",
            "outcome-immutable",
            "probe-failed",
            "snapshot-dirty",
            "snapshot-tree-mismatch",
            "work-item-closed",
            "work-item-not-found",
            "attestation-id-mismatch",
            "attestation-id-too-long",
            "attestation-incomplete",
            "snapshot-not-head",
        ],
        // Guarda interna que nenhum binário alcança.
        not_on_page: &["byproducts-unavailable", "runner-unavailable"],
        in_output: &[],
    },
    Command {
        words: "check sweep",
        codes: &["process-table-unreadable"],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "check retire",
        codes: &[
            "check-loosening-refused",
            "check-not-found",
            "check-not-orphaned",
            "origin-main-unreadable",
            "owner-override",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "guideline retire",
        codes: &[
            "guideline-not-found",
            "guideline-retired",
            "successor-is-self",
            "successor-not-current",
            "supersedes-cycle",
            "guideline-retire-by-command",
            "retirement-reason-required",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "byproduct",
        codes: &[
            "attestation-not-found",
            "byproduct-corrupt",
            "byproduct-missing",
            "byproduct-unreadable",
            "byproducts-unavailable",
            "check-not-found",
            "invalid-arguments",
        ],
        // Guarda interna que nenhum binário alcança.
        not_on_page: &["byproducts-unavailable"],
        in_output: &[],
    },
    Command {
        words: "byproduct prune",
        codes: &["byproduct-prune-failed", "retention-unavailable"],
        // Guarda interna que nenhum binário alcança.
        not_on_page: &["retention-unavailable"],
        in_output: &[],
    },
    Command {
        words: "hooks install",
        codes: &[
            "binary-in-build-dir",
            "binary-in-worktree",
            "binary-path-unreadable",
            "hooks-dir-unwritable",
            "hooks-existing",
            "hooks-path-conflict",
            "hooks-path-unreachable",
            "probe-failed",
        ],
        not_on_page: &[],
        in_output: &["binary-in-build-dir", "binary-in-worktree"],
    },
    Command {
        words: "hooks post-commit",
        codes: &["probe-failed"],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "hooks post-merge",
        codes: &["probe-failed"],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "spec init",
        codes: &[
            "invalid-workflow-config",
            "spec-exists",
            "spec-slug-invalid",
            "spec-store-unusable",
            "probe-failed",
            "work-item-closed",
            "work-item-not-found",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "spec validate",
        codes: &[
            "invalid-workflow-config",
            "spec-invalid",
            "spec-not-found",
            "spec-store-unusable",
            "probe-failed",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "report answers",
        codes: &["work-item-not-found"],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "report recurrences",
        codes: &["invalid-workflow-config"],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "report retro",
        codes: &[
            "invalid-workflow-config",
            "spec-store-unusable",
            "probe-failed",
            "work-item-not-found",
        ],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "report sessions",
        codes: &["work-item-not-found"],
        not_on_page: &[],
        in_output: &[],
    },
    Command {
        words: "hook session-start",
        codes: &[
            "invalid-workflow-config",
            "git-hooks-missing",
            "git-hooks-outdated",
            "render-failed",
            "invalid-hook-input",
        ],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
    Command {
        words: "hook spec-lock",
        codes: &[
            "invalid-workflow-config",
            "freeze-mark-unwritable",
            "notes-folder-unwritable",
            "path-unresolvable",
            "invalid-hook-input",
        ],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
    Command {
        words: "hook branch-created",
        codes: &[
            "invalid-workflow-config",
            "freeze-mark-unwritable",
            "worktree-exclude-unreadable",
        ],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
    Command {
        words: "hook branch-birth",
        codes: &[
            "invalid-workflow-config",
            "freeze-mark-unwritable",
            "worktree-exclude-unreadable",
            "invalid-hook-input",
        ],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
    Command {
        words: "hook command-guard",
        codes: &[
            "invalid-workflow-config",
            "creation-gate-unavailable",
            "protected-branch-push",
            "worktree-gate-refused",
            "invalid-hook-input",
        ],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
    Command {
        words: "hook mcp-merge-guard",
        codes: &[
            "invalid-workflow-config",
            "merge-through-omhl",
            "invalid-hook-input",
        ],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
    Command {
        words: "hook agent-role",
        codes: &[],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
    Command {
        words: "hook subagent-start",
        codes: &[],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
    Command {
        words: "hook mcp-write-warning",
        codes: &[],
        not_on_page: NO_PAGE,
        in_output: &[],
    },
];

fn page_name(words: &str) -> String {
    format!("{}.md", words.replace(' ', "-"))
}

fn page_text(name: &str) -> Option<String> {
    PAGE_DIRS
        .iter()
        .find_map(|dir| fs::read_to_string(repo_root().join(dir).join(name)).ok())
}

/// As folhas da CLI mais os `hook *`, que `leaf_commands` deixa de fora.
fn cli_commands() -> Vec<String> {
    let cli = Cli::command();
    let hook = cli
        .find_subcommand("hook")
        .expect("the CLI has the hook command");

    leaf_commands()
        .into_iter()
        .chain(
            hook.get_subcommands()
                .map(|child| format!("hook {}", child.get_name())),
        )
        .filter(|leaf| leaf != "hook help")
        .collect()
}

fn not_codes() -> Vec<&'static str> {
    NOT_CODES.iter().map(|(code, _)| *code).collect()
}

/// O texto de `## <heading>` até o próximo `## `, vazio quando a página não tem a seção.
fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let marker = format!("\n## {heading}\n");
    let Some(start) = text.find(&marker) else {
        return ", ";
    };
    let body = &text[start + marker.len()..];

    body.find("\n## ").map_or(body, |end| &body[..end])
}

fn catalog_codes() -> Vec<&'static str> {
    let mut codes: Vec<&str> = CATALOG
        .iter()
        .flat_map(|command| command.codes.iter().copied())
        .chain(COMMON)
        .collect();
    codes.sort();
    codes.dedup();

    codes
}

fn scanned_codes() -> Vec<String> {
    let mut codes: Vec<String> = CODE_SOURCES
        .iter()
        .chain(LOCAL_SOURCES.iter())
        .flat_map(|source| {
            code_literals(
                &fs::read_to_string(repo_root().join(source)).expect("the source is read"),
            )
        })
        .collect();
    codes.sort();
    codes.dedup();

    codes
}

/// Literais varridos que não são `NOT_CODES` nem estão no catálogo.
fn uncatalogued(scanned: &[String], catalog: &[&str], not_codes: &[&str]) -> Vec<String> {
    scanned
        .iter()
        .filter(|code| !catalog.contains(&code.as_str()) && !not_codes.contains(&code.as_str()))
        .cloned()
        .collect()
}

fn unsourced<'a>(catalog: &[&'a str], scanned: &[String]) -> Vec<&'a str> {
    catalog
        .iter()
        .copied()
        .filter(|code| !scanned.iter().any(|s| s == code))
        .collect()
}

/// Cada `(página, código)` ausente da seção `## Errors` da página do comando (ou de `## Output`,
/// para os avisos declarados em `in_output`), com a página ausente marcada `<no page>`.
fn missing_on_pages(catalog: &[Command], read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    catalog
        .iter()
        .filter(|command| command.not_on_page != NO_PAGE)
        .flat_map(|command| {
            let name = page_name(command.words);
            let text = read(&name).unwrap_or_else(|| "<no page>".to_owned());
            command
                .codes
                .iter()
                .filter(|code| !COMMON.contains(code) && !command.not_on_page.contains(code))
                .filter(|code| {
                    let heading = if command.in_output.contains(code) {
                        "Output"
                    } else {
                        "Errors"
                    };
                    !section(&text, heading).contains(&format!("`{code}`"))
                })
                .map(|code| format!("{name}: {code}"))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn absent_common(errors_page: &str) -> Vec<&'static str> {
    let errors = section(errors_page, "Errors");

    COMMON
        .iter()
        .copied()
        .filter(|code| !errors.contains(&format!("`{code}`")))
        .collect()
}

/// Folhas da CLI sem comando no catálogo, comandos sem folha e `hook *` sem `NO_PAGE`.
fn command_gaps(catalog: &[Command], leaves: &[String]) -> Vec<String> {
    let words: Vec<&str> = catalog.iter().map(|command| command.words).collect();
    let unlisted = leaves
        .iter()
        .filter(|leaf| !words.contains(&leaf.as_str()))
        .map(|leaf| format!("not in catalog: {leaf}"));
    let unknown = words
        .iter()
        .filter(|word| !leaves.iter().any(|leaf| leaf == *word))
        .map(|word| format!("not a CLI command: {word}"));
    let paged_hooks = catalog
        .iter()
        .filter(|command| command.words.starts_with("hook ") && command.not_on_page != NO_PAGE)
        .map(|command| format!("hook without NO_PAGE: {}", command.words));

    unlisted.chain(unknown).chain(paged_hooks).collect()
}

#[test]
fn it_should_catalog_every_code_literal_of_the_production_sources() {
    let scanned = scanned_codes();

    let missing = uncatalogued(&scanned, &catalog_codes(), &not_codes());

    assert!(
        missing.is_empty(),
        "codes without a command in the catalog: {missing:?}"
    );
}

#[test]
fn it_should_source_every_catalog_code_from_a_scanned_literal() {
    let scanned = scanned_codes();

    let stray = unsourced(&catalog_codes(), &scanned);

    assert!(
        stray.is_empty(),
        "catalog codes found in no production source: {stray:?}"
    );
}

#[test]
fn it_should_name_a_code_dropped_from_the_catalog() {
    let scanned = vec!["binary-in-build-dir".to_owned(), "fresh-code".to_owned()];

    let missing = uncatalogued(&scanned, &["binary-in-build-dir"], &[]);

    assert_eq!(missing, ["fresh-code"]);
}

#[test]
fn it_should_name_a_non_code_literal_once_its_exclusion_is_removed() {
    let scanned = vec!["rests-on".to_owned()];

    let missing = uncatalogued(&scanned, &[], &[]);

    assert_eq!(missing, ["rests-on"]);
}

#[test]
fn it_should_skip_the_declared_non_code_literals() {
    let scanned: Vec<String> = not_codes().iter().map(|code| (*code).to_owned()).collect();

    let missing = uncatalogued(&scanned, &[], &not_codes());

    assert!(missing.is_empty(), "non-codes reported: {missing:?}");
}

#[test]
fn it_should_name_a_catalog_code_that_no_source_returns() {
    let scanned = vec!["binary-in-build-dir".to_owned()];

    let stray = unsourced(&["binary-in-build-dir", "ghost-code"], &scanned);

    assert_eq!(stray, ["ghost-code"]);
}

#[test]
fn it_should_list_each_catalog_code_in_the_errors_section_of_its_command_page() {
    let missing = missing_on_pages(CATALOG, page_text);

    assert!(
        missing.is_empty(),
        "codes missing from their command page:\n{}",
        missing.join("\n")
    );
}

#[test]
fn it_should_name_the_page_and_the_code_when_a_page_lacks_a_code() {
    let catalog = [Command {
        words: "hooks install",
        codes: &["binary-in-build-dir", "ghost-code"],
        not_on_page: &[],
        in_output: &[],
    }];
    let page = "# omhl hooks install\n\n## Errors\n\n- `binary-in-build-dir` (exit 0): ...\n";

    let missing = missing_on_pages(&catalog, |_| Some(page.to_owned()));

    assert_eq!(missing, ["hooks-install.md: ghost-code"]);
}

#[test]
fn it_should_report_a_code_that_appears_only_outside_the_errors_section() {
    let catalog = [Command {
        words: "hooks install",
        codes: &["binary-in-build-dir"],
        not_on_page: &[],
        in_output: &[],
    }];
    let page = "# omhl hooks install\n\n## Output\n\n`binary-in-build-dir`\n\n## Errors\n\n- `other-code`\n";

    let missing = missing_on_pages(&catalog, |_| Some(page.to_owned()));

    assert_eq!(missing, ["hooks-install.md: binary-in-build-dir"]);
}

#[test]
fn it_should_list_the_common_codes_in_the_errors_section_of_the_errors_page() {
    let text = page_text("errors.md").expect("errors.md is read");

    let absent = absent_common(&text);

    assert!(
        absent.is_empty(),
        "common codes missing from errors.md: {absent:?}"
    );
}

#[test]
fn it_should_name_a_common_code_missing_from_the_errors_section() {
    let lines: String = COMMON
        .iter()
        .filter(|code| **code != "no-marker")
        .map(|code| format!("- `{code}` (exit 1): ...\n"))
        .collect();
    let page = format!("# Errors\n\n## Errors\n\n{lines}\n## Examples\n\n`no-marker`\n");

    let absent = absent_common(&page);

    assert_eq!(absent, ["no-marker"]);
}

#[test]
fn it_should_catalog_exactly_the_cli_leaf_commands() {
    let leaves = cli_commands();

    let gaps = command_gaps(CATALOG, &leaves);

    assert!(
        gaps.is_empty(),
        "catalog and CLI disagree:\n{}",
        gaps.join("\n")
    );
}

#[test]
fn it_should_name_a_cli_command_missing_from_the_catalog() {
    let leaves = vec!["list".to_owned(), "verify".to_owned()];
    let catalog = [Command {
        words: "list",
        codes: &[],
        not_on_page: &[],
        in_output: &[],
    }];

    let gaps = command_gaps(&catalog, &leaves);

    assert_eq!(gaps, ["not in catalog: verify"]);
}

#[test]
fn it_should_name_a_hook_command_without_its_no_page_entry() {
    let leaves = vec!["hook spec-lock".to_owned()];
    let catalog = [Command {
        words: "hook spec-lock",
        codes: &[],
        not_on_page: &[],
        in_output: &[],
    }];

    let gaps = command_gaps(&catalog, &leaves);

    assert_eq!(gaps, ["hook without NO_PAGE: hook spec-lock"]);
}

/// Códigos que só o `errors.md` lista: repeti-los no `## Errors` de uma página de comando volta a duplicar o catálogo.
const ERRORS_PAGE_ONLY: [&str; 4] = [
    "invalid-project-dir",
    "no-marker",
    "db-inside-project",
    "invalid-session-id",
];

/// Os códigos de `ERRORS_PAGE_ONLY` listados como item no `## Errors` da página `name`.
fn errors_page_only_bullets(name: &str, text: &str) -> Vec<String> {
    if name == "errors.md" {
        return Vec::new();
    }

    section(text, "Errors")
        .lines()
        .flat_map(|line| {
            ERRORS_PAGE_ONLY
                .iter()
                .filter(move |code| {
                    ["- ", "* ", "+ "]
                        .iter()
                        .any(|marker| line.trim_start().starts_with(&format!("{marker}`{code}`")))
                })
                .map(move |code| format!("{name}: {code}"))
        })
        .collect()
}

#[test]
fn it_should_flag_a_common_code_listed_in_the_errors_section_of_a_command_page() {
    for marker in ["- ", "* ", "+ "] {
        let text = format!(
            "# get\n\n## Errors\n\n{marker}`no-marker` (exit 1): no marker.\n\n## Examples\n\nnone\n"
        );

        let found = errors_page_only_bullets("get.md", &text);

        assert_eq!(found, vec!["get.md: no-marker".to_owned()], "{marker:?}");
    }
}

#[test]
fn it_should_flag_a_common_code_when_the_errors_section_is_the_last_of_the_page() {
    let text = "# get\n\n## Errors\n\n- `INVALID_INPUT` (exit 1): bad id.\n- `invalid-session-id` (exit 1): bad session.\n";

    let found = errors_page_only_bullets("get.md", text);

    assert_eq!(found, vec!["get.md: invalid-session-id".to_owned()]);
}

#[test]
fn it_should_accept_a_common_code_mentioned_outside_the_errors_section() {
    let text = "# merge\n\n## Usage\n\n- `db-inside-project` shows up when --db is inside.\n\n## Errors\n\n- `INVALID_INPUT` (exit 1): bad id.\n";

    let found = errors_page_only_bullets("merge.md", text);

    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn it_should_accept_the_common_codes_listed_in_the_errors_page() {
    let text = "# errors\n\n## Errors\n\n- `invalid-project-dir` (exit 1): missing dir.\n";

    let found = errors_page_only_bullets("errors.md", text);

    assert!(found.is_empty(), "{found:?}");
}

/// Nome e caminho de cada página `.md` em `plugin/skills/*/references/`, de toda skill.
fn reference_pages() -> Vec<(String, PathBuf)> {
    let skills =
        fs::read_dir(repo_root().join("plugin/skills")).expect("the skills directory is readable");
    let mut pages = Vec::new();
    for skill in skills {
        let references = skill
            .expect("the skill entry is readable")
            .path()
            .join("references");
        let Ok(entries) = fs::read_dir(&references) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("the directory entry is readable").path();
            if path.extension().is_some_and(|ext| ext == "md") {
                let name = path
                    .file_name()
                    .expect("a page has a file name")
                    .to_string_lossy()
                    .into_owned();
                pages.push((name, path));
            }
        }
    }

    pages
}

#[test]
fn it_should_keep_the_common_codes_out_of_the_errors_section_of_every_command_page() {
    let found: Vec<String> = reference_pages()
        .iter()
        .flat_map(|(name, path)| {
            let text = fs::read_to_string(path).expect("the page is readable");
            errors_page_only_bullets(name, &text)
        })
        .collect();

    assert!(
        found.is_empty(),
        "common codes listed in a command page; keep them only in errors.md: {found:?}"
    );
}
