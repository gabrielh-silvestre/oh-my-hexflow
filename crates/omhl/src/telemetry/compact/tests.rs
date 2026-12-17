use std::collections::BTreeMap;

use super::{compact, day_of};
use crate::telemetry::{Event, RETENTION, Run, Sums, Total, TotalKey, Who};

const DAY: u64 = 86_400 * 1_000_000_000;
const NOW: u64 = 1_800_000_000 * 1_000_000_000;
const OUTSIDE: u64 = NOW - RETENTION.as_nanos() as u64 - DAY;

fn run(at_ns: u64, caller: Who, code: Option<&str>) -> Run {
    Run {
        version: "0.5.0".to_owned(),
        at_ns,
        duration_us: 10,
        lock_us: 1,
        disk_us: 2,
        child_us: BTreeMap::from([("git".to_owned(), 3)]),
        command: Some("list".to_owned()),
        options: Vec::new(),
        format: Some("agent".to_owned()),
        output_bytes: 40,
        records: None,
        target: vec!["work-items.w1".to_owned()],
        role: Some("omhl:analyst".to_owned()),
        session: Some("sess-mark".to_owned()),
        work_item: Some("work-items.w1".to_owned()),
        project: "acme".to_owned(),
        caller,
        claude: false,
        code: code.map(str::to_owned),
        field: None,
    }
}

fn line(text: &str) -> Vec<u8> {
    format!("{text}\n").into_bytes()
}

fn key(day: Option<&str>) -> TotalKey {
    TotalKey {
        version: "0.5.0".to_owned(),
        project: "acme".to_owned(),
        role: Some("omhl:analyst".to_owned()),
        command: Some("list".to_owned()),
        code: None,
        field: None,
        day: day.map(str::to_owned),
    }
}

#[test]
fn it_should_keep_a_run_inside_the_retention_as_its_line() {
    let text = line("recent");
    let recent = run(NOW - DAY, Who::Agent, None);

    let compacted = compact(vec![(text.clone(), Some(Event::Run(recent)))], NOW);

    assert_eq!((compacted.totals, compacted.kept), (Vec::new(), vec![text]));
}

#[test]
fn it_should_fold_an_old_run_into_a_total_without_session_work_item_target_or_day() {
    let mut old = run(OUTSIDE, Who::Agent, None);
    old.records = Some(5);

    let compacted = compact(vec![(line("old"), Some(Event::Run(old)))], NOW);

    assert_eq!(compacted.kept, Vec::<Vec<u8>>::new());
    assert_eq!(compacted.totals.len(), 1);
    let total = &compacted.totals[0];

    assert_eq!(total.key, key(None));
    assert_eq!(total.observed_ns, NOW);
    assert_eq!(
        total.sums,
        Sums {
            runs: 1,
            duration_us: 10,
            lock_us: 1,
            disk_us: 2,
            child_us: BTreeMap::from([("git".to_owned(), 3)]),
            output_bytes: 40,
            records: 5,
            records_runs: 1,
        }
    );
}

#[test]
fn it_should_add_the_old_runs_of_one_key_and_tell_its_fields_apart() {
    let mut first = run(OUTSIDE, Who::Agent, Some("kind-missing"));
    let mut second = run(OUTSIDE, Who::Agent, Some("kind-missing"));
    let mut other = run(OUTSIDE, Who::Agent, Some("kind-missing"));
    (first.records, second.records, other.records) = (Some(5), None, Some(1));
    second.child_us = BTreeMap::from([("git".to_owned(), 4), ("gh".to_owned(), 7)]);
    other.field = Some("items/0/body/data".to_owned());

    let compacted = compact(
        [first, second, other]
            .map(|run| (line("old"), Some(Event::Run(run))))
            .to_vec(),
        NOW,
    );

    let by_runs: Vec<(u64, u64, u64, u64)> = compacted
        .totals
        .iter()
        .map(|total| {
            (
                total.sums.runs,
                total.sums.records,
                total.sums.records_runs,
                total.sums.duration_us,
            )
        })
        .collect();

    assert_eq!(compacted.totals.len(), 2);
    assert_eq!(by_runs, [(2, 5, 1, 20), (1, 1, 1, 10)]);
    let together = compacted
        .totals
        .iter()
        .find(|total| total.sums.runs == 2)
        .expect("two runs share a key");

    assert_eq!(
        (
            together.key.code.as_deref(),
            together.key.field.as_deref(),
            together.sums.child_us.clone(),
        ),
        (
            Some("kind-missing"),
            None,
            BTreeMap::from([("git".to_owned(), 7), ("gh".to_owned(), 7)]),
        )
    );
}

#[test]
fn it_should_fold_hook_passes_by_day_inside_the_window_and_merge_the_older_ones() {
    let (inside, before, far) = (NOW - DAY, NOW - 2 * DAY, OUTSIDE);
    let passes = [
        (
            line("a"),
            Some(Event::Run(run(inside, Who::ClaudeHook, None))),
        ),
        (
            line("b"),
            Some(Event::Run(run(inside, Who::ClaudeHook, None))),
        ),
        (
            line("c"),
            Some(Event::Run(run(before, Who::ClaudeHook, None))),
        ),
        (line("d"), Some(Event::Run(run(far, Who::ClaudeHook, None)))),
    ];
    let refused = run(inside, Who::ClaudeHook, Some("agent-named"));

    let compacted = compact(passes.to_vec(), NOW);
    let kept = compact(vec![(line("refused"), Some(Event::Run(refused)))], NOW);

    let mut days: Vec<Option<String>> = compacted
        .totals
        .iter()
        .map(|total| total.key.day.clone())
        .collect();
    days.sort();
    let runs: Vec<u64> = compacted
        .totals
        .iter()
        .map(|total| total.sums.runs)
        .collect();

    assert_eq!(compacted.kept, Vec::<Vec<u8>>::new());
    assert_eq!(
        (days, runs),
        (
            vec![None, Some(day_of(before)), Some(day_of(inside)),],
            vec![1, 1, 2]
        )
    );
    assert_eq!(kept.totals, Vec::<Total>::new());
    assert_eq!(kept.kept, vec![line("refused")]);
}

#[test]
fn it_should_add_an_existing_total_and_drop_a_day_that_left_the_window() {
    let mut aged = Total {
        key: key(Some(&day_of(OUTSIDE))),
        sums: Sums {
            runs: 7,
            records: 70,
            ..Sums::default()
        },
        observed_ns: 0,
    };
    aged.sums.duration_us = 70;
    let current = Total {
        key: key(None),
        sums: Sums {
            runs: 2,
            records: 20,
            ..Sums::default()
        },
        observed_ns: 0,
    };

    let compacted = compact(
        [
            (line("aged"), Some(Event::Total(aged))),
            (line("current"), Some(Event::Total(current))),
        ]
        .to_vec(),
        NOW,
    );

    assert_eq!(compacted.kept, Vec::<Vec<u8>>::new());
    assert_eq!(compacted.totals.len(), 1);
    assert_eq!(
        (
            compacted.totals[0].key.clone(),
            compacted.totals[0].sums.runs
        ),
        (key(None), 9)
    );
    assert_eq!(
        (
            compacted.totals[0].sums.records,
            compacted.totals[0].sums.duration_us,
            compacted.totals[0].observed_ns,
        ),
        (90, 70, NOW)
    );
}

#[test]
fn it_should_copy_a_line_it_does_not_understand_and_drop_the_head_and_an_old_cleanup() {
    let unknown = line("not a line omhl understands");
    let cleanup_inside = line("cleanup inside");
    let cleanup_outside = line("cleanup outside");

    let compacted = compact(
        [
            (line("head"), Some(Event::Head { at_ns: 0 })),
            (unknown.clone(), None),
            (unknown.clone(), None),
            (
                cleanup_inside.clone(),
                Some(Event::Cleanup {
                    at_ns: NOW - DAY,
                    held_ms: 4,
                }),
            ),
            (
                cleanup_outside,
                Some(Event::Cleanup {
                    at_ns: OUTSIDE,
                    held_ms: 9,
                }),
            ),
        ]
        .to_vec(),
        NOW,
    );

    assert_eq!(
        (compacted.totals, compacted.kept),
        (Vec::new(), vec![unknown.clone(), unknown, cleanup_inside])
    );
}
