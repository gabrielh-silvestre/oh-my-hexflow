use super::{CompleteContext, can_loosen, handling_below_target};

/// A context with one blind source and no failure; the higher the position, the later its review.
fn clean(first_review_seq: u64) -> CompleteContext {
    CompleteContext {
        first_review_seq,
        judged_sources: 50,
        failed_sources: 0,
        blind_sources: 1,
        blind_disagreements: 0,
    }
}

fn clean_contexts(count: u64) -> Vec<CompleteContext> {
    (1..=count).map(clean).collect()
}

#[test]
fn it_should_offer_to_loosen_from_the_tenth_clean_context() {
    let mut nine = clean_contexts(9);
    nine[0].blind_sources = 10;

    let offered = [can_loosen(&nine), can_loosen(&clean_contexts(10))];

    assert_eq!(offered, [false, true]);
}

#[test]
fn it_should_offer_to_loosen_with_two_percent_failed_sources_and_not_above() {
    let mut at_the_limit = clean_contexts(10);
    at_the_limit[3].failed_sources = 1;
    let mut above = at_the_limit.clone();
    above[3].judged_sources = 49;

    let offered = [can_loosen(&at_the_limit), can_loosen(&above)];

    assert_eq!(offered, [true, false]);
}

#[test]
fn it_should_offer_to_loosen_only_with_ten_blind_sources() {
    let ten = clean_contexts(10);
    let mut nine = ten.clone();
    nine[0].blind_sources = 0;

    let offered = [can_loosen(&nine), can_loosen(&ten)];

    assert_eq!(offered, [false, true]);
}

#[test]
fn it_should_not_offer_to_loosen_with_one_blind_disagreement() {
    let mut contexts = clean_contexts(10);
    contexts[4].blind_disagreements = 1;

    let offered = can_loosen(&contexts);

    assert!(!offered);
}

#[test]
fn it_should_judge_the_ten_contexts_reviewed_last_whatever_their_order() {
    let mut dirty_oldest = clean_contexts(11);
    dirty_oldest[0].failed_sources = 50;
    dirty_oldest.reverse();
    let mut dirty_newest = clean_contexts(11);
    dirty_newest[10].failed_sources = 50;
    dirty_newest.reverse();

    let offered = [can_loosen(&dirty_oldest), can_loosen(&dirty_newest)];

    assert_eq!(offered, [true, false]);
}

#[test]
fn it_should_judge_the_handling_only_from_ten_reviewed_contexts_and_ten_warned_decisions() {
    let counts = [(9, 10), (10, 9), (10, 10)];

    let below = counts.map(|(contexts, warned)| handling_below_target(contexts, warned, 0));

    assert_eq!(below, [false, false, true]);
}

#[test]
fn it_should_report_the_handling_only_below_eight_in_ten() {
    let counts = [(10, 8), (10, 7), (15, 12), (15, 11)];

    let below = counts.map(|(warned, handled)| handling_below_target(10, warned, handled));

    assert_eq!(below, [false, true, false, true]);
}
