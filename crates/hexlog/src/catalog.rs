use hexcore::{HexcoreError, NodeHistory, RelationHistory, TypeDef, TypeName, read_histories};
use serde_json::json;

pub const PREMISE_NAMESPACE: &str = "premises";
pub const GUIDELINE_NAMESPACE: &str = "guidelines";
pub const GAP_NAMESPACE: &str = "gaps";
pub const FACT_NAMESPACE: &str = "facts";
pub const DECISION_REVIEW_NAMESPACE: &str = "decision-reviews";
pub const RESTS_ON_RELATION: &str = "rests-on";

const SOURCE: &str = include_str!("catalog.json");
const TYPES_WITH_CONTEXT: [&str; 5] = ["premise", "decision", "gap", "fact", "decision-review"];
const TYPES_REQUIRING_CONTEXT: [&str; 2] = ["fact", "decision-review"];
const SUPERSEDES_RELATION: &str = "supersedes";

/// What the layer above names, because this crate does not know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallerTerms {
    /// Field that holds the context of a record; it is stored and never interpreted.
    pub context_field: &'static str,
    /// Types of the caller that may also supersede a guideline.
    pub guideline_successors: &'static [&'static str],
}

/// Namespace que o id de um node deve ter, por tipo.
pub fn namespace_of(type_name: &str) -> Option<&'static str> {
    match type_name {
        "guideline" => Some(GUIDELINE_NAMESPACE),
        "premise" => Some(PREMISE_NAMESPACE),
        "decision" => Some("decisions"),
        "gap" => Some(GAP_NAMESPACE),
        "fact" => Some(FACT_NAMESPACE),
        "decision-review" => Some(DECISION_REVIEW_NAMESPACE),
        _ => None,
    }
}

/// Every version of the types and relations of this crate, completed with the terms of the caller.
pub fn histories(
    terms: &CallerTerms,
) -> Result<(Vec<NodeHistory>, Vec<RelationHistory>), HexcoreError> {
    let (mut types, mut relations) = read_histories(SOURCE)?;
    for (_, definition) in types.iter_mut().flat_map(|history| &mut history.versions) {
        if TYPES_WITH_CONTEXT.contains(&definition.name.as_str()) {
            add_context(definition, terms.context_field);
        }
    }
    // A ordem da lista entra no fingerprint: os tipos de quem usa vêm sempre depois.
    let successors = terms
        .guideline_successors
        .iter()
        .map(|name| TypeName::parse(name))
        .collect::<Result<Vec<_>, _>>()?;
    for (_, definition) in relations
        .iter_mut()
        .flat_map(|history| &mut history.versions)
    {
        if definition.name.as_str() == SUPERSEDES_RELATION
            && let Some(from) = &mut definition.from
        {
            from.extend_from_slice(&successors);
        }
    }

    Ok((types, relations))
}

fn add_context(definition: &mut TypeDef, field: &str) {
    definition.schema["properties"][field] =
        json!({"type": "string", "minLength": 1, "maxLength": 200});
    if TYPES_REQUIRING_CONTEXT.contains(&definition.name.as_str())
        && let Some(required) = definition.schema["required"].as_array_mut()
    {
        required.push(json!(field));
    }
}
