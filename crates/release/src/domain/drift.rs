//! A page save after an import is drift until that same drift is confirmed.

#[derive(Clone, PartialEq, Eq)]
pub struct Drift {
    seen: Option<String>,
    confirmed: Option<String>,
}

impl Drift {
    pub fn recorded(seen: Option<&str>, confirmed: Option<&str>) -> Self {
        Self {
            seen: seen.map(str::to_string),
            confirmed: confirmed.map(str::to_string),
        }
    }

    pub fn seen(&self) -> Option<&str> {
        self.seen.as_deref()
    }

    pub fn confirmed(&self) -> Option<&str> {
        self.confirmed.as_deref()
    }
}

pub fn blocks_import(drift: &Drift) -> bool {
    match drift.seen.as_deref() {
        None => false,
        Some(seen) => drift.confirmed.as_deref() != Some(seen),
    }
}

pub fn note_hotfix(drift: &Drift, drift_id: &str) -> Result<Drift, &'static str> {
    if !valid_id(drift_id) {
        return Err("drift id is invalid");
    }
    Ok(Drift {
        seen: Some(drift_id.to_string()),
        confirmed: drift.confirmed.clone(),
    })
}

pub fn confirm_seen(drift: &Drift, drift_id: &str) -> Result<Drift, &'static str> {
    if !valid_id(drift_id) {
        return Err("drift id is invalid");
    }
    if drift.seen.as_deref() != Some(drift_id) {
        return Err("confirmation does not cover the drift that was seen");
    }
    Ok(Drift {
        seen: drift.seen.clone(),
        confirmed: Some(drift_id.to_string()),
    })
}

fn valid_id(drift_id: &str) -> bool {
    !drift_id.is_empty() && !drift_id.chars().any(char::is_whitespace)
}
