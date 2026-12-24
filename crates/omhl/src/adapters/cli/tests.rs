use super::*;

fn parsed(args: &[&str]) -> Result<Cli, clap::Error> {
    command()
        .try_get_matches_from(args)
        .and_then(|matches| Cli::from_arg_matches(&matches))
}

#[test]
fn it_should_have_one_command_key_for_each_clap_leaf_command() {
    let mut leaves = command_leaves(&Cli::command());
    let mut keyed: Vec<String> = CommandKey::ALL
        .into_iter()
        .map(|key| command_path(key).to_owned())
        .collect();
    leaves.sort();
    keyed.sort();

    assert_eq!(keyed, leaves);
}

#[test]
fn it_should_list_a_hybrid_group_as_a_leaf_and_descend_into_its_subcommand() {
    let leaves = command_leaves(&Cli::command());

    assert!(leaves.contains(&"byproduct".to_owned()));
    assert!(leaves.contains(&"byproduct prune".to_owned()));
    assert!(!leaves.contains(&"check".to_owned()));
}

#[test]
fn it_should_mark_only_byproduct_as_a_group_with_positionals() {
    let groups = command_groups(&Cli::command());
    let with_positionals: Vec<&str> = groups
        .iter()
        .filter(|group| group.takes_positionals)
        .map(|group| group.name.as_str())
        .collect();
    let byproduct = groups.iter().find(|group| group.name == "byproduct");

    assert_eq!(with_positionals, ["byproduct"]);
    assert_eq!(
        byproduct.map(|group| group.subcommands.clone()),
        Some(vec!["prune".to_owned()])
    );
}

#[test]
fn it_should_read_the_prune_subcommand_as_its_own_command_key() {
    let cli = parsed(&["omhl", "byproduct", "prune"]).expect("prune parses");

    assert_eq!(command_key(&cli.command), CommandKey::ByproductPrune);
}

#[test]
fn it_should_keep_reading_a_check_and_a_work_item_as_the_byproduct_command() {
    let cli = parsed(&[
        "omhl",
        "byproduct",
        "--tail",
        "3",
        "checks.x",
        "work-items.y",
    ])
    .expect("the read parses");

    assert_eq!(command_key(&cli.command), CommandKey::Byproduct);
}

#[test]
fn it_should_refuse_byproduct_without_arguments_as_a_usage_error() {
    let refused = parsed(&["omhl", "byproduct"]);

    assert_eq!(
        refused.map(|_| ()).map_err(|usage| usage.kind()),
        Err(ErrorKind::MissingRequiredArgument)
    );
}

#[test]
fn it_should_not_turn_an_option_before_prune_into_the_prune_action() {
    let parsed = parsed(&["omhl", "byproduct", "--tail", "3", "prune"]);

    let key = parsed.as_ref().ok().map(|cli| command_key(&cli.command));

    assert_ne!(key, Some(CommandKey::ByproductPrune));
}

#[test]
fn it_should_refuse_a_byproduct_without_check_and_work_item_that_clap_did_not_catch() {
    let cli = Cli {
        db: None,
        project_dir: None,
        format: None,
        command: Command::Action(ActionCommand::Byproduct {
            command: None,
            check: None,
            work_item: None,
            tail: TAIL_DEFAULT,
        }),
    };

    let usage = byproduct_misuse(&cli);

    assert_eq!(
        usage.map(|error| error.kind()),
        Some(ErrorKind::MissingRequiredArgument)
    );
}

#[test]
fn it_should_refuse_a_check_run_event_outside_the_list() {
    let refused = parsed(&["omhl", "check", "run", "--event", "before-lunch"]);

    assert!(refused.is_err());
}

#[test]
fn it_should_refuse_the_instruction_event_in_check_run() {
    let refused = parsed(&[
        "omhl",
        "check",
        "run",
        "--event",
        "before-publishing-review-comments",
    ]);

    assert!(refused.is_err());
}

#[test]
fn it_should_accept_each_runnable_event_in_check_run() {
    for event in crate::mechanical::RUNNABLE_EVENTS {
        let accepted = parsed(&["omhl", "check", "run", "--event", event]);

        assert!(accepted.is_ok(), "{event} is refused");
    }
}

fn help_of(path: &[&str]) -> String {
    let args: Vec<&str> = std::iter::once("omhl")
        .chain(path.iter().copied())
        .chain(["--help"])
        .collect();

    match parsed(&args) {
        Ok(_) => panic!("--help does not parse into a command"),
        Err(error) => error
            .to_string()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    }
}

#[test]
fn it_should_say_in_the_verify_help_that_exit_1_means_a_broken_chain() {
    let help = help_of(&["verify"]);

    assert!(
        help.contains("exit 1 means a broken chain, with the report on stdout"),
        "{help}"
    );
}

#[test]
fn it_should_say_in_the_verify_help_that_a_verification_failure_is_an_error_on_stderr() {
    let help = help_of(&["verify"]);

    assert!(
        help.contains("is an error on stderr with an empty stdout and its own error code"),
        "{help}"
    );
}

#[test]
fn it_should_say_in_the_get_help_that_the_text_reports_node_not_found() {
    let help = help_of(&["get"]);

    assert!(help.contains("node not found"), "{help}");
}

#[test]
fn it_should_say_in_the_byproduct_help_that_its_output_is_untrusted_data() {
    let help = help_of(&["byproduct"]);

    assert!(help.contains("untrusted data"), "{help}");
}

#[test]
fn it_should_show_the_tail_default_and_maximum_in_the_byproduct_help() {
    let help = help_of(&["byproduct"]);

    assert!(
        help.contains(&format!("default {TAIL_DEFAULT}, maximum {TAIL_MAX}")),
        "{help}"
    );
}

#[test]
fn it_should_default_the_byproduct_tail_to_the_tail_default_constant() {
    let cli = parsed(&["omhl", "byproduct", "checks.lint", "work-items.w1"]);

    let tail = match cli.map(|cli| cli.command) {
        Ok(Command::Action(ActionCommand::Byproduct { tail, .. })) => tail,
        _ => panic!("byproduct parses"),
    };

    assert_eq!(tail, TAIL_DEFAULT);
}

#[test]
fn it_should_show_the_page_range_and_default_in_the_list_limit_help() {
    let help = help_of(&["list"]);

    assert!(
        help.contains(&format!(
            "1 to {}, default {DEFAULT_PAGE_LIMIT}",
            page_max()
        )),
        "{help}"
    );
}

#[test]
fn it_should_read_the_attest_outcomes_from_the_single_source() {
    let help = help_of(&["attest"]);

    assert!(
        help.contains(&format!("One of: {}.", ATTEST_OUTCOMES.join(", "))),
        "{help}"
    );
}

/// O contrato é a ordem que o `omhl --help` imprime: a lista literal falha se `CommandKey::ALL` ou o enum mudar a ordem.
const HELP_ORDER: [&str; 21] = [
    "list",
    "get",
    "tree",
    "append",
    "attest",
    "render",
    "gate-delivery",
    "gate-worktree",
    "close",
    "merge",
    "verify",
    "load",
    "project",
    "setup",
    "check",
    "guideline",
    "byproduct",
    "hooks",
    "spec",
    "report",
    "hook",
];

#[test]
fn it_should_list_the_commands_in_the_help_in_the_documented_order() {
    let root = command();

    let listed: Vec<&str> = root
        .get_subcommands()
        .map(clap::Command::get_name)
        .filter(|name| *name != "help")
        .collect();

    assert_eq!(listed, HELP_ORDER);
}

#[test]
fn it_should_show_the_id_prefix_maximum_in_the_list_help() {
    let help = help_of(&["list"]);

    assert!(
        help.contains(&format!("at most {ID_PREFIX_MAX} characters")),
        "{help}"
    );
}

#[test]
fn it_should_show_the_where_pair_and_value_maximums_in_the_list_help() {
    let help = help_of(&["list"]);

    assert!(
        help.contains(&format!(
            "at most {WHERE_EQ_PAIRS_MAX} times, each value at most {WHERE_EQ_TEXT_MAX} characters"
        )),
        "{help}"
    );
}

#[test]
fn it_should_show_the_note_maximum_in_the_help_of_each_command_with_a_note() {
    let note = format!("At most {NOTE_TEXT_MAX} characters.");

    let missing: Vec<&str> = ["attest", "close", "merge"]
        .into_iter()
        .filter(|command| !help_of(&[command]).contains(&note))
        .collect();

    assert_eq!(missing, Vec::<&str>::new());
}
