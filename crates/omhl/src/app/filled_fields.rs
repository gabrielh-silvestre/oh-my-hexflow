use hexcore::{AppendRequest, ItemBody, SemanticId};
use serde_json::{Value, json};

use super::engine::Engine;
use super::error::AppError;
use crate::error::{OmhlError, RuleCode};
use crate::graphs::HEXLOG_TERMS;
use crate::ports::sources::head_commit;

const HEAD_COMMIT: &str = "head_commit";
const JUDGED: &str = "judged";

impl Engine<'_> {
    /// Fills, in the request itself, the fields a caller may not choose.
    pub(super) fn fill_recorded_fields(
        &mut self,
        parsed: &mut AppendRequest,
    ) -> Result<(), AppError> {
        let context = HEXLOG_TERMS.context_field;
        let mut head = None;
        for (index, item) in parsed.items.iter_mut().enumerate() {
            let ItemBody::Node {
                type_name, data, ..
            } = &mut item.body
            else {
                continue;
            };
            let Some(fields) = data.as_object_mut() else {
                continue;
            };
            let filled: &[&str] = match type_name.as_str() {
                "fact" => &[HEAD_COMMIT],
                "decision-review" => &[JUDGED, context],
                _ => continue,
            };
            if let Some(field) = filled.iter().find(|field| fields.contains_key(**field)) {
                let pointer = format!("/items/{index}/body/data/{field}");
                return Err(OmhlError::rule(RuleCode::FieldSetByOmhl, &pointer).into());
            }
            if type_name.as_str() == "fact" {
                if head.is_none() {
                    head = Some(self.project_head()?);
                }
                if let Some(Some(commit)) = &head {
                    fields.insert(HEAD_COMMIT.to_owned(), json!(commit));
                }
                continue;
            }
            // Without a decision to read, the guard refuses the item with its own reason.
            let Some(id) = fields
                .get("decision")
                .and_then(Value::as_str)
                .and_then(|raw| SemanticId::parse(raw).ok())
            else {
                continue;
            };
            let Some(decision) = self.omhl.get(&self.tenant, &id)? else {
                continue;
            };
            fields.insert(JUDGED.to_owned(), json!(decision.record_id));
            if let Some(value) = decision.data.get(context) {
                fields.insert(context.to_owned(), value.clone());
            }
        }

        Ok(())
    }

    fn project_head(&self) -> Result<Option<String>, AppError> {
        let Some(root) = self.project_root.as_deref() else {
            return Ok(None);
        };

        head_commit(root).map_err(|error| AppError::probe_failed(&error.message))
    }
}
