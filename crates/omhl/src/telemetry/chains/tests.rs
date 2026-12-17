use std::collections::BTreeMap;

use super::{
    ChainCounts, Followed, LINK_GAP, Repeat, Sequence, chain_counts, chains, follow_refusals,
};
use crate::telemetry::{Run, Who};

const SECOND_NS: u64 = 1_000_000_000;

/// An agent run of the project `acme` that takes no time and starts `second` seconds in.
fn run(command: &str, second: u64) -> Run {
    Run {
        version: "0.5.0".to_owned(),
        at_ns: second * SECOND_NS,
        duration_us: 0,
        lock_us: 0,
        disk_us: 0,
        child_us: BTreeMap::new(),
        command: Some(command.to_owned()),
        options: Vec::new(),
        format: None,
        output_bytes: 0,
        records: None,
        target: Vec::new(),
        role: None,
        session: None,
        work_item: None,
        project: "acme".to_owned(),
        caller: Who::Agent,
        claude: true,
        code: None,
        field: None,
    }
}

fn in_session(command: &str, second: u64, session: &str) -> Run {
    Run {
        session: Some(session.to_owned()),
        ..run(command, second)
    }
}

fn on(mut run: Run, targets: &[&str]) -> Run {
    run.target = targets.iter().map(|target| (*target).to_owned()).collect();
    run
}

fn refused(mut run: Run, code: &str) -> Run {
    run.code = Some(code.to_owned());
    run
}

fn after_seq(mut run: Run) -> Run {
    run.options = vec!["--after-seq".to_owned()];
    run
}

fn counts(runs: &[Run], approximate: bool) -> ChainCounts {
    chain_counts(&chains(runs), approximate)
}

fn followed(runs: &[Run]) -> Vec<Followed> {
    follow_refusals(&chains(runs), false)
}

/// Code, count, refusals with a later success and attempts.
fn tally(followed: &[Followed]) -> Vec<(&str, u64, u64, u64)> {
    followed
        .iter()
        .map(|of| (of.code.as_str(), of.count, of.later_success, of.attempts))
        .collect()
}

fn repeat(command: &str, repeats: u64, longest: u64) -> Repeat {
    Repeat {
        command: command.to_owned(),
        repeats,
        longest,
    }
}

fn pair(first: &str, then: &str, count: u64) -> Sequence {
    Sequence {
        first: first.to_owned(),
        then: then.to_owned(),
        count,
    }
}

fn gap_ns() -> u64 {
    u64::try_from(LINK_GAP.as_nanos()).expect("the gap fits")
}

/// Two sessionless runs, the second one `after_end_ns` after the first one ended.
fn two_runs_apart(after_end_ns: u64) -> [Run; 2] {
    let first = Run {
        duration_us: 5_000_000,
        ..run("list", 0)
    };
    let second = Run {
        at_ns: 5 * SECOND_NS + after_end_ns,
        ..run("list", 0)
    };

    [first, second]
}

#[test]
fn it_should_link_a_sessionless_run_that_starts_ten_minutes_after_the_previous_one_ended() {
    let runs = two_runs_apart(600 * SECOND_NS);

    let counted = counts(&runs, true);

    assert_eq!(gap_ns(), 600 * SECOND_NS);
    assert_eq!(counted.repeated, vec![repeat("list", 1, 2)]);
}

#[test]
fn it_should_not_link_a_sessionless_run_that_starts_later_than_ten_minutes_after_the_end() {
    let runs = two_runs_apart(600 * SECOND_NS + 1);

    let counted = counts(&runs, true);

    assert_eq!(chains(&runs).len(), 2);
    assert_eq!(counted, ChainCounts::default());
}

#[test]
fn it_should_link_the_runs_of_a_session_however_far_apart_they_are() {
    let runs = [
        in_session("list", 0, "s1"),
        in_session("list", 86_400, "s1"),
    ];

    assert_eq!(counts(&runs, false).repeated, vec![repeat("list", 1, 2)]);
    assert_eq!(counts(&runs, true), ChainCounts::default());
}

#[test]
fn it_should_keep_sessions_and_sessionless_runs_in_chains_of_their_own() {
    let runs = [
        in_session("list", 0, "s1"),
        in_session("list", 1, "s2"),
        run("list", 2),
        in_session("get", 3, "s1"),
    ];

    let exact = counts(&runs, false);

    assert_eq!(exact.repeated, Vec::new());
    assert_eq!(exact.sequences, vec![pair("list", "get", 1)]);
    assert_eq!(counts(&runs, true), ChainCounts::default());
}

#[test]
fn it_should_start_another_chain_when_the_role_changes() {
    for session in [Some("s1"), None] {
        let runs: Vec<Run> = [None, Some("omhl:critic"), Some("omhl:analyst")]
            .into_iter()
            .zip(0..)
            .map(|(role, second)| Run {
                role: role.map(str::to_owned),
                session: session.map(str::to_owned),
                ..run("list", second)
            })
            .collect();

        assert_eq!(chains(&runs).len(), 3, "{session:?}");
    }
}

#[test]
fn it_should_start_another_chain_when_the_project_changes() {
    for session in [Some("s1"), None] {
        let runs: Vec<Run> = ["acme", "beta"]
            .into_iter()
            .zip(0..)
            .map(|(project, second)| Run {
                project: project.to_owned(),
                session: session.map(str::to_owned),
                ..run("list", second)
            })
            .collect();

        assert_eq!(chains(&runs).len(), 2, "{session:?}");
    }
}

#[test]
fn it_should_order_a_chain_by_the_start_of_its_runs() {
    let runs = [run("append", 2), run("list", 0), run("get", 1)];

    let counted = counts(&runs, true);

    assert_eq!(counted.sequences.len(), 2);
    assert!(counted.sequences.contains(&pair("list", "get", 1)));
    assert!(counted.sequences.contains(&pair("get", "append", 1)));
}

#[test]
fn it_should_count_each_repeat_and_keep_the_longest_row_of_a_command() {
    let commands = ["get", "get", "get", "list", "get", "get"];
    let runs: Vec<Run> = commands
        .into_iter()
        .zip(0..)
        .map(|(command, second)| run(command, second))
        .collect();

    let counted = counts(&runs, true);

    assert_eq!(counted.repeated, vec![repeat("get", 3, 3)]);
    assert_eq!(counted.sequences.len(), 2);
    assert!(counted.sequences.contains(&pair("get", "list", 1)));
    assert!(counted.sequences.contains(&pair("list", "get", 1)));
}

#[test]
fn it_should_count_a_repeat_whatever_the_options_of_the_two_runs() {
    let runs = [
        run("list", 0),
        Run {
            options: vec!["--type".to_owned()],
            ..run("list", 1)
        },
    ];

    assert_eq!(counts(&runs, true).repeated, vec![repeat("list", 1, 2)]);
}

#[test]
fn it_should_count_a_next_page_of_list_apart_from_repeats_and_sequences() {
    let runs = [
        run("list", 0),
        after_seq(run("list", 1)),
        after_seq(run("list", 2)),
    ];

    let counted = counts(&runs, true);

    assert_eq!(
        counted,
        ChainCounts {
            paging: 2,
            ..ChainCounts::default()
        }
    );
}

#[test]
fn it_should_leave_a_page_out_of_the_row_of_list_around_it() {
    let runs = [run("list", 0), after_seq(run("list", 1)), run("list", 2)];

    let counted = counts(&runs, true);

    assert_eq!(counted.repeated, vec![repeat("list", 1, 2)]);
    assert_eq!(counted.paging, 1);
}

#[test]
fn it_should_not_take_a_first_list_with_a_cursor_as_paging() {
    let runs = [run("get", 0), after_seq(run("list", 1))];

    let counted = counts(&runs, true);

    assert_eq!(counted.paging, 0);
    assert_eq!(counted.sequences, vec![pair("get", "list", 1)]);
}

#[test]
fn it_should_count_a_cursor_on_another_command_as_a_repeat() {
    let runs = [run("get", 0), after_seq(run("get", 1))];

    let counted = counts(&runs, true);

    assert_eq!(counted.paging, 0);
    assert_eq!(counted.repeated, vec![repeat("get", 1, 2)]);
}

#[test]
fn it_should_not_let_a_hook_or_git_hook_run_break_a_repeat() {
    let between = |command: &str, second, caller| Run {
        caller,
        ..in_session(command, second, "s1")
    };
    let runs = [
        in_session("list", 0, "s1"),
        between("hook agent-role", 1, Who::ClaudeHook),
        between("check run", 2, Who::GitHook),
        in_session("list", 3, "s1"),
    ];

    let counted = counts(&runs, false);

    assert_eq!(counted.repeated, vec![repeat("list", 1, 2)]);
    assert_eq!(counted.sequences, Vec::new());
}

#[test]
fn it_should_give_two_and_one_attempts_to_a_command_refused_twice_before_it_passes() {
    let runs = [
        refused(on(run("append", 0), &["a"]), "kind-missing"),
        refused(on(run("append", 1), &["a"]), "kind-missing"),
        on(run("append", 2), &["a"]),
    ];

    let followed = follow_refusals(&chains(&runs), true);

    assert_eq!(tally(&followed), vec![("kind-missing", 2, 2, 3)]);
    assert_eq!(followed[0].average_tenths(), Some(15));
}

#[test]
fn it_should_follow_an_unknown_target_by_the_command_alone() {
    let runs = [
        refused(in_session("append", 0, "s1"), "input-invalid-json"),
        in_session("list", 1, "s1"),
        refused(on(in_session("append", 2, "s1"), &["b"]), "kind-missing"),
        on(in_session("append", 3, "s1"), &["b"]),
    ];

    let followed = followed(&runs);

    assert_eq!(
        tally(&followed),
        vec![("input-invalid-json", 1, 1, 2), ("kind-missing", 1, 1, 1)]
    );
}

#[test]
fn it_should_skip_the_runs_of_another_target_when_it_follows_a_refusal() {
    let runs = [
        refused(on(in_session("get", 0, "s1"), &["a"]), "NOT_FOUND"),
        on(in_session("get", 1, "s1"), &["b"]),
        on(in_session("list", 2, "s1"), &["a"]),
        on(in_session("get", 3, "s1"), &["a"]),
    ];

    assert_eq!(tally(&followed(&runs)), vec![("NOT_FOUND", 1, 1, 1)]);
}

#[test]
fn it_should_take_the_first_of_several_targets() {
    let runs = [
        refused(on(in_session("attest", 0, "s1"), &["a", "w"]), "BUSY"),
        on(in_session("attest", 1, "s1"), &["b", "a"]),
        on(in_session("attest", 2, "s1"), &["a", "z"]),
    ];

    assert_eq!(tally(&followed(&runs)), vec![("BUSY", 1, 1, 1)]);
}

#[test]
fn it_should_keep_a_refusal_with_no_later_success_without_an_average() {
    let runs = [
        on(in_session("append", 0, "s1"), &["a"]),
        refused(on(in_session("append", 1, "s1"), &["a"]), "BUSY"),
    ];

    let followed = followed(&runs);

    assert_eq!(tally(&followed), vec![("BUSY", 1, 0, 0)]);
    assert_eq!(followed[0].average_tenths(), None);
}

#[test]
fn it_should_not_take_a_success_of_another_chain_as_the_success_of_a_refusal() {
    let runs = [
        refused(in_session("append", 0, "s1"), "BUSY"),
        in_session("append", 1, "s2"),
        run("append", 2),
    ];

    assert_eq!(tally(&followed(&runs)), vec![("BUSY", 1, 0, 0)]);
    assert_eq!(follow_refusals(&chains(&runs), true), Vec::new());
}

#[test]
fn it_should_add_up_one_line_per_code_and_field_of_a_command() {
    let field = |mut run: Run, field: &str| {
        run.field = Some(field.to_owned());
        run
    };
    let runs = [
        field(refused(in_session("append", 0, "s1"), "kind-missing"), "a"),
        field(refused(in_session("append", 1, "s1"), "kind-missing"), "b"),
    ];

    let followed = followed(&runs);

    assert_eq!(followed.len(), 2);
    assert!(followed.iter().all(|of| of.count == 1));
}

/// Command, code, field, count, refusals with a later success and attempts.
type Line<'a> = (&'a str, &'a str, Option<&'a str>, u64, u64, u64);

fn lines(followed: &[Followed]) -> Vec<Line<'_>> {
    followed
        .iter()
        .map(|of| {
            (
                of.command.as_str(),
                of.code.as_str(),
                of.field.as_deref(),
                of.count,
                of.later_success,
                of.attempts,
            )
        })
        .collect()
}

#[test]
fn it_should_give_each_command_its_own_line_for_the_same_code_and_field() {
    let wrong_id = |command: &str, second| Run {
        field: Some("id".to_owned()),
        ..refused(on(in_session(command, second, "s1"), &["a"]), "NOT_FOUND")
    };
    let runs = [
        wrong_id("get", 0),
        wrong_id("get", 1),
        on(in_session("get", 2, "s1"), &["a"]),
        wrong_id("tree", 3),
    ];

    let followed = followed(&runs);

    assert_eq!(
        lines(&followed),
        vec![
            ("get", "NOT_FOUND", Some("id"), 2, 2, 3),
            ("tree", "NOT_FOUND", Some("id"), 1, 0, 0),
        ]
    );
}

#[test]
fn it_should_order_tied_refusals_by_command_then_code_then_field() {
    let never = |command: &str, second, code: &str, field: Option<&str>| Run {
        field: field.map(str::to_owned),
        ..refused(in_session(command, second, "s1"), code)
    };
    let runs = [
        never("tree", 0, "a-code", None),
        never("get", 1, "b-code", None),
        never("get", 2, "a-code", Some("y")),
        never("get", 3, "a-code", Some("x")),
    ];

    let followed = followed(&runs);

    let order: Vec<(&str, &str, Option<&str>)> = lines(&followed)
        .into_iter()
        .map(|(command, code, field, ..)| (command, code, field))
        .collect();
    assert_eq!(
        order,
        [
            ("get", "a-code", Some("x")),
            ("get", "a-code", Some("y")),
            ("get", "b-code", None),
            ("tree", "a-code", None),
        ]
    );
}

#[test]
fn it_should_order_the_refusals_by_average_attempts_and_then_by_count() {
    let session = |command: &str, second, code: Option<&str>| {
        let mut run = in_session(command, second, "s1");
        run.code = code.map(str::to_owned);
        run
    };
    let runs = [
        session("get", 0, Some("once")),
        session("get", 1, None),
        session("list", 2, Some("thrice")),
        session("list", 3, Some("twice")),
        session("list", 4, Some("often")),
        session("list", 5, None),
        session("list", 6, Some("often")),
        session("list", 7, None),
        session("render", 8, Some("never")),
    ];

    let followed = followed(&runs);

    let codes: Vec<&str> = followed.iter().map(|of| of.code.as_str()).collect();
    assert_eq!(codes, ["thrice", "twice", "often", "once", "never"]);
}

#[test]
fn it_should_not_follow_the_refusals_of_hooks_git_hooks_and_usage_errors() {
    let by = |command: &str, second, caller| Run {
        caller,
        ..refused(in_session(command, second, "s1"), "checks-failed")
    };
    let runs = [
        by("hook command-guard", 0, Who::ClaudeHook),
        by("check run", 1, Who::GitHook),
        refused(in_session("list", 2, "s1"), "usage-error"),
        in_session("check run", 3, "s1"),
        in_session("list", 4, "s1"),
    ];

    assert_eq!(followed(&runs), Vec::new());
}

#[test]
fn it_should_round_the_average_attempts_to_the_nearest_tenth() {
    let average = |later_success, attempts| {
        Followed {
            command: "get".to_owned(),
            code: "BUSY".to_owned(),
            field: None,
            count: later_success,
            later_success,
            attempts,
        }
        .average_tenths()
    };

    assert_eq!(
        [average(3, 4), average(3, 5), average(0, 0)],
        [Some(13), Some(17), None]
    );
}
