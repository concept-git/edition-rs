/// Who is asking. Only a member grant can allow a space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SubjectKind {
    Member,
    Operator,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
}

pub fn decide(kind: SubjectKind, tenant_matches: bool, member_grant: bool) -> Decision {
    if kind == SubjectKind::Member && tenant_matches && member_grant {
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
    member_grant: bool,
    limit: PageLimit,
) -> Decision {
    if decide(kind, tenant_matches, member_grant) == Decision::Deny {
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
