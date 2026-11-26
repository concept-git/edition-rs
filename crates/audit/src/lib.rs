//! Committed facts for one tenant, with erasure that later facts cannot undo.

mod adapters;
mod api;
mod domain;
mod usecase;

pub use api::*;
