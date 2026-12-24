use hexcore::{
    AppendItem, AppendRequest, ItemBody, NodeView, RelationQuery, RelationTypeName, RelationView,
    SemanticId,
};
use serde_json::{Value, json};

use super::action::Caller;
use super::engine::{Engine, bounded_text, parse_at};
use super::error::AppError;
use crate::extensions::model::ExtensionKind;
use crate::guideline_axes::{FORCE_RETIRED, force_of};

const SUPERSEDES: &str = "supersedes";

impl Engine<'_> {
    pub(super) fn guideline_retire(
        &mut self,
        caller: &Caller,
        guideline: &str,
        by: Option<&str>,
        reason: Option<&str>,
    ) -> Result<Value, AppError> {
        let id = parse_at(SemanticId::parse, guideline, "/id")?;
        let node = self
            .current_guideline(&id)?
            .ok_or_else(|| AppError::guideline_not_found("/id"))?;
        if force_of(&node.data) == FORCE_RETIRED {
            return Err(AppError::guideline_retired("/id"));
        }
        let reason = reason.ok_or_else(|| AppError::retirement_reason_required("/reason"))?;
        bounded_text(reason, "/reason")?;
        let successor = by.map(|by| self.successor(&id, by)).transpose()?;

        let mut items = Vec::with_capacity(2);
        if let Some(successor) = &successor {
            items.push(AppendItem {
                body: ItemBody::Relation {
                    relation_type: parse_at(RelationTypeName::parse, SUPERSEDES, "/by")?,
                    from: successor.clone(),
                    to: id.clone(),
                },
                base: None,
                snapshot: None,
                external_id: None,
            });
        }
        let mut data = node.data.clone();
        data["force"] = json!(FORCE_RETIRED);
        data["retirement_reason"] = json!(reason);
        items.push(AppendItem {
            body: ItemBody::Node {
                id: node.id.clone(),
                type_name: node.type_name,
                data,
            },
            base: Some(node.record_id),
            snapshot: None,
            external_id: None,
        });
        let request = AppendRequest {
            tenant: self.tenant.clone(),
            author: Caller::guideline_retirer(caller.agent).author(),
            key: None,
            items,
        };
        self.omhl
            .append(&request)
            .map_err(|error| AppError::from(error).into_supersedes_cycle("/by"))?;

        let mut value = json!({ "retired": id, "superseded_by": successor, "reason": reason });
        if successor.is_none() {
            value["warnings"] = json!([{
                "code": "retired-without-destination",
                "message": "nothing took the place of the guideline",
            }]);
        }

        Ok(value)
    }

    pub(super) fn current_supersedes(
        &mut self,
        from: Option<&SemanticId>,
        to: Option<&SemanticId>,
    ) -> Result<Vec<RelationView>, AppError> {
        let query = RelationQuery {
            relation_type: Some(RelationTypeName::parse(SUPERSEDES)?),
            from: from.cloned(),
            to: to.cloned(),
            include_retired: false,
        };

        Ok(self.omhl.relations(&self.tenant, &query)?)
    }

    fn current_guideline(&mut self, id: &SemanticId) -> Result<Option<NodeView>, AppError> {
        Ok(self.omhl.get(&self.tenant, id)?.filter(|node| {
            node.type_name.as_str() == ExtensionKind::Guideline.type_name()
                && id
                    .as_str()
                    .starts_with(ExtensionKind::Guideline.id_prefix())
        }))
    }

    fn successor(&mut self, retired: &SemanticId, by: &str) -> Result<SemanticId, AppError> {
        let successor = parse_at(SemanticId::parse, by, "/by")?;
        if &successor == retired {
            return Err(AppError::successor_is_self("/by"));
        }
        let current = match self.current_guideline(&successor)? {
            Some(node) => force_of(&node.data) != FORCE_RETIRED,
            None => self.current_check(&successor)?.is_some(),
        };

        match current {
            true => Ok(successor),
            false => Err(AppError::successor_not_current("/by")),
        }
    }
}
