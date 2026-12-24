use std::collections::HashSet;
use std::path::Path;

use hexcore::{NodeView, TenantId};
use serde_json::{Value, json};

use super::error::AppError;
use super::read::all_nodes;
use super::spec::{session_spec_dir, session_work_item};
use crate::facade::Omhl;
use crate::probe::NativeRefusal;
use crate::render::{CONTEXT_BUDGET, RenderInput, WorkItems, render};
use crate::workflow::branch_policy::BranchConfig;
use crate::workflow::config::NativeConfig;

const INVALID_WORKFLOW_NOTICE: &str = "WARNING: .omhl/workflow.toml is not accepted (invalid-workflow-config): gate-delivery and close refuse until it is fixed; run omhl load --dry-run for details";
const MAIN_DIR_UNKNOWN_NOTICE: &str = "WARNING: the main directory was not resolved (main-dir-unknown): gate-delivery and close refuse; run git init if the project has no repository, or check the repository if it has one";

/// O `render` nunca recusa: o que não se lê sai do bloco, e o preâmbulo diz por quê.
pub(super) fn render_context(
    omhl: &mut Omhl<'_>,
    tenant: &TenantId,
    native: Result<NativeConfig, NativeRefusal>,
    root: Option<&Path>,
    policy: &BranchConfig,
) -> Result<Value, AppError> {
    let guidelines = all_nodes(omhl, tenant, "guideline")?;
    let work_items = all_nodes(omhl, tenant, "work-item")?;
    let mut loader_guidelines = HashSet::new();
    for view in &guidelines {
        if omhl.is_loader_guideline(tenant, &view.id, &view.data)? {
            loader_guidelines.insert(view.id.as_str().to_owned());
        }
    }
    let session: Option<&NodeView> = root
        .and_then(|root| session_work_item(root, policy))
        .and_then(|id| work_items.iter().find(|item| item.id == id));
    let spec_dir = root
        .zip(session)
        .and_then(|(root, item)| session_spec_dir(root, &item.id));
    let input = RenderInput {
        tenant: tenant.as_str(),
        notice: native.err().as_ref().map(refusal_notice),
        guidelines: &guidelines,
        loader_guidelines: &loader_guidelines,
        work_items: match session {
            Some(item) => WorkItems::Session {
                item,
                spec_dir: spec_dir.as_deref(),
            },
            None => WorkItems::Open(&work_items),
        },
    };

    let rendered = render(&input, CONTEXT_BUDGET);

    Ok(json!({ "text": rendered.text, "omitted": rendered.omitted }))
}

fn refusal_notice(refusal: &NativeRefusal) -> &'static str {
    match refusal {
        NativeRefusal::MainDirUnknown => MAIN_DIR_UNKNOWN_NOTICE,
        NativeRefusal::InvalidWorkflow(_) => INVALID_WORKFLOW_NOTICE,
    }
}
