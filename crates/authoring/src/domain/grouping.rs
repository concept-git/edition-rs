/// Nesting level of a collection. The root is level 1, and level 3 is the deepest
/// collection that can still be stored.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CollectionDepth(u8);

impl CollectionDepth {
    pub const MAX: u8 = 3;
    pub const TOO_DEEP: &'static str = "a collection can be nested at most 3 levels";

    pub fn root() -> Self {
        Self(1)
    }

    pub fn parse(raw: i32) -> Result<Self, &'static str> {
        if (1..=i32::from(Self::MAX)).contains(&raw) {
            Ok(Self(raw as u8))
        } else {
            Err("collection depth is invalid")
        }
    }

    pub fn child(self) -> Result<Self, &'static str> {
        if self.0 >= Self::MAX {
            Err(Self::TOO_DEEP)
        } else {
            Ok(Self(self.0 + 1))
        }
    }

    pub fn get(self) -> i32 {
        i32::from(self.0)
    }
}

pub struct TagName(String);

impl TagName {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        name(
            raw,
            "tag name is required",
            "tag name is too long",
            "tag name is invalid",
        )
        .map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub struct CollectionName(String);

impl CollectionName {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        name(
            raw,
            "collection name is required",
            "collection name is too long",
            "collection name is invalid",
        )
        .map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn name(
    raw: &str,
    empty: &'static str,
    long: &'static str,
    invalid: &'static str,
) -> Result<String, &'static str> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(empty);
    }
    if name.chars().count() > 120 {
        return Err(long);
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(invalid);
    }
    Ok(name.to_string())
}
