#![cfg_attr(not(test), deny(clippy::non_ascii_literal))]

mod catalog;
pub mod gap;
pub mod guideline_axes;

pub use crate::catalog::{
    CallerTerms, GAP_NAMESPACE, GUIDELINE_NAMESPACE, PREMISE_NAMESPACE, RESTS_ON_RELATION,
    histories, namespace_of,
};

#[cfg(test)]
mod test_support;
