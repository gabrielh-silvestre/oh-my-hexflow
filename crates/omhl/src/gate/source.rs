use hexcore::{
    ChainHead, Hexcore, ListFilter, NodeView, PageRequest, RelationQuery, RelationTypeName,
    RelationView, TenantId,
};

use super::GateSource;
use crate::error::OmhlError;

pub struct HexcoreSource<'a, 'd> {
    hexcore: &'a mut Hexcore<'d>,
    page_size: u32,
}

impl<'a, 'd> HexcoreSource<'a, 'd> {
    pub fn new(hexcore: &'a mut Hexcore<'d>, page_size: u32) -> HexcoreSource<'a, 'd> {
        HexcoreSource { hexcore, page_size }
    }
}

impl GateSource for HexcoreSource<'_, '_> {
    fn chain_head(&mut self, tenant: &TenantId) -> Result<ChainHead, OmhlError> {
        Ok(self.hexcore.chain_head(tenant)?)
    }

    fn nodes(
        &mut self,
        tenant: &TenantId,
        filter: &ListFilter,
    ) -> Result<Vec<NodeView>, OmhlError> {
        let mut nodes = Vec::new();
        let mut after_seq = None;
        loop {
            let request = PageRequest {
                limit: self.page_size,
                after_seq,
            };
            let page = self.hexcore.list(tenant, filter, &request)?;
            nodes.extend(page.items);
            match page.next_after_seq {
                Some(next) => after_seq = Some(next),
                None => return Ok(nodes),
            }
        }
    }

    fn relations(
        &mut self,
        tenant: &TenantId,
        relation_type: &RelationTypeName,
    ) -> Result<Vec<RelationView>, OmhlError> {
        let query = RelationQuery {
            relation_type: Some(relation_type.clone()),
            from: None,
            to: None,
            include_retired: false,
        };

        Ok(self.hexcore.relations(tenant, &query)?)
    }

    fn loader_guideline(
        &mut self,
        tenant: &TenantId,
        id: &hexcore::SemanticId,
        data: &serde_json::Value,
    ) -> Result<bool, crate::error::OmhlError> {
        crate::loader_guideline::is_loader_guideline(self.hexcore, tenant, id, data)
    }
}
