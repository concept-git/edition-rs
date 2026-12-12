#![allow(async_fn_in_trait)]
pub use release_domain as domain;
pub mod usecase;
pub use usecase::*;
pub mod after;
pub use after::*;

use uuid::Uuid;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedPage {
    pub page_id: Uuid,
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub content_hash: String,
    pub trashed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedRelease {
    pub release_id: Uuid,
    pub space_id: Uuid,
    pub sequence: i64,
    pub pages: Vec<PublishedPage>,
}

#[derive(Debug)]
pub enum ReleaseReadError {
    Unavailable(String),
}

impl std::fmt::Display for ReleaseReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReleaseReadError {}

pub mod ports;
