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
