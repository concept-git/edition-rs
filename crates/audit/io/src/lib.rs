//! Committed facts for one tenant, with erasure that later facts cannot undo.

mod adapters;
mod api;
use audit_app as usecase;
use audit_domain as domain;

pub use api::*;
