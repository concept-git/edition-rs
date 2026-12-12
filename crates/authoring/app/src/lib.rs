#![allow(async_fn_in_trait)]
pub use authoring_domain as domain;
pub mod usecase;
pub use usecase::*;
pub mod follow;
pub use follow::*;

#[derive(Debug)]
pub enum ReadError {
    NotFound,
    Unavailable(String),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::Unavailable(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReadError {}
