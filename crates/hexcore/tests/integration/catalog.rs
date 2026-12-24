use crate::support;

use std::sync::mpsc;
use std::time::Duration;

use hexcore::chain::{canonical, sha256hex};
use hexcore::{
    Catalog, DataViolation, ErrorCode, RelationTypeDef, RelationTypeName, TypeDef, TypeName,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use support::{
    Harness, append_one, assert_refusal, node, on_small_stack, relation, relation_query, request,
    sid, tenant,
};

fn type_name(text: &str) -> TypeName {
    TypeName::parse(text).unwrap()
}

fn relation_name(text: &str) -> RelationTypeName {
    RelationTypeName::parse(text).unwrap()
}

fn hash_of(document: &Value) -> String {
    sha256hex(&canonical(document).unwrap()).as_str().to_owned()
}

fn type_def(name: &str, schema: Value) -> TypeDef {
    TypeDef {
        name: type_name(name),
        schema,
        requires_snapshot: false,
        equivalent: None,
    }
}

fn relation_def(name: &str) -> RelationTypeDef {
    RelationTypeDef {
        name: relation_name(name),
        from: None,
        to: None,
        acyclic: false,
        equivalent: None,
    }
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(left, right)| ((*left).to_owned(), (*right).to_owned()))
        .collect()
}

fn accepted(schema: Value) -> Catalog {
    match Catalog::new(vec![type_def("t", schema)], vec![]) {
        Ok(catalog) => catalog,
        Err(error) => panic!("the catalog refused a schema of the subset: {error:?}"),
    }
}

fn violations(schema: Value, data: &Value) -> Vec<(String, String)> {
    match accepted(schema).validate_data(&type_name("t"), data) {
        Ok(()) => Vec::new(),
        Err(found) => found
            .into_iter()
            .map(|DataViolation { pointer, code }| (pointer, code))
            .collect(),
    }
}

fn within_five_seconds<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });

    receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("the work finished within 5 seconds")
}

/// `$defs` d0..d<depth>: d0 é inteiro não negativo e cada nível aplica o anterior duas vezes.
fn dag_schema(combinator: &str, depth: usize) -> Value {
    let mut defs = Map::new();
    defs.insert("d0".to_owned(), json!({"type": "integer", "minimum": 0}));
    for level in 1..=depth {
        let previous = json!({"$ref": format!("#/$defs/d{}", level - 1)});
        let mut def = Map::new();
        def.insert(combinator.to_owned(), json!([previous.clone(), previous]));
        defs.insert(format!("d{level}"), Value::Object(def));
    }
    json!({
        "type": "object",
        "properties": {"v": {"$ref": format!("#/$defs/d{depth}")}},
        "$defs": defs
    })
}

#[test]
fn it_should_validate_a_shared_ref_dag_in_polynomial_time() {
    let (all_of_valid, all_of_invalid, any_of_invalid) = within_five_seconds(|| {
        let all_of = dag_schema("allOf", 30);
        let any_of = dag_schema("anyOf", 30);
        (
            violations(all_of.clone(), &json!({"v": 5})),
            violations(all_of, &json!({"v": -1})),
            violations(any_of, &json!({"v": -1})),
        )
    });

    assert!(all_of_valid.is_empty());
    assert_eq!(all_of_invalid, pairs(&[("/v", "minimum")]));
    assert_eq!(any_of_invalid, pairs(&[("/v", "any-of")]));
}

#[test]
fn it_should_expose_type_definitions_through_an_opened_hexlog() {
    let harness = Harness::new();
    let strict_schema = json!({"type": "object", "properties": {"a": {"type": "string"}}});
    let catalog = Catalog::new(
        vec![
            TypeDef {
                name: type_name("strict"),
                schema: strict_schema.clone(),
                requires_snapshot: true,
                equivalent: None,
            },
            type_def("plain", json!({"type": "object"})),
        ],
        Vec::new(),
    )
    .unwrap();

    let hexcore = harness.open_with(&harness.config(), catalog);
    let exposed = hexcore.catalog();
    let observed = (
        exposed
            .type_def(&type_name("strict"))
            .unwrap()
            .requires_snapshot,
        exposed
            .type_def(&type_name("plain"))
            .unwrap()
            .requires_snapshot,
        exposed
            .type_hash(&type_name("strict"))
            .map(|hash| hash.as_str().to_owned()),
        exposed.type_hash(&type_name("missing")).cloned(),
    );

    assert_eq!(
        observed,
        (
            true,
            false,
            Some(hash_of(
                &json!({"name": "strict", "schema": strict_schema, "requires_snapshot": true})
            )),
            None,
        )
    );
}

#[test]
fn it_should_expose_relation_type_definitions_through_an_opened_hexlog() {
    let harness = Harness::new();
    let catalog = Catalog::new(
        vec![type_def("strict", json!({"type": "object"}))],
        vec![
            RelationTypeDef {
                name: relation_name("after"),
                from: Some(vec![type_name("strict")]),
                to: None,
                acyclic: true,
                equivalent: None,
            },
            relation_def("links"),
        ],
    )
    .unwrap();

    let hexcore = harness.open_with(&harness.config(), catalog);
    let exposed = hexcore.catalog();
    let observed = (
        exposed
            .relation_type_def(&relation_name("after"))
            .unwrap()
            .acyclic,
        exposed
            .relation_type_def(&relation_name("links"))
            .unwrap()
            .acyclic,
        exposed
            .relation_type_hash(&relation_name("after"))
            .map(|hash| hash.as_str().to_owned()),
        exposed
            .relation_type_hash(&relation_name("missing"))
            .cloned(),
    );

    assert_eq!(
        observed,
        (
            true,
            false,
            Some(hash_of(
                &json!({"name": "after", "from": ["strict"], "acyclic": true})
            )),
            None,
        )
    );
}

#[derive(Deserialize)]
struct JsonCatalog {
    types: Vec<TypeDef>,
    relations: Vec<RelationTypeDef>,
}

fn catalog_from_json(raw: &str) -> Catalog {
    let model: JsonCatalog = serde_json::from_str(raw).unwrap();
    Catalog::new(model.types, model.relations).unwrap()
}

#[test]
fn it_should_enforce_requires_snapshot_loaded_from_json_definitions() {
    let harness = Harness::new();
    let catalog = catalog_from_json(
        r#"{
          "types": [
            {"name": "strict-note", "schema": {"type": "object"}, "requires_snapshot": true}
          ],
          "relations": []
        }"#,
    );
    let mut hexcore = harness.open_acme_with(&harness.config(), catalog);

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![node("a.one", "strict-note", json!({}))],
        ))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "snapshot-required",
        "/items/0/snapshot",
    );
}

#[test]
fn it_should_enforce_endpoint_type_constraints_loaded_from_json_definitions() {
    let harness = Harness::new();
    let catalog = catalog_from_json(
        r#"{
          "types": [
            {"name": "note", "schema": {"type": "object"}},
            {"name": "task", "schema": {"type": "object"}}
          ],
          "relations": [
            {"name": "after", "from": ["note"], "acyclic": true, "equivalent": null}
          ]
        }"#,
    );
    let mut hexcore = harness.open_acme_with(&harness.config(), catalog);
    append_one(&mut hexcore, node("a.task", "task", json!({})));
    append_one(&mut hexcore, node("a.note", "note", json!({})));

    let error = hexcore
        .append(&request(
            "acme",
            None,
            vec![relation("after", "a.task", "a.note")],
        ))
        .unwrap_err();

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "endpoint-type",
        "/items/0/body/from",
    );
}

#[test]
fn it_should_accept_endpoints_of_any_type_when_relation_lists_are_null() {
    let harness = Harness::new();
    let catalog = catalog_from_json(
        r#"{
          "types": [
            {"name": "note", "schema": {"type": "object"}},
            {"name": "task", "schema": {"type": "object"}}
          ],
          "relations": [
            {"name": "links", "from": null, "to": null, "equivalent": null}
          ]
        }"#,
    );
    let mut hexcore = harness.open_acme_with(&harness.config(), catalog);
    append_one(&mut hexcore, node("a.note", "note", json!({})));
    append_one(&mut hexcore, node("a.task", "task", json!({})));

    append_one(&mut hexcore, relation("links", "a.note", "a.task"));

    let stored = hexcore
        .relations(&tenant("acme"), &relation_query())
        .unwrap();
    let endpoints: Vec<(&str, &str)> = stored
        .iter()
        .map(|view| (view.from.as_str(), view.to.as_str()))
        .collect();
    assert_eq!(endpoints, [("a.note", "a.task")]);
}

#[test]
fn it_should_iterate_over_every_type_definition_of_the_catalog() {
    let harness = Harness::new();
    let types = ["alpha", "beta", "gamma"]
        .into_iter()
        .map(|name| type_def(name, json!({"type": "object"})))
        .collect();
    let catalog = Catalog::new(types, Vec::new()).unwrap();
    let hexcore = harness.open_with(&harness.config(), catalog);

    let mut names: Vec<&str> = hexcore
        .catalog()
        .type_defs()
        .map(|def| def.name.as_str())
        .collect();
    names.sort_unstable();

    assert_eq!(names, ["alpha", "beta", "gamma"]);
}

#[test]
fn it_should_write_a_node_and_a_relation_whose_type_and_relation_type_share_a_name() {
    let harness = Harness::new();
    let catalog = Catalog::new(
        vec![type_def("same", json!({"type": "object"}))],
        vec![relation_def("same")],
    )
    .unwrap();
    let mut hexcore = harness.open_acme_with(&harness.config(), catalog);
    append_one(&mut hexcore, node("a.one", "same", json!({})));
    append_one(&mut hexcore, node("a.two", "same", json!({})));

    append_one(&mut hexcore, relation("same", "a.one", "a.two"));

    let found_node = hexcore
        .get(&tenant("acme"), &sid("a.one"))
        .unwrap()
        .unwrap();
    let found_relations = hexcore
        .relations(&tenant("acme"), &relation_query())
        .unwrap();
    let endpoints: Vec<(&str, &str)> = found_relations
        .iter()
        .map(|view| (view.from.as_str(), view.to.as_str()))
        .collect();
    assert_eq!(found_node.type_name.as_str(), "same");
    assert_eq!(endpoints, [("a.one", "a.two")]);
}

#[test]
fn it_should_refuse_a_ref_chain_deeper_than_1024_with_max_depth_exceeded() {
    let error = on_small_stack(|| {
        let mut defs = Map::new();
        defs.insert("d0".to_owned(), json!({"type": "integer"}));
        for level in 1..1_050 {
            let target = format!("#/$defs/d{}", level - 1);
            defs.insert(format!("d{level}"), json!({"$ref": target}));
        }
        let schema = json!({
            "type": "object",
            "properties": {"v": {"$ref": "#/$defs/d1049"}},
            "$defs": defs
        });
        let catalog = Catalog::new(vec![type_def("t", schema)], vec![]).unwrap();
        let harness = Harness::new();
        let mut hexcore = harness.open_acme_with(&harness.config(), catalog);

        hexcore
            .append(&request(
                "acme",
                None,
                vec![node("a.one", "t", json!({"v": 1}))],
            ))
            .unwrap_err()
    });

    assert_refusal(
        &error,
        ErrorCode::InvalidRecord,
        "max-depth-exceeded",
        "/items/0/body/data",
    );
}
