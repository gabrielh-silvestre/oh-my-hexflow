use hexcore::{Catalog, NodeHistory, Policy, RelationTypeDef, TypeDef, TypeName, Version};
use serde::Deserialize;
use serde_json::{Value, json};

// Catálogo de referência das tabelas da seção 5 e da tabela de mutações: `note` (sem snapshot),
// `strict-note` (`requires_snapshot`), `task`, a relation `after` (`acyclic`, qualquer extremo) e
// `owned-by` (só de `task` para `note`). `note` não fecha `additionalProperties`: os testes de
// filtro gravam campos livres em `data`.
const REFERENCE: &str = r#"{
  "types": [
    {
      "name": "note",
      "schema": {
        "type": "object",
        "properties": {
          "text": {"type": "string", "maxLength": 200},
          "count": {"type": "integer", "minimum": 0}
        }
      }
    },
    {
      "name": "strict-note",
      "schema": {
        "type": "object",
        "properties": {
          "text": {"type": "string", "maxLength": 200}
        }
      },
      "requires_snapshot": true
    },
    {
      "name": "task",
      "schema": {"type": "object"}
    }
  ],
  "relations": [
    {"name": "after", "acyclic": true},
    {"name": "owned-by", "from": ["task"], "to": ["note"]}
  ]
}"#;

#[derive(Deserialize)]
struct Reference {
    types: Vec<TypeDef>,
    relations: Vec<RelationTypeDef>,
}

pub fn reference_catalog() -> Catalog {
    let reference: Reference =
        serde_json::from_str(REFERENCE).expect("the embedded reference definitions are valid JSON");

    Catalog::new(reference.types, reference.relations)
        .expect("the reference definitions are accepted by the catalog")
}

/// Catálogo local só com os tipos dados (nome e schema), sem relation types nem `requires_snapshot`.
pub fn catalog_of(types: Vec<(&str, Value)>) -> Catalog {
    let types = types
        .into_iter()
        .map(|(name, schema)| TypeDef {
            name: TypeName::parse(name).expect("valid type name"),
            schema,
            requires_snapshot: false,
            equivalent: None,
        })
        .collect();

    Catalog::new(types, Vec::new()).expect("the local definitions are accepted by the catalog")
}

/// `note` fechado em que cada lista de campos opcionais de texto é uma versão: a primeira é a 1.0.
pub fn note_history(versions: &[&str]) -> Catalog {
    let versions = (1..=versions.len())
        .map(|count| {
            let properties: serde_json::Map<String, Value> = versions[..count]
                .iter()
                .map(|field| ((*field).to_owned(), json!({"type": "string"})))
                .collect();
            let version = Version {
                major: 1,
                minor: u32::try_from(count - 1).expect("few versions"),
            };
            let rule = TypeDef {
                name: TypeName::parse("note").expect("valid type name"),
                schema: json!({
                    "type": "object",
                    "additionalProperties": false,
                    "properties": properties,
                }),
                requires_snapshot: false,
                equivalent: None,
            };

            (version, rule)
        })
        .collect();
    let history = NodeHistory {
        policy: Policy::Grows,
        versions,
    };

    Catalog::with_history(vec![history], Vec::new()).expect("the history is accepted")
}
