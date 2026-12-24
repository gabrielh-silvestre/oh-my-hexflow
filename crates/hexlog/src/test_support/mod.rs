use serde_json::{Value, json};

pub fn decision_data(text: &str, work_item: Option<&str>) -> Value {
    let mut data = json!({
        "text": text,
        "evidence": [{ "source": "docs", "summary": "the docs say so" }],
    });
    if let Some(id) = work_item {
        data["work_item"] = json!(id);
    }

    data
}
