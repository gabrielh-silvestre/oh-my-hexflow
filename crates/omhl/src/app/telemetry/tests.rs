use super::known_field;

const TYPED: &str = "MARKER-9b2a-typed-by-somebody";

#[test]
fn it_should_keep_the_known_segments_and_drop_the_list_positions() {
    let kept = known_field("items/0/body/data/12/question");

    assert_eq!(kept.as_deref(), Some("items/body/data/question"));
}

#[test]
fn it_should_cut_the_field_before_the_first_segment_omhl_does_not_know() {
    let kept = known_field(&format!("items/3/body/data/{TYPED}/x/1"));

    assert_eq!(kept, Some("items/body/data".to_owned()));
}

#[test]
fn it_should_give_no_field_when_the_first_segment_is_not_known() {
    let none = [TYPED, "7/9", ""].map(known_field);

    assert_eq!(none, [None, None, None]);
}

#[test]
fn it_should_give_no_field_when_only_a_known_key_follows_typed_text() {
    let kept = known_field(&format!("{TYPED}/items/body/data/question"));

    assert_eq!(kept, None);
}
