use hexcore::{FieldName, ListFilter, PageRequest, Scalar, TypeName};
use hexlog::premise::{lacks_late_mark, validate_origin_unchanged};

use super::append::{Guard, NodeItem};
use crate::error::{OmhlError, RuleCode};

const ORIGIN: &str = "body/data/origin";

impl Guard<'_, '_> {
    pub(super) fn check_origin(&mut self, node: &NodeItem<'_>) -> Result<(), OmhlError> {
        let current = match node.base {
            Some(_) => self.hexcore.get(self.tenant, node.id)?,
            None => None,
        };
        let current = current.as_ref().map(|view| &view.data);
        if let Some(current) = current {
            validate_origin_unchanged(node.data, current)
                .map_err(|refusal| node.refused(&refusal))?;
        }
        if lacks_late_mark(node.data, current) && self.work_item_has_decision(node)? {
            return Err(node.error(RuleCode::OriginRequired, ORIGIN));
        }

        Ok(())
    }

    /// Conta o lote (o `list` só vê o que já foi gravado) e só a `decision` vigente.
    fn work_item_has_decision(&mut self, node: &NodeItem<'_>) -> Result<bool, OmhlError> {
        let Some(work_item) = node.field("work_item") else {
            return Ok(false);
        };
        if self.batch_decision_work_items.contains(work_item) {
            return Ok(true);
        }
        let filter = ListFilter {
            type_name: Some(TypeName::parse("decision")?),
            id_prefix: None,
            snapshot: None,
            where_eq: vec![(
                FieldName::parse("work_item")?,
                Scalar::Str(work_item.to_owned()),
            )],
        };
        let first = PageRequest {
            limit: 1,
            after_seq: None,
        };

        Ok(!self
            .hexcore
            .list(self.tenant, &filter, &first)?
            .items
            .is_empty())
    }
}
