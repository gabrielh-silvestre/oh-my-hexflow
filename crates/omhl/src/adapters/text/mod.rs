mod base;
mod check_run;
mod codes;
mod decision_reviews;
mod doc;
mod error;
mod gate;
mod get;
mod layout;
mod list;
mod load;
mod merge;
mod render;
mod report;
mod sessions;
mod setup;
mod simple;
mod spec_validate;
#[cfg(test)]
mod tests;
mod tree;
mod usage;
mod verify;
mod vocab;

use serde_json::Value;

use base::BaseRenderer;
use doc::Doc;

pub use base::{Entry, NodeContainer, Outcome, Profile, Region, Scope, Shape, WILDCARD};
pub(crate) use doc::one_line;
pub use vocab::{
    AgentVocabulary, HumanVocabulary, NEXT_LABEL, NOTHING_BLOCKED, SECRET_WARNING, SYMBOL_ERROR,
    SYMBOL_OK, SYMBOL_WARNING, State, Vocabulary,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Agent,
    Human,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKey {
    List,
    Get,
    Tree,
    Append,
    Attest,
    Render,
    GateDelivery,
    GateWorktree,
    Close,
    Merge,
    Verify,
    Load,
    Project,
    Setup,
    CheckRun,
    CheckSweep,
    CheckRetire,
    GuidelineRetire,
    Byproduct,
    ByproductPrune,
    HooksInstall,
    HooksPostCommit,
    HooksPostMerge,
    SpecInit,
    SpecValidate,
    ReportAnswers,
    ReportRecurrences,
    ReportDecisionReviews,
    ReportRetro,
    ReportSessions,
    ReportCodes,
    ReportUsage,
    HookSessionStart,
    HookSpecLock,
    HookAgentRole,
    HookSubagentStart,
    HookBranchCreated,
    HookBranchBirth,
    HookCommandGuard,
    HookMcpMergeGuard,
    HookMcpWriteWarning,
}

impl CommandKey {
    pub const ALL: [CommandKey; 41] = [
        Self::List,
        Self::Get,
        Self::Tree,
        Self::Append,
        Self::Attest,
        Self::Render,
        Self::GateDelivery,
        Self::GateWorktree,
        Self::Close,
        Self::Merge,
        Self::Verify,
        Self::Load,
        Self::Project,
        Self::Setup,
        Self::CheckRun,
        Self::CheckSweep,
        Self::CheckRetire,
        Self::GuidelineRetire,
        Self::Byproduct,
        Self::ByproductPrune,
        Self::HooksInstall,
        Self::HooksPostCommit,
        Self::HooksPostMerge,
        Self::SpecInit,
        Self::SpecValidate,
        Self::ReportAnswers,
        Self::ReportRecurrences,
        Self::ReportDecisionReviews,
        Self::ReportRetro,
        Self::ReportSessions,
        Self::ReportCodes,
        Self::ReportUsage,
        Self::HookSessionStart,
        Self::HookSpecLock,
        Self::HookAgentRole,
        Self::HookSubagentStart,
        Self::HookBranchCreated,
        Self::HookBranchBirth,
        Self::HookCommandGuard,
        Self::HookMcpMergeGuard,
        Self::HookMcpWriteWarning,
    ];
}

pub trait Renderer {
    fn success(&self, value: &Value) -> Doc;

    /// `value` é o `{"error": {...}}` de `AppError::to_json`.
    fn failure(&self, value: &Value) -> Doc;
}

pub fn renderer_for(key: CommandKey) -> Option<&'static dyn Renderer> {
    match key {
        CommandKey::CheckRun => Some(&BaseRenderer(check_run::CheckRun)),
        CommandKey::Verify => Some(&BaseRenderer(verify::Verify)),
        CommandKey::Setup => Some(&BaseRenderer(setup::Setup)),
        CommandKey::List => Some(&BaseRenderer(list::List)),
        CommandKey::Get => Some(&BaseRenderer(get::Get)),
        CommandKey::Tree => Some(&BaseRenderer(tree::Tree)),
        CommandKey::Render => Some(&render::Render),
        CommandKey::ReportAnswers => Some(&BaseRenderer(report::Answers)),
        CommandKey::ReportRecurrences => Some(&BaseRenderer(report::Recurrences)),
        CommandKey::ReportDecisionReviews => Some(&BaseRenderer(decision_reviews::DecisionReviews)),
        CommandKey::ReportRetro => Some(&BaseRenderer(report::Retro)),
        CommandKey::ReportSessions => Some(&BaseRenderer(sessions::Sessions)),
        CommandKey::ReportCodes => Some(&BaseRenderer(codes::Codes)),
        CommandKey::ReportUsage => Some(&BaseRenderer(usage::Usage)),
        CommandKey::Project => Some(&BaseRenderer(simple::Project)),
        CommandKey::CheckSweep => Some(&BaseRenderer(simple::CheckSweep)),
        CommandKey::CheckRetire => Some(&BaseRenderer(simple::CheckRetire)),
        CommandKey::GuidelineRetire => Some(&BaseRenderer(simple::GuidelineRetire)),
        CommandKey::HooksInstall => Some(&BaseRenderer(simple::HooksInstall)),
        CommandKey::SpecInit => Some(&BaseRenderer(simple::SpecInit)),
        CommandKey::Byproduct => Some(&BaseRenderer(simple::Byproduct)),
        CommandKey::ByproductPrune => Some(&BaseRenderer(simple::ByproductPrune)),
        CommandKey::Append => Some(&BaseRenderer(simple::Append)),
        CommandKey::Attest => Some(&BaseRenderer(simple::Attest)),
        CommandKey::Load => Some(&BaseRenderer(load::Load)),
        CommandKey::SpecValidate => Some(&BaseRenderer(spec_validate::SpecValidate)),
        CommandKey::GateDelivery => Some(&BaseRenderer(gate::GateDelivery)),
        CommandKey::Close => Some(&BaseRenderer(gate::Close)),
        CommandKey::Merge => Some(&BaseRenderer(merge::Merge)),
        CommandKey::GateWorktree
        | CommandKey::HooksPostCommit
        | CommandKey::HooksPostMerge
        | CommandKey::HookSessionStart
        | CommandKey::HookSpecLock
        | CommandKey::HookAgentRole
        | CommandKey::HookSubagentStart
        | CommandKey::HookBranchBirth
        | CommandKey::HookCommandGuard
        | CommandKey::HookMcpMergeGuard
        | CommandKey::HookMcpWriteWarning
        | CommandKey::HookBranchCreated => None,
    }
}

pub fn profile_for(key: CommandKey) -> &'static Profile {
    match key {
        CommandKey::Verify => &verify::PROFILE,
        CommandKey::Setup => &setup::PROFILE,
        CommandKey::CheckRun => &check_run::PROFILE,
        CommandKey::List => &list::PROFILE,
        CommandKey::Get => &get::PROFILE,
        CommandKey::Tree => &tree::PROFILE,
        CommandKey::Render => &render::PROFILE,
        CommandKey::ReportAnswers => &report::ANSWERS_PROFILE,
        CommandKey::ReportRecurrences => &report::RECURRENCES_PROFILE,
        CommandKey::ReportDecisionReviews => &decision_reviews::PROFILE,
        CommandKey::ReportRetro => &report::RETRO_PROFILE,
        CommandKey::ReportSessions => &sessions::PROFILE,
        CommandKey::ReportCodes => &codes::PROFILE,
        CommandKey::ReportUsage => &usage::PROFILE,
        CommandKey::Project => &simple::PROJECT_PROFILE,
        CommandKey::CheckSweep => &simple::CHECK_SWEEP_PROFILE,
        CommandKey::CheckRetire => &simple::CHECK_RETIRE_PROFILE,
        CommandKey::GuidelineRetire => &simple::GUIDELINE_RETIRE_PROFILE,
        CommandKey::HooksInstall => &simple::HOOKS_INSTALL_PROFILE,
        CommandKey::SpecInit => &simple::SPEC_INIT_PROFILE,
        CommandKey::Byproduct => &simple::BYPRODUCT_PROFILE,
        CommandKey::ByproductPrune => &simple::BYPRODUCT_PRUNE_PROFILE,
        CommandKey::Append => &simple::APPEND_PROFILE,
        CommandKey::Attest => &simple::ATTEST_PROFILE,
        CommandKey::GateDelivery => &gate::GATE_DELIVERY_PROFILE,
        CommandKey::Close => &gate::CLOSE_PROFILE,
        CommandKey::Merge => &merge::PROFILE,
        CommandKey::Load => &load::PROFILE,
        CommandKey::SpecValidate => &spec_validate::PROFILE,
        CommandKey::GateWorktree
        | CommandKey::HooksPostCommit
        | CommandKey::HooksPostMerge
        | CommandKey::HookSessionStart
        | CommandKey::HookSpecLock
        | CommandKey::HookAgentRole
        | CommandKey::HookSubagentStart
        | CommandKey::HookBranchBirth
        | CommandKey::HookCommandGuard
        | CommandKey::HookMcpMergeGuard
        | CommandKey::HookMcpWriteWarning
        | CommandKey::HookBranchCreated => &Profile::EMPTY,
    }
}

pub fn render_success(key: CommandKey, value: &Value, layout: Layout) -> String {
    match renderer_for(key) {
        Some(renderer) => {
            let doc = renderer.success(value);
            match layout {
                Layout::Agent => layout::agent(&doc, &AgentVocabulary),
                Layout::Human => layout::human(&doc, &HumanVocabulary),
            }
        }
        None => value.to_string(),
    }
}

pub fn render_failure(key: CommandKey, value: &Value, layout: Layout) -> String {
    match renderer_for(key) {
        Some(renderer) => {
            let doc = renderer.failure(value);
            match layout {
                Layout::Agent => layout::agent(&doc, &AgentVocabulary),
                Layout::Human => layout::human(&doc, &HumanVocabulary),
            }
        }
        None => value.to_string(),
    }
}

/// Os comandos lidos por máquina. A lista é independente de `renderer_for`:
/// o teste de fechamento confronta as duas.
pub fn deferred(key: CommandKey) -> bool {
    match key {
        CommandKey::HookSessionStart
        | CommandKey::HookSpecLock
        | CommandKey::HookAgentRole
        | CommandKey::HookSubagentStart
        | CommandKey::HookBranchCreated
        | CommandKey::HookBranchBirth
        | CommandKey::HookCommandGuard
        | CommandKey::HookMcpMergeGuard
        | CommandKey::HookMcpWriteWarning
        | CommandKey::HooksPostCommit
        | CommandKey::HooksPostMerge
        | CommandKey::GateWorktree => true,
        CommandKey::List
        | CommandKey::Get
        | CommandKey::Tree
        | CommandKey::Append
        | CommandKey::Attest
        | CommandKey::Render
        | CommandKey::GateDelivery
        | CommandKey::Close
        | CommandKey::Merge
        | CommandKey::Verify
        | CommandKey::Load
        | CommandKey::Project
        | CommandKey::Setup
        | CommandKey::CheckRun
        | CommandKey::CheckSweep
        | CommandKey::CheckRetire
        | CommandKey::GuidelineRetire
        | CommandKey::Byproduct
        | CommandKey::ByproductPrune
        | CommandKey::HooksInstall
        | CommandKey::SpecInit
        | CommandKey::SpecValidate
        | CommandKey::ReportAnswers
        | CommandKey::ReportRecurrences
        | CommandKey::ReportDecisionReviews
        | CommandKey::ReportRetro
        | CommandKey::ReportSessions
        | CommandKey::ReportCodes
        | CommandKey::ReportUsage => false,
    }
}
