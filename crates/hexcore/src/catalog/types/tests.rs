use serde_json::{Map, Value, json};

use super::{Catalog, RelationTypeDef, TypeDef};
use crate::engine::ports::DataViolation;
use crate::error::{ErrorCode, HexcoreError};
use crate::ids::{RelationTypeName, TypeName};
use crate::test_support as support;

const DEF_HASHES: &str = include_str!("../../../tests/fixtures/def_hashes.json");
const SCHEMA_PREFIX: &str = "/types/t/schema";
const STACK_2_MIB: usize = 2 * 1024 * 1024;

fn type_name(text: &str) -> TypeName {
    TypeName::parse(text).unwrap()
}

fn relation_name(text: &str) -> RelationTypeName {
    RelationTypeName::parse(text).unwrap()
}

fn type_def(name: &str, schema: Value) -> TypeDef {
    TypeDef {
        name: type_name(name),
        schema,
        requires_snapshot: false,
        equivalent: None,
    }
}

fn relation_def(name: &str, from: Option<&[&str]>, to: Option<&[&str]>) -> RelationTypeDef {
    let names = |list: &[&str]| list.iter().map(|text| type_name(text)).collect();
    RelationTypeDef {
        name: relation_name(name),
        from: from.map(names),
        to: to.map(names),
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

fn refused(result: Result<Catalog, HexcoreError>) -> Vec<(String, String)> {
    let Err(error) = result else {
        panic!("the catalog accepted a definition that must be refused");
    };
    assert_eq!(error.code, ErrorCode::InvalidSchema);
    error
        .details
        .into_iter()
        .map(|detail| (detail.path, detail.code))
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

fn validate_result(schema: Value, data: &Value) -> Result<(), Vec<(String, String)>> {
    accepted(schema)
        .validate_data(&type_name("t"), data)
        .map_err(|found| {
            found
                .into_iter()
                .map(|DataViolation { pointer, code }| (pointer, code))
                .collect()
        })
}

fn json_text(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn nested_around(levels: usize, innermost: Value) -> Value {
    let mut value = innermost;
    for _ in 1..levels {
        let mut wrapper = Map::new();
        wrapper.insert("c".to_owned(), value);
        value = Value::Object(wrapper);
    }
    value
}

fn nested(levels: usize) -> Value {
    nested_around(levels, Value::Object(Map::new()))
}

fn string_fields_schema(count: usize) -> Value {
    let properties: Map<String, Value> = (0..count)
        .map(|index| (format!("f{index:02}"), json!({"type": "string"})))
        .collect();
    json!({"type": "object", "properties": properties})
}

fn fields_data(count: usize, wrong: usize) -> Value {
    let fields: Map<String, Value> = (0..count)
        .map(|index| {
            let value = if index < wrong { json!(1) } else { json!("ok") };
            (format!("f{index:02}"), value)
        })
        .collect();
    Value::Object(fields)
}

fn on_a_2_mib_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(STACK_2_MIB)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn it_should_not_overflow_the_stack_on_deeply_nested_data() {
    let outcome = on_a_2_mib_stack(|| {
        let schema = json!({
            "type": "object",
            "properties": {
                "n": {"type": "integer"},
                "c": {"allOf": [{"allOf": [{"$ref": "#"}]}]}
            }
        });
        let data = nested_around(126, json!({"n": "x"}));

        violations(schema, &data)
    });

    let deepest = format!("{}/n", "/c".repeat(125));
    assert_eq!(outcome, pairs(&[(deepest.as_str(), "type")]));
}

#[test]
fn it_should_report_max_depth_exceeded_on_a_very_long_ref_chain() {
    let found = on_a_2_mib_stack(|| {
        let mut defs = Map::new();
        defs.insert("d0".to_owned(), json!({"type": "integer"}));
        for level in 1..10_000 {
            let target = format!("#/$defs/d{}", level - 1);
            defs.insert(format!("d{level}"), json!({"$ref": target}));
        }
        let schema = json!({
            "type": "object",
            "properties": {"v": {"$ref": "#/$defs/d9999"}},
            "$defs": defs
        });

        violations(schema, &json!({"v": 1}))
    });

    assert_eq!(found, pairs(&[("", "max-depth-exceeded")]));
}

#[test]
fn it_should_cap_the_refusal_of_a_catalog_at_50_details_with_a_single_marker() {
    let schema_with_unknown_keywords = |count: usize| {
        let mut schema = Map::new();
        schema.insert("type".to_owned(), json!("object"));
        for index in 0..count {
            schema.insert(format!("k{index:02}"), json!(1));
        }
        Value::Object(schema)
    };

    let sixty = refused(Catalog::new(
        vec![type_def("t", schema_with_unknown_keywords(60))],
        vec![],
    ));
    let fifty = refused(Catalog::new(
        vec![type_def("t", schema_with_unknown_keywords(50))],
        vec![],
    ));

    let keyword_details = |count: usize| -> Vec<(String, String)> {
        (0..count)
            .map(|index| {
                (
                    format!("{SCHEMA_PREFIX}/k{index:02}"),
                    "keyword-not-allowed".to_owned(),
                )
            })
            .collect()
    };
    let mut expected_sixty = keyword_details(50);
    expected_sixty.push((String::new(), "too-many-errors".to_owned()));
    assert_eq!(sixty, expected_sixty);
    assert_eq!(fifty, keyword_details(50));
}

#[test]
fn it_should_match_the_ts_oracle_def_hash_for_each_definition_shape() {
    let fixture = json_text(DEF_HASHES);
    let definitions = fixture["definitions"].as_array().unwrap();
    assert_eq!(definitions.len(), 6);

    for (index, definition) in definitions.iter().enumerate() {
        let kind = definition["kind"].as_str().unwrap();
        let expected = definition["def_hash"].as_str().unwrap();
        let document = definition["document"].clone();

        let actual = if kind == "type" {
            let def: TypeDef = serde_json::from_value(document).unwrap();
            let name = def.name.clone();
            let catalog = Catalog::new(vec![def], vec![]).unwrap();
            catalog.type_hash(&name).unwrap().as_str().to_owned()
        } else {
            let def: RelationTypeDef = serde_json::from_value(document).unwrap();
            let name = def.name.clone();
            let catalog = Catalog::new(vec![], vec![def]).unwrap();
            catalog
                .relation_type_hash(&name)
                .unwrap()
                .as_str()
                .to_owned()
        };

        assert_eq!(actual, expected, "definition {index} ({kind})");
    }
}

#[test]
fn it_should_compute_a_stable_def_hash() {
    let schema = json!({"type": "object", "properties": {"a": {"type": "string"}}});
    let other_schema = json!({"type": "object", "properties": {"a": {"type": "integer"}}});
    let relation = relation_def("after", Some(&["t"]), None);
    let name = type_name("t");
    let relation_key = relation_name("after");

    let first = Catalog::new(vec![type_def("t", schema.clone())], vec![relation.clone()]).unwrap();
    let second = Catalog::new(vec![type_def("t", schema)], vec![relation]).unwrap();
    let different = Catalog::new(vec![type_def("t", other_schema)], vec![]).unwrap();
    let first_type = first.type_hash(&name);
    let second_type = second.type_hash(&name);
    let different_type = different.type_hash(&name);
    let first_relation = first.relation_type_hash(&relation_key);
    let second_relation = second.relation_type_hash(&relation_key);
    let missing = first.type_hash(&type_name("missing"));

    assert_ne!(first_type, None);
    assert_ne!(first_relation, None);
    assert_ne!(first_type, different_type);
    assert_eq!(
        (first_type, first_relation, missing),
        (second_type, second_relation, None)
    );
}

#[test]
fn it_should_refuse_each_invalid_definition_at_its_pointer_with_its_code() {
    struct Row {
        case: &'static str,
        types: Vec<TypeDef>,
        relations: Vec<RelationTypeDef>,
        expected: Vec<(String, String)>,
        sorted: bool,
    }
    let schema_row = |case: &'static str, schema: Value, expected: &[(&str, &str)]| Row {
        case,
        types: vec![type_def("t", schema)],
        relations: vec![],
        expected: pairs(expected),
        sorted: false,
    };
    let equivalent_type_row = |case: &'static str, uri: &str| {
        let mut def = type_def("t", json!({"type": "object"}));
        def.equivalent = Some(uri.to_owned());
        Row {
            case,
            types: vec![def],
            relations: vec![],
            expected: pairs(&[("/types/t/equivalent", "equivalent-uri-format")]),
            sorted: false,
        }
    };
    let attachment = json!({"type": "string", "format": "attachment"});
    let schema_uri = "https://json-schema.org/draft/2020-12/schema";
    let mut relation_bad_equivalent = relation_def("r", None, None);
    relation_bad_equivalent.equivalent = Some(" https://example.com".to_owned());
    let rows = vec![
        schema_row(
            "reject_a_schema_with_pattern_or_pattern_properties/pattern",
            json!({"type": "object", "properties": {"a": {"type": "string", "pattern": "^x"}}}),
            &[(
                "/types/t/schema/properties/a/pattern",
                "pattern-not-allowed",
            )],
        ),
        schema_row(
            "reject_a_schema_with_pattern_or_pattern_properties/patternProperties",
            json!({"type": "object", "patternProperties": {"^x": {"type": "string"}}}),
            &[("/types/t/schema/patternProperties", "pattern-not-allowed")],
        ),
        schema_row(
            "reject_an_external_ref",
            json!({"type": "object", "properties": {"a": {"$ref": "https://example.com/other.json"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-not-internal")],
        ),
        schema_row(
            "reject_a_schema_whose_root_is_not_an_object/string",
            json!({"type": "string"}),
            &[("/types/t/schema", "root-not-object")],
        ),
        schema_row(
            "reject_a_schema_whose_root_is_not_an_object/empty",
            json!({}),
            &[("/types/t/schema", "root-not-object")],
        ),
        schema_row(
            "reject_a_schema_whose_root_is_not_an_object/true",
            json!(true),
            &[("/types/t/schema", "root-not-object")],
        ),
        schema_row(
            "reject_a_schema_whose_root_is_not_an_object/false",
            json!(false),
            &[("/types/t/schema", "root-not-object")],
        ),
        schema_row(
            "reject_a_schema_whose_root_is_not_an_object/nullable_object",
            json!({"type": ["object", "null"]}),
            &[("/types/t/schema", "root-not-object")],
        ),
        equivalent_type_row(
            "reject_a_malformed_equivalent_uri/leading_space",
            " https://example.com",
        ),
        equivalent_type_row(
            "reject_a_malformed_equivalent_uri/trailing_space",
            "https://example.com ",
        ),
        equivalent_type_row(
            "reject_a_malformed_equivalent_uri/tab",
            "https://exa\tmple.com",
        ),
        equivalent_type_row(
            "reject_a_malformed_equivalent_uri/newline",
            "https://example.com/a\nb",
        ),
        equivalent_type_row(
            "reject_a_malformed_equivalent_uri/control_char",
            "https://example.com/a\u{1}b",
        ),
        equivalent_type_row(
            "reject_a_malformed_equivalent_uri/inner_space",
            "https://example.com/a b",
        ),
        equivalent_type_row(
            "reject_a_malformed_equivalent_uri/del_char",
            "https://example.com\u{7f}",
        ),
        equivalent_type_row("reject_a_malformed_equivalent_uri/relative", "foo/bar"),
        equivalent_type_row("reject_a_malformed_equivalent_uri/empty", ""),
        Row {
            case: "reject_a_malformed_equivalent_uri/relation",
            types: vec![],
            relations: vec![relation_bad_equivalent],
            expected: pairs(&[("/relations/r/equivalent", "equivalent-uri-format")]),
            sorted: false,
        },
        schema_row(
            "reject_a_ref_cycle_without_descending_into_the_instance/root",
            json!({"type": "object", "$ref": "#"}),
            &[("/types/t/schema/$ref", "ref-cycle")],
        ),
        schema_row(
            "reject_a_ref_cycle_without_descending_into_the_instance/allOf",
            json!({"type": "object", "allOf": [{"$ref": "#"}]}),
            &[("/types/t/schema/allOf/0/$ref", "ref-cycle")],
        ),
        schema_row(
            "reject_a_ref_cycle_without_descending_into_the_instance/anyOf",
            json!({"type": "object", "anyOf": [{"$ref": "#"}]}),
            &[("/types/t/schema/anyOf/0/$ref", "ref-cycle")],
        ),
        schema_row(
            "reject_a_ref_cycle_without_descending_into_the_instance/not",
            json!({"type": "object", "not": {"$ref": "#"}}),
            &[("/types/t/schema/not/$ref", "ref-cycle")],
        ),
        schema_row(
            "reject_a_ref_cycle_without_descending_into_the_instance/mutual_defs",
            json!({"type": "object", "$defs": {
                "a": {"$ref": "#/$defs/b"},
                "b": {"$ref": "#/$defs/a"}
            }}),
            &[
                ("/types/t/schema/$defs/a/$ref", "ref-cycle"),
                ("/types/t/schema/$defs/b/$ref", "ref-cycle"),
            ],
        ),
        schema_row(
            "reject_a_ref_to_a_non_schema_location/enum_item",
            json!({"type": "object", "enum": [{"type": "object"}], "properties": {"a": {"$ref": "#/enum/0"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-unresolved")],
        ),
        schema_row(
            "reject_a_ref_to_a_non_schema_location/properties_map",
            json!({"type": "object", "properties": {"a": {"$ref": "#/properties"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-unresolved")],
        ),
        schema_row(
            "reject_a_ref_to_a_non_schema_location/missing_def",
            json!({"type": "object", "properties": {"a": {"$ref": "#/$defs/missing"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-unresolved")],
        ),
        schema_row(
            "reject_a_ref_to_a_non_schema_location/other_json",
            json!({"type": "object", "properties": {"a": {"$ref": "other.json#"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-not-internal")],
        ),
        schema_row(
            "reject_a_ref_to_a_non_schema_location/http_ref",
            json!({"type": "object", "properties": {"a": {"$ref": "http://x/y#"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-not-internal")],
        ),
        schema_row(
            "reject_a_ref_to_a_non_schema_location/anchor_ref",
            json!({"type": "object", "properties": {"a": {"$ref": "#foo"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-not-internal")],
        ),
        schema_row(
            "reject_non_safe_integers_in_the_schema/decimal",
            json_text(r#"{"type":"object","properties":{"n":{"type":"integer","minimum":1.5}}}"#),
            &[(
                "/types/t/schema/properties/n/minimum",
                "number-not-safe-integer",
            )],
        ),
        schema_row(
            "reject_non_safe_integers_in_the_schema/float_zero",
            json_text(r#"{"type":"object","properties":{"n":{"enum":[1.0]}}}"#),
            &[(
                "/types/t/schema/properties/n/enum/0",
                "number-not-safe-integer",
            )],
        ),
        schema_row(
            "reject_non_safe_integers_in_the_schema/exponent",
            json_text(r#"{"type":"object","properties":{"n":{"const":{"a":[1e2]}}}}"#),
            &[(
                "/types/t/schema/properties/n/const/a/0",
                "number-not-safe-integer",
            )],
        ),
        schema_row(
            "reject_non_safe_integers_in_the_schema/above_max_safe",
            json_text(
                r#"{"type":"object","properties":{"n":{"type":"integer","minimum":9007199254740992}}}"#,
            ),
            &[(
                "/types/t/schema/properties/n/minimum",
                "number-not-safe-integer",
            )],
        ),
        schema_row(
            "reject_a_keyword_outside_the_whitelist/requred",
            json!({"type": "object", "requred": ["a"]}),
            &[("/types/t/schema/requred", "keyword-not-allowed")],
        ),
        schema_row(
            "reject_a_keyword_outside_the_whitelist/$id",
            json!({"type": "object", "$id": "https://example.com/s"}),
            &[("/types/t/schema/$id", "keyword-not-allowed")],
        ),
        schema_row(
            "reject_a_keyword_outside_the_whitelist/$dynamicRef",
            json!({"type": "object", "$dynamicRef": "#x"}),
            &[("/types/t/schema/$dynamicRef", "keyword-not-allowed")],
        ),
        schema_row(
            "reject_a_keyword_outside_the_whitelist/$async",
            json!({"type": "object", "$async": true}),
            &[("/types/t/schema/$async", "keyword-not-allowed")],
        ),
        schema_row(
            "reject_a_keyword_outside_the_whitelist/uniqueItems",
            json!({"type": "object", "uniqueItems": true}),
            &[("/types/t/schema/uniqueItems", "keyword-not-allowed")],
        ),
        schema_row(
            "accept_annotation_keywords_and_check_their_type/wrong_title_type",
            json!({"type": "object", "title": 1}),
            &[("/types/t/schema/title", "keyword-type")],
        ),
        schema_row(
            "reject_a_format_other_than_attachment/email",
            json!({"type": "object", "properties": {"f": {"type": "string", "format": "email"}}}),
            &[(
                "/types/t/schema/properties/f/format",
                "format-not-supported",
            )],
        ),
        schema_row(
            "reject_a_format_other_than_attachment/content-sha",
            json!({"type": "object", "properties": {"f": {"type": "string", "format": "content-sha"}}}),
            &[(
                "/types/t/schema/properties/f/format",
                "format-not-supported",
            )],
        ),
        schema_row(
            "reject_a_format_other_than_attachment/date",
            json!({"type": "object", "properties": {"f": {"type": "string", "format": "date"}}}),
            &[(
                "/types/t/schema/properties/f/format",
                "format-not-supported",
            )],
        ),
        schema_row(
            "reject_a_format_other_than_attachment/empty",
            json!({"type": "object", "properties": {"f": {"type": "string", "format": ""}}}),
            &[(
                "/types/t/schema/properties/f/format",
                "format-not-supported",
            )],
        ),
        schema_row(
            "reject_a_format_other_than_attachment/non_string_format",
            json!({"type": "object", "properties": {"f": {"type": "string", "format": 1}}}),
            &[("/types/t/schema/properties/f/format", "keyword-type")],
        ),
        schema_row(
            "reject_a_format_other_than_attachment/missing_type",
            json!({"type": "object", "properties": {"f": {"format": "attachment"}}}),
            &[(
                "/types/t/schema/properties/f/format",
                "format-not-supported",
            )],
        ),
        schema_row(
            "reject_a_format_other_than_attachment/integer_type",
            json!({"type": "object", "properties": {"f": {"type": "integer", "format": "attachment"}}}),
            &[(
                "/types/t/schema/properties/f/format",
                "format-not-supported",
            )],
        ),
        schema_row(
            "reject_format_attachment_outside_the_top_level_property_positions/nested_object",
            json!({"type": "object", "properties": {"o": {"type": "object", "properties": {"f": attachment}}}}),
            &[(
                "/types/t/schema/properties/o/properties/f/format",
                "format-not-supported",
            )],
        ),
        schema_row(
            "reject_format_attachment_outside_the_top_level_property_positions/anyOf",
            json!({"type": "object", "properties": {"f": {"anyOf": [attachment]}}}),
            &[(
                "/types/t/schema/properties/f/anyOf/0/format",
                "format-not-supported",
            )],
        ),
        schema_row(
            "reject_format_attachment_outside_the_top_level_property_positions/$defs",
            json!({"type": "object", "$defs": {"h": attachment}}),
            &[("/types/t/schema/$defs/h/format", "format-not-supported")],
        ),
        schema_row(
            "reject_format_attachment_outside_the_top_level_property_positions/root",
            json!({"type": "object", "format": "attachment"}),
            &[("/types/t/schema/format", "format-not-supported")],
        ),
        Row {
            case: "reject_a_relation_type_with_an_empty_endpoint_list/from",
            types: vec![],
            relations: vec![relation_def("r", Some(&[]), None)],
            expected: pairs(&[("/relations/r/from", "empty-endpoint-list")]),
            sorted: false,
        },
        Row {
            case: "reject_a_relation_type_with_an_empty_endpoint_list/to",
            types: vec![],
            relations: vec![relation_def("r", None, Some(&[]))],
            expected: pairs(&[("/relations/r/to", "empty-endpoint-list")]),
            sorted: false,
        },
        Row {
            case: "reject_a_relation_type_with_a_repeated_endpoint_type/from",
            types: vec![],
            relations: vec![relation_def("r", Some(&["note", "note"]), None)],
            expected: pairs(&[("/relations/r/from", "duplicate-endpoint-type")]),
            sorted: false,
        },
        Row {
            case: "reject_a_relation_type_with_a_repeated_endpoint_type/to",
            types: vec![],
            relations: vec![relation_def("r", None, Some(&["task", "task"]))],
            expected: pairs(&[("/relations/r/to", "duplicate-endpoint-type")]),
            sorted: false,
        },
        Row {
            case: "reject_a_relation_type_with_a_repeated_endpoint_type/both",
            types: vec![],
            relations: vec![relation_def(
                "r",
                Some(&["note", "note"]),
                Some(&["task", "task"]),
            )],
            expected: pairs(&[
                ("/relations/r/from", "duplicate-endpoint-type"),
                ("/relations/r/to", "duplicate-endpoint-type"),
            ]),
            sorted: true,
        },
        schema_row(
            "accept_the_2020_12_schema_uri_only_at_the_root/draft_07",
            json!({"$schema": "http://json-schema.org/draft-07/schema#", "type": "object"}),
            &[("/types/t/schema/$schema", "schema-uri")],
        ),
        schema_row(
            "accept_the_2020_12_schema_uri_only_at_the_root/trailing_hash",
            json!({"$schema": "https://json-schema.org/draft/2020-12/schema#", "type": "object"}),
            &[("/types/t/schema/$schema", "schema-uri")],
        ),
        schema_row(
            "accept_the_2020_12_schema_uri_only_at_the_root/nested",
            json!({"type": "object", "properties": {"a": {"$schema": schema_uri}}}),
            &[("/types/t/schema/properties/a/$schema", "schema-uri")],
        ),
        schema_row(
            "accept_the_2020_12_schema_uri_only_at_the_root/not_text",
            json!({"$schema": 1, "type": "object"}),
            &[("/types/t/schema/$schema", "keyword-type")],
        ),
        schema_row(
            "point_ref_pattern_and_type_refusals_at_the_offending_keyword/ref_not_internal",
            json!({"type": "object", "properties": {"a": {"$ref": "https://example.com/s.json"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-not-internal")],
        ),
        schema_row(
            "point_ref_pattern_and_type_refusals_at_the_offending_keyword/ref_unresolved",
            json!({"type": "object", "properties": {"a": {"$ref": "#/$defs/missing"}}}),
            &[("/types/t/schema/properties/a/$ref", "ref-unresolved")],
        ),
        schema_row(
            "point_ref_pattern_and_type_refusals_at_the_offending_keyword/pattern",
            json!({"type": "object", "properties": {"a": {"type": "string", "pattern": "^x"}}}),
            &[(
                "/types/t/schema/properties/a/pattern",
                "pattern-not-allowed",
            )],
        ),
        schema_row(
            "point_ref_pattern_and_type_refusals_at_the_offending_keyword/patternProperties",
            json!({"type": "object", "patternProperties": {"^x": {"type": "string"}}}),
            &[("/types/t/schema/patternProperties", "pattern-not-allowed")],
        ),
        schema_row(
            "point_ref_pattern_and_type_refusals_at_the_offending_keyword/keyword_type",
            json!({"type": "object", "title": 1}),
            &[("/types/t/schema/title", "keyword-type")],
        ),
        schema_row(
            "report_a_ref_cycle_once_per_ref_on_the_cycle/root",
            json!({"type": "object", "$ref": "#"}),
            &[("/types/t/schema/$ref", "ref-cycle")],
        ),
        schema_row(
            "report_a_ref_cycle_once_per_ref_on_the_cycle/allOf",
            json!({"type": "object", "allOf": [{"$ref": "#"}]}),
            &[("/types/t/schema/allOf/0/$ref", "ref-cycle")],
        ),
        schema_row(
            "report_a_ref_cycle_once_per_ref_on_the_cycle/anyOf",
            json!({"type": "object", "anyOf": [{"$ref": "#"}]}),
            &[("/types/t/schema/anyOf/0/$ref", "ref-cycle")],
        ),
        schema_row(
            "report_a_ref_cycle_once_per_ref_on_the_cycle/not",
            json!({"type": "object", "not": {"$ref": "#"}}),
            &[("/types/t/schema/not/$ref", "ref-cycle")],
        ),
        schema_row(
            "report_a_ref_cycle_once_per_ref_on_the_cycle/mutual_defs",
            json!({"type": "object", "$defs": {
                "a": {"$ref": "#/$defs/b"},
                "b": {"$ref": "#/$defs/a"}
            }}),
            &[
                ("/types/t/schema/$defs/a/$ref", "ref-cycle"),
                ("/types/t/schema/$defs/b/$ref", "ref-cycle"),
            ],
        ),
        Row {
            case: "reject_a_repeated_type_or_relation_name/type",
            types: vec![
                type_def("t", json!({"type": "object"})),
                type_def("t", json!({"type": "object"})),
                type_def("t", json!({"type": "object"})),
            ],
            relations: vec![],
            expected: pairs(&[("/types/t", "duplicate-name")]),
            sorted: false,
        },
        Row {
            case: "reject_a_repeated_type_or_relation_name/relation",
            types: vec![],
            relations: vec![relation_def("r", None, None), relation_def("r", None, None)],
            expected: pairs(&[("/relations/r", "duplicate-name")]),
            sorted: false,
        },
        schema_row(
            "reject_an_empty_type_list_and_a_repeated_required_name/empty_type_list",
            json!({"type": "object", "properties": {"a": {"type": []}}}),
            &[("/types/t/schema/properties/a/type", "keyword-type")],
        ),
        schema_row(
            "reject_an_empty_type_list_and_a_repeated_required_name/repeated_required",
            json!({
                "type": "object",
                "properties": {"a": {"type": "string"}},
                "required": ["a", "a"]
            }),
            &[("/types/t/schema/required", "keyword-type")],
        ),
        Row {
            case: "report_only_the_json_guard_findings_when_the_schema_also_has_other_problems",
            types: vec![
                type_def(
                    "t",
                    json!({
                        "type": "object",
                        "properties": {
                            "a": {"type": "number", "minimum": 1.5},
                            "b": {"type": "string", "pattern": "^x"}
                        }
                    }),
                ),
                type_def(
                    "u",
                    json!({
                        "type": "object",
                        "properties": {"b": {"type": "string", "pattern": "^x"}}
                    }),
                ),
            ],
            relations: vec![],
            expected: pairs(&[
                (
                    "/types/t/schema/properties/a/minimum",
                    "number-not-safe-integer",
                ),
                (
                    "/types/u/schema/properties/b/pattern",
                    "pattern-not-allowed",
                ),
            ]),
            sorted: false,
        },
    ];

    for row in rows {
        let mut actual = refused(Catalog::new(row.types, row.relations));
        if row.sorted {
            actual.sort();
        }

        assert_eq!(actual, row.expected, "case {}", row.case);
    }
}

#[test]
fn it_should_accept_each_valid_definition_form() {
    struct Row {
        case: &'static str,
        types: Vec<TypeDef>,
        relations: Vec<RelationTypeDef>,
        data_check: Option<(Value, Vec<(String, String)>)>,
    }
    let equivalent_row = |case: &'static str, uri: &str| {
        let mut def = type_def("t", json!({"type": "object"}));
        def.equivalent = Some(uri.to_owned());
        Row {
            case,
            types: vec![def],
            relations: vec![],
            data_check: None,
        }
    };
    let null_from: RelationTypeDef = serde_json::from_str(r#"{"name":"r","from":null}"#).unwrap();
    let rows = vec![
        equivalent_row(
            "accept_a_wellformed_equivalent_uri/urn",
            "urn:isbn:0451450523",
        ),
        equivalent_row(
            "accept_a_wellformed_equivalent_uri/mailto",
            "mailto:someone@example.com",
        ),
        equivalent_row(
            "accept_a_wellformed_equivalent_uri/https",
            "https://example.com/n",
        ),
        equivalent_row(
            "accept_a_wellformed_equivalent_uri/unresolvable_host",
            "https://unresolvable-host.invalid/n",
        ),
        Row {
            case: "accept_a_recursive_ref_guarded_by_properties/property",
            types: vec![type_def(
                "t",
                json!({"type": "object", "properties": {"n": {"type": "integer"}, "child": {"$ref": "#"}}}),
            )],
            relations: vec![],
            data_check: Some((
                json!({"child": {"child": {"n": "x"}}}),
                pairs(&[("/child/child/n", "type")]),
            )),
        },
        Row {
            case: "accept_a_recursive_ref_guarded_by_properties/items",
            types: vec![type_def(
                "t",
                json!({"type": "object", "properties": {"list": {"type": "array", "items": {"$ref": "#"}}}}),
            )],
            relations: vec![],
            data_check: None,
        },
        Row {
            case: "accept_a_recursive_ref_guarded_by_properties/additionalProperties",
            types: vec![type_def(
                "t",
                json!({"type": "object", "additionalProperties": {"$ref": "#"}}),
            )],
            relations: vec![],
            data_check: None,
        },
        Row {
            case: "reject_non_safe_integers_in_the_schema/safe_boundary",
            types: vec![type_def(
                "t",
                json_text(
                    r#"{"type":"object","properties":{"n":{"type":"integer","maximum":9007199254740991}}}"#,
                ),
            )],
            relations: vec![],
            data_check: None,
        },
        Row {
            case: "accept_annotation_keywords_and_check_their_type",
            types: vec![type_def(
                "t",
                json!({
                    "type": "object",
                    "title": "T",
                    "description": "d",
                    "$comment": "c",
                    "default": {},
                    "examples": [{}],
                    "deprecated": true,
                    "readOnly": false,
                    "writeOnly": false
                }),
            )],
            relations: vec![],
            data_check: None,
        },
        Row {
            case: "accept_format_attachment_on_a_top_level_property_its_items_and_a_nullable_string",
            types: vec![type_def(
                "t",
                json!({
                    "type": "object",
                    "properties": {
                        "f": {"type": "string", "format": "attachment"},
                        "l": {"type": "array", "items": {"type": "string", "format": "attachment"}},
                        "n": {"type": ["string", "null"], "format": "attachment"}
                    }
                }),
            )],
            relations: vec![],
            data_check: None,
        },
        Row {
            case: "reject_a_relation_type_with_an_empty_endpoint_list/none_endpoints",
            types: vec![],
            relations: vec![relation_def("r", None, None)],
            data_check: None,
        },
        Row {
            case: "reject_a_relation_type_with_an_empty_endpoint_list/null_from",
            types: vec![],
            relations: vec![null_from],
            data_check: None,
        },
        Row {
            case: "accept_the_2020_12_schema_uri_only_at_the_root/at_root",
            types: vec![type_def(
                "t",
                json!({
                    "$schema": "https://json-schema.org/draft/2020-12/schema",
                    "type": "object"
                }),
            )],
            relations: vec![],
            data_check: None,
        },
        Row {
            case: "accept_a_type_and_a_relation_type_with_the_same_name",
            types: vec![type_def("same", json!({"type": "object"}))],
            relations: vec![relation_def("same", None, None)],
            data_check: None,
        },
        Row {
            case: "accept_a_repeated_enum_value_and_an_empty_required_list",
            types: vec![type_def(
                "t",
                json!({
                    "type": "object",
                    "properties": {"a": {"type": "string", "enum": ["x", "x"]}},
                    "required": []
                }),
            )],
            relations: vec![],
            data_check: Some((json!({"a": "x"}), pairs(&[]))),
        },
    ];

    for row in rows {
        let schema = row.types.first().map(|def| def.schema.clone());
        let result = Catalog::new(row.types, row.relations).map(|_| ());

        assert_eq!(result, Ok(()), "case {}", row.case);
        if let (Some(schema), Some((data, expected))) = (schema, row.data_check) {
            assert_eq!(violations(schema, &data), expected, "case {}", row.case);
        }
    }
}

#[test]
fn it_should_validate_data_per_the_contract_table() {
    struct Row {
        case: &'static str,
        schema: Value,
        data: Value,
        expected: Result<(), Vec<(String, String)>>,
    }
    let note_schema = support::catalog::reference_catalog()
        .type_def(&type_name("note"))
        .unwrap()
        .schema
        .clone();
    let property_names_schema = json!({
        "type": "object",
        "properties": {
            "pattern": {"type": "string"},
            "$ref": {"type": "integer"},
            "$defs": {"type": "boolean"}
        }
    });
    let escaped_refs_schema = json!({
        "type": "object",
        "properties": {
            "pa": {"$ref": "#/$defs/a~1b"},
            "pc": {"$ref": "#/$defs/c~0d"},
            "pe": {"$ref": "#/$defs/"},
            "pq": {"$ref": "#/$defs/q%22"},
            "px": {"$ref": "#/$defs/x%20y"}
        },
        "$defs": {
            "a/b": {"type": "string"},
            "c~d": {"type": "integer"},
            "": {"type": "boolean"},
            "q\"": {"type": "null"},
            "x y": {"type": "array"}
        }
    });
    let ref_siblings_schema = json!({
        "type": "object",
        "properties": {"s": {"$ref": "#/$defs/str", "maxLength": 2}},
        "$defs": {"str": {"type": "string"}}
    });
    let max_one_schema =
        json!({"type": "object", "properties": {"s": {"type": "string", "maxLength": 1}}});
    let min_two_schema =
        json!({"type": "object", "properties": {"s": {"type": "string", "minLength": 2}}});
    let attachment_schema = json!({
        "type": "object",
        "properties": {
            "f": {"type": "string", "format": "attachment"},
            "l": {"type": "array", "items": {"type": "string", "format": "attachment"}},
            "n": {"type": ["string", "null"], "format": "attachment"}
        }
    });
    let hash = "a".repeat(64);
    let mut rows = vec![
        Row {
            case: "refuse_numbers_that_are_not_safe_integers_in_data/mixed",
            schema: json!({"type": "object", "properties": {"a": {"type": "integer"}}}),
            data: json_text(r#"{"a":"x","b":0.5}"#),
            expected: Err(pairs(&[("/b", "number-not-safe-integer")])),
        },
        Row {
            case: "accept_data_that_satisfies_the_schema/empty",
            schema: note_schema.clone(),
            data: json!({}),
            expected: Ok(()),
        },
        Row {
            case: "accept_data_that_satisfies_the_schema/full",
            schema: note_schema,
            data: json!({"text": "hello", "count": 3}),
            expected: Ok(()),
        },
        Row {
            case: "treat_property_names_as_names_not_keywords/valid",
            schema: property_names_schema.clone(),
            data: json!({"pattern": "x", "$ref": 1, "$defs": true}),
            expected: Ok(()),
        },
        Row {
            case: "treat_property_names_as_names_not_keywords/invalid",
            schema: property_names_schema,
            data: json!({"pattern": 1, "$ref": "x", "$defs": 2}),
            expected: Err(pairs(&[
                ("/$defs", "type"),
                ("/$ref", "type"),
                ("/pattern", "type"),
            ])),
        },
        Row {
            case: "resolve_ref_pointers_with_escapes_and_empty_tokens/matching",
            schema: escaped_refs_schema.clone(),
            data: json!({"pa": "s", "pc": 3, "pe": true, "pq": null, "px": []}),
            expected: Ok(()),
        },
        Row {
            case: "resolve_ref_pointers_with_escapes_and_empty_tokens/swapped",
            schema: escaped_refs_schema,
            data: json!({"pa": 1, "pc": "s", "pe": 1, "pq": 1, "px": 1}),
            expected: Err(pairs(&[
                ("/pa", "type"),
                ("/pc", "type"),
                ("/pe", "type"),
                ("/pq", "type"),
                ("/px", "type"),
            ])),
        },
        Row {
            case: "evaluate_ref_siblings/too_long",
            schema: ref_siblings_schema.clone(),
            data: json!({"s": "abc"}),
            expected: Err(pairs(&[("/s", "max-length")])),
        },
        Row {
            case: "evaluate_ref_siblings/within",
            schema: ref_siblings_schema,
            data: json!({"s": "ab"}),
            expected: Ok(()),
        },
        Row {
            case: "not_look_into_all_of_for_additional_properties",
            schema: json!({
                "type": "object",
                "allOf": [{"properties": {"a": {"type": "string"}}}],
                "additionalProperties": false
            }),
            data: json!({"a": "x"}),
            expected: Err(pairs(&[("/a", "additional-properties")])),
        },
        Row {
            case: "report_a_single_violation_for_a_failing_any_of/any_of",
            schema: json!({"type": "object", "properties": {"v": {"anyOf": [{"type": "string"}, {"type": "boolean"}]}}}),
            data: json!({"v": 1}),
            expected: Err(pairs(&[("/v", "any-of")])),
        },
        Row {
            case: "report_a_single_violation_for_a_failing_any_of/one_of_none",
            schema: json!({"type": "object", "properties": {"v": {"oneOf": [{"type": "string"}, {"type": "boolean"}]}}}),
            data: json!({"v": 1}),
            expected: Err(pairs(&[("/v", "one-of")])),
        },
        Row {
            case: "report_a_single_violation_for_a_failing_any_of/one_of_two",
            schema: json!({"type": "object", "properties": {"v": {"oneOf": [{"type": "integer"}, {"minimum": 0}]}}}),
            data: json!({"v": 1}),
            expected: Err(pairs(&[("/v", "one-of")])),
        },
        Row {
            case: "count_string_length_in_code_points/emoji_within_max",
            schema: max_one_schema.clone(),
            data: json!({"s": "💩"}),
            expected: Ok(()),
        },
        Row {
            case: "count_string_length_in_code_points/two_chars_over_max",
            schema: max_one_schema,
            data: json!({"s": "ab"}),
            expected: Err(pairs(&[("/s", "max-length")])),
        },
        Row {
            case: "count_string_length_in_code_points/emoji_under_min",
            schema: min_two_schema,
            data: json!({"s": "💩"}),
            expected: Err(pairs(&[("/s", "min-length")])),
        },
        Row {
            case: "use_a_pointer_with_tilde_escapes_in_violations",
            schema: json!({"type": "object", "properties": {"a/b~c": {"type": "integer"}}}),
            data: json!({"a/b~c": "x"}),
            expected: Err(pairs(&[("/a~1b~0c", "type")])),
        },
        Row {
            case: "name_the_missing_property_in_the_required_pointer",
            schema: json!({
                "type": "object",
                "required": ["m2", "m1", "a/b~c"],
                "properties": {"o": {"type": "object", "required": ["x"]}}
            }),
            data: json!({"a/b~c": 1, "o": {}}),
            expected: Err(pairs(&[
                ("/m2", "required"),
                ("/m1", "required"),
                ("/o/x", "required"),
            ])),
        },
        Row {
            case: "refuse_data_nested_beyond_the_record_body_limit/at_limit",
            schema: json!({"type": "object"}),
            data: nested(126),
            expected: Ok(()),
        },
        Row {
            case: "refuse_data_nested_beyond_the_record_body_limit/beyond",
            schema: json!({"type": "object"}),
            data: nested(127),
            expected: Err(pairs(&[("/c".repeat(126).as_str(), "max-depth-exceeded")])),
        },
        Row {
            case: "require_a_sha256_hash_in_a_field_marked_as_attachment/valid",
            schema: attachment_schema.clone(),
            data: json!({"f": hash, "n": null}),
            expected: Ok(()),
        },
        Row {
            case: "require_a_sha256_hash_in_a_field_marked_as_attachment/too_short",
            schema: attachment_schema.clone(),
            data: json!({"f": "abc"}),
            expected: Err(pairs(&[("/f", "format")])),
        },
        Row {
            case: "require_a_sha256_hash_in_a_field_marked_as_attachment/uppercase",
            schema: attachment_schema.clone(),
            data: json!({"f": "A".repeat(64)}),
            expected: Err(pairs(&[("/f", "format")])),
        },
        Row {
            case: "require_a_sha256_hash_in_a_field_marked_as_attachment/length_63",
            schema: attachment_schema.clone(),
            data: json!({"f": "a".repeat(63)}),
            expected: Err(pairs(&[("/f", "format")])),
        },
        Row {
            case: "require_a_sha256_hash_in_a_field_marked_as_attachment/array_item",
            schema: attachment_schema.clone(),
            data: json!({"l": [hash, "bad"]}),
            expected: Err(pairs(&[("/l/1", "format")])),
        },
        Row {
            case: "require_a_sha256_hash_in_a_field_marked_as_attachment/wrong_type",
            schema: attachment_schema,
            data: json!({"f": 5}),
            expected: Err(pairs(&[("/f", "type")])),
        },
    ];
    for text in [
        "1.0",
        "1e2",
        "0.5",
        "-0",
        "-0.0",
        "9007199254740992",
        "-9007199254740992",
        "18446744073709551615",
    ] {
        rows.push(Row {
            case: "refuse_numbers_that_are_not_safe_integers_in_data/unsafe",
            schema: json!({"type": "object"}),
            data: json_text(&format!(r#"{{"a":{text}}}"#)),
            expected: Err(pairs(&[("/a", "number-not-safe-integer")])),
        });
    }
    for text in ["0", "7", "9007199254740991", "-9007199254740991"] {
        rows.push(Row {
            case: "refuse_numbers_that_are_not_safe_integers_in_data/safe",
            schema: json!({"type": "object"}),
            data: json_text(&format!(r#"{{"a":{text}}}"#)),
            expected: Ok(()),
        });
    }

    for row in rows {
        let actual = validate_result(row.schema, &row.data);

        assert_eq!(actual, row.expected, "case {} ({})", row.case, row.data);
    }
}

#[test]
fn it_should_cap_data_violations_at_50_with_a_single_marker() {
    let cases = [
        (
            "not_add_too_many_errors_at_exactly_50_violations/49",
            49usize,
            false,
        ),
        (
            "not_add_too_many_errors_at_exactly_50_violations/50",
            50usize,
            false,
        ),
        (
            "not_add_too_many_errors_at_exactly_50_violations/51",
            51usize,
            true,
        ),
        (
            "list_every_violation_with_json_pointers_up_to_50/60",
            60usize,
            true,
        ),
    ];

    for (case, wrong, marker) in cases {
        let found = violations(string_fields_schema(60), &fields_data(60, wrong));

        let listed = wrong.min(50);
        let mut expected: Vec<(String, String)> = (0..listed)
            .map(|index| (format!("/f{index:02}"), "type".to_owned()))
            .collect();
        if marker {
            expected.push((String::new(), "too-many-errors".to_owned()));
        }
        assert_eq!(found, expected, "case {case}");
    }
}
