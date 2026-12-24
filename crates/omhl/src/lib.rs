#![cfg_attr(not(test), deny(clippy::non_ascii_literal))]

#[cfg(not(target_os = "linux"))]
compile_error!("omhl supports only Linux; build it on Linux");

pub mod adapters;
pub mod app;
pub mod byproduct;
pub mod close_adjustments;
pub mod delivery_gate;
pub mod error;
pub mod extensions;
pub mod facade;
pub mod gate;
pub mod git_snapshot;
pub mod graphs;
pub mod guard;
pub mod guidance;
pub use hexlog::guideline_axes;
pub mod loader_guideline;
pub mod mechanical;
pub mod native;
pub mod ports;
pub mod probe;
pub mod project;
pub mod projection;
pub mod provider;
pub mod render;
pub mod runner;
mod telemetry;
#[cfg(test)]
mod test_support;
pub mod workflow;
