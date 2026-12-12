//! Kinds, scopes, and the rules for issuing, revoking, and anonymizing credentials.
//! No database, HTTP, or hash algorithm.

use uuid::Uuid;

/// Which credential a row is. Management acts for a member. API acts for one space.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Management,
    Api,
}

/// A module a management credential may call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ManagementScope {
    Identity,
    Content,
    Release,
    Delivery,
    Audit,
}

impl ManagementScope {
    const ALL: [Self; 5] = [
        Self::Identity,
        Self::Content,
        Self::Release,
        Self::Delivery,
        Self::Audit,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Content => "content",
            Self::Release => "release",
            Self::Delivery => "delivery",
            Self::Audit => "audit",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "identity" => Some(Self::Identity),
            "content" => Some(Self::Content),
            "release" => Some(Self::Release),
            "delivery" => Some(Self::Delivery),
            "audit" => Some(Self::Audit),
            _ => None,
        }
    }

    fn bit(self) -> u8 {
        match self {
            Self::Identity => 1 << 0,
            Self::Content => 1 << 1,
            Self::Release => 1 << 2,
            Self::Delivery => 1 << 3,
            Self::Audit => 1 << 4,
        }
    }
}

/// Scopes on one management credential. Each scope appears at most once.
/// The empty set is allowed: it is a subset of every authority.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ManagementScopes {
    bits: u8,
}

/// Why a scope list was rejected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScopeError {
    Unknown,
    Duplicate,
    Empty,
}

impl ScopeError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "scope is invalid",
            Self::Duplicate => "scope is duplicated",
            Self::Empty => "scope is empty",
        }
    }
}

impl ManagementScopes {
    pub fn parse<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<Self, ScopeError> {
        let mut bits = 0u8;
        for name in names {
            let Some(scope) = ManagementScope::parse(name.trim()) else {
                return Err(ScopeError::Unknown);
            };
            let bit = scope.bit();
            if bits & bit != 0 {
                return Err(ScopeError::Duplicate);
            }
            bits |= bit;
        }
        Ok(Self { bits })
    }

    pub fn contains(self, scope: ManagementScope) -> bool {
        self.bits & scope.bit() != 0
    }

    pub fn is_subset_of(self, other: Self) -> bool {
        self.bits & !other.bits == 0
    }

    /// Identity, content, release, delivery, audit. Request order is not kept.
    pub fn names(self) -> Vec<&'static str> {
        ManagementScope::ALL
            .into_iter()
            .filter(|scope| self.contains(*scope))
            .map(ManagementScope::as_str)
            .collect()
    }
}

/// A capability an API credential may use inside its one space.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ApiScope {
    Read,
    Write,
    Publish,
}

impl ApiScope {
    const ALL: [Self; 3] = [Self::Read, Self::Write, Self::Publish];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Publish => "publish",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "publish" => Some(Self::Publish),
            _ => None,
        }
    }

    fn bit(self) -> u8 {
        match self {
            Self::Read => 1 << 0,
            Self::Write => 1 << 1,
            Self::Publish => 1 << 2,
        }
    }
}

/// Scopes on one API credential. The set cannot be empty.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ApiScopes {
    bits: u8,
}

impl ApiScopes {
    pub fn parse<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<Self, ScopeError> {
        let mut bits = 0u8;
        let mut seen = false;
        for name in names {
            let Some(scope) = ApiScope::parse(name.trim()) else {
                return Err(ScopeError::Unknown);
            };
            let bit = scope.bit();
            if bits & bit != 0 {
                return Err(ScopeError::Duplicate);
            }
            bits |= bit;
            seen = true;
        }
        if !seen {
            return Err(ScopeError::Empty);
        }
        Ok(Self { bits })
    }

    pub fn contains(self, scope: ApiScope) -> bool {
        self.bits & scope.bit() != 0
    }

    pub fn names(self) -> Vec<&'static str> {
        ApiScope::ALL
            .into_iter()
            .filter(|scope| self.contains(*scope))
            .map(ApiScope::as_str)
            .collect()
    }
}

/// Who is calling. A session may use every management command.
/// A management credential may use only its scopes. An API credential is itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bearer {
    Session {
        user: Uuid,
        tenant: Uuid,
    },
    Management {
        token: Uuid,
        user: Uuid,
        tenant: Uuid,
        scopes: ManagementScopes,
    },
    Api {
        token: Uuid,
        tenant: Uuid,
        space: Uuid,
        scopes: ApiScopes,
    },
}

/// A management credential that may be stored. The secret is not part of this value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct IssuedManagement {
    pub user: Uuid,
    pub tenant: Uuid,
    pub scopes: ManagementScopes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IssueError {
    WiderThanIssuer,
    ApiCannotIssue,
}

/// Management commands this bearer may call.
/// A session may call all of them. A management bearer may call only its scopes.
/// An API bearer may call none: it does not inherit the issuer's grants.
pub fn permits_management(bearer: &Bearer, scope: ManagementScope) -> bool {
    match *bearer {
        Bearer::Session { .. } => true,
        Bearer::Management { scopes, .. } => scopes.contains(scope),
        Bearer::Api { .. } => false,
    }
}

/// Why an API capability was refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ApiDenial {
    /// The bearer is not an API credential.
    NotApi,
    /// The space is not the one pinned on the token.
    OtherSpace,
    /// The token does not carry this capability.
    MissingScope,
}

/// An API capability in one space.
/// Only an API bearer has these, and only inside the space pinned on the token.
/// A session or management bearer does not gain them from its other grants.
pub fn permit_api(bearer: &Bearer, space: Uuid, scope: ApiScope) -> Result<(), ApiDenial> {
    match *bearer {
        Bearer::Api {
            space: pinned,
            scopes,
            ..
        } => {
            if pinned != space {
                Err(ApiDenial::OtherSpace)
            } else if scopes.contains(scope) {
                Ok(())
            } else {
                Err(ApiDenial::MissingScope)
            }
        }
        Bearer::Session { .. } | Bearer::Management { .. } => Err(ApiDenial::NotApi),
    }
}

/// An API credential that may be stored. It keeps the requested scopes and one
/// space. It does not keep the issuer's management scopes or other spaces.
/// `issuer` is recorded so the member can revoke it; the bearer itself has no user.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct IssuedApi {
    pub issuer: Uuid,
    pub tenant: Uuid,
    pub space: Uuid,
    pub scopes: ApiScopes,
}

/// Issue an API credential pinned to `space`.
/// A session may issue one. A management bearer may issue one only with the
/// identity scope. An API bearer cannot. The result does not inherit the
/// issuer's other grants.
pub fn issue_api(
    issuer: &Bearer,
    space: Uuid,
    requested: ApiScopes,
) -> Result<IssuedApi, IssueError> {
    match *issuer {
        Bearer::Session { user, tenant } => Ok(IssuedApi {
            issuer: user,
            tenant,
            space,
            scopes: requested,
        }),
        Bearer::Management {
            user,
            tenant,
            scopes,
            ..
        } => {
            if !scopes.contains(ManagementScope::Identity) {
                return Err(IssueError::WiderThanIssuer);
            }
            Ok(IssuedApi {
                issuer: user,
                tenant,
                space,
                scopes: requested,
            })
        }
        Bearer::Api { .. } => Err(IssueError::ApiCannotIssue),
    }
}

/// The bearer an issued API credential becomes. It carries the pin and the
/// requested scopes, not the issuer.
pub fn api_bearer(token: Uuid, issued: IssuedApi) -> Bearer {
    Bearer::Api {
        token,
        tenant: issued.tenant,
        space: issued.space,
        scopes: issued.scopes,
    }
}

/// Issue a management credential for the member the issuer represents.
/// The requested scopes must be a subset of the issuer's authority.
/// An API bearer cannot issue one.
pub fn issue_management(
    issuer: &Bearer,
    requested: ManagementScopes,
) -> Result<IssuedManagement, IssueError> {
    match *issuer {
        Bearer::Session { user, tenant } => Ok(IssuedManagement {
            user,
            tenant,
            scopes: requested,
        }),
        Bearer::Management {
            user,
            tenant,
            scopes,
            ..
        } => {
            if !requested.is_subset_of(scopes) {
                return Err(IssueError::WiderThanIssuer);
            }
            Ok(IssuedManagement {
                user,
                tenant,
                scopes: requested,
            })
        }
        Bearer::Api { .. } => Err(IssueError::ApiCannotIssue),
    }
}

/// One stored credential, without its hash.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StoredCredential {
    pub kind: Kind,
    pub token: Uuid,
    pub tenant: Uuid,
    pub user: Option<Uuid>,
    pub space: Option<Uuid>,
    pub revoked: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RevokeError {
    NotTheMember,
    AlreadyRevoked,
    NotManagement,
    NotApi,
}

/// Mark a management credential revoked. The record stays; only `revoked` changes.
/// The actor must be that member. A management actor also needs the identity scope.
pub fn revoke(
    actor: &Bearer,
    credential: StoredCredential,
) -> Result<StoredCredential, RevokeError> {
    if credential.kind != Kind::Management {
        return Err(RevokeError::NotManagement);
    }
    let (actor_user, actor_tenant, allowed) = match *actor {
        Bearer::Session { user, tenant } => (user, tenant, true),
        Bearer::Management {
            user,
            tenant,
            scopes,
            ..
        } => (user, tenant, scopes.contains(ManagementScope::Identity)),
        Bearer::Api { .. } => return Err(RevokeError::NotTheMember),
    };
    if !allowed || actor_tenant != credential.tenant || credential.user != Some(actor_user) {
        return Err(RevokeError::NotTheMember);
    }
    if credential.revoked {
        return Err(RevokeError::AlreadyRevoked);
    }
    Ok(StoredCredential {
        revoked: true,
        ..credential
    })
}

/// Mark an API credential revoked. The record stays; only `revoked` changes.
/// The actor must be the member who issued it. A management actor also needs
/// the identity scope. An API bearer cannot revoke one.
pub fn revoke_api(
    actor: &Bearer,
    credential: StoredCredential,
) -> Result<StoredCredential, RevokeError> {
    if credential.kind != Kind::Api {
        return Err(RevokeError::NotApi);
    }
    let (actor_user, actor_tenant, allowed) = match *actor {
        Bearer::Session { user, tenant } => (user, tenant, true),
        Bearer::Management {
            user,
            tenant,
            scopes,
            ..
        } => (user, tenant, scopes.contains(ManagementScope::Identity)),
        Bearer::Api { .. } => return Err(RevokeError::NotTheMember),
    };
    if !allowed || actor_tenant != credential.tenant || credential.user != Some(actor_user) {
        return Err(RevokeError::NotTheMember);
    }
    if credential.revoked {
        return Err(RevokeError::AlreadyRevoked);
    }
    Ok(StoredCredential {
        revoked: true,
        ..credential
    })
}

/// What identity must do when a member is erased.
/// Management credentials are revoked. API credentials stay, but the issuer is
/// cleared and the caller must replace the stored hash.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anonymize {
    RevokeManagement { token: Uuid },
    ClearApiIssuer { token: Uuid },
}

pub fn anonymize(member: Uuid, credentials: &[StoredCredential]) -> Vec<Anonymize> {
    let mut steps = Vec::new();
    for credential in credentials {
        match credential.kind {
            Kind::Management if credential.user == Some(member) && !credential.revoked => {
                steps.push(Anonymize::RevokeManagement {
                    token: credential.token,
                });
            }
            Kind::Api if credential.user == Some(member) => {
                steps.push(Anonymize::ClearApiIssuer {
                    token: credential.token,
                });
            }
            _ => {}
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn scopes(names: &[&str]) -> ManagementScopes {
        ManagementScopes::parse(names.iter().copied()).unwrap()
    }

    #[test]
    fn management_scopes_reject_unknown_and_duplicate_names() {
        assert_eq!(
            ManagementScopes::parse(["publish"]).unwrap_err(),
            ScopeError::Unknown
        );
        assert_eq!(
            ManagementScopes::parse(["content", "content"]).unwrap_err(),
            ScopeError::Duplicate
        );
        assert_eq!(
            scopes(&["release", "content"]).names(),
            vec!["content", "release"]
        );
    }

    #[test]
    fn api_scopes_cannot_be_empty_or_a_management_module() {
        assert_eq!(
            ApiScopes::parse(std::iter::empty()).unwrap_err(),
            ScopeError::Empty
        );
        assert_eq!(
            ApiScopes::parse(["identity"]).unwrap_err(),
            ScopeError::Unknown
        );
        assert_eq!(
            ApiScopes::parse(["publish", "read"]).unwrap().names(),
            vec!["read", "publish"]
        );
    }

    #[test]
    fn a_session_can_issue_any_subset_and_a_management_token_cannot_widen() {
        let user = id(1);
        let tenant = id(2);
        let session = Bearer::Session { user, tenant };
        let requested = scopes(&["audit", "content"]);
        let issued = issue_management(&session, requested).unwrap();
        assert_eq!(issued.user, user);
        assert_eq!(issued.tenant, tenant);
        assert_eq!(issued.scopes.names(), vec!["content", "audit"]);

        let limited = Bearer::Management {
            token: id(3),
            user,
            tenant,
            scopes: scopes(&["identity", "content"]),
        };
        assert_eq!(
            issue_management(&limited, scopes(&["identity", "content", "release"])).unwrap_err(),
            IssueError::WiderThanIssuer
        );
        let narrower = issue_management(&limited, scopes(&["content"])).unwrap();
        assert_eq!(narrower.user, user);
        assert_eq!(narrower.scopes.names(), vec!["content"]);

        let api = Bearer::Api {
            token: id(4),
            tenant,
            space: id(5),
            scopes: ApiScopes::parse(["read"]).unwrap(),
        };
        assert_eq!(
            issue_management(&api, scopes(&["content"])).unwrap_err(),
            IssueError::ApiCannotIssue
        );
    }

    #[test]
    fn revoke_keeps_the_record_and_only_the_member_can_do_it() {
        let user = id(1);
        let tenant = id(2);
        let token = id(3);
        let stored = StoredCredential {
            kind: Kind::Management,
            token,
            tenant,
            user: Some(user),
            space: None,
            revoked: false,
        };
        let actor = Bearer::Session { user, tenant };
        let revoked = revoke(&actor, stored).unwrap();
        assert!(revoked.revoked);
        assert_eq!(revoked.token, token);
        assert_eq!(revoked.user, Some(user));
        assert_eq!(
            revoke(&actor, revoked).unwrap_err(),
            RevokeError::AlreadyRevoked
        );

        let other = Bearer::Session {
            user: id(9),
            tenant,
        };
        assert_eq!(
            revoke(&other, stored).unwrap_err(),
            RevokeError::NotTheMember
        );
        let content_only = Bearer::Management {
            token: id(8),
            user,
            tenant,
            scopes: scopes(&["content"]),
        };
        assert_eq!(
            revoke(&content_only, stored).unwrap_err(),
            RevokeError::NotTheMember
        );
    }

    #[test]
    fn anonymize_revokes_management_credentials_and_clears_api_issuers() {
        let member = id(1);
        let management = StoredCredential {
            kind: Kind::Management,
            token: id(2),
            tenant: id(3),
            user: Some(member),
            space: None,
            revoked: false,
        };
        let already = StoredCredential {
            revoked: true,
            token: id(4),
            ..management
        };
        let api = StoredCredential {
            kind: Kind::Api,
            token: id(5),
            tenant: id(3),
            user: Some(member),
            space: Some(id(6)),
            revoked: false,
        };
        let someone_else = StoredCredential {
            user: Some(id(7)),
            token: id(8),
            ..management
        };
        assert_eq!(
            anonymize(member, &[management, already, api, someone_else]),
            vec![
                Anonymize::RevokeManagement { token: id(2) },
                Anonymize::ClearApiIssuer { token: id(5) },
            ]
        );
    }

    #[test]
    fn an_api_token_does_not_inherit_the_issuer_grants() {
        let user = id(1);
        let tenant = id(2);
        let space = id(3);
        let other = id(4);
        let session = Bearer::Session { user, tenant };
        let requested = ApiScopes::parse(["write"]).unwrap();
        let issued = issue_api(&session, space, requested).unwrap();
        assert_eq!(issued.issuer, user);
        assert_eq!(issued.tenant, tenant);
        assert_eq!(issued.space, space);
        assert_eq!(issued.scopes.names(), vec!["write"]);

        let bearer = api_bearer(id(5), issued);
        assert!(permits_management(&session, ManagementScope::Identity));
        assert!(permits_management(&session, ManagementScope::Content));
        assert!(permits_management(&session, ManagementScope::Release));
        assert!(permits_management(&session, ManagementScope::Delivery));
        assert!(permits_management(&session, ManagementScope::Audit));
        assert!(!permits_management(&bearer, ManagementScope::Identity));
        assert!(!permits_management(&bearer, ManagementScope::Content));
        assert!(!permits_management(&bearer, ManagementScope::Release));
        assert!(!permits_management(&bearer, ManagementScope::Delivery));
        assert!(!permits_management(&bearer, ManagementScope::Audit));
        assert!(permit_api(&bearer, space, ApiScope::Write).is_ok());
        assert_eq!(
            permit_api(&bearer, other, ApiScope::Write).unwrap_err(),
            ApiDenial::OtherSpace
        );
        assert_eq!(
            permit_api(&bearer, space, ApiScope::Read).unwrap_err(),
            ApiDenial::MissingScope
        );
        assert_eq!(
            permit_api(&bearer, space, ApiScope::Publish).unwrap_err(),
            ApiDenial::MissingScope
        );
        assert_eq!(
            permit_api(&session, space, ApiScope::Write).unwrap_err(),
            ApiDenial::NotApi
        );

        let content = Bearer::Management {
            token: id(6),
            user,
            tenant,
            scopes: scopes(&["content"]),
        };
        assert_eq!(
            issue_api(&content, space, requested).unwrap_err(),
            IssueError::WiderThanIssuer
        );
        assert_eq!(
            issue_api(&bearer, space, requested).unwrap_err(),
            IssueError::ApiCannotIssue
        );

        let stored = StoredCredential {
            kind: Kind::Api,
            token: id(5),
            tenant,
            user: Some(user),
            space: Some(space),
            revoked: false,
        };
        let revoked = revoke_api(&session, stored).unwrap();
        assert!(revoked.revoked);
        assert_eq!(revoked.space, Some(space));
        assert_eq!(
            revoke_api(&bearer, stored).unwrap_err(),
            RevokeError::NotTheMember
        );
        assert_eq!(
            revoke_api(&content, stored).unwrap_err(),
            RevokeError::NotTheMember
        );
    }
}
