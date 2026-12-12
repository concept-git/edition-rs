pub mod grouping;
mod toc;

pub use toc::{TocShape, within_seven};

pub struct SpaceName(String);

impl SpaceName {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let name = raw.trim();
        if name.is_empty() {
            return Err("space name is required");
        }
        if name.chars().count() > 120 {
            return Err("space name is too long");
        }
        if name.chars().any(|c| c.is_control()) {
            return Err("space name is invalid");
        }
        Ok(Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpaceKind {
    Authored,
    Synced,
}

impl SpaceKind {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        match raw {
            "authored" => Ok(Self::Authored),
            "synced" => Ok(Self::Synced),
            _ => Err("space kind is invalid"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Authored => "authored",
            Self::Synced => "synced",
        }
    }
}

pub struct PagePath(String);

impl PagePath {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let path = raw.trim();
        if path.is_empty() {
            return Err("page path is required");
        }
        if path.chars().count() > 512 {
            return Err("page path is too long");
        }
        if path.starts_with('/')
            || path.ends_with('/')
            || path.contains("//")
            || path.contains('\\')
            || path.chars().any(|c| c.is_control())
        {
            return Err("page path is invalid");
        }
        if path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return Err("page path is invalid");
        }
        Ok(Self(path.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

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

pub struct PageBody(String);

impl PageBody {
    pub const MAX_BYTES: usize = 2 * 1024 * 1024;

    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        if raw.len() > Self::MAX_BYTES {
            return Err("page body is larger than 2MiB");
        }
        Ok(Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

/// Optimistic lock. Zero is not a stored revision.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Revision(u64);

impl Revision {
    pub fn first() -> Self {
        Self(1)
    }

    pub fn parse(raw: i64) -> Result<Self, &'static str> {
        if raw <= 0 {
            return Err("revision is invalid");
        }
        Ok(Self(raw as u64))
    }

    pub fn get(self) -> i64 {
        self.0 as i64
    }

    pub fn matches(self, current: i64) -> bool {
        self.get() == current
    }

    pub fn next(self) -> Option<Self> {
        if self.0 >= i64::MAX as u64 {
            None
        } else {
            Some(Self(self.0 + 1))
        }
    }
}
