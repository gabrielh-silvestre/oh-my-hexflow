//! O pedido aprovado, que chega pela entrada, e os dois lotes que ele vira.

use hexcore::pointer_segment;
use serde_json::{Map, Value, json};

use super::super::error::AppError;
use super::refusal::request_invalid;

const WORK_ITEM_KEY: &str = "project-setup-work-item";
const PREMISES_KEY: &str = "project-setup-premises";
const REQUEST_FIELDS: [&str; 7] = [
    "tenant",
    "confirmed_by",
    "guidelines",
    "premises",
    "work_item",
    "plan",
    "gitignore",
];
const CONFIRMATION_FIELDS: [&str; 3] = ["by", "question", "answer"];
const ITEM_FIELDS: [&str; 3] = ["id", "kind", "text"];
const WORK_ITEM_FIELDS: [&str; 2] = ["id", "title"];

struct Item {
    id: String,
    kind: String,
    text: String,
}

pub(super) struct Request {
    pub(super) tenant: String,
    confirmed_by: Value,
    guidelines: Vec<Item>,
    premises: Vec<Item>,
    pub(super) work_item: String,
    title: String,
    pub(super) plan: String,
    pub(super) gitignore: Option<String>,
}

impl Request {
    pub(super) fn parse(value: &Value) -> Result<Request, AppError> {
        let request = object(value, "", &REQUEST_FIELDS)?;
        let confirmed_by = required(request, "", "confirmed_by")?;
        let confirmation = object(confirmed_by, "/confirmed_by", &CONFIRMATION_FIELDS)?;
        for field in CONFIRMATION_FIELDS {
            text(confirmation, "/confirmed_by", field)?;
        }
        let work_item = object(
            required(request, "", "work_item")?,
            "/work_item",
            &WORK_ITEM_FIELDS,
        )?;
        let premises = item_list(request, "premises")?;
        if premises.is_empty() {
            return Err(request_invalid("/premises", "needs at least one premise"));
        }

        Ok(Request {
            tenant: text(request, "", "tenant")?,
            confirmed_by: confirmed_by.clone(),
            guidelines: item_list(request, "guidelines")?,
            premises,
            work_item: text(work_item, "/work_item", "id")?,
            title: text(work_item, "/work_item", "title")?,
            plan: text(request, "", "plan")?,
            gitignore: match request.contains_key("gitignore") {
                true => Some(text(request, "", "gitignore")?),
                false => None,
            },
        })
    }

    pub(super) fn guideline_ids(&self) -> Vec<&str> {
        self.guidelines
            .iter()
            .map(|item| item.id.as_str())
            .collect()
    }

    pub(super) fn premise_ids(&self) -> Vec<&str> {
        self.premises.iter().map(|item| item.id.as_str()).collect()
    }

    /// O item de trabalho vai antes das premissas, que apontam para ele.
    pub(super) fn batches(&self) -> [Value; 2] {
        let work_item = node(
            &self.work_item,
            "work-item",
            &json!({ "title": self.title, "type": "chore", "status": "open" }),
        );
        let guidelines = self.guidelines.iter().map(|item| {
            let data = json!({
                "text": item.text,
                "kind": item.kind,
                "confirmed_by": self.confirmed_by,
            });
            node(&item.id, "guideline", &data)
        });
        let premises = self.premises.iter().map(|item| {
            let data = json!({
                "text": item.text,
                "kind": item.kind,
                "status": "confirmed",
                "work_item": self.work_item,
                "confirmed_by": self.confirmed_by,
            });
            node(&item.id, "premise", &data)
        });
        let first: Vec<Value> = std::iter::once(work_item).chain(guidelines).collect();

        [
            json!({ "key": WORK_ITEM_KEY, "items": first }),
            json!({ "key": PREMISES_KEY, "items": premises.collect::<Vec<_>>() }),
        ]
    }
}

fn node(id: &str, type_name: &str, data: &Value) -> Value {
    json!({ "body": { "kind": "node", "id": id, "type": type_name, "data": data } })
}

fn child(pointer: &str, key: &str) -> String {
    format!("{pointer}/{}", pointer_segment(key))
}

fn object<'v>(
    value: &'v Value,
    pointer: &str,
    fields: &[&str],
) -> Result<&'v Map<String, Value>, AppError> {
    let Value::Object(map) = value else {
        return Err(request_invalid(pointer, "must be an object"));
    };
    match map.keys().find(|key| !fields.contains(&key.as_str())) {
        Some(key) => Err(request_invalid(&child(pointer, key), "unknown field")),
        None => Ok(map),
    }
}

fn required<'v>(
    map: &'v Map<String, Value>,
    pointer: &str,
    key: &str,
) -> Result<&'v Value, AppError> {
    map.get(key)
        .ok_or_else(|| request_invalid(&child(pointer, key), "missing field"))
}

fn text(map: &Map<String, Value>, pointer: &str, key: &str) -> Result<String, AppError> {
    required(map, pointer, key)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| request_invalid(&child(pointer, key), "must be a string"))
}

fn item_list(map: &Map<String, Value>, key: &str) -> Result<Vec<Item>, AppError> {
    let pointer = child("", key);
    let Value::Array(entries) = required(map, "", key)? else {
        return Err(request_invalid(&pointer, "must be a list"));
    };

    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let pointer = format!("{pointer}/{index}");
            let item = object(entry, &pointer, &ITEM_FIELDS)?;

            Ok(Item {
                id: text(item, &pointer, "id")?,
                kind: text(item, &pointer, "kind")?,
                text: text(item, &pointer, "text")?,
            })
        })
        .collect()
}
