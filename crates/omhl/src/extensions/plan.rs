use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::model::{Extension, ExtensionIssue, ExtensionKind};
use crate::guideline_axes::{FORCE_RETIRED, force_of};

pub(crate) const LOADER_CLIENT: &str = "loader";
const CHECK_TYPE: &str = "check";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingNode {
    pub id: String,
    pub type_name: String,
    pub data: Value,
    pub record_id: String,
    pub retired: bool,
    pub author_client: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingRelation {
    pub from: String,
    pub to: String,
    pub retired: bool,
    pub author_client: String,
}

pub struct PlanInput<'a> {
    pub extensions: &'a [Extension],
    pub existing_nodes: &'a [ExistingNode],
    pub existing_relations: &'a [ExistingRelation],
    pub existing_rests_on: &'a [ExistingRelation],
    pub native_check_ids: &'a [String],
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlannedChange {
    CreateNode {
        id: String,
        type_name: String,
        data: Value,
        path: String,
    },
    ReviseNode {
        id: String,
        type_name: String,
        data: Value,
        base: String,
        path: String,
    },
    CreateRelation {
        from: String,
        to: String,
        path: String,
    },
    CreateRestsOn {
        from: String,
        to: String,
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub id: String,
    pub code: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub changes: Vec<PlannedChange>,
    pub unchanged: Vec<String>,
    pub skipped: Vec<Skipped>,
    pub orphans: Vec<String>,
    pub orphan_relations: Vec<(String, String)>,
    pub orphan_rests_on: Vec<(String, String)>,
    pub warnings: Vec<ExtensionIssue>,
}

enum Target {
    Live,
    Retired,
    Unknown,
}

struct Context<'a> {
    nodes: HashMap<&'a str, &'a ExistingNode>,
    /// Declared id mapped to "the file is skipped because the store retired it".
    declared: HashMap<&'a str, bool>,
    natives: &'a [String],
    live: HashSet<(&'a str, &'a str)>,
    retired: HashSet<(&'a str, &'a str)>,
    rests_on_live: HashSet<(&'a str, &'a str)>,
    rests_on_retired: HashSet<(&'a str, &'a str)>,
}

pub fn plan(input: &PlanInput) -> Result<Plan, Vec<ExtensionIssue>> {
    plan_with_loader_guideline_ids(input, None)
}

pub fn plan_with_loader_guideline_ids(
    input: &PlanInput,
    loader_guideline_ids: Option<&HashSet<String>>,
) -> Result<Plan, Vec<ExtensionIssue>> {
    let mut extensions: Vec<&Extension> = input.extensions.iter().collect();
    extensions.sort_by(|a, b| a.id.cmp(&b.id));
    let nodes: HashMap<&str, &ExistingNode> = input
        .existing_nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();

    let mut plan = Plan::default();
    let mut declared = HashMap::new();
    for extension in &extensions {
        let skipped = plan_node(
            extension,
            nodes.get(extension.id.as_str()).copied(),
            &mut plan,
        );
        declared.insert(extension.id.as_str(), skipped);
    }
    let context = Context {
        nodes,
        declared,
        natives: input.native_check_ids,
        live: relation_pairs(input.existing_relations, false),
        retired: relation_pairs(input.existing_relations, true),
        rests_on_live: relation_pairs(input.existing_rests_on, false),
        rests_on_retired: relation_pairs(input.existing_rests_on, true),
    };

    plan_relations(&extensions, &context, &mut plan)?;
    plan.orphans = orphan_nodes(
        input.existing_nodes,
        &context.declared,
        loader_guideline_ids,
    );
    plan.orphan_relations = orphan_relations(&extensions, input.existing_relations, |e| &e.after);
    plan.orphan_rests_on = orphan_relations(&extensions, input.existing_rests_on, |e| &e.rests_on);
    plan.warnings
        .sort_by(|a, b| (&a.path, &a.message).cmp(&(&b.path, &b.message)));
    Ok(plan)
}

fn plan_node(extension: &Extension, existing: Option<&ExistingNode>, plan: &mut Plan) -> bool {
    let id = extension.id.clone();
    match existing {
        None => plan.changes.push(PlannedChange::CreateNode {
            id,
            type_name: extension.kind.type_name().to_owned(),
            data: extension.data.clone(),
            path: extension.path.clone(),
        }),
        Some(node) if node.retired || guideline_force_retired(node) => {
            plan.skipped.push(Skipped {
                id,
                code: "extension-retired",
            });
            return true;
        }
        Some(node) => {
            let mut data = extension.data.clone();
            if extension.kind == ExtensionKind::Guideline {
                preserve_guideline_axes(&mut data, &node.data);
            }
            if data == node.data {
                plan.unchanged.push(id);
            } else {
                plan.changes.push(PlannedChange::ReviseNode {
                    id,
                    type_name: extension.kind.type_name().to_owned(),
                    data,
                    base: node.record_id.clone(),
                    path: extension.path.clone(),
                });
            }
        }
    }
    false
}

fn orphan_candidate(node: &ExistingNode, loader_guideline_ids: Option<&HashSet<String>>) -> bool {
    match node.type_name.as_str() {
        CHECK_TYPE => node.author_client == LOADER_CLIENT,
        kind if kind == ExtensionKind::Guideline.type_name() => {
            force_of(&node.data) != FORCE_RETIRED
                && loader_guideline_ids
                    .map(|ids| ids.contains(&node.id))
                    .unwrap_or(node.author_client == LOADER_CLIENT)
        }
        _ => false,
    }
}

fn guideline_force_retired(node: &ExistingNode) -> bool {
    node.type_name == ExtensionKind::Guideline.type_name() && force_of(&node.data) == FORCE_RETIRED
}

fn preserve_guideline_axes(data: &mut Value, stored: &Value) {
    let Some(obj) = data.as_object_mut() else {
        return;
    };
    for key in ["force", "transposition", "transposition_confirmed_by"] {
        match stored.get(key) {
            Some(value) => {
                obj.insert(key.to_owned(), value.clone());
            }
            None => {
                obj.remove(key);
            }
        }
    }
}

fn declared_target(id: &str, context: &Context) -> Option<Target> {
    context.declared.get(id).map(|&skipped| {
        if skipped {
            Target::Retired
        } else {
            Target::Live
        }
    })
}

fn resolve_guideline_target(id: &str, context: &Context) -> Target {
    if let Some(target) = declared_target(id, context) {
        return target;
    }
    match context.nodes.get(id) {
        Some(node) if node.type_name == ExtensionKind::Guideline.type_name() => {
            if node.retired || guideline_force_retired(node) {
                Target::Retired
            } else {
                Target::Live
            }
        }
        _ => Target::Unknown,
    }
}

fn resolve_target(id: &str, context: &Context) -> Target {
    if let Some(target) = declared_target(id, context) {
        return target;
    }
    if context.natives.iter().any(|native| native == id) {
        return Target::Live;
    }
    match context.nodes.get(id) {
        Some(node) if node.type_name == CHECK_TYPE && node.retired => Target::Retired,
        Some(node) if node.type_name == CHECK_TYPE => Target::Live,
        _ => Target::Unknown,
    }
}

fn plan_relations(
    extensions: &[&Extension],
    context: &Context,
    plan: &mut Plan,
) -> Result<(), Vec<ExtensionIssue>> {
    let mut creations: Vec<(&str, &str, &str)> = Vec::new();
    let mut rests_on_creations: Vec<(&str, &str, &str)> = Vec::new();
    let mut errors = Vec::new();

    for extension in extensions
        .iter()
        .filter(|e| !context.declared[e.id.as_str()])
    {
        plan_after_targets(extension, context, plan, &mut creations, &mut errors);
        plan_rests_on_targets(
            extension,
            context,
            plan,
            &mut rests_on_creations,
            &mut errors,
        );
    }

    if !errors.is_empty() {
        errors.sort_by(|a, b| (&a.path, &a.message).cmp(&(&b.path, &b.message)));
        return Err(errors);
    }
    push_relation_creations(creations, plan, |from, to, path| {
        PlannedChange::CreateRelation { from, to, path }
    });
    push_relation_creations(rests_on_creations, plan, |from, to, path| {
        PlannedChange::CreateRestsOn { from, to, path }
    });
    Ok(())
}

fn plan_after_targets<'e>(
    extension: &'e Extension,
    context: &Context,
    plan: &mut Plan,
    creations: &mut Vec<(&'e str, &'e str, &'e str)>,
    errors: &mut Vec<ExtensionIssue>,
) {
    for target in &extension.after {
        let pair = (extension.id.as_str(), target.as_str());
        let issue = |code, message| ExtensionIssue {
            path: extension.path.clone(),
            code,
            message,
            next_step: None,
        };
        match resolve_target(target, context) {
            Target::Unknown => errors.push(issue(
                "unknown-after-target",
                format!("{} is not declared, native or live in the store", target),
            )),
            Target::Retired => plan.warnings.push(issue(
                "after-target-retired",
                format!("{} is retired; no relation planned", target),
            )),
            Target::Live if context.live.contains(&pair) => {}
            Target::Live if context.retired.contains(&pair) => plan.warnings.push(issue(
                "relation-retired",
                format!("the relation to {} is retired; no relation planned", target),
            )),
            Target::Live => creations.push((pair.0, pair.1, extension.path.as_str())),
        }
    }
}

fn plan_rests_on_targets<'e>(
    extension: &'e Extension,
    context: &Context,
    plan: &mut Plan,
    creations: &mut Vec<(&'e str, &'e str, &'e str)>,
    errors: &mut Vec<ExtensionIssue>,
) {
    for target in &extension.rests_on {
        let pair = (extension.id.as_str(), target.as_str());
        let issue = |code, message| ExtensionIssue {
            path: extension.path.clone(),
            code,
            message,
            next_step: None,
        };
        match resolve_guideline_target(target, context) {
            Target::Unknown => errors.push(issue(
                "unknown-rests-on-target",
                format!("{target} is not declared or live as a guideline in the store"),
            )),
            Target::Retired => plan.warnings.push(issue(
                "rests-on-target-retired",
                format!("{target} is retired; no relation planned"),
            )),
            Target::Live if context.rests_on_live.contains(&pair) => {}
            Target::Live if context.rests_on_retired.contains(&pair) => plan.warnings.push(issue(
                "relation-retired",
                format!("the relation to {target} is retired; no relation planned"),
            )),
            Target::Live => creations.push((pair.0, pair.1, extension.path.as_str())),
        }
    }
}

fn push_relation_creations(
    mut creations: Vec<(&str, &str, &str)>,
    plan: &mut Plan,
    build: impl Fn(String, String, String) -> PlannedChange,
) {
    creations.sort();
    creations.dedup_by_key(|(from, to, _)| (*from, *to));
    plan.changes.extend(
        creations
            .into_iter()
            .map(|(from, to, path)| build(from.to_owned(), to.to_owned(), path.to_owned())),
    );
}

fn relation_pairs(relations: &[ExistingRelation], retired: bool) -> HashSet<(&str, &str)> {
    relations
        .iter()
        .filter(|relation| relation.retired == retired)
        .map(|relation| (relation.from.as_str(), relation.to.as_str()))
        .collect()
}

fn orphan_nodes(
    nodes: &[ExistingNode],
    declared: &HashMap<&str, bool>,
    loader_guideline_ids: Option<&HashSet<String>>,
) -> Vec<String> {
    let mut orphans: Vec<String> = nodes
        .iter()
        .filter(|node| !node.retired && !declared.contains_key(node.id.as_str()))
        .filter(|node| orphan_candidate(node, loader_guideline_ids))
        .map(|node| node.id.clone())
        .collect();
    orphans.sort();
    orphans
}

fn orphan_relations(
    extensions: &[&Extension],
    relations: &[ExistingRelation],
    targets: impl Fn(&Extension) -> &Vec<String>,
) -> Vec<(String, String)> {
    let declared: HashSet<(&str, &str)> = extensions
        .iter()
        .flat_map(|e| targets(e).iter().map(|to| (e.id.as_str(), to.as_str())))
        .collect();
    let mut orphans: Vec<(String, String)> = relations
        .iter()
        .filter(|relation| !relation.retired && relation.author_client == LOADER_CLIENT)
        .filter(|relation| !declared.contains(&(relation.from.as_str(), relation.to.as_str())))
        .map(|relation| (relation.from.clone(), relation.to.clone()))
        .collect();
    orphans.sort();
    orphans
}

#[cfg(test)]
mod tests;
