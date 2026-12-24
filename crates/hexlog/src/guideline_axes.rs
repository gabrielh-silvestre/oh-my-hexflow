use serde_json::{Value, json};

pub const FORCE_DEFAULT: &str = "in-force";
pub const TRANSPOSITION_DEFAULT: &str = "not-transposed";

pub const FORCE_IN_FORCE: &str = "in-force";
pub const FORCE_RETIRED: &str = "retired";

pub const TRANSPOSITION_NOT: &str = "not-transposed";
pub const TRANSPOSITION_PARTIAL: &str = "partially-transposed";
pub const TRANSPOSITION_FULL: &str = "transposed";

pub fn force_of(data: &Value) -> &str {
    data.get("force")
        .and_then(Value::as_str)
        .unwrap_or(FORCE_DEFAULT)
}

pub fn transposition_of(data: &Value) -> &str {
    data.get("transposition")
        .and_then(Value::as_str)
        .unwrap_or(TRANSPOSITION_DEFAULT)
}

pub fn data_with_defaults(data: &Value) -> Value {
    let mut out = data.clone();
    if out.get("force").is_none() {
        out["force"] = json!(FORCE_DEFAULT);
    }
    if out.get("transposition").is_none() {
        out["transposition"] = json!(TRANSPOSITION_DEFAULT);
    }
    out
}

pub fn matches_axis_where(data: &Value, field: &str, expected: &str) -> bool {
    match field {
        "force" => force_of(data) == expected,
        "transposition" => transposition_of(data) == expected,
        _ => true,
    }
}

pub fn axis_where_fields(where_eq: &[(impl AsRef<str>, impl AsRef<str>)]) -> Vec<(String, String)> {
    where_eq
        .iter()
        .filter_map(|(field, value)| {
            let field = field.as_ref();
            if field == "force" || field == "transposition" {
                Some((field.to_owned(), value.as_ref().to_owned()))
            } else {
                None
            }
        })
        .collect()
}

pub fn visible_in_session(data: &Value) -> bool {
    force_of(data) == FORCE_IN_FORCE && transposition_of(data) == TRANSPOSITION_NOT
}
