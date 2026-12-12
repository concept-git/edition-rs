/// Who is asking. A member needs a grant. An API token is allowed only on the
/// space pinned on that token, and it has no user id. An operator is refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SubjectKind {
    Member,
    Operator,
    Api,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Allow,
    Deny,
}

/// `space_allowed` is a member grant, or an API token whose pin is this space.
pub fn decide(kind: SubjectKind, tenant_matches: bool, space_allowed: bool) -> Decision {
    let kind_ok = matches!(kind, SubjectKind::Member | SubjectKind::Api);
    if kind_ok && tenant_matches && space_allowed {
        Decision::Allow
    } else {
        Decision::Deny
    }
}

/// A page limit only removes readers who already have the space.
/// `Open` leaves the space grant as it is. `Named` keeps only those names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageLimit {
    Open,
    Named { caller_named: bool },
}

pub fn decide_page(
    kind: SubjectKind,
    tenant_matches: bool,
    space_allowed: bool,
    limit: PageLimit,
) -> Decision {
    if decide(kind, tenant_matches, space_allowed) == Decision::Deny {
        return Decision::Deny;
    }
    match limit {
        PageLimit::Open => Decision::Allow,
        PageLimit::Named { caller_named: true } => Decision::Allow,
        PageLimit::Named {
            caller_named: false,
        } => Decision::Deny,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_api_subject_allows_only_its_pinned_space() {
        assert_eq!(decide(SubjectKind::Api, true, true), Decision::Allow);
        assert_eq!(decide(SubjectKind::Api, true, false), Decision::Deny);
        assert_eq!(decide(SubjectKind::Api, false, true), Decision::Deny);
        assert_eq!(decide(SubjectKind::Member, true, true), Decision::Allow);
        assert_eq!(decide(SubjectKind::Operator, true, true), Decision::Deny);
    }

    #[test]
    fn page_restrictions_only_narrow_an_allowed_read() {
        assert_eq!(
            decide_page(SubjectKind::Api, true, true, PageLimit::Open),
            Decision::Allow
        );
        assert_eq!(
            decide_page(
                SubjectKind::Api,
                true,
                true,
                PageLimit::Named {
                    caller_named: false
                }
            ),
            Decision::Deny
        );
        assert_eq!(
            decide_page(SubjectKind::Api, true, false, PageLimit::Open),
            Decision::Deny
        );
        assert_eq!(
            decide_page(
                SubjectKind::Member,
                true,
                false,
                PageLimit::Named { caller_named: true }
            ),
            Decision::Deny
        );
    }
}
