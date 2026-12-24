use crate::guideline_axes::FORCE_RETIRED;
use crate::refusal::Reason;

const GUIDELINE: &str = "guideline";
const ARCHITECTURE_KIND: &str = "architecture";

/// The record a relation points to, as far as the caller knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target<'a> {
    pub type_name: &'a str,
    pub kind: Option<&'a str>,
    pub force: Option<&'a str>,
}

pub fn validate_rests_on(source_type: &str, target: Target<'_>) -> Result<(), Reason> {
    if source_type == GUIDELINE {
        if target.type_name != GUIDELINE {
            return Err(Reason::RestsOnTargetType);
        }
        if target.kind == Some(ARCHITECTURE_KIND) {
            return Err(Reason::RestsOnArchitecture);
        }
    }

    validate_target_in_force(target)
}

pub fn validate_target_in_force(target: Target<'_>) -> Result<(), Reason> {
    if target.type_name == GUIDELINE && target.force == Some(FORCE_RETIRED) {
        return Err(Reason::GuidelineRetired);
    }

    Ok(())
}
