//! Site names and which published pages a reader may see.

pub mod redirect;

mod hostname;
mod prefix;
pub mod project;

pub use hostname::{CustomHostname, admit_primary};
pub use prefix::{MountRefusal, admit_mount};

pub struct Slug(String);

impl Slug {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let slug = raw.trim().to_ascii_lowercase();
        if slug.is_empty() {
            return Err("slug is required");
        }
        if slug.len() > 63 {
            return Err("slug is too long");
        }
        let bytes = slug.as_bytes();
        let ok = bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
            && !slug.starts_with('-')
            && !slug.ends_with('-')
            && !slug.contains("--");
        if !ok {
            return Err("slug is invalid");
        }
        Ok(Self(slug))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub struct Hostname(String);

impl Hostname {
    pub fn for_slug(slug: &Slug) -> Self {
        Self(format!("{}.edition.test", slug.as_str()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A new site is private. This type has no public variant.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Private,
}

impl Visibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
        }
    }
}

pub fn lookup_host(raw: &str) -> Option<String> {
    let host = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || host.len() > 253
        || host.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    Some(host)
}

#[derive(Clone)]
pub struct ReleasedPage {
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub content_hash: String,
    pub trashed: bool,
}

pub fn visible(mut pages: Vec<ReleasedPage>) -> Vec<ReleasedPage> {
    pages.retain(|page| !page.trashed);
    pages.sort_by(|left, right| left.path.cmp(&right.path));
    pages
}

pub struct CanonicalPath(String);

impl CanonicalPath {
    pub fn parse(raw: &str) -> Option<Self> {
        let path = raw.trim().trim_matches('/');
        if path.is_empty()
            || path
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return None;
        }
        Some(Self(path.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }

    pub fn overlaps_prefix(&self, other: &Self) -> bool {
        let mut left_parts = self.0.split('/');
        let mut right_parts = other.0.split('/');
        loop {
            match (left_parts.next(), right_parts.next()) {
                (Some(left_part), Some(right_part)) if left_part == right_part => {}
                (Some(_), Some(_)) => return false,
                _ => return true,
            }
        }
    }
}

pub fn find<'a>(pages: &'a [ReleasedPage], path: &str) -> Option<&'a ReleasedPage> {
    let path = CanonicalPath::parse(path)?;
    pages.iter().find(|page| page.path == path.as_str())
}
