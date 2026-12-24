use std::collections::BTreeSet;

use hexcore::chain::sha256hex;

use super::{Candidate, area, sample};

const IDS: [&str; 10] = [
    "decisions.a",
    "decisions.b",
    "decisions.c",
    "decisions.d",
    "decisions.e",
    "decisions.f",
    "decisions.g",
    "decisions.h",
    "decisions.i",
    "decisions.j",
];

/// The first `count` ids, in the order the sample walks them when each id is its own first record.
fn in_order(count: usize) -> Vec<&'static str> {
    let mut ids = IDS[..count].to_vec();
    ids.sort_by_key(|id| sha256hex(id).as_str().to_owned());

    ids
}

fn candidate(id: &'static str, author: &str, areas: &[&str]) -> Candidate<'static> {
    Candidate {
        id,
        first_record_id: id.to_owned(),
        author: author.to_owned(),
        areas: areas.iter().map(|area| (*area).to_owned()).collect(),
    }
}

fn alike(count: usize) -> Vec<Candidate<'static>> {
    IDS[..count]
        .iter()
        .map(|id| candidate(id, "claude", &["crates/omhl"]))
        .collect()
}

fn set(ids: &[&'static str]) -> BTreeSet<&'static str> {
    ids.iter().copied().collect()
}

#[test]
fn it_should_take_every_decision_when_there_are_fewer_than_four() {
    let candidates = alike(3);

    let chosen = sample(&candidates);

    assert_eq!(chosen, set(&IDS[..3]));
}

#[test]
fn it_should_take_sixty_percent_rounded_up_in_the_order_of_the_first_record_hash() {
    let sizes = [(4, 3), (5, 3), (7, 5), (10, 6)];

    let chosen = sizes.map(|(count, _)| sample(&alike(count)));

    assert_eq!(
        chosen,
        sizes.map(|(count, taken)| set(&in_order(count)[..taken]))
    );
}

#[test]
fn it_should_take_one_decision_of_each_author_even_the_last_in_order() {
    let last = in_order(10)[9];
    let candidates: Vec<Candidate> = IDS
        .iter()
        .map(|id| {
            let author = if *id == last { "user" } else { "claude" };
            candidate(id, author, &["crates/omhl"])
        })
        .collect();

    let chosen = sample(&candidates);

    assert!(chosen.contains(last), "{chosen:?}");
}

#[test]
fn it_should_take_one_decision_of_each_area_even_the_last_in_order() {
    let last = in_order(10)[9];
    let candidates: Vec<Candidate> = IDS
        .iter()
        .map(|id| {
            let own = if *id == last { "docs" } else { "crates/omhl" };
            candidate(id, "claude", &[own])
        })
        .collect();

    let chosen = sample(&candidates);

    assert!(chosen.contains(last), "{chosen:?}");
}

#[test]
fn it_should_take_the_decisions_without_a_file_fact_as_one_more_area() {
    let order = in_order(10);
    let without_area = &order[8..];
    let candidates: Vec<Candidate> = IDS
        .iter()
        .map(|id| match without_area.contains(id) {
            true => candidate(id, "claude", &[]),
            false => candidate(id, "claude", &["crates/omhl"]),
        })
        .collect();

    let chosen = sample(&candidates);

    let taken: Vec<bool> = without_area.iter().map(|id| chosen.contains(id)).collect();
    assert_eq!((taken, chosen.len()), (vec![true, false], 6), "{chosen:?}");
}

#[test]
fn it_should_count_a_decision_of_two_areas_for_both() {
    let order = in_order(10);
    let candidates: Vec<Candidate> = IDS
        .iter()
        .map(|id| {
            let areas: &[&str] = if *id == order[0] {
                &["crates/omhl", "docs"]
            } else if *id == order[9] {
                &["docs"]
            } else {
                &["crates/omhl"]
            };
            candidate(id, "claude", areas)
        })
        .collect();

    let chosen = sample(&candidates);

    assert_eq!(chosen, set(&order[..6]));
}

#[test]
fn it_should_pass_sixty_percent_to_cover_every_author_and_area() {
    let by_author: Vec<Candidate> = IDS[..5]
        .iter()
        .map(|id| candidate(id, id, &["crates/omhl"]))
        .collect();
    let by_area: Vec<Candidate> = IDS[..5]
        .iter()
        .map(|id| candidate(id, "claude", &[id]))
        .collect();

    let chosen = [sample(&by_author), sample(&by_area)];

    assert_eq!(chosen, [set(&IDS[..5]), set(&IDS[..5])]);
}

#[test]
fn it_should_give_the_same_sample_for_any_order_of_the_decisions() {
    let forward = alike(7);
    let mut backward = alike(7);
    backward.reverse();

    let chosen = sample(&backward);

    assert_eq!(chosen, sample(&forward));
}

#[test]
fn it_should_read_the_area_of_a_file_as_its_first_two_folder_levels() {
    let paths = [
        "crates/omhl/src/app/mod.rs",
        "crates/omhl/Cargo.toml",
        "docs/telemetry.md",
        "README.md",
        "./README.md",
    ];

    let areas = paths.map(area);

    assert_eq!(areas, ["crates/omhl", "crates/omhl", "docs", ".", "."]);
}
