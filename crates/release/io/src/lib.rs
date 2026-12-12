//! Immutable content release: one current version per space, with rollback.

mod adapters;
use release_app::after;
mod api;
use release_app as usecase;

pub use api::*;
