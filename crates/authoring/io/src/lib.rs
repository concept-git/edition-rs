//! Space, page, revision, and table of contents.

mod adapters;
mod api;
use authoring_app as usecase;
use authoring_app::follow;
use authoring_domain as domain;

pub use api::*;
