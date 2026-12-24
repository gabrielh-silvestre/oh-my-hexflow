//! How one version of a definition may differ from the one before it.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use crate::engine::ports::LineageKind;
use crate::error::push_pointer_segment;

/// Refuses by default: whatever is not on the closed list is a break.
pub(super) fn is_addition(kind: LineageKind, old: &Value, new: &Value) -> bool {
    match kind {
        LineageKind::Node => {
            same_except(old, new, &["schema"])
                && match (old.get("schema"), new.get("schema")) {
                    (Some(old), Some(new)) => schema_grows(old, new),
                    _ => false,
                }
        }
        LineageKind::Relation => {
            same_except(old, new, &["from", "to"])
                && ["from", "to"]
                    .iter()
                    .all(|side| list_grows(old.get(side), new.get(side)))
        }
    }
}

fn same_except(old: &Value, new: &Value, free: &[&str]) -> bool {
    let (Value::Object(old), Value::Object(new)) = (old, new) else {
        return false;
    };
    old.keys()
        .chain(new.keys())
        .filter(|key| !free.contains(&key.as_str()))
        .all(|key| old.get(key) == new.get(key))
}

fn list_grows(old: Option<&Value>, new: Option<&Value>) -> bool {
    match (old, new) {
        (None, None) => true,
        (Some(Value::Array(old)), Some(Value::Array(new))) => {
            old.iter().all(|value| new.contains(value))
        }
        _ => false,
    }
}

fn schema_grows(old: &Value, new: &Value) -> bool {
    if old == new {
        return true;
    }
    // Um `$ref` para fora de `$defs` pode ler o trecho que cresce por dentro de um `not` ou `oneOf`.
    refs_stay_in_defs(old) && refs_stay_in_defs(new) && node_grows(old, new)
}

fn refs_stay_in_defs(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            let stays = match map.get("$ref") {
                Some(Value::String(target)) => target.starts_with("#/$defs/"),
                _ => true,
            };
            stays && map.values().all(refs_stay_in_defs)
        }
        Value::Array(items) => items.iter().all(refs_stay_in_defs),
        _ => true,
    }
}

fn node_grows(old: &Value, new: &Value) -> bool {
    if old == new {
        return true;
    }
    if !same_except(old, new, &["properties", "items", "enum"]) {
        return false;
    }
    let enum_grows = list_grows(old.get("enum"), new.get("enum"));
    let items_grow = match (old.get("items"), new.get("items")) {
        (None, None) => true,
        (Some(old), Some(new)) => node_grows(old, new),
        _ => false,
    };
    enum_grows && items_grow && properties_grow(old, new)
}

fn properties_grow(old: &Value, new: &Value) -> bool {
    let empty = Map::new();
    let of = |schema| match Value::get(schema, "properties") {
        None => Some(&empty),
        Some(found) => found.as_object(),
    };
    let (Some(before), Some(after)) = (of(old), of(new)) else {
        return false;
    };
    let kept = before
        .iter()
        .all(|(name, schema)| after.get(name).is_some_and(|next| node_grows(schema, next)));
    let closed = old.get("additionalProperties") == Some(&Value::Bool(false));
    let required = new.get("required").and_then(Value::as_array);
    let optional = |name: &str| {
        !required.is_some_and(|names| names.iter().any(|found| found.as_str() == Some(name)))
    };
    kept && after
        .keys()
        .filter(|name| !before.contains_key(*name))
        .all(|name| closed && optional(name))
}

/// A step into the data: a property, or any position of an array.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Step<'s> {
    Property(&'s str),
    Item,
}

fn declared_paths<'s>(
    schema: &'s Value,
    path: &mut Vec<Step<'s>>,
    found: &mut BTreeSet<Vec<Step<'s>>>,
) {
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        for (name, child) in properties {
            path.push(Step::Property(name));
            found.insert(path.clone());
            declared_paths(child, path, found);
            path.pop();
        }
    }
    if let Some(items) = schema.get("items") {
        path.push(Step::Item);
        declared_paths(items, path, found);
        path.pop();
    }
}

/// Pointers of every place where `data` holds the property at `path`.
fn places(data: &Value, path: &[Step<'_>], pointer: &mut String, found: &mut Vec<String>) {
    let Some((step, rest)) = path.split_first() else {
        found.push(pointer.clone());
        return;
    };
    let mark = pointer.len();
    match step {
        Step::Property(name) => {
            if let Some(child) = data.get(name) {
                pointer.push('/');
                push_pointer_segment(pointer, name);
                places(child, rest, pointer, found);
                pointer.truncate(mark);
            }
        }
        Step::Item => {
            for (index, child) in data.as_array().into_iter().flatten().enumerate() {
                pointer.push('/');
                pointer.push_str(&index.to_string());
                places(child, rest, pointer, found);
                pointer.truncate(mark);
            }
        }
    }
}

/// The pointer of a property that only the stored schema declares and that `next` holds in fewer
/// places than `current`.
pub(super) fn erased_property(
    stored: &Value,
    program: &Value,
    current: &Value,
    next: &Value,
) -> Option<String> {
    let mut known = BTreeSet::new();
    declared_paths(program, &mut Vec::new(), &mut known);
    let mut declared = BTreeSet::new();
    declared_paths(stored, &mut Vec::new(), &mut declared);
    declared.difference(&known).find_map(|path| {
        let (mut before, mut after) = (Vec::new(), Vec::new());
        places(current, path, &mut String::new(), &mut before);
        places(next, path, &mut String::new(), &mut after);
        if after.len() >= before.len() {
            return None;
        }
        let gone = before.iter().position(|place| !after.contains(place));
        Some(before.swap_remove(gone.unwrap_or(0)))
    })
}

#[cfg(test)]
mod tests;
