/// Why a record is refused; the caller owns the code and the text shown to who wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    ContextMissing,
    OriginInvalid,
    OriginImmutable,
    BasisNotAllowed,
    ConfirmationRequired,
    ConfirmationInvalid,
    KindMissing,
    KindInvalid,
    RestsOnTargetType,
    RestsOnArchitecture,
    GuidelineRetired,
    RetirementByCommandOnly,
    ReactivationUnsupported,
    TranspositionConfirmationRequired,
    TranspositionConfirmationReused,
    TranspositionTransitionInvalid,
    DiscardedOptionRequired,
    FileSourceInEvidence,
    CitedFactMissing,
    FileSourceRequired,
    ExcerptRequired,
    FileSourceUnreadable,
    ExcerptNotFound,
    ReviewTargetInvalid,
    ReviewTargetWithoutContext,
    ReviewFailedSourcesInvalid,
    ReviewAuthorForbidden,
}

/// The reason and the pointer, inside the item, of what caused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub reason: Reason,
    pub pointer: String,
}

impl Refusal {
    pub(crate) fn new(reason: Reason, pointer: impl Into<String>) -> Refusal {
        Refusal {
            reason,
            pointer: pointer.into(),
        }
    }
}
