use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NestingConfig {
    pub min_owner_answers: u32,
    pub max_gaps: u32,
}

impl Default for NestingConfig {
    fn default() -> Self {
        Self {
            min_owner_answers: 5,
            max_gaps: 15,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnerRelease {
    pub id: String,
    pub by: String,
    pub phrase: String,
    pub reason: String,
    pub answers: u32,
    pub min_owner_answers: u32,
    pub ambiguity: u32,
    pub ambiguity_limit: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnerAnswerFacts {
    pub count: usize,
    pub release: Option<OwnerRelease>,
}

impl OwnerAnswerFacts {
    pub fn meets_minimum(&self, min_owner_answers: u32) -> bool {
        min_owner_answers == 0 || self.count >= min_owner_answers as usize || self.release.is_some()
    }
}
