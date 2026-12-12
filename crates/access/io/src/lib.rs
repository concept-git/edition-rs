//! Space grants and page restrictions. Decisions stay here; authoring keeps pages.

mod adapters;
mod api;
use access_app as usecase;
use access_domain as domain;

pub use api::*;
