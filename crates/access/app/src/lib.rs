#![allow(async_fn_in_trait)]
pub use access_domain as domain;
pub mod usecase;
pub use usecase::*;

pub use domain::SubjectKind;
