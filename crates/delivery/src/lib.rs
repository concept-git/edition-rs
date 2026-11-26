//! A private site on a platform hostname, reading only the current release.

mod adapters;
mod api;
mod domain;
mod follow;
mod usecase;

pub use api::*;
