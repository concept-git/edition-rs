//! Immutable content release: one current version per space, with rollback.

mod adapters;
mod after;
mod api;
mod domain;
mod usecase;

pub use api::*;
