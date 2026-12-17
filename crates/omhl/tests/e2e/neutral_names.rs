//! CA-059: os nomes novos do `int1` (CMP-045) usam termos do git ou do plugin, nunca `pr` solto nem
//! `gh`; `pull-request` só no tipo e nos códigos `pull-request-*`.

use crate::support;

use support::child::omhl;

/// A lista permitida desta spec: comandos e hooks novos (os eventos e o gate não têm ajuda própria).
const ALLOWED: [&str; 7] = [
    "merge",
    "post-merge",
    "branch-birth",
    "command-guard",
    "mcp-merge-guard",
    "mcp-write-warning",
    "branch-created",
];

fn has_forbidden_word(name: &str) -> bool {
    name.split(['-', ' ', '_'])
        .any(|word| word == "pr" || word == "gh")
}

/// Os nomes da seção `Commands:` da ajuda de `omhl <group> --help`.
fn help_commands(group: &[&str]) -> Vec<String> {
    let mut args = group.to_vec();
    args.push("--help");
    let output = omhl(&args).run();
    assert_eq!(output.code, Some(0), "stderr: {}", output.stderr);

    output
        .stdout
        .lines()
        .skip_while(|line| !line.starts_with("Commands:"))
        .skip(1)
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| line.split_whitespace().next().map(str::to_owned))
        .filter(|name| name != "help")
        .collect()
}

#[test]
fn it_should_name_no_command_or_hook_of_the_binary_with_pr_or_gh() {
    let names: Vec<String> = [&[][..], &["hook"], &["hooks"]]
        .iter()
        .flat_map(|group| help_commands(group))
        .collect();

    let forbidden: Vec<&String> = names
        .iter()
        .filter(|name| has_forbidden_word(name))
        .collect();
    assert!(forbidden.is_empty(), "{forbidden:?}");
}

#[test]
fn it_should_keep_pull_request_out_of_the_command_and_hook_names() {
    let names: Vec<String> = [&[][..], &["hook"], &["hooks"]]
        .iter()
        .flat_map(|group| help_commands(group))
        .collect();

    let named: Vec<&String> = names
        .iter()
        .filter(|name| name.contains("pull-request"))
        .collect();
    assert!(named.is_empty(), "{named:?}");
}

#[test]
fn it_should_offer_each_new_command_and_hook_in_the_binary_help() {
    let names: Vec<String> = [&[][..], &["hook"], &["hooks"]]
        .iter()
        .flat_map(|group| help_commands(group))
        .collect();

    let absent: Vec<&str> = ALLOWED
        .iter()
        .copied()
        .filter(|name| !names.iter().any(|offered| offered == name))
        .collect();
    assert!(absent.is_empty(), "{absent:?} not in {names:?}");
}

#[test]
fn it_should_list_the_four_events_in_the_check_run_help() {
    let output = omhl(&["check", "run", "--help"]).run();

    for name in [
        "before-commit",
        "before-push",
        "before-merge",
        "before-publishing-review-comments",
    ] {
        assert!(output.stdout.contains(name), "help lists {name}");
    }
}
