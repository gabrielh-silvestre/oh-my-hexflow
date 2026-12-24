use hexcore::ErrorCode;
use serde_json::{Value, json};

use self::CodeGroup::{Friction, OmhlFailure, Protection};
use crate::error::RuleCode;

/// The label of a command line that did not parse: it carries no error code of its own.
pub const USAGE_ERROR: &str = "usage-error";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeGroup {
    /// Solved only by redoing the request.
    Friction,
    /// The agent has to change the work or wait.
    Protection,
    /// omhl itself, or the environment it runs in, failed.
    OmhlFailure,
}

impl CodeGroup {
    const ALL: [CodeGroup; 3] = [Friction, Protection, OmhlFailure];

    pub fn as_str(self) -> &'static str {
        match self {
            Friction => "friction",
            Protection => "protection",
            OmhlFailure => "omhl-failure",
        }
    }
}

type Row = (&'static str, CodeGroup, &'static str);

/// Codes written as text; a code that also has a `RuleCode` is listed only there.
const TEXT_CODES: &[Row] = &[
    (
        USAGE_ERROR,
        Friction,
        "The command line did not parse; fix the command or option and run again.",
    ),
    (
        "setup-parent-missing",
        Friction,
        "The parent of the project folder does not exist; create it or choose another folder.",
    ),
    (
        "setup-folder-not-new",
        Protection,
        "The folder already holds a project; choose an empty or missing one.",
    ),
    (
        "setup-tenant-taken",
        Protection,
        "Another project on this machine has the name; choose another one.",
    ),
    (
        "setup-tenant-invalid",
        Friction,
        "The project name has a character or a size the marker refuses.",
    ),
    (
        "setup-identity-missing",
        Protection,
        "Git has no user.name or user.email; the human has to set them.",
    ),
    (
        "setup-request-missing",
        Friction,
        "The folder is new and no request came on stdin; send it.",
    ),
    (
        "setup-request-invalid",
        Friction,
        "The setup request has a missing or refused field; fix it and send it again.",
    ),
    (
        "setup-request-differs",
        Friction,
        "A half done setup got another request; run it with no input.",
    ),
    (
        "setup-git-refused",
        Protection,
        "Git refused a step of the setup; remove the cause and run it again.",
    ),
    (
        "setup-write-failed",
        OmhlFailure,
        "The setup could not write a file; remove the cause and run it again.",
    ),
    (
        "append-invalid",
        Friction,
        "The append request has a wrong shape; send it again in the documented one.",
    ),
    (
        "invalid-arguments",
        Friction,
        "An argument has an invalid value; run the command again with a valid one.",
    ),
    (
        "input-too-large",
        Friction,
        "The input passes the size limit; send a smaller one.",
    ),
    (
        "input-not-utf8",
        Friction,
        "The input is not UTF-8 text; send it again encoded as UTF-8.",
    ),
    (
        "input-too-deep",
        Friction,
        "The input is nested too deeply; send a flatter one.",
    ),
    (
        "input-invalid-json",
        Friction,
        "The input is not valid JSON; fix the syntax and send it again.",
    ),
    (
        "input-unreadable",
        OmhlFailure,
        "omhl could not read its own standard input.",
    ),
    (
        "invalid-hook-input",
        OmhlFailure,
        "The hook event did not have the shape omhl reads, so the hook could not decide.",
    ),
    (
        "freeze-mark-unwritable",
        OmhlFailure,
        "omhl could not write the freeze mark of a spec; the lock decided without it.",
    ),
    (
        "worktree-exclude-unreadable",
        OmhlFailure,
        "omhl could not learn from git whether the worktree folder is ignored.",
    ),
    (
        "notes-folder-unwritable",
        OmhlFailure,
        "omhl could not create the notes folder; the lock let the write through.",
    ),
    (
        "path-unresolvable",
        OmhlFailure,
        "omhl could not resolve the real path of the edited file.",
    ),
    (
        "owner-override",
        Protection,
        "Only the owner may pass this option, outside Claude Code; ask the owner.",
    ),
    (
        "invalid-project-dir",
        Friction,
        "The project folder does not exist or cannot be resolved; run again with a valid one.",
    ),
    (
        "no-marker",
        Friction,
        "The folder is not inside an omhl project; run the command again from inside one.",
    ),
    (
        "db-inside-project",
        Friction,
        "The database path is inside the project; run again with a path outside it.",
    ),
    (
        "no-project-root",
        OmhlFailure,
        "omhl ran without a project root, which its own setup should provide.",
    ),
    (
        "render-failed",
        OmhlFailure,
        "omhl rendered a session context without text; this is a bug.",
    ),
    (
        "runner-unavailable",
        OmhlFailure,
        "omhl ran without a command runner, which its own setup should provide.",
    ),
    (
        "byproducts-unavailable",
        OmhlFailure,
        "omhl ran without a store for check outputs, which its own setup should provide.",
    ),
    (
        "retention-unavailable",
        OmhlFailure,
        "omhl ran without output retention, which its own setup should provide.",
    ),
    (
        "commit-mark-unavailable",
        OmhlFailure,
        "omhl could not read or write the commit mark.",
    ),
    (
        "binary-path-unreadable",
        OmhlFailure,
        "omhl could not find the path of its own binary.",
    ),
    (
        "action-outside-engine",
        OmhlFailure,
        "omhl sent an action to the wrong layer; this is a bug.",
    ),
    (
        "process-table-unreadable",
        OmhlFailure,
        "omhl could not read the process table of the system.",
    ),
    (
        "extensions-invalid",
        Protection,
        "A guideline or check file of the project is invalid; the file has to be fixed first.",
    ),
    (
        "projection-failed",
        OmhlFailure,
        "omhl could not write the projection folder.",
    ),
    (
        "checks-failed",
        Protection,
        "A blocking check failed; the work has to change until it passes.",
    ),
    (
        "check-not-run",
        Protection,
        "A check ended without a verdict; its command or environment has to be fixed first.",
    ),
    (
        "attestation-refused",
        Protection,
        "The verdict was refused for the current tree or work item; the work has to change first.",
    ),
    (
        "attestation-not-recorded",
        OmhlFailure,
        "The verdict was computed, but omhl could not store it.",
    ),
    (
        "check-not-mechanical",
        Friction,
        "The check has no command to run; record its outcome with omhl attest instead.",
    ),
    (
        "check-not-orphaned",
        Protection,
        "The check file still exists; its removal has to be merged before the check is retired.",
    ),
    (
        "origin-main-unreadable",
        OmhlFailure,
        "omhl could not read the local origin/main, so it could not confirm the removal.",
    ),
    (
        "byproduct-unreadable",
        OmhlFailure,
        "omhl could not read the stored output of the check.",
    ),
    (
        "byproduct-missing",
        Protection,
        "The attestation has no stored output; the check has to run again first.",
    ),
    (
        "byproduct-corrupt",
        OmhlFailure,
        "The stored output of the check is damaged.",
    ),
    (
        "byproduct-prune-failed",
        OmhlFailure,
        "omhl could not delete the old stored outputs.",
    ),
    (
        "guideline-not-found",
        Friction,
        "No current guideline has this id; run again with an id that exists.",
    ),
    (
        "retirement-reason-required",
        Protection,
        "Retiring a guideline needs the owner's reason; ask for it first.",
    ),
    (
        "successor-not-current",
        Friction,
        "The successor is not a current guideline or check; run again with one that is.",
    ),
    (
        "successor-is-self",
        Friction,
        "A guideline cannot succeed itself; run again with another successor.",
    ),
    (
        "supersedes-cycle",
        Friction,
        "The successor was itself superseded by this guideline; run again with another one.",
    ),
    (
        "failed-delivery-unneeded",
        Friction,
        "No question refused the delivery; close it again without the failed-delivery option.",
    ),
    (
        "delivery-not-on-work-item-branch",
        Friction,
        "The current branch is not the one of the work item; run the close again from it.",
    ),
    (
        "delivery-not-integrated",
        Protection,
        "The delivery is not in the target branch yet; it has to be integrated first.",
    ),
    (
        "adjustment-commit-missing",
        Protection,
        "A harness adjustment has no commit; the commit has to be recorded first.",
    ),
    (
        "adjustment-commit-not-ancestor",
        Protection,
        "A harness adjustment points outside this delivery; its record has to be fixed first.",
    ),
    (
        "branch-name-invalid",
        Protection,
        "The branch does not name a work item; the work has to move to a branch that does.",
    ),
    (
        "head-ambiguous",
        Friction,
        "HEAD is detached with no single branch; check out the branch and run the command again.",
    ),
    (
        "branch-protected",
        Protection,
        "The branch only receives work through a pull request; move the work to another branch.",
    ),
    (
        "commit-mark-missing",
        Protection,
        "A commit on this exception branch needs the commit mark, made on purpose first.",
    ),
    (
        "push-ref-not-checked-out",
        Protection,
        "A pushed ref is not the checked-out one, so its checks would not cover it.",
    ),
    (
        "push-input-invalid",
        OmhlFailure,
        "The pre-push input from git did not have the shape omhl reads.",
    ),
    (
        "worktree-dirty",
        Protection,
        "The working tree has uncommitted changes; commit or remove them first.",
    ),
    (
        "worktree-differs-from-index",
        Protection,
        "The working tree differs from what will be committed; stage or remove the changes first.",
    ),
    (
        "attestation-not-found",
        Protection,
        "The check has no outcome for this work item; it has to run first.",
    ),
    (
        "hooks-existing",
        Protection,
        "The install would disable hooks the repository already has; the human has to decide.",
    ),
    (
        "hooks-path-conflict",
        Protection,
        "The hooks path already points elsewhere; the human has to decide before it changes.",
    ),
    (
        "hooks-path-unreachable",
        OmhlFailure,
        "git does not resolve the hooks omhl installed; the git configuration has to be fixed.",
    ),
    (
        "hooks-dir-unwritable",
        OmhlFailure,
        "omhl could not write the hooks folder.",
    ),
    (
        "spec-exists",
        Friction,
        "The work item already has a spec folder; use it instead of creating another.",
    ),
    (
        "spec-store-unusable",
        OmhlFailure,
        "omhl could not read or write the specs folder.",
    ),
    (
        "spec-slug-invalid",
        Friction,
        "The slug has invalid characters or length; run again with a valid one.",
    ),
    (
        "spec-not-found",
        Protection,
        "The work item has no spec; it has to be written first.",
    ),
    (
        "spec-invalid",
        Protection,
        "The spec breaks a rule of structure or graph; it has to be fixed first.",
    ),
    (
        "prefix-not-allowed",
        Friction,
        "The branch name does not follow the project format; run again with one that does.",
    ),
    (
        "main-dir-unknown",
        OmhlFailure,
        "omhl could not find the main folder of the repository.",
    ),
    (
        "worktree-gate-refused",
        Protection,
        "The work item lacks what its type requires before a branch; record it first.",
    ),
    (
        "amendment-divergence-not-open",
        Protection,
        "Only an open divergence can be approved with an amendment; its state has to change first.",
    ),
    (
        "amendment-invalid",
        Protection,
        "The amendment file is missing or breaks a rule; it has to be fixed first.",
    ),
    (
        "no-database-path",
        OmhlFailure,
        "The environment gives no folder for the database.",
    ),
    (
        "database-file",
        OmhlFailure,
        "omhl could not resolve or create the database file.",
    ),
    (
        "invalid-marker",
        OmhlFailure,
        "omhl could not read the project marker, so it cannot serve the project until it is fixed.",
    ),
    (
        "invalid-workflow-config",
        OmhlFailure,
        "omhl could not read the workflow file, so it cannot serve the project until it is fixed.",
    ),
    (
        "integration-off",
        Protection,
        "The project has no provider integration; the merge has to happen on the provider.",
    ),
    (
        "head-detached",
        Friction,
        "HEAD is detached; run the merge again from the branch of the work item.",
    ),
    (
        "branch-not-work-item",
        Friction,
        "The current branch is not the one of the work item; run the merge again from it.",
    ),
    (
        "origin-missing",
        Protection,
        "The repository has no origin remote; it has to be added first.",
    ),
    (
        "origin-host-mismatch",
        Protection,
        "The origin is on another host than the declared provider; one of them has to be fixed.",
    ),
    (
        "provider-cli-missing",
        OmhlFailure,
        "The provider command line is not installed; the environment has to be fixed.",
    ),
    (
        "provider-not-authenticated",
        OmhlFailure,
        "The provider command line is not logged in; the environment has to be fixed.",
    ),
    (
        "provider-cli-too-old",
        OmhlFailure,
        "The provider command line is too old; the environment has to be fixed.",
    ),
    (
        "head-not-pushed",
        Protection,
        "The local HEAD is not what the pull request has; push it first.",
    ),
    (
        "pull-request-base-mismatch",
        Protection,
        "The pull request targets another branch; its base has to be changed first.",
    ),
    (
        "pull-request-not-found",
        Protection,
        "The branch has no pull request; it has to be opened first.",
    ),
    (
        "pull-request-ambiguous",
        Protection,
        "The branch has more than one pull request; the extra ones have to be closed first.",
    ),
    (
        "fork-unsupported",
        Protection,
        "omhl does not merge from or into a fork; the merge has to happen on the provider.",
    ),
    (
        "merge-refused",
        Protection,
        "The provider did not merge; the cause it gave has to be fixed first.",
    ),
    (
        "merge-pending",
        Protection,
        "The provider has the merge in a queue; wait for it to finish.",
    ),
    (
        "ci-not-green",
        Protection,
        "A CI check failed; the work has to change until it passes.",
    ),
    (
        "ci-running",
        Protection,
        "The CI is still running; wait for it to finish.",
    ),
    (
        "ci-required-missing",
        Protection,
        "The project requires a CI run and none was seen yet; wait for it.",
    ),
    (
        "pull-request-record-exists",
        Protection,
        "A record already has the id of this pull request; the owner has to decide.",
    ),
    (
        "close-refused",
        Protection,
        "A question of the delivery gate failed; its cause has to be fixed first.",
    ),
    (
        "close-warnings",
        Protection,
        "Only warnings of the delivery gate failed; passing them needs the owner's authorization.",
    ),
    (
        "merge-through-omhl",
        Protection,
        "The agent merges only through omhl merge, which checks the CI and the delivery gate first.",
    ),
    (
        "creation-gate-unavailable",
        OmhlFailure,
        "The creation gate could not read the branch name and let the command go on.",
    ),
    (
        "heredoc-substitution",
        Friction,
        "The heredoc body would run commands; send it again with the terminator quoted.",
    ),
    (
        "agent-named",
        Friction,
        "A named plugin agent does not load its skills; make the call again without a name.",
    ),
    (
        "role-assignment",
        Protection,
        "Only the plugin sets the agent role; a command may not give itself one.",
    ),
    (
        "role-unset",
        Protection,
        "Only the plugin sets the agent role; a command may not remove it.",
    ),
    // Retirados do hook; a telemetria das versões anteriores ainda os traz.
    (
        "command-unreadable",
        Friction,
        "The command has an open quote or is too complex to read; send it again fixed.",
    ),
    (
        "wrapper-unreadable",
        Friction,
        "omhl came behind a wrapper the hook cannot read; run omhl directly.",
    ),
    (
        "compound-command",
        Friction,
        "omhl came joined to another command; run it alone.",
    ),
    (
        "role-prefix-unreachable",
        Friction,
        "Something came before omhl in the command; start the command with omhl.",
    ),
    (
        "role-matrix-unreadable",
        OmhlFailure,
        "omhl could not read which commands the role may run.",
    ),
    (
        "command-outside-matrix",
        Protection,
        "The role may not run this command; it belongs to another role or the main session.",
    ),
    (
        "spec-frozen",
        Protection,
        "The approved spec is frozen; correct it with a divergence and an amendment.",
    ),
    (
        "spec-dir-frozen",
        Protection,
        "Changing the specs folder would release a frozen spec; only the owner may do it.",
    ),
    (
        "branch-format-unmarked",
        Protection,
        "Changing the branch format would release a spec without its freeze mark; write the mark first.",
    ),
    (
        "git-dir-protected",
        Protection,
        "The spec lock relies on the git folder; only the owner changes it.",
    ),
    (
        "marker-protected",
        Protection,
        "The edit would break the project marker the spec lock relies on.",
    ),
    (
        "spec-lock-unavailable",
        OmhlFailure,
        "The spec lock could not read git or the spec folder, so it denied the edit.",
    ),
    (
        "spec-in-linked-worktree",
        Friction,
        "Specs live in the main folder; make the same edit there.",
    ),
    (
        "spec-folder-unknown",
        Friction,
        "The frozen work item has its spec in another folder; write in the existing one.",
    ),
];

fn rule_code(code: RuleCode) -> (CodeGroup, &'static str) {
    match code {
        RuleCode::FieldSetByOmhl => (
            Friction,
            "omhl fills this field; send the request again without it.",
        ),
        RuleCode::DiscardedOptionRequired => (
            Friction,
            "A decision names what it discarded and why; add it, or record what was seen as a fact.",
        ),
        RuleCode::FileSourceInEvidence => (
            Friction,
            "A decision reaches a file through a fact; record the fact and cite its id.",
        ),
        RuleCode::CitedFactMissing => (
            Friction,
            "The source names no current fact; cite one id per source, or record the fact.",
        ),
        RuleCode::FileSourceRequired => (
            Friction,
            "The source has to be a project file; give the relative path, or record a measurement.",
        ),
        RuleCode::ExcerptRequired => (
            Friction,
            "A file source needs an excerpt; send the request again with the lines.",
        ),
        RuleCode::FileSourceUnreadable => (
            Friction,
            "The file cannot be checked; record a measurement whose source is the command that shows it.",
        ),
        RuleCode::ExcerptNotFound => (
            Protection,
            "The excerpt is not in the file; a fact holds only what the source shows.",
        ),
        RuleCode::ReviewTargetInvalid => (
            Friction,
            "Only a current decision with a discarded option and a work item is reviewed.",
        ),
        RuleCode::ReviewFailedSourcesInvalid => (
            Friction,
            "The failed sources have to agree with the verdict and the evidence.",
        ),
        RuleCode::ReviewImmutable => (Friction, "A review stays as recorded; record a new one."),
        RuleCode::ReviewAuthorForbidden => (
            Protection,
            "Whoever wrote the decision cannot review it; another agent or a person has to.",
        ),
        RuleCode::IdNamespace => (
            Friction,
            "The id is outside the namespace of its type; send it again with the right prefix.",
        ),
        RuleCode::UseCloseWorkItem => (
            Friction,
            "Closing has its own command; run omhl close instead of the append.",
        ),
        RuleCode::InvalidTransition => (
            Protection,
            "The current status does not allow this change; the work has to reach the required state first.",
        ),
        RuleCode::WorkItemNotFound => (
            Friction,
            "No work item has this id; send the request again with an id that exists.",
        ),
        RuleCode::WorkItemClosed => (
            Protection,
            "A closed work item takes no more records; the change belongs to an open one.",
        ),
        RuleCode::WorkItemTypeUnknown => (
            Protection,
            "The work item has no type the project knows; the type has to be recorded first.",
        ),
        RuleCode::TypeChangeLoosens => (
            Protection,
            "The new type asks for less than the current one; only the owner may loosen it.",
        ),
        RuleCode::CheckLooseningRefused => (
            Protection,
            "The change would loosen or remove a stored check; only the owner may do it.",
        ),
        RuleCode::CheckNotFound => (
            Friction,
            "No current check has this id; send the request again with an id that exists.",
        ),
        RuleCode::AttestationIdMismatch => (
            Friction,
            "The attestation id does not match its snapshot, check and work item; send the computed id.",
        ),
        RuleCode::AttestationIdTooLong => (
            Friction,
            "The computed attestation id is too long; send the request with shorter ids.",
        ),
        RuleCode::SnapshotNotHead => (
            Protection,
            "The attested commit is not the current HEAD; the tree has to be at that commit first.",
        ),
        RuleCode::SnapshotDirty => (
            Protection,
            "The working tree has uncommitted changes; they have to be committed or removed first.",
        ),
        RuleCode::ProbeFailed => (
            OmhlFailure,
            "omhl could not read git or the provider, so it could not decide.",
        ),
        RuleCode::OutcomeImmutable => (
            Protection,
            "This tree already has another outcome; only a change in the work gives a new verdict.",
        ),
        RuleCode::ReactivationUnsupported => (
            Friction,
            "A retired node cannot be revived; send the content as a new node with a new id.",
        ),
        RuleCode::WhereEqTooMany => (
            Friction,
            "The filter has too many pairs; run the list again with fewer.",
        ),
        RuleCode::WhereEqValueTooLong => (
            Friction,
            "A filter value is too long; run the list again with a shorter one.",
        ),
        RuleCode::GateInconsistent => (
            OmhlFailure,
            "Another write landed while omhl read the gate, so it had no consistent state to answer from.",
        ),
        RuleCode::SnapshotTreeMismatch => (
            Protection,
            "The tree changed while the check ran, so the verdict does not cover the current work.",
        ),
        RuleCode::CheckRunAuthor => (
            Protection,
            "Only a real run may record the outcome of a mechanical check, never a hand-written one.",
        ),
        RuleCode::AttestationIncomplete => (
            Friction,
            "The attestation lacks a required field; send it again with the field filled.",
        ),
        RuleCode::ConfirmationRequired => (
            Protection,
            "The record needs the human's literal answer; ask for it first.",
        ),
        RuleCode::ConfirmationInvalid => (
            Friction,
            "The confirmation is malformed; send it again in the expected shape.",
        ),
        RuleCode::KindMissing => (
            Friction,
            "The guideline has no kind; send it again with one.",
        ),
        RuleCode::KindInvalid => (
            Friction,
            "The guideline kind is not an accepted value; send it again with a valid one.",
        ),
        RuleCode::CheckLabelInvalid => (
            Friction,
            "The check concern or variant has invalid characters; send it again with valid ones.",
        ),
        RuleCode::OriginInvalid => (
            Friction,
            "This premise cannot carry an origin; send it again without the field.",
        ),
        RuleCode::BasisNotAllowed => (
            Friction,
            "This premise cannot carry a basis; send it again without the field.",
        ),
        RuleCode::OriginImmutable => (
            Friction,
            "A revision cannot change the origin of a premise; send it again with the stored one.",
        ),
        RuleCode::OriginRequired => (
            Friction,
            "A business premise recorded after a decision must say it is late; send it again with the origin.",
        ),
        RuleCode::RestsOnArchitecture => (
            Friction,
            "A guideline cannot rest on an architecture one; send the relation with another target.",
        ),
        RuleCode::RestsOnTargetType => (
            Friction,
            "A guideline can only rest on another guideline; send the relation with another target.",
        ),
        RuleCode::GuidelineRetireByCommand => (
            Friction,
            "Retiring a guideline has its own command; run omhl guideline retire instead.",
        ),
        RuleCode::GuidelineRetired => (
            Friction,
            "The guideline is already retired: retiring it again does nothing, and a record points at one in force.",
        ),
        RuleCode::TranspositionConfirmationRequired => (
            Protection,
            "Declaring or revoking a transposition needs the owner's answer; ask for it first.",
        ),
        RuleCode::TranspositionConfirmationReused => (
            Protection,
            "The confirmation repeats the stored one; a new answer from the owner is needed.",
        ),
        RuleCode::TranspositionTransitionInvalid => (
            Protection,
            "The guideline is not in the state this transposition change starts from.",
        ),
        RuleCode::AdjustmentCommitInvalid => (
            Friction,
            "The adjustment commit is not a full hash; send it again with the full one.",
        ),
        RuleCode::RoleLost => (
            Protection,
            "Another hook dropped the agent role from the command; omhl refused to record it as the session.",
        ),
        RuleCode::RoleUnknown => (
            Protection,
            "The agent role is not one omhl knows, so it may not run omhl under that role.",
        ),
        RuleCode::RoleRecordForbidden => (
            Protection,
            "The role may not record this; the record belongs to another role.",
        ),
        RuleCode::RoleRevisionForbidden => (
            Protection,
            "The role may not revise this node; its author or the owner has to make the change.",
        ),
        RuleCode::RoleAnswerForbidden => (
            Protection,
            "The role may not answer this gap; the answer has to come from the owner or another role.",
        ),
        RuleCode::RoleRetirementForbidden => (
            Protection,
            "The caller may not retire this record; another role or the owner has to do it.",
        ),
        RuleCode::MixedAuthors => (
            Friction,
            "The batch mixes authors; send one request per author.",
        ),
        RuleCode::InvalidSessionId => (
            Friction,
            "The session id in the environment is malformed; unset it or run inside a session, and send the request again.",
        ),
        RuleCode::ReviewBaseInvalid => (
            Friction,
            "The review base gives no range to review; run the command again with a valid base.",
        ),
        RuleCode::DivisionInvalid => (
            Friction,
            "The child list of the division is malformed or collides with another item; send a fixed list.",
        ),
        RuleCode::DivisionConfirmationReused => (
            Protection,
            "The division repeats the stored confirmation; a new answer from the owner is needed.",
        ),
        RuleCode::DivisionApprovalImmutable => (
            Friction,
            "The plan did not change, so its approval cannot either; send the stored approval again.",
        ),
        RuleCode::DivisionAmendmentReserved => (
            Friction,
            "An amendment is only valid on a frozen division; send the plan again without it.",
        ),
        RuleCode::DivisionAmendmentNotApproved => (
            Protection,
            "A frozen division changes only with an approved amendment; get it approved first.",
        ),
        RuleCode::DivisionChildNotAbandoned => (
            Protection,
            "A removed child is still open or was delivered; it has to be abandoned or kept.",
        ),
        RuleCode::DivisionBranchMismatch => (
            Friction,
            "The branch does not follow the project format; send the division with the formatted one.",
        ),
        RuleCode::DivisionFrozen => (
            Protection,
            "The division is frozen; it changes only through a divergence and an approved amendment.",
        ),
        RuleCode::ParentNotEligible => (
            Protection,
            "The parent cannot open children yet; its approval, branch or spec has to be ready first.",
        ),
        RuleCode::WorkItemImmutable => (
            Friction,
            "A revision cannot move the record to another work item; send it again with the original one.",
        ),
        RuleCode::AbandonListMismatch => (
            Protection,
            "The open descendants differ from the confirmed list; the owner has to confirm the current one.",
        ),
        RuleCode::AbandonListTooLong => (
            Friction,
            "There are too many descendants for one call; abandon them by subtrees.",
        ),
    }
}

fn store_code(code: ErrorCode) -> (CodeGroup, &'static str) {
    match code {
        ErrorCode::InvalidInput => (
            Friction,
            "The request breaks the format of an argument or field; send it again in the right format.",
        ),
        ErrorCode::InvalidRecord => (
            Friction,
            "The record does not match the schema of its type; send it again with the listed fields fixed.",
        ),
        ErrorCode::InvalidSchema => (
            OmhlFailure,
            "A type definition inside omhl is invalid; no request can fix it.",
        ),
        ErrorCode::TypeNotFound => (
            Friction,
            "No node type has this name; send the request again with a type that exists.",
        ),
        ErrorCode::RelationTypeNotFound => (
            Friction,
            "No relation type has this name; send the request again with one that exists.",
        ),
        ErrorCode::TenantNotFound => (
            OmhlFailure,
            "The database does not have the project that omhl should have created on opening it.",
        ),
        ErrorCode::ReservedId => (
            Friction,
            "The id belongs to a native node; send the request again with another id.",
        ),
        ErrorCode::ForkRejected => (
            Friction,
            "The base is an old version of the record; read the current one and send the request again.",
        ),
        ErrorCode::CycleRejected => (
            Friction,
            "The relation would close a cycle; send the request without it or with another target.",
        ),
        ErrorCode::IdempotencyConflict => (
            Friction,
            "The key already recorded a different request; send this one with a new key.",
        ),
        ErrorCode::ChainBroken => (
            OmhlFailure,
            "The stored chain of records does not verify; the database needs repair.",
        ),
        ErrorCode::Busy => (
            OmhlFailure,
            "The database stayed locked past the retries; omhl could not serve.",
        ),
        ErrorCode::StoreError => (OmhlFailure, "The database could not be read or written."),
        ErrorCode::Internal => (
            OmhlFailure,
            "omhl reached a state it does not expect; this is a bug.",
        ),
    }
}

fn rows() -> impl Iterator<Item = Row> {
    let rules = RuleCode::ALL.iter().map(|code| {
        let (group, reason) = rule_code(*code);
        (code.as_str(), group, reason)
    });
    let store = ErrorCode::ALL.iter().map(|code| {
        let (group, reason) = store_code(*code);
        (code.as_str(), group, reason)
    });

    rules.chain(store).chain(TEXT_CODES.iter().copied())
}

pub fn code_has_group(code: &str) -> bool {
    group_of(code).is_some()
}

pub(super) fn group_of(code: &str) -> Option<CodeGroup> {
    rows()
        .find(|(listed, _, _)| *listed == code)
        .map(|(_, group, _)| group)
}

pub(super) fn report_codes() -> Value {
    let groups: Vec<Value> = CodeGroup::ALL
        .into_iter()
        .map(|group| {
            let mut codes: Vec<(&str, &str)> = rows()
                .filter(|(_, of, _)| *of == group)
                .map(|(code, _, reason)| (code, reason))
                .collect();
            codes.sort_unstable();
            let codes: Vec<Value> = codes
                .into_iter()
                .map(|(code, reason)| json!({ "code": code, "reason": reason }))
                .collect();

            json!({ "group": group.as_str(), "codes": codes })
        })
        .collect();

    json!({ "groups": groups })
}
