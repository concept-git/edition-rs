//! Checked values. Constructors run at the HTTP boundary; later code trusts them.

#[derive(Clone, PartialEq, Eq)]
pub struct Email(String);

impl Email {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let email = raw.trim().to_lowercase();
        if email.len() > 254 {
            return Err("email is invalid");
        }
        let Some((local, domain)) = email.split_once('@') else {
            return Err("email is invalid");
        };
        if local.is_empty()
            || domain.len() < 3
            || !domain.contains('.')
            || domain.starts_with('.')
            || domain.ends_with('.')
            || email.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err("email is invalid");
        }
        Ok(Self(email))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub struct Password(String);

impl Password {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        if raw.chars().count() < 8 || raw.len() > 128 {
            return Err("password must be 8 to 128 characters");
        }
        Ok(Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password([redacted])")
    }
}

/// Consecutive wrong passwords for one user. Five locks the account, and a
/// later correct password cannot clear that lock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FailureCount(u32);

impl FailureCount {
    pub const LOCK_AT: u32 = 5;

    pub fn from_stored(value: i32) -> Option<Self> {
        u32::try_from(value).ok().map(Self)
    }

    pub fn is_locked(self) -> bool {
        self.0 >= Self::LOCK_AT
    }

    pub fn after_wrong_password(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    /// `None` once the account is locked, so a success cannot unlock it.
    pub fn cleared(self) -> Option<Self> {
        if self.is_locked() {
            None
        } else {
            Some(Self(0))
        }
    }

    pub fn as_stored(self) -> i32 {
        i32::try_from(self.0).unwrap_or(i32::MAX)
    }
}

/// A frozen tenant accepts neither a new login nor a change to its data.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TenantAccess {
    Open,
    Frozen,
}

impl TenantAccess {
    pub fn from_persisted(frozen: bool) -> Self {
        if frozen { Self::Frozen } else { Self::Open }
    }

    pub fn is_frozen(self) -> bool {
        matches!(self, Self::Frozen)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TenantName(String);

impl TenantName {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let name = raw.trim();
        if name.is_empty() {
            return Err("tenant name is required");
        }
        if name.chars().count() > 120 {
            return Err("tenant name is too long");
        }
        if name.chars().any(|c| c.is_control()) {
            return Err("tenant name is invalid");
        }
        Ok(Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TeamName(String);

impl TeamName {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let name = raw.trim();
        if name.is_empty() {
            return Err("team name is required");
        }
        if name.chars().count() > 80 {
            return Err("team name is too long");
        }
        if name.chars().any(|c| c.is_control()) {
            return Err("team name is invalid");
        }
        Ok(Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Owner,
    Member,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Member => "member",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "owner" => Some(Self::Owner),
            "member" => Some(Self::Member),
            _ => None,
        }
    }
}

/// A pending invitation can be accepted. Accepted and expired ones cannot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InvitationStatus {
    Pending,
    Accepted,
    Expired,
}

pub enum InvitationDenial {
    AlreadyAccepted,
    Expired,
}

impl InvitationStatus {
    pub fn from_row(accepted: bool, expired: bool) -> Self {
        if accepted {
            Self::Accepted
        } else if expired {
            Self::Expired
        } else {
            Self::Pending
        }
    }

    pub fn accept(self) -> Result<(), InvitationDenial> {
        match self {
            Self::Pending => Ok(()),
            Self::Accepted => Err(InvitationDenial::AlreadyAccepted),
            Self::Expired => Err(InvitationDenial::Expired),
        }
    }
}

/// The tenant must keep one owner. Deleting that owner is refused until
/// ownership has moved to someone else.
pub fn owner_deletion_refused(owner_count: usize, target_is_owner: bool) -> bool {
    target_is_owner && owner_count <= 1
}

/// Session principal. Owners and other tenant users are members.
/// Operators are not created by registration.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PrincipalKind {
    Member,
    Operator,
}

impl PrincipalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Operator => "operator",
        }
    }
}
