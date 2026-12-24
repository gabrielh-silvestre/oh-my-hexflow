use std::collections::{HashMap, HashSet, VecDeque};

use hexcore::{ChainHead, NodeView};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Division {
    pub branch: String,
    pub children: Vec<DivisionChild>,
    pub approved: bool,
    pub amendment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DivisionChild {
    pub id: String,
    pub title: String,
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChildState {
    Reserved,
    Open,
    Delivered,
    FailedDelivery,
    Abandoned,
}

impl ChildState {
    pub fn fulfills_dependency(self) -> bool {
        matches!(self, Self::Delivered | Self::FailedDelivery)
    }
}

#[derive(Debug, Clone)]
pub struct Nesting {
    pub head: ChainHead,
    nodes: HashMap<String, IndexedWorkItem>,
    parents: HashMap<String, String>,
}

#[derive(Debug, Clone)]
struct IndexedWorkItem {
    view: NodeView,
    state: ChildState,
    division: Option<Division>,
}

impl Nesting {
    pub fn from_nodes(head: ChainHead, work_items: Vec<NodeView>) -> Self {
        let mut nodes = HashMap::with_capacity(work_items.len());
        let mut parents = HashMap::new();

        for view in work_items {
            let id = view.id.as_str().to_owned();
            let state = classify_state(&view.data);
            let division = decode_division(&view.data);
            if let Some(div) = &division {
                for child in &div.children {
                    parents.insert(child.id.clone(), id.clone());
                }
            }
            nodes.insert(
                id,
                IndexedWorkItem {
                    view,
                    state,
                    division,
                },
            );
        }

        Self {
            head,
            nodes,
            parents,
        }
    }

    pub fn node(&self, id: &str) -> Option<&NodeView> {
        self.nodes.get(id).map(|item| &item.view)
    }

    pub fn division(&self, id: &str) -> Option<&Division> {
        self.nodes.get(id).and_then(|item| item.division.as_ref())
    }

    pub fn parent(&self, id: &str) -> Option<&str> {
        self.parents.get(id).map(String::as_str)
    }

    pub fn ancestor_chain<'a>(&'a self, id: &'a str) -> Vec<&'a str> {
        let mut chain = Vec::new();
        let mut seen = HashSet::new();
        let mut current = Some(id);
        while let Some(item_id) = current {
            if !seen.insert(item_id) {
                break;
            }
            chain.push(item_id);
            current = self.parent(item_id);
        }
        chain
    }

    pub fn state(&self, id: &str) -> ChildState {
        self.nodes
            .get(id)
            .map_or(ChildState::Reserved, |item| item.state)
    }

    pub fn waits_for(&self, id: &str) -> Vec<&str> {
        let Some(parent_id) = self.parent(id) else {
            return Vec::new();
        };
        let Some(division) = self.division(parent_id) else {
            return Vec::new();
        };
        let Some(child) = division.children.iter().find(|c| c.id == id) else {
            return Vec::new();
        };
        child
            .depends_on
            .iter()
            .map(String::as_str)
            .filter(|dep| !self.state(dep).fulfills_dependency())
            .collect()
    }

    pub fn open_descendants(&self, id: &str) -> Vec<&str> {
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        seen.insert(id);
        let mut queue = VecDeque::new();
        if let Some(division) = self.division(id) {
            for child in &division.children {
                queue.push_back(child.id.as_str());
            }
        }
        while let Some(child_id) = queue.pop_front() {
            if !seen.insert(child_id) {
                continue;
            }
            if self.state(child_id) == ChildState::Open {
                result.push(child_id);
            }
            if let Some(division) = self.division(child_id) {
                for grand in &division.children {
                    queue.push_back(grand.id.as_str());
                }
            }
        }
        result
    }

    pub fn delivery_target(&self, id: &str) -> Option<&str> {
        let parent_id = self.parent(id)?;
        let division = self.division(parent_id)?;
        Some(division.branch.as_str())
    }

    pub fn top_parents(&self) -> Vec<&str> {
        let mut result: Vec<&str> = self
            .nodes
            .iter()
            .filter(|(id, item)| item.division.is_some() && self.parent(id).is_none())
            .map(|(id, _)| id.as_str())
            .collect();
        result.sort_unstable();
        result
    }

    pub fn waited_by(&self, id: &str) -> Vec<&str> {
        let Some(parent_id) = self.parent(id) else {
            return Vec::new();
        };
        let Some(division) = self.division(parent_id) else {
            return Vec::new();
        };
        division
            .children
            .iter()
            .map(|child| child.id.as_str())
            .filter(|child_id| self.waits_for(child_id).contains(&id))
            .collect()
    }
}

pub fn decode_division(data: &Value) -> Option<Division> {
    let div = data.get("division")?.as_object()?;
    let branch = div.get("branch")?.as_str()?.to_owned();
    let raw_children = div.get("children")?.as_array()?;
    let mut children = Vec::with_capacity(raw_children.len());
    for entry in raw_children {
        let obj = entry.as_object()?;
        let id = obj.get("id")?.as_str()?.to_owned();
        let title = obj.get("title")?.as_str()?.to_owned();
        let depends_on = obj
            .get("depends_on")?
            .as_array()?
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect();
        children.push(DivisionChild {
            id,
            title,
            depends_on,
        });
    }
    let amendment = div
        .get("amendment")
        .and_then(|value| value.as_str())
        .map(str::to_owned);
    let has_confirmed_by = div.get("confirmed_by").is_some_and(|v| !v.is_null());
    let approved = has_confirmed_by || amendment.is_some();

    Some(Division {
        branch,
        children,
        approved,
        amendment,
    })
}

fn classify_state(data: &Value) -> ChildState {
    if data.get("status").and_then(Value::as_str) != Some("closed") {
        return ChildState::Open;
    }
    if data.get("abandonment").is_some_and(|v| !v.is_null()) {
        return ChildState::Abandoned;
    }
    if data.get("delivery_failure").is_some_and(|v| !v.is_null()) {
        return ChildState::FailedDelivery;
    }
    ChildState::Delivered
}
