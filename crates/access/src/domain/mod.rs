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
