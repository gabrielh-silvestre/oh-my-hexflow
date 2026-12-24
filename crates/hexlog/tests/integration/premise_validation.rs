use hexlog::premise::validate_premise;
use hexlog::{Reason, Refusal};
use serde_json::json;

#[test]
fn it_should_name_the_context_field_of_the_caller_in_the_pointer() {
    let data = json!({"text": "t", "status": "assumed", "kind": "business"});

    let refusal = validate_premise(&data, "ticket", None).expect_err("the premise is refused");

    let Refusal { reason, pointer } = refusal;
    assert!(matches!(reason, Reason::ContextMissing), "{pointer}");
    assert_eq!(pointer, "body/data/ticket");
}
