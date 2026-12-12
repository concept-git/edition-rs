//! A private site, a custom domain, and reading only the current release.
#![allow(async_fn_in_trait)]

mod adapters;
mod api;
use delivery_domain as domain;
mod follow;
use delivery_app as usecase;

pub use api::*;
