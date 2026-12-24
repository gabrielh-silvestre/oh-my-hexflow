use std::collections::BTreeMap;

use super::{ChainCounts, Followed, Repeat, chain_counts, chains, follow_refusals};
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
        warnings: BTreeMap::new(),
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
fn it_should_start_another_chain_when_the_role_or_the_project_changes() {
    for session in [Some("s1"), None] {
        let runs: Vec<Run> = [
            (None, "acme"),
            (Some("omhl:critic"), "acme"),
            (Some("omhl:analyst"), "acme"),
            (Some("omhl:analyst"), "beta"),
        ]
        .into_iter()
        .zip(0..)
        .map(|((role, project), second)| Run {
            role: role.map(str::to_owned),
            project: project.to_owned(),
            session: session.map(str::to_owned),
            ..run("list", second)
        })
        .collect();

        assert_eq!(chains(&runs).len(), 4, "{session:?}");
    }
}

#[test]
fn it_should_leave_a_page_out_of_the_row_of_list_around_it() {
    let runs = [run("list", 0), after_seq(run("list", 1)), run("list", 2)];

    let counted = counts(&runs, true);

    assert_eq!(counted.repeated, vec![repeat("list", 1, 2)]);
    assert_eq!(counted.paging, 1);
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
