use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use super::history::{NodeHistory, RelationHistory};
use super::validate::{CompiledSchema, REPORT_MAX, compile, detail, violation};
use crate::engine::chain::{canonical, sha256hex};
use crate::engine::limits::json_issues;
use crate::engine::model::{DEFINITION_TYPE, Policy, Version};
use crate::engine::ports::{
    DataViolation, DeclaredDefinition, Definitions, LineageKind, NodeTypeInfo, RelationTypeInfo,
    StoredRule,
};
use crate::error::{Detail, ErrorCode, HexcoreError, TOO_MANY_ERRORS};
use crate::ids::{Hash, RelationTypeName, TypeName};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypeDef {
    pub name: TypeName,
    pub schema: Value,
    #[serde(default)]
    pub requires_snapshot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equivalent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationTypeDef {
    pub name: RelationTypeName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Vec<TypeName>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Vec<TypeName>>,
    #[serde(default)]
    pub acyclic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equivalent: Option<String>,
}

#[derive(Clone)]
struct TypeEntry {
    def: TypeDef,
    info: NodeTypeInfo,
    schema: CompiledSchema,
}

#[derive(Clone)]
struct RelationEntry {
    def: RelationTypeDef,
    info: RelationTypeInfo,
}

/// Definições validadas na construção; só lê depois disso, então é `Send + Sync`.
#[derive(Clone)]
pub struct Catalog {
    types: HashMap<String, TypeEntry>,
    relations: HashMap<String, RelationEntry>,
    declared: Vec<DeclaredDefinition>,
}

const FIRST_VERSION: Version = Version { major: 1, minor: 0 };

/// URI bem formada: o `url` aceita e não há espaço nem controle (o `url` apara as pontas em silêncio).
fn is_wellformed_uri(text: &str) -> bool {
    !text.chars().any(|c| c <= ' ' || c == '\u{7f}') && Url::parse(text).is_ok()
}

fn definition_hash<T: Serialize>(def: &T) -> Result<Hash, HexcoreError> {
    let document = serde_json::to_value(def)
        .map_err(|_| HexcoreError::internal("definition cannot be serialized"))?;
    Ok(sha256hex(&canonical(&document)?))
}

fn refuse_equivalent(equivalent: Option<&str>, path: String, details: &mut Vec<Detail>) {
    if equivalent.is_some_and(|text| !is_wellformed_uri(text)) {
        details.push(detail(path, "equivalent-uri-format"));
    }
}

/// Recusas de um tipo; devolve o schema compilado quando ele está limpo.
fn refuse_type(def: &TypeDef, details: &mut Vec<Detail>) -> Option<CompiledSchema> {
    let schema_path = format!("/types/{}/schema", def.name.as_str());
    let compiled = refuse_schema(&def.schema, &schema_path, details);
    refuse_equivalent(
        def.equivalent.as_deref(),
        format!("/types/{}/equivalent", def.name.as_str()),
        details,
    );
    compiled
}

fn refuse_schema(
    schema: &Value,
    schema_path: &str,
    details: &mut Vec<Detail>,
) -> Option<CompiledSchema> {
    if !matches!(schema.get("type"), Some(Value::String(name)) if name == "object") {
        details.push(detail(schema_path.to_owned(), "root-not-object"));
        return None;
    }
    let issues = json_issues(schema, REPORT_MAX + 1);
    if !issues.is_empty() {
        details.extend(
            issues
                .into_iter()
                .map(|(pointer, code)| detail(format!("{schema_path}{pointer}"), code)),
        );
        return None;
    }
    match compile(schema) {
        Ok(compiled) => Some(compiled),
        Err(found) => {
            details.extend(found.into_iter().map(|mut problem| {
                problem.path.insert_str(0, schema_path);
                problem
            }));
            None
        }
    }
}

fn refuse_relation(def: &RelationTypeDef, details: &mut Vec<Detail>) {
    let base = format!("/relations/{}", def.name.as_str());
    for (field, list) in [("from", &def.from), ("to", &def.to)] {
        let Some(names) = list else { continue };
        let mut seen = HashSet::new();
        if names.is_empty() {
            details.push(detail(format!("{base}/{field}"), "empty-endpoint-list"));
        } else if names.iter().any(|name| !seen.insert(name.as_str())) {
            details.push(detail(format!("{base}/{field}"), "duplicate-endpoint-type"));
        }
    }
    refuse_equivalent(
        def.equivalent.as_deref(),
        format!("{base}/equivalent"),
        details,
    );
}

fn refuse_repeated_names<'n>(
    names: impl Iterator<Item = &'n str>,
    collection: &str,
    details: &mut Vec<Detail>,
) {
    let mut seen = HashSet::new();
    let mut reported = HashSet::new();
    for name in names {
        if !seen.insert(name) && reported.insert(name) {
            details.push(detail(format!("/{collection}/{name}"), "duplicate-name"));
        }
    }
}

/// An empty history has no current rule, and the engine keeps its own type name for itself.
fn refuse_history<'n>(
    collection: &str,
    names: impl Iterator<Item = Option<&'n str>>,
    details: &mut Vec<Detail>,
) {
    for (index, name) in names.enumerate() {
        match name {
            None => details.push(detail(format!("/{collection}/{index}"), "empty-history")),
            Some(DEFINITION_TYPE) => details.push(Detail::new(
                format!("/{collection}/{DEFINITION_TYPE}"),
                "reserved-type-name",
                "the name is kept for type definitions; give the type another name",
            )),
            Some(_) => {}
        }
    }
}

/// The entry of a stored node rule, when this program can read and compile it.
fn stored_type(rule: &StoredRule<'_>) -> Option<TypeEntry> {
    let def = TypeDef::deserialize(rule.definition).ok()?;
    let schema = refuse_schema(&def.schema, "", &mut Vec::new())?;
    let info = NodeTypeInfo {
        requires_snapshot: def.requires_snapshot,
        def_hash: rule.def_hash.clone(),
    };
    Some(TypeEntry { def, info, schema })
}

fn stored_relation(rule: &StoredRule<'_>) -> Option<RelationEntry> {
    let def = RelationTypeDef::deserialize(rule.definition).ok()?;
    let info = relation_info(&def, rule.def_hash.clone());
    Some(RelationEntry { def, info })
}

fn relation_info(def: &RelationTypeDef, def_hash: Hash) -> RelationTypeInfo {
    RelationTypeInfo {
        from: def.from.clone(),
        to: def.to.clone(),
        acyclic: def.acyclic,
        def_hash,
    }
}

/// Only a node type has records that can all be revised together.
fn refuse_relation_policy(histories: &[RelationHistory], details: &mut Vec<Detail>) {
    for history in histories {
        if history.policy == Policy::MovesTogether
            && let Some((_, def)) = history.versions.last()
        {
            details.push(Detail::new(
                format!("/relations/{}", def.name.as_str()),
                "policy-not-allowed",
                "a relation type cannot be moves-together; declare it grows or grows-forever",
            ));
        }
    }
}

fn declared_definitions(
    types: Vec<NodeHistory>,
    relations: Vec<RelationHistory>,
) -> Result<Vec<DeclaredDefinition>, HexcoreError> {
    let mut declared = Vec::new();
    for history in types {
        for (version, def) in &history.versions {
            declared.push(declared_definition(
                (LineageKind::Node, def.name.as_str()),
                (*version, history.policy),
                def,
            )?);
        }
    }
    for history in relations {
        for (version, def) in &history.versions {
            declared.push(declared_definition(
                (LineageKind::Relation, def.name.as_str()),
                (*version, history.policy),
                def,
            )?);
        }
    }
    // A ordenação é estável: as versões de um tipo ficam na ordem declarada.
    declared.sort_by(|a, b| {
        let rank = |found: &DeclaredDefinition| found.kind == LineageKind::Relation;
        (rank(a), &a.name).cmp(&(rank(b), &b.name))
    });
    Ok(declared)
}

fn declared_definition<T: Serialize>(
    (kind, name): (LineageKind, &str),
    (version, policy): (Version, Policy),
    def: &T,
) -> Result<DeclaredDefinition, HexcoreError> {
    let definition = serde_json::to_value(def)
        .map_err(|_| HexcoreError::internal("definition cannot be serialized"))?;
    Ok(DeclaredDefinition {
        kind,
        name: name.to_owned(),
        version,
        policy,
        def_hash: sha256hex(&canonical(&definition)?),
        definition,
    })
}

impl Catalog {
    fn type_entry(&self, name: &TypeName) -> Option<&TypeEntry> {
        self.types.get(name.as_str())
    }

    fn relation_entry(&self, name: &RelationTypeName) -> Option<&RelationEntry> {
        self.relations.get(name.as_str())
    }

    /// Every type at version 1.0, free to grow.
    pub fn new(
        types: Vec<TypeDef>,
        relations: Vec<RelationTypeDef>,
    ) -> Result<Catalog, HexcoreError> {
        let types = types
            .into_iter()
            .map(|def| NodeHistory {
                policy: Policy::Grows,
                versions: vec![(FIRST_VERSION, def)],
            })
            .collect();
        let relations = relations
            .into_iter()
            .map(|def| RelationHistory {
                policy: Policy::Grows,
                versions: vec![(FIRST_VERSION, def)],
            })
            .collect();
        Catalog::with_history(types, relations)
    }

    /// Only the current rule of each type is validated; earlier versions are stored as declared.
    pub fn with_history(
        type_histories: Vec<NodeHistory>,
        relation_histories: Vec<RelationHistory>,
    ) -> Result<Catalog, HexcoreError> {
        let mut details = Vec::new();
        refuse_history(
            "types",
            type_histories
                .iter()
                .map(|history| history.versions.last().map(|(_, def)| def.name.as_str())),
            &mut details,
        );
        refuse_history(
            "relations",
            relation_histories
                .iter()
                .map(|history| history.versions.last().map(|(_, def)| def.name.as_str())),
            &mut details,
        );
        refuse_relation_policy(&relation_histories, &mut details);
        let types: Vec<TypeDef> = type_histories
            .iter()
            .filter_map(|history| history.versions.last().map(|(_, def)| def.clone()))
            .collect();
        let relations: Vec<RelationTypeDef> = relation_histories
            .iter()
            .filter_map(|history| history.versions.last().map(|(_, def)| def.clone()))
            .collect();
        let mut schemas = Vec::with_capacity(types.len());
        refuse_repeated_names(
            types.iter().map(|def| def.name.as_str()),
            "types",
            &mut details,
        );
        refuse_repeated_names(
            relations.iter().map(|def| def.name.as_str()),
            "relations",
            &mut details,
        );
        for def in &types {
            if details.len() > REPORT_MAX {
                break;
            }
            schemas.extend(refuse_type(def, &mut details));
        }
        for def in &relations {
            if details.len() > REPORT_MAX {
                break;
            }
            refuse_relation(def, &mut details);
        }
        if !details.is_empty() {
            details.truncate(REPORT_MAX + 1);
            if details.len() > REPORT_MAX {
                details[REPORT_MAX] = detail(String::new(), TOO_MANY_ERRORS);
            }
            return Err(HexcoreError {
                code: ErrorCode::InvalidSchema,
                message: "invalid catalog definitions".to_owned(),
                details,
            });
        }

        let mut type_entries = HashMap::with_capacity(types.len());
        for (def, schema) in types.into_iter().zip(schemas) {
            let info = NodeTypeInfo {
                requires_snapshot: def.requires_snapshot,
                def_hash: definition_hash(&def)?,
            };
            type_entries.insert(
                def.name.as_str().to_owned(),
                TypeEntry { def, info, schema },
            );
        }
        let mut relation_entries = HashMap::with_capacity(relations.len());
        for def in relations {
            let info = relation_info(&def, definition_hash(&def)?);
            relation_entries.insert(def.name.as_str().to_owned(), RelationEntry { def, info });
        }
        Ok(Catalog {
            types: type_entries,
            relations: relation_entries,
            declared: declared_definitions(type_histories, relation_histories)?,
        })
    }

    /// This catalog with the rules a database holds in place of its own, and the lineage ids of
    /// the rules it cannot compile, which keep its own.
    pub(crate) fn with_stored(&self, rules: &[StoredRule<'_>]) -> (Catalog, Vec<String>) {
        let mut catalog = self.clone();
        let mut unreadable = Vec::new();
        for rule in rules {
            let name = rule.name.to_owned();
            let replaced = match rule.kind {
                LineageKind::Node => stored_type(rule).map(|entry| {
                    catalog.types.insert(name, entry);
                }),
                LineageKind::Relation => stored_relation(rule).map(|entry| {
                    catalog.relations.insert(name, entry);
                }),
            };
            if replaced.is_none() {
                unreadable.push(rule.kind.definition_id(rule.name));
            }
        }
        (catalog, unreadable)
    }

    pub fn type_def(&self, name: &TypeName) -> Option<&TypeDef> {
        self.type_entry(name).map(|entry| &entry.def)
    }

    /// Todos os tipos do catálogo, em ordem não especificada.
    pub fn type_defs(&self) -> impl Iterator<Item = &TypeDef> {
        self.types.values().map(|entry| &entry.def)
    }

    pub fn relation_type_def(&self, name: &RelationTypeName) -> Option<&RelationTypeDef> {
        self.relation_entry(name).map(|entry| &entry.def)
    }

    pub fn type_hash(&self, name: &TypeName) -> Option<&Hash> {
        self.type_entry(name).map(|entry| &entry.info.def_hash)
    }

    pub fn relation_type_hash(&self, name: &RelationTypeName) -> Option<&Hash> {
        self.relation_entry(name).map(|entry| &entry.info.def_hash)
    }

    pub fn validate_data(&self, name: &TypeName, data: &Value) -> Result<(), Vec<DataViolation>> {
        match self.type_entry(name) {
            Some(entry) => entry.schema.validate(data),
            None => Err(vec![violation(String::new(), "type-not-found")]),
        }
    }
}

impl Definitions for Catalog {
    fn node_type(&self, name: &TypeName) -> Option<&NodeTypeInfo> {
        self.type_entry(name).map(|entry| &entry.info)
    }

    fn relation_type(&self, name: &RelationTypeName) -> Option<&RelationTypeInfo> {
        self.relation_entry(name).map(|entry| &entry.info)
    }

    fn validate_data(&self, name: &TypeName, data: &Value) -> Result<(), Vec<DataViolation>> {
        Catalog::validate_data(self, name, data)
    }

    fn declared(&self) -> &[DeclaredDefinition] {
        &self.declared
    }

    fn is_readable(&self, kind: LineageKind, definition: &Value) -> bool {
        match kind {
            LineageKind::Node => TypeDef::deserialize(definition).is_ok(),
            LineageKind::Relation => RelationTypeDef::deserialize(definition).is_ok(),
        }
    }

    fn replacing(&self, rules: &[StoredRule<'_>]) -> (Box<dyn Definitions>, Vec<String>) {
        let (catalog, unreadable) = self.with_stored(rules);
        (Box::new(catalog), unreadable)
    }
}
