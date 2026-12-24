use super::handling_below_target;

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
