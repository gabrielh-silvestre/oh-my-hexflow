use crate::catalog::types::{RelationTypeDef, TypeDef};
use crate::engine::model::{Policy, Version};

/// Every version of the rule of a node type, oldest first; the last one is the current rule.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeHistory {
    pub policy: Policy,
    pub versions: Vec<(Version, TypeDef)>,
}

/// Every version of the rule of a relation type, oldest first; the last one is the current rule.
#[derive(Debug, Clone, PartialEq)]
pub struct RelationHistory {
    pub policy: Policy,
    pub versions: Vec<(Version, RelationTypeDef)>,
}
