use super::*;

#[test]
fn it_should_declare_the_boolean_ok_as_derived() {
    let shape = PROFILE
        .success
        .iter()
        .find(|entry| entry.key == "ok")
        .map(|entry| entry.shape);

    assert_eq!(shape, Some(Shape::Derived));
}

#[test]
fn it_should_count_one_record_in_the_singular() {
    let value = serde_json::json!({ "ok": true, "total_records": 1, "total_breaks": 0 });

    let summary = Verify.summary(&value);

    assert_eq!(summary, ["chain ok", "1 record"]);
}

#[test]
fn it_should_count_one_break_in_the_singular() {
    let value = serde_json::json!({ "ok": false, "total_records": 2, "total_breaks": 1 });

    let summary = Verify.summary(&value);

    assert_eq!(summary, ["chain broken", "2 records", "1 break"]);
}
