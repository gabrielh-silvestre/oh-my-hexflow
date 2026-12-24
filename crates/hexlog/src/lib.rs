#![cfg_attr(not(test), deny(clippy::non_ascii_literal))]

mod catalog;
pub mod confirmation;
pub mod gap;
pub mod guideline;
pub mod guideline_axes;
pub mod premise;
mod refusal;
pub mod rests_on;

pub use crate::catalog::{
    CallerTerms, GAP_NAMESPACE, GUIDELINE_NAMESPACE, PREMISE_NAMESPACE, RESTS_ON_RELATION,
    histories, namespace_of,
};
pub use crate::refusal::{Reason, Refusal};

#[cfg(test)]
mod test_support;
