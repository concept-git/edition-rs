//! A private site, a custom domain, and reading only the current release.
#![allow(async_fn_in_trait)]

mod adapters;
mod api;
mod domain;
mod follow;
mod usecase;

pub use api::*;
