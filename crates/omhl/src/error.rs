use std::fmt;

use hexcore::HexcoreError;
use hexlog::Reason;

use crate::guidance::Guidance;

// A literal, not a const: concat! in both session-id messages accepts only literals.
macro_rules! session_id_max_utf16 {
    () => {
        "100"
    };
}
pub(crate) use session_id_max_utf16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OmhlError {
    Hexcore(HexcoreError),
    /// `pointer` é um JSON Pointer (RFC 6901); vazio quando não se aplica.
    Rule {
        code: RuleCode,
        pointer: String,
    },
    /// `Rule` com o identificador que causou a recusa para compor a mensagem.
    RuleWithId {
        code: RuleCode,
        pointer: String,
        id: String,
    },
}

impl OmhlError {
    pub fn rule(code: RuleCode, pointer: &str) -> OmhlError {
        OmhlError::Rule {
            code,
            pointer: pointer.to_owned(),
        }
    }

    pub fn rule_with_id(code: RuleCode, pointer: &str, id: &str) -> OmhlError {
        OmhlError::RuleWithId {
            code,
            pointer: pointer.to_owned(),
            id: id.to_owned(),
        }
    }
}

impl From<Reason> for RuleCode {
    fn from(reason: Reason) -> Self {
        match reason {
            Reason::ContextMissing => RuleCode::WorkItemNotFound,
            Reason::OriginInvalid => RuleCode::OriginInvalid,
            Reason::OriginImmutable => RuleCode::OriginImmutable,
            Reason::BasisNotAllowed => RuleCode::BasisNotAllowed,
            Reason::ConfirmationRequired => RuleCode::ConfirmationRequired,
            Reason::ConfirmationInvalid => RuleCode::ConfirmationInvalid,
            Reason::KindMissing => RuleCode::KindMissing,
            Reason::KindInvalid => RuleCode::KindInvalid,
            Reason::RestsOnTargetType => RuleCode::RestsOnTargetType,
            Reason::RestsOnArchitecture => RuleCode::RestsOnArchitecture,
            Reason::GuidelineRetired => RuleCode::GuidelineRetired,
            Reason::RetirementByCommandOnly => RuleCode::GuidelineRetireByCommand,
            Reason::ReactivationUnsupported => RuleCode::ReactivationUnsupported,
            Reason::TranspositionConfirmationRequired => {
                RuleCode::TranspositionConfirmationRequired
            }
            Reason::TranspositionConfirmationReused => RuleCode::TranspositionConfirmationReused,
            Reason::TranspositionTransitionInvalid => RuleCode::TranspositionTransitionInvalid,
            Reason::DiscardedOptionRequired => RuleCode::DiscardedOptionRequired,
            Reason::FileSourceInEvidence => RuleCode::FileSourceInEvidence,
            Reason::CitedFactMissing => RuleCode::CitedFactMissing,
            Reason::FileSourceRequired => RuleCode::FileSourceRequired,
            Reason::ExcerptRequired => RuleCode::ExcerptRequired,
            Reason::FileSourceUnreadable => RuleCode::FileSourceUnreadable,
            Reason::ExcerptNotFound => RuleCode::ExcerptNotFound,
            Reason::ReviewFailedSourcesInvalid => RuleCode::ReviewFailedSourcesInvalid,
            Reason::ReviewAuthorForbidden => RuleCode::ReviewAuthorForbidden,
            Reason::ReviewTargetInvalid | Reason::ReviewTargetWithoutContext => {
                RuleCode::ReviewTargetInvalid
            }
        }
    }
}

impl From<HexcoreError> for OmhlError {
    fn from(error: HexcoreError) -> Self {
        OmhlError::Hexcore(error)
    }
}

impl fmt::Display for OmhlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OmhlError::Hexcore(error) => write!(f, "{error}"),
            OmhlError::Rule { code, pointer } if pointer.is_empty() => {
                write!(f, "{}", code.as_str())
            }
            OmhlError::Rule { code, pointer } => write!(f, "{} at {pointer}", code.as_str()),
            OmhlError::RuleWithId { code, pointer, id } if pointer.is_empty() => {
                write!(f, "{} ({id})", code.as_str())
            }
            OmhlError::RuleWithId { code, pointer, id } => {
                write!(f, "{} ({id}) at {pointer}", code.as_str())
            }
        }
    }
}

impl std::error::Error for OmhlError {}

/// The list comes from the declaration itself, so a new variant cannot be left out of it.
macro_rules! listed_enum {
    ($(#[$meta:meta])* pub enum $name:ident { $($variant:ident,)+ }) => {
        $(#[$meta])*
        pub enum $name {
            $($variant,)+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant,)+];
        }
    };
}

listed_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum RuleCode {
        IdNamespace,
        UseCloseWorkItem,
        InvalidTransition,
        WorkItemNotFound,
        WorkItemClosed,
        WorkItemTypeUnknown,
        TypeChangeLoosens,
        CheckLooseningRefused,
        CheckNotFound,
        AttestationIdMismatch,
        AttestationIdTooLong,
        SnapshotNotHead,
        SnapshotDirty,
        ProbeFailed,
        OutcomeImmutable,
        ReactivationUnsupported,
        WhereEqTooMany,
        WhereEqValueTooLong,
        GateInconsistent,
        SnapshotTreeMismatch,
        CheckRunAuthor,
        AttestationIncomplete,
        ConfirmationRequired,
        ConfirmationInvalid,
        KindMissing,
        KindInvalid,
        CheckLabelInvalid,
        OriginInvalid,
        OriginImmutable,
        OriginRequired,
        BasisNotAllowed,
        RestsOnArchitecture,
        RestsOnTargetType,
        GuidelineRetireByCommand,
        GuidelineRetired,
        TranspositionConfirmationRequired,
        TranspositionConfirmationReused,
        TranspositionTransitionInvalid,
        AdjustmentCommitInvalid,
        RoleUnknown,
        RoleLost,
        RoleRecordForbidden,
        RoleRevisionForbidden,
        RoleAnswerForbidden,
        RoleRetirementForbidden,
        MixedAuthors,
        InvalidSessionId,
        ReviewBaseInvalid,
        DivisionInvalid,
        DivisionConfirmationReused,
        DivisionApprovalImmutable,
        DivisionAmendmentReserved,
        DivisionAmendmentNotApproved,
        DivisionChildNotAbandoned,
        DivisionBranchMismatch,
        DivisionFrozen,
        ParentNotEligible,
        WorkItemImmutable,
        AbandonListMismatch,
        AbandonListTooLong,
        FieldSetByOmhl,
        DiscardedOptionRequired,
        FileSourceInEvidence,
        CitedFactMissing,
        FileSourceRequired,
        ExcerptRequired,
        FileSourceUnreadable,
        ExcerptNotFound,
        ReviewTargetInvalid,
        ReviewFailedSourcesInvalid,
        ReviewImmutable,
        ReviewAuthorForbidden,
    }
}

impl RuleCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            RuleCode::IdNamespace => "id-namespace",
            RuleCode::UseCloseWorkItem => "use-close-work-item",
            RuleCode::InvalidTransition => "invalid-transition",
            RuleCode::WorkItemNotFound => "work-item-not-found",
            RuleCode::WorkItemTypeUnknown => "work-item-type-unknown",
            RuleCode::TypeChangeLoosens => "type-change-loosens",
            RuleCode::CheckLooseningRefused => "check-loosening-refused",
            RuleCode::WorkItemClosed => "work-item-closed",
            RuleCode::CheckNotFound => "check-not-found",
            RuleCode::AttestationIdMismatch => "attestation-id-mismatch",
            RuleCode::AttestationIdTooLong => "attestation-id-too-long",
            RuleCode::SnapshotNotHead => "snapshot-not-head",
            RuleCode::SnapshotDirty => "snapshot-dirty",
            RuleCode::ProbeFailed => "probe-failed",
            RuleCode::OutcomeImmutable => "outcome-immutable",
            RuleCode::ReactivationUnsupported => "reactivation-unsupported",
            RuleCode::WhereEqTooMany => "where-eq-too-many",
            RuleCode::WhereEqValueTooLong => "where-eq-value-too-long",
            RuleCode::GateInconsistent => "gate-inconsistent",
            RuleCode::SnapshotTreeMismatch => "snapshot-tree-mismatch",
            RuleCode::CheckRunAuthor => "check-run-author",
            RuleCode::AttestationIncomplete => "attestation-incomplete",
            RuleCode::ConfirmationRequired => "confirmation-required",
            RuleCode::ConfirmationInvalid => "confirmation-invalid",
            RuleCode::KindMissing => "kind-missing",
            RuleCode::KindInvalid => "kind-invalid",
            RuleCode::CheckLabelInvalid => "check-label-invalid",
            RuleCode::OriginInvalid => "origin-invalid",
            RuleCode::OriginImmutable => "origin-immutable",
            RuleCode::OriginRequired => "origin-required",
            RuleCode::BasisNotAllowed => "basis-not-allowed",
            RuleCode::RestsOnArchitecture => "rests-on-architecture",
            RuleCode::RestsOnTargetType => "rests-on-target-type",
            RuleCode::GuidelineRetireByCommand => "guideline-retire-by-command",
            RuleCode::GuidelineRetired => "guideline-retired",
            RuleCode::TranspositionConfirmationRequired => "transposition-confirmation-required",
            RuleCode::TranspositionConfirmationReused => "transposition-confirmation-reused",
            RuleCode::TranspositionTransitionInvalid => "transposition-transition-invalid",
            RuleCode::AdjustmentCommitInvalid => "adjustment-commit-invalid",
            RuleCode::RoleUnknown => "role-unknown",
            RuleCode::RoleLost => "role-lost",
            RuleCode::RoleRecordForbidden => "role-record-forbidden",
            RuleCode::RoleRevisionForbidden => "role-revision-forbidden",
            RuleCode::RoleAnswerForbidden => "role-answer-forbidden",
            RuleCode::RoleRetirementForbidden => "role-retirement-forbidden",
            RuleCode::MixedAuthors => "mixed-authors",
            RuleCode::InvalidSessionId => "invalid-session-id",
            RuleCode::ReviewBaseInvalid => "review-base-invalid",
            RuleCode::DivisionInvalid => "division-invalid",
            RuleCode::DivisionConfirmationReused => "division-confirmation-reused",
            RuleCode::DivisionApprovalImmutable => "division-approval-immutable",
            RuleCode::DivisionAmendmentReserved => "division-amendment-reserved",
            RuleCode::DivisionAmendmentNotApproved => "division-amendment-not-approved",
            RuleCode::DivisionChildNotAbandoned => "division-child-not-abandoned",
            RuleCode::DivisionBranchMismatch => "division-branch-mismatch",
            RuleCode::DivisionFrozen => "division-frozen",
            RuleCode::ParentNotEligible => "parent-not-eligible",
            RuleCode::WorkItemImmutable => "work-item-immutable",
            RuleCode::AbandonListMismatch => "abandon-list-mismatch",
            RuleCode::AbandonListTooLong => "abandon-list-too-long",
            RuleCode::FieldSetByOmhl => "field-set-by-omhl",
            RuleCode::DiscardedOptionRequired => "discarded-option-required",
            RuleCode::FileSourceInEvidence => "file-source-in-evidence",
            RuleCode::CitedFactMissing => "cited-fact-missing",
            RuleCode::FileSourceRequired => "file-source-required",
            RuleCode::ExcerptRequired => "excerpt-required",
            RuleCode::FileSourceUnreadable => "file-source-unreadable",
            RuleCode::ExcerptNotFound => "excerpt-not-found",
            RuleCode::ReviewTargetInvalid => "review-target-invalid",
            RuleCode::ReviewFailedSourcesInvalid => "review-failed-sources-invalid",
            RuleCode::ReviewImmutable => "review-immutable",
            RuleCode::ReviewAuthorForbidden => "review-author-forbidden",
        }
    }

    pub fn guidance(self) -> Option<Guidance> {
        match self {
            RuleCode::WorkItemTypeUnknown => Some(Guidance {
                cause: "the work item has no type the project's matrix knows",
                next_step: "record the type with omhl append (field type) on the work item, or name the branch with its prefix in the table",
            }),
            RuleCode::KindMissing => Some(Guidance {
                cause: "the guideline has no kind",
                next_step: "set kind to business or architecture in the item data and append again",
            }),
            RuleCode::KindInvalid => Some(Guidance {
                cause: "the guideline kind must be business or architecture",
                next_step: "set kind to business or architecture in the item data and append again",
            }),
            RuleCode::CheckLabelInvalid => Some(Guidance {
                cause: "a check concern or variant can only use lowercase letters a-z, digits 0-9 and hyphen",
                next_step: "rewrite concern and variant with only [a-z0-9-], 1 to 40 characters each, and append again",
            }),
            RuleCode::OriginInvalid => Some(Guidance {
                cause: "only a business premise can carry origin late; a technical premise or one without kind cannot",
                next_step: "drop origin from the premise, or set kind to business when the premise is a late business one, and append again",
            }),
            RuleCode::BasisNotAllowed => Some(Guidance {
                cause: "only the critic or the solo flow can mark basis, and only on a technical premise they confirm",
                next_step: "drop basis from the premise, or confirm a technical premise as the critic or the solo flow with basis code or measurement, and append again",
            }),
            RuleCode::OriginImmutable => Some(Guidance {
                cause: "a revision cannot add, change or drop the origin of a premise",
                next_step: "keep the origin the premise already has, or append a new premise with the origin you need",
            }),
            RuleCode::WorkItemImmutable => Some(Guidance {
                cause: "a revision cannot move an interview record to another work item",
                next_step: "keep the original work_item, or retire the record and append the exchange to the correct open work item",
            }),
            RuleCode::OriginRequired => Some(Guidance {
                cause: "the work item already has a decision, so a new business premise is late and must carry origin late",
                next_step: "on creation, add origin late to the premise data and append again; when a revision turns a premise into a business one, append a new premise with origin late instead, because adding origin in a revision gives origin-immutable",
            }),
            RuleCode::RestsOnArchitecture => Some(Guidance {
                cause: "a guideline cannot rest on an architecture guideline; only a decision or a premise can",
                next_step: "rest it on a business guideline, or record the link from a decision",
            }),
            RuleCode::RestsOnTargetType => Some(Guidance {
                cause: "a guideline can only rest on another guideline",
                next_step: "rest the guideline on a business guideline, or move the premise under a decision",
            }),
            RuleCode::GuidelineRetireByCommand => Some(Guidance {
                cause: "a guideline can only be retired by the retire command",
                next_step: "retire a guideline with omhl guideline retire",
            }),
            RuleCode::GuidelineRetired => Some(Guidance {
                cause: "a retired guideline cannot be transposed, anchored or have its transposition changed",
                next_step: "point the record at a guideline in force",
            }),
            RuleCode::TranspositionConfirmationRequired => Some(Guidance {
                cause: "declaring or revoking a complete transposition needs the owner's confirmation",
                next_step: "add transposition_confirmed_by with by person:<name> and the owner's literal question and answer",
            }),
            RuleCode::TranspositionConfirmationReused => Some(Guidance {
                cause: "the confirmation is a copy of the one already stored; each declaration or revocation needs a new answer from the owner",
                next_step: "ask the owner again and record the new literal question and answer",
            }),
            RuleCode::AdjustmentCommitInvalid => Some(Guidance {
                cause: "a harness adjustment commit must be 40 to 64 lowercase hexadecimal characters",
                next_step: "pin the full lowercase SHA of the commit that made the adjustment",
            }),
            RuleCode::TranspositionTransitionInvalid => Some(Guidance {
                cause: "this change of transposition is not allowed through append",
                next_step: "declare transposed only from partially-transposed and revoke only from transposed; the close writes partially-transposed",
            }),
            RuleCode::FieldSetByOmhl => Some(Guidance {
                cause: "omhl fills this field, so the request cannot send it",
                next_step: "drop the field and append again",
            }),
            RuleCode::DiscardedOptionRequired => Some(Guidance {
                cause: "a decision names the option it discarded and why; a statement with a single possible path is something seen, not a decision",
                next_step: "add discarded with option and reason, or record what was seen as a fact, and append again",
            }),
            RuleCode::FileSourceInEvidence => Some(Guidance {
                cause: "the evidence of a decision cites a file only through a fact whose excerpt omhl checked",
                next_step: "record a fact with that source and an excerpt and cite the fact id; when the first word is a project file only because it is the command, write the program first, as in `sh scripts/x.sh --flag`",
            }),
            RuleCode::CitedFactMissing => Some(Guidance {
                cause: "the evidence cites a fact that does not exist or is retired",
                next_step: "cite one id per source, with nothing around or after it, of a current fact; when it does not exist, record it earlier in the same request or before it",
            }),
            RuleCode::FileSourceRequired => Some(Guidance {
                cause: "a fact with basis code or with an excerpt needs a file of the project as its source",
                next_step: "give the path relative to the project, or record what a command shows as a measurement without excerpt",
            }),
            RuleCode::ExcerptRequired => Some(Guidance {
                cause: "a fact whose source is a file needs an excerpt of it",
                next_step: "copy the lines into excerpt; when the first word is a project file only because it is the command, write the program first, as in `sh scripts/x.sh --flag`",
            }),
            RuleCode::FileSourceUnreadable => Some(Guidance {
                cause: "the source file is not UTF-8, is above 1 MiB or cannot be read",
                next_step: "record a measurement whose source is the command that shows what you saw",
            }),
            RuleCode::ExcerptNotFound => Some(Guidance {
                cause: "the excerpt is not in the source file",
                next_step: "commit the file first, then copy the text as the file is at HEAD, without line numbers; a file git ignores is read from disk",
            }),
            RuleCode::ReviewTargetInvalid => Some(Guidance {
                cause: "only a current decision with discarded and work_item can be reviewed",
                next_step: "point decision at a reviewable decision; one without work_item is first revised with it",
            }),
            RuleCode::ReviewFailedSourcesInvalid => Some(Guidance {
                cause: "failed lists evidence sources of the decision, empty when supported and at least one when unsupported",
                next_step: "copy the failing sources from the evidence, or change the verdict",
            }),
            RuleCode::ReviewImmutable => Some(Guidance {
                cause: "a review is not revised or retired",
                next_step: "record a new review; the latest one counts",
            }),
            RuleCode::ReviewAuthorForbidden => Some(Guidance {
                cause: "the reviewer wrote a revision of this decision",
                next_step: "ask the verifier or a person at a terminal",
            }),
            RuleCode::RoleUnknown => Some(Guidance {
                cause: "OMHL_ROLE accepts only the seven hook-managed agent roles and is only accepted under Claude Code",
                next_step: "unset OMHL_ROLE, or set it to one of the seven hook-managed agent roles while running under Claude Code",
            }),
            RuleCode::RoleLost => Some(Guidance {
                cause: "a plugin agent sent this request, but OMHL_ROLE was lost on the way: another PreToolUse hook rewrote the command",
                next_step: "stop and tell the owner: the other PreToolUse hook of Bash must leave commands that mention omhl untouched",
            }),
            RuleCode::RoleRecordForbidden => Some(Guidance {
                cause: "the role is not allowed to record this node or relation type, or this content (a divergence is created open), or the relation origin does not exist or is not its own",
                next_step: "append only the types and content the role may write, or leave this record to the role that owns it",
            }),
            RuleCode::RoleRevisionForbidden => Some(Guidance {
                cause: "the role may only revise nodes it recorded (or confirm an assumed premise when allowed), and never change a premise or gap kind, close a divergence, or move a contradicted node out of its work item; a confirmed premise or a closed divergence is not revised again",
                next_step: "append a new node of your own instead, or ask the owner to make the change",
            }),
            RuleCode::RoleAnswerForbidden => Some(Guidance {
                cause: "the critic answers only a technical gap, and solo answers a business or untyped gap only from a person-confirmed premise",
                next_step: "leave the gap to the owner, confirm the premise with a person, or point the answers relation at a technical gap",
            }),
            RuleCode::RoleRetirementForbidden => Some(Guidance {
                cause: "this caller may not retire this node or relation",
                next_step: "ask the verifier or the owner to retire the contradicts relation; nobody retires what they recorded",
            }),
            RuleCode::MixedAuthors => Some(Guidance {
                cause: "the batch mixes records of the solo role with records of the main session",
                next_step: "send one append request per author",
            }),
            RuleCode::InvalidSessionId => Some(Guidance {
                cause: concat!(
                    "CLAUDE_CODE_SESSION_ID is set but empty, is not UTF-8, is longer than ",
                    session_id_max_utf16!(),
                    " UTF-16 units or equals outside-claude-code"
                ),
                next_step: "unset CLAUDE_CODE_SESSION_ID, or run omhl inside a Claude Code session",
            }),
            RuleCode::ReviewBaseInvalid => Some(Guidance {
                cause: "the review base is not valid, so there is no range to review",
                next_step: "pass a --base that names the integration branch the pull request targets",
            }),
            RuleCode::TypeChangeLoosens => Some(Guidance {
                cause: "the new work item type asks for less than the current type, which loosens what the work item must deliver",
                next_step: "keep the current type, or ask the owner to make the change with --owner-override, run outside Claude Code",
            }),
            RuleCode::DivisionInvalid => Some(Guidance {
                cause: "the division child list has an invalid id, duplicate id, cycle, unknown dependency, or collides with an existing item or another parent",
                next_step: "fix the child list or abandon the existing item and use a new child id",
            }),
            RuleCode::DivisionConfirmationReused => Some(Guidance {
                cause: "the division confirmation reuses the same question and answer pair as the stored approval",
                next_step: "ask the owner a new question with person:<name>",
            }),
            RuleCode::DivisionApprovalImmutable => Some(Guidance {
                cause: "the division plan did not change, so the stored confirmed_by cannot be dropped or altered",
                next_step: "copy the stored division.confirmed_by into the revision",
            }),
            RuleCode::DivisionAmendmentReserved => Some(Guidance {
                cause: "division.amendment is only valid after the division is frozen",
                next_step: "omit amendment before freeze and update the plan with confirmed_by",
            }),
            RuleCode::DivisionAmendmentNotApproved => Some(Guidance {
                cause: "a frozen division cannot change without a matching approved parent amendment in the same request",
                next_step: "validate the amendment file, close any removed open children with omhl close --abandon, and send the parent divergence revision to spec-stale with that amendment together with the parent division in one omhl append; if that divergence was already sent to spec-stale alone, revise it back to open first and then send both in one omhl append",
            }),
            RuleCode::DivisionChildNotAbandoned => Some(Guidance {
                cause: "a child removed from the division is still open, delivered, or failed-delivery rather than reserved or abandoned",
                next_step: "abandon an open child with omhl close --abandon before the omhl append that removes it, or keep an already delivered or failed child in the division",
            }),
            RuleCode::DivisionBranchMismatch => Some(Guidance {
                cause: "the division branch does not match the project format for this parent work item",
                next_step: "use the parent's formatted branch",
            }),
            RuleCode::DivisionFrozen => Some(Guidance {
                cause: "the work item is already frozen, branched, or has recorded children, so its division cannot be added, changed, or removed directly",
                next_step: "finish as an ordinary item or abandon and restart a new parent for late division, or record a divergence and approved amendment for a frozen plan",
            }),
            RuleCode::ParentNotEligible => Some(Guidance {
                cause: "the parent work item is not eligible to open children yet",
                next_step: "record division.confirmed_by, create the parent branch, or fix omhl spec validate",
            }),
            RuleCode::CheckLooseningRefused => Some(Guidance {
                cause: "the revised check turns blocking off, removes its run or moves a blocking check out of the required events, which loosens a check already stored",
                next_step: "keep the check blocking, with its run and on a required event, or ask the owner to retire the check and declare a new one",
            }),
            RuleCode::AbandonListMismatch => Some(Guidance {
                cause: "the --descendant list does not match the current open descendants",
                next_step: "show the updated table of open descendants to the owner and pass the new confirmation with --descendant, --by, --question, and --answer",
            }),
            RuleCode::AbandonListTooLong => Some(Guidance {
                cause: "the work item has more than 49 open descendants to abandon in one call",
                next_step: "abandon by subtrees first so each call closes at most 49 descendants",
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
