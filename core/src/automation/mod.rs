//! Automations: trigger → condition → action.

pub mod conditions;
pub mod engine;
pub mod lua;
pub mod model;

pub use engine::Engine;
pub use model::Automation;
