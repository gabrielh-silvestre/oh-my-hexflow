pub const TONE: &str = "guidelines.tone";

pub const BRIEF: &str = "guidelines.brief";

pub const REASON: &str = "The model already does this on its own";

/// O aviso da aposentadoria sem destino, igual em toda saída JSON.
pub fn no_destination_warning() -> serde_json::Value {
    serde_json::json!([{
        "code": "retired-without-destination",
        "message": "nothing took the place of the guideline",
    }])
}
