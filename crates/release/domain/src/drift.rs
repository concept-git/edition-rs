//! A page save after an import is drift until that same drift is confirmed.

use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drift {
    Clear,
    Pending { seen: Uuid, confirmed: Option<Uuid> },
    Confirmed(Uuid),
}

impl Drift {
    pub fn recorded(seen: Option<Uuid>, confirmed: Option<Uuid>) -> Self {
        match (seen, confirmed) {
            (None, _) => Self::Clear,
            (Some(seen), Some(confirmed)) if seen == confirmed => Self::Confirmed(seen),
            (Some(seen), confirmed) => Self::Pending { seen, confirmed },
        }
    }

    pub fn blocking_id(&self) -> Option<Uuid> {
        match *self {
            Self::Pending { seen, .. } => Some(seen),
            Self::Clear | Self::Confirmed(_) => None,
        }
    }

    pub fn as_pair(&self) -> (Option<Uuid>, Option<Uuid>) {
        match *self {
            Self::Clear => (None, None),
            Self::Pending { seen, confirmed } => (Some(seen), confirmed),
            Self::Confirmed(id) => (Some(id), Some(id)),
        }
    }

    pub fn note_hotfix(&self, drift_id: Uuid) -> Self {
        let confirmed = match *self {
            Self::Clear => None,
            Self::Pending { confirmed, .. } => confirmed,
            Self::Confirmed(id) => Some(id),
        };
        Self::recorded(Some(drift_id), confirmed)
    }

    pub fn confirm_seen(&self, drift_id: Uuid) -> Result<Self, &'static str> {
        match *self {
            Self::Pending { seen, .. } | Self::Confirmed(seen) if seen == drift_id => {
                Ok(Self::Confirmed(drift_id))
            }
            _ => Err("confirmation does not cover the drift that was seen"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotfix_blocks_until_that_same_drift_is_confirmed() {
        let first = Uuid::from_u128(1);
        let second = Uuid::from_u128(2);

        let clear = Drift::recorded(None, None);
        assert_eq!(clear.blocking_id(), None);

        let pending = clear.note_hotfix(first);
        assert_eq!(pending.blocking_id(), Some(first));
        assert!(pending.confirm_seen(second).is_err());

        let confirmed = pending.confirm_seen(first).unwrap();
        assert_eq!(confirmed.blocking_id(), None);
        assert_eq!(confirmed.as_pair(), (Some(first), Some(first)));

        let re_drifted = confirmed.note_hotfix(second);
        assert_eq!(re_drifted.blocking_id(), Some(second));
        assert_eq!(re_drifted.as_pair(), (Some(second), Some(first)));
    }
}
