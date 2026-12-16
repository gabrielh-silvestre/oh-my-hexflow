use crate::support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use ::omhl::guard::{ROLE_REFERENCE_COMMANDS, ROLE_REFERENCE_MATRIX};
use support::repo_checks::repo_root;

const MARK_LINE: &str =
    r#"printf 'omhl-commit-mark v1\n' > "$(git rev-parse --absolute-git-dir)/omhl-commit-mark""#;
const MECHANICAL_GATES_PAGE: &str = "docs/mechanical-gates.md";
const COMMIT_MARK_COMMAND: &str = "plugin/commands/omhl-commit-mark.md";
const DIRECTIVES_FLOW_PAGE: &str = "docs/directives-flow.md";
const DIRECTIVES_FLOW_SKILL: &str = "plugin/skills/directives-flow/SKILL.md";
/// Âncoras da skill, sempre entre crases no texto; origem: bloco S13 do plano e decisões (e), (i) e (j).
const SKILL_ANCHORS: [&str; 17] = [
    // as quatro categorias de proposta da retro
    "guideline",
    "premise",
    "spec-section",
    "check",
    // retro e novo check
    "omhl report retro",
    ".omhl/checks/",
    "omhl load",
    // gravar pela CLI (`omhl append`, `omhl attest`)
    "append",
    "omhl append",
    "omhl attest",
    // emenda (decisão j)
    "divergence",
    "open",
    "emenda-NN.md",
    "omhl spec validate",
    "spec-stale",
    "amendment",
    "confirmed_by",
];

// Apoio

fn read_repo_file(relative: &str) -> String {
    fs::read_to_string(repo_root().join(relative))
        .unwrap_or_else(|error| panic!("{relative} is readable: {error}"))
}

fn missing_from<'a>(page: &str, wanted: &[&'a str]) -> Vec<&'a str> {
    wanted
        .iter()
        .copied()
        .filter(|item| !page.contains(&format!("`{item}`")))
        .collect()
}

/// Colunas da matriz por papel: `commands`, `append.nodes`, `append.relations`, `append.retire`.
type RoleColumns = Vec<BTreeSet<String>>;

fn cell_items(cell: &str) -> BTreeSet<String> {
    cell.split(',')
        .map(|item| item.trim().trim_matches('`').to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

/// Primeira tabela da seção `### A matriz por papel`, por papel (sem cabeçalho e separador).
fn documented_role_matrix(page: &str) -> BTreeMap<String, RoleColumns> {
    page.lines()
        .skip_while(|line| *line != "### A matriz por papel")
        .skip(1)
        .skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'))
        .skip(2)
        .map(|row| {
            let mut cells = row.trim().trim_matches('|').split('|');
            let role = cells.next().expect("the row has a role cell");

            (
                role.trim().trim_matches('`').to_string(),
                cells.map(cell_items).collect(),
            )
        })
        .collect()
}

fn set_of(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| item.to_string()).collect()
}

/// Os comandos do papel; `omhl:solo` não é um agente e não tem nenhum.
fn commands_of(role: &str) -> &[&str] {
    ROLE_REFERENCE_COMMANDS
        .iter()
        .find(|(command_role, _)| *command_role == role)
        .map_or(&[], |(_, commands)| *commands)
}

fn compiled_role_matrix() -> BTreeMap<String, RoleColumns> {
    ROLE_REFERENCE_MATRIX
        .iter()
        .map(|(role, nodes, relations, retire)| {
            (
                role.to_string(),
                vec![
                    set_of(commands_of(role)),
                    set_of(nodes),
                    set_of(relations),
                    set_of(retire),
                ],
            )
        })
        .collect()
}

#[test]
fn it_should_keep_the_commands_of_the_seven_agents_and_give_omhl_solo_none() {
    let agents: BTreeSet<&str> = ROLE_REFERENCE_COMMANDS
        .iter()
        .map(|(role, _)| *role)
        .collect();
    let graph_roles: BTreeSet<&str> = ROLE_REFERENCE_MATRIX
        .iter()
        .map(|(role, ..)| *role)
        .collect();

    assert_eq!(agents.len(), 7);
    assert!(graph_roles.is_superset(&agents));
    assert!(commands_of("omhl:solo").is_empty());
}

// Documentação

#[test]
fn it_should_link_the_mechanical_gates_page_from_the_readme() {
    let readme = read_repo_file("README.md");

    assert!(readme.contains("](docs/mechanical-gates.md)"));
    assert!(repo_root().join(MECHANICAL_GATES_PAGE).is_file());
}

#[test]
fn it_should_provide_the_commit_mark_command_with_the_marker_line() {
    let command = read_repo_file(COMMIT_MARK_COMMAND);
    let page = read_repo_file(MECHANICAL_GATES_PAGE);

    assert!(command.lines().any(|line| line == MARK_LINE));
    assert!(command.contains("omhl-commit-mark v1"));
    assert!(page.contains("](../plugin/commands/omhl-commit-mark.md)"));
}

#[test]
fn it_should_name_diretiva_as_the_pt_br_name_of_guideline_in_the_glossary() {
    let glossary = read_repo_file("GLOSSARY.md").to_lowercase();

    let entry = glossary
        .split("\n**")
        .find(|block| block.starts_with("guideline**:"))
        .expect("the glossary has a Guideline entry");
    let avoid_lines: Vec<&str> = entry
        .lines()
        .filter(|line| line.starts_with("_avoid_:"))
        .collect();

    assert!(entry.contains("diretiva"), "Guideline entry lacks diretiva");
    assert!(
        !avoid_lines.is_empty(),
        "Guideline entry has no _Avoid_ line"
    );
    assert!(
        avoid_lines.iter().all(|line| !line.contains("directive")),
        "Guideline _Avoid_ still lists directive: {avoid_lines:?}"
    );
}

#[test]
fn it_should_provide_the_directives_flow_page() {
    assert!(repo_root().join(DIRECTIVES_FLOW_PAGE).is_file());
}

#[test]
fn it_should_link_the_directives_flow_page_from_the_readme() {
    let readme = read_repo_file("README.md");

    assert!(readme.contains("](docs/directives-flow.md)"));
}

#[test]
fn it_should_link_the_directives_flow_page_from_agents_md() {
    let agents = read_repo_file("AGENTS.md");

    assert!(agents.contains("](docs/directives-flow.md)"));
}

#[test]
fn it_should_link_contributing_from_agents_md_without_pointing_at_moved_text() {
    let agents = read_repo_file("AGENTS.md");

    assert!(agents.contains("](CONTRIBUTING.md)"));
    assert!(!agents.contains("](docs/mechanical-gates.md#"));
}

#[test]
fn it_should_tell_agents_md_to_write_through_the_cli() {
    let agents = read_repo_file("AGENTS.md");

    let append_line = agents
        .lines()
        .find(|line| line.contains("omhl append"))
        .expect("AGENTS.md mentions omhl append");

    assert!(!append_line.contains("nunca"));
}

#[test]
fn it_should_provide_the_directives_flow_skill_with_name_and_description_in_the_frontmatter() {
    let skill = read_repo_file(DIRECTIVES_FLOW_SKILL);

    let frontmatter: Vec<&str> = skill
        .strip_prefix("---\n")
        .and_then(|rest| rest.split("\n---").next())
        .expect("the skill starts with a frontmatter")
        .lines()
        .collect();
    let value_of = |key: &str| {
        frontmatter
            .iter()
            .find_map(|line| line.strip_prefix(key))
            .map(str::trim)
    };

    assert_eq!(value_of("name:"), Some("directives-flow"));
    assert!(value_of("description:").is_some_and(|text| !text.is_empty()));
}

#[test]
fn it_should_cover_every_required_anchor_in_the_directives_flow_skill() {
    let skill = read_repo_file(DIRECTIVES_FLOW_SKILL);

    let missing = missing_from(&skill, &SKILL_ANCHORS);

    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn it_should_keep_the_matrix_table_in_docs_directives_flow_equal_to_the_compiled_matrix() {
    let page = read_repo_file(DIRECTIVES_FLOW_PAGE);

    let documented = documented_role_matrix(&page);

    assert_eq!(documented, compiled_role_matrix());
}

// CA-057: a declaração deste repositório (CMP-043)

const REPO_WORKFLOW: &str = ".omhl/workflow.toml";

fn repo_workflow() -> ::omhl::workflow::config::WorkflowConfig {
    let path = repo_root().join(REPO_WORKFLOW);
    let bytes = fs::read(&path).expect("the workflow is readable");

    ::omhl::workflow::config::parse_workflow(&path, &bytes).expect("parse_workflow accepts it")
}

fn repo_workflow_toml() -> toml::Value {
    toml::from_str(&read_repo_file(REPO_WORKFLOW)).expect("the workflow is TOML")
}

#[test]
fn it_should_declare_the_git_hooks_and_the_creation_gate_in_this_repository() {
    let config = repo_workflow();

    assert!(config.git.hooks);
    assert!(config.creation_gate.enabled);
}

#[test]
fn it_should_declare_github_with_required_ci_in_this_repository() {
    let config = repo_workflow();

    let provider = config.provider.expect("the provider is declared");
    assert_eq!(
        provider.name,
        ::omhl::workflow::config::ProviderName::Github
    );
    assert!(provider.require_ci);
}

#[test]
fn it_should_leave_out_the_provider_host_and_the_worktree_table_in_this_repository() {
    let raw = repo_workflow_toml();

    assert!(raw["provider"].get("host").is_none());
    assert!(raw.get("worktree").is_none());
}
