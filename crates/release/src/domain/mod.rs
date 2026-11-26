//! Retention, rollback, and the refusal to rewrite a release that was built.

mod bundle;
mod drift;

pub use bundle::{
    Bundle, DraftEntry, JobProgress, ListedNode, ListedPage, TocPlace, from_listing, manifest,
    progress, toc_places,
};
pub use drift::{Drift, blocks_import, confirm_seen, note_hotfix};

pub const RETAINED: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageFormat {
    Markdown,
    Html,
    Text,
}

impl PageFormat {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        match raw {
            "markdown" => Ok(Self::Markdown),
            "html" => Ok(Self::Html),
            "text" => Ok(Self::Text),
            _ => Err("page format is invalid"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Html => "html",
            Self::Text => "text",
        }
    }
}

pub struct ContentHash(String);

impl ContentHash {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let ok = raw.len() == 64
            && raw
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase());
        if ok {
            Ok(Self(raw.to_string()))
        } else {
            Err("content hash is invalid")
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[allow(dead_code)]
pub struct PageSnap {
    page_id: String,
    path: String,
    format: PageFormat,
    revision: u64,
    content_hash: ContentHash,
    trashed: bool,
}

impl PageSnap {
    pub fn parse(
        page_id: &str,
        path: &str,
        format: &str,
        revision: i64,
        content_hash: &str,
        trashed: bool,
    ) -> Result<Self, &'static str> {
        if page_id.is_empty() || page_id.chars().any(char::is_whitespace) {
            return Err("page id is invalid");
        }
        if path.is_empty() {
            return Err("page path is invalid");
        }
        let Some(revision) = u64::try_from(revision).ok().filter(|value| *value >= 1) else {
            return Err("revision is invalid");
        };
        Ok(Self {
            page_id: page_id.to_string(),
            path: path.to_string(),
            format: PageFormat::parse(format)?,
            revision,
            content_hash: ContentHash::parse(content_hash)?,
            trashed,
        })
    }
}

#[allow(dead_code)]
pub struct TocSnap {
    children: Vec<TocSnap>,
}

impl TocSnap {
    pub fn node(page_id: &str, children: Vec<TocSnap>) -> Result<Self, &'static str> {
        if page_id.is_empty() || page_id.chars().any(char::is_whitespace) {
            return Err("toc page is invalid");
        }
        Ok(Self { children })
    }
}

pub struct Snapshot {
    pages: Vec<PageSnap>,
    toc: Vec<TocSnap>,
}

impl Snapshot {
    pub fn new(pages: Vec<PageSnap>, toc: Vec<TocSnap>) -> Self {
        Self { pages, toc }
    }
}

#[derive(Debug)]
pub struct Immutable;

/// A built release keeps the snapshot it was sealed with.
pub fn refuse_replacement(existing: &Snapshot, proposed: &Snapshot) -> Result<(), Immutable> {
    let _ = (
        existing.pages.len(),
        existing.toc.len(),
        proposed.pages.len(),
        proposed.toc.len(),
    );
    Err(Immutable)
}

pub fn next_sequence(max: Option<u64>) -> Option<u64> {
    match max {
        None => Some(1),
        Some(current) if current < i64::MAX as u64 => Some(current + 1),
        Some(_) => None,
    }
}

pub fn sequence(raw: i64) -> Result<u64, &'static str> {
    u64::try_from(raw)
        .ok()
        .filter(|value| *value >= 1)
        .ok_or("release sequence is invalid")
}

/// Sequences to delete so the promoted release and at most `RETAINED - 1` others remain.
pub fn drop_oldest(oldest_first: &[u64], promoted: u64) -> Vec<u64> {
    let mut kept = oldest_first.to_vec();
    if !kept.contains(&promoted) {
        kept.push(promoted);
    }
    kept.sort_unstable();
    kept.dedup();
    let mut dropped = Vec::new();
    while kept.len() > RETAINED {
        let Some(pos) = kept.iter().position(|sequence| *sequence != promoted) else {
            break;
        };
        dropped.push(kept.remove(pos));
    }
    dropped
}

pub enum Rollback {
    Move,
    NotOlder,
}

pub fn rollback(current: Option<u64>, target: u64) -> Rollback {
    match current {
        Some(sequence) if target < sequence => Rollback::Move,
        Some(_) => Rollback::NotOlder,
        None => Rollback::Move,
    }
}

pub enum Discard {
    Remove,
    IsCurrent,
}

pub fn discard(current: Option<u64>, target: u64) -> Discard {
    if current == Some(target) {
        Discard::IsCurrent
    } else {
        Discard::Remove
    }
}
