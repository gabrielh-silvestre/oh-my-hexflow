// Os construtores de caso recebem o JSON literal; `&Value` só poluiria as tabelas.
#![allow(clippy::needless_pass_by_value)]

use serde_json::{Value, json};

use super::{erased_property, is_addition};
use crate::engine::model::LineageKind;

fn node_rule(schema: Value) -> Value {
    json!({"name": "note", "schema": schema, "requires_snapshot": false})
}

fn closed(properties: Value) -> Value {
    json!({"type": "object", "additionalProperties": false, "properties": properties})
}

fn text() -> Value {
    json!({"type": "string"})
}

fn choice(values: &[&str]) -> Value {
    json!({"type": "string", "enum": values})
}

/// Casos (rótulo, schema antigo, schema novo) de um node type cujo veredito não foi `expected`.
fn misjudged(expected: bool, cases: Vec<(&'static str, Value, Value)>) -> Vec<&'static str> {
    cases
        .into_iter()
        .filter(|(_, old, new)| {
            let verdict = is_addition(
                LineageKind::Node,
                &node_rule(old.clone()),
                &node_rule(new.clone()),
            );

            verdict != expected
        })
        .map(|(label, _, _)| label)
        .collect()
}

#[test]
fn it_should_accept_a_new_optional_property_or_enum_value_reached_by_properties_and_items() {
    let item =
        |properties: Value| closed(json!({"list": {"type": "array", "items": closed(properties)}}));
    let nested = |properties: Value| closed(json!({"meta": closed(properties)}));
    let list_of =
        |values: &[&str]| closed(json!({"tags": {"type": "array", "items": choice(values)}}));

    let refused = misjudged(
        true,
        vec![
            (
                "new optional property",
                closed(json!({"a": text()})),
                closed(json!({"a": text(), "b": text()})),
            ),
            (
                "new property with required inside",
                closed(json!({"a": text()})),
                closed(json!({
                    "a": text(),
                    "b": {"type": "object", "required": ["c"], "properties": {"c": text()}},
                })),
            ),
            (
                "new property in nested object",
                nested(json!({"a": text()})),
                nested(json!({"a": text(), "b": text()})),
            ),
            (
                "new property in array items",
                item(json!({"a": text()})),
                item(json!({"a": text(), "b": text()})),
            ),
            (
                "new enum value",
                closed(json!({"a": choice(&["x"])})),
                closed(json!({"a": choice(&["x", "y"])})),
            ),
            (
                "new enum value in array items",
                list_of(&["x"]),
                list_of(&["x", "y"]),
            ),
        ],
    );

    assert_eq!(refused, Vec::<&str>::new());
}

#[test]
fn it_should_refuse_a_change_of_properties_or_values_that_is_not_an_addition() {
    let accepted = misjudged(
        false,
        vec![
            (
                "new required property",
                closed(json!({"a": text()})),
                json!({
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {"a": text(), "b": {"type": "string", "default": "d"}},
                    "required": ["b"],
                }),
            ),
            (
                "property becomes required",
                closed(json!({"a": text()})),
                json!({
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {"a": text()},
                    "required": ["a"],
                }),
            ),
            (
                "required list entry removed",
                json!({
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {"a": text()},
                    "required": ["a"],
                }),
                closed(json!({"a": text()})),
            ),
            (
                "property removed",
                closed(json!({"a": text(), "b": text()})),
                closed(json!({"a": text()})),
            ),
            (
                "enum value removed",
                closed(json!({"a": choice(&["x", "y"])})),
                closed(json!({"a": choice(&["x"])})),
            ),
            (
                "enum created",
                closed(json!({"a": text()})),
                closed(json!({"a": choice(&["x"])})),
            ),
            (
                "type widened",
                closed(json!({"a": {"type": "integer"}})),
                closed(json!({"a": {"type": "number"}})),
            ),
            (
                "object opened",
                closed(json!({"a": text()})),
                json!({"type": "object", "properties": {"a": text()}}),
            ),
            (
                "new property of an open object",
                json!({"type": "object", "properties": {"a": text()}}),
                json!({"type": "object", "properties": {"a": text(), "b": text()}}),
            ),
        ],
    );

    assert_eq!(accepted, Vec::<&str>::new());
}

#[test]
fn it_should_refuse_an_addition_reached_through_anything_but_properties_and_items() {
    let under = |keyword: &str, inner: Value| {
        let mut schema = closed(json!({"a": text()}));
        schema[keyword] = inner;
        schema
    };
    let narrow = json!({"properties": {"a": choice(&["x"])}});
    let wide = json!({"properties": {"a": choice(&["x", "y"])}});
    let mut cases = vec![
        (
            "enum under not",
            under("not", narrow.clone()),
            under("not", wide.clone()),
        ),
        (
            "enum under if",
            under("if", narrow.clone()),
            under("if", wide.clone()),
        ),
    ];
    for (label, keyword) in [
        ("enum under oneOf", "oneOf"),
        ("enum under anyOf", "anyOf"),
        ("enum under allOf", "allOf"),
    ] {
        cases.push((
            label,
            under(keyword, json!([narrow])),
            under(keyword, json!([wide])),
        ));
    }
    cases.push((
        "new oneOf variant",
        closed(json!({"a": {"oneOf": [{"const": "x"}, {"const": "y"}]}})),
        closed(json!({"a": {"oneOf": [{"const": "x"}, {"const": "y"}, {"type": "string"}]}})),
    ));
    let shared = |properties: Value| {
        let mut schema = closed(json!({"a": {"$ref": "#/$defs/p"}}));
        schema["$defs"] = json!({"p": closed(properties)});
        schema
    };
    cases.push((
        "new property in a shared definition",
        shared(json!({"n": text()})),
        shared(json!({"n": text(), "age": text()})),
    ));
    cases.push((
        "new prefix item",
        closed(json!({"a": {"type": "array", "prefixItems": [text()]}})),
        closed(json!({"a": {"type": "array", "prefixItems": [text(), {"type": "integer"}]}})),
    ));
    assert_eq!(misjudged(false, cases), Vec::<&str>::new());
}

#[test]
fn it_should_accept_only_growth_of_the_endpoint_lists_of_a_relation_type() {
    let owns = |from: &[&str], to: &[&str]| json!({"name": "owns", "from": from, "to": to, "acyclic": false});
    let base = owns(&["task"], &["note"]);
    let judge = |new: &Value| is_addition(LineageKind::Relation, &base, new);

    let grown = [
        judge(&owns(&["task", "note"], &["note"])),
        judge(&owns(&["task"], &["note", "task"])),
    ];
    let broken = [
        judge(&owns(&["note"], &["note"])),
        judge(&owns(&["task"], &[])),
        judge(&json!({"name": "owns", "to": ["note"], "acyclic": false})),
        judge(&json!({"name": "owns", "from": ["task"], "acyclic": false})),
    ];

    assert_eq!(grown, [true; 2]);
    assert_eq!(broken, [false; 4]);
}

#[test]
fn it_should_refuse_a_change_of_requires_snapshot_acyclic_or_equivalent() {
    let node = node_rule(closed(json!({})));
    let relation = json!({"name": "after", "acyclic": false});
    let changed = |base: &Value, key: &str, value: Value| {
        let mut rule = base.clone();
        rule[key] = value;
        rule
    };

    let verdicts = [
        is_addition(
            LineageKind::Node,
            &node,
            &changed(&node, "requires_snapshot", json!(true)),
        ),
        is_addition(
            LineageKind::Node,
            &node,
            &changed(&node, "equivalent", json!("schema:Note")),
        ),
        is_addition(
            LineageKind::Relation,
            &relation,
            &changed(&relation, "acyclic", json!(true)),
        ),
        is_addition(
            LineageKind::Relation,
            &relation,
            &changed(&relation, "equivalent", json!("schema:After")),
        ),
    ];

    assert_eq!(verdicts, [false; 4]);
}

/// O programa só conhece `a`; a regra gravada também declara `note`, `meta.note` e `list[].note`.
fn erased(current: Value, next: Value) -> Option<String> {
    let rule = |extra: bool| {
        let mut plain = json!({"a": text()});
        let mut inner = json!({"a": text()});
        if extra {
            inner["note"] = text();
            plain["note"] = text();
        }
        plain["meta"] = closed(inner.clone());
        plain["list"] = json!({"type": "array", "items": closed(inner)});
        closed(plain)
    };

    erased_property(&rule(true), &rule(false), &current, &next)
}

#[test]
fn it_should_report_no_loss_when_the_unknown_property_is_absent_or_kept() {
    let found = [
        erased(json!({"a": "1"}), json!({"a": "2"})),
        erased(
            json!({"a": "1", "note": "n"}),
            json!({"a": "2", "note": "n"}),
        ),
        erased(json!({"note": "n"}), json!({"note": "other"})),
        erased(
            json!({"meta": {"note": "n"}}),
            json!({"meta": {"a": "1", "note": "n"}}),
        ),
        erased(
            json!({"list": [{"note": "n"}, {"a": "1"}]}),
            json!({"list": [{"a": "1"}, {"note": "n"}]}),
        ),
        erased(json!({"a": "1"}), json!({})),
    ];

    assert_eq!(found, [const { None }; 6]);
}

#[test]
fn it_should_point_to_the_unknown_property_that_the_new_data_drops() {
    let found = [
        erased(json!({"a": "1", "note": "n"}), json!({"a": "1"})),
        erased(json!({"meta": {"note": "n"}}), json!({"meta": {}})),
        erased(json!({"meta": {"note": "n"}}), json!({})),
        erased(
            json!({"list": [{"note": "n"}, {"note": "m"}]}),
            json!({"list": [{"note": "n"}, {"a": "1"}]}),
        ),
    ];

    assert_eq!(
        found.map(Option::unwrap_or_default),
        ["/note", "/meta/note", "/meta/note", "/list/1/note"]
    );
}
