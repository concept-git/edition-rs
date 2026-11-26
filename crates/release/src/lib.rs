//! Immutable content release: one current version per space, with rollback.

mod adapters;
mod api;
mod domain;
mod usecase;

pub use api::*;
