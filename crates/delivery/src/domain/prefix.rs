/// Why a mount cannot be added to a site.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MountRefusal {
    AlreadyMounted,
    PathPrefix,
}

/// A site may mount a space once. Page paths already on that site must not
/// be prefixes of the incoming paths, in either direction.
pub fn admit_mount(
    same_space: bool,
    existing: &[String],
    incoming: &[String],
) -> Result<(), MountRefusal> {
    if same_space {
        return Err(MountRefusal::AlreadyMounted);
    }
    if existing.iter().any(|left| {
        incoming
            .iter()
            .any(|right| one_prefixes_the_other(left, right))
    }) {
        return Err(MountRefusal::PathPrefix);
    }
    Ok(())
}

fn one_prefixes_the_other(left: &str, right: &str) -> bool {
    let mut left_parts = left.split('/');
    let mut right_parts = right.split('/');
    loop {
        match (left_parts.next(), right_parts.next()) {
            (Some(left_part), Some(right_part)) if left_part == right_part => {}
            (Some(_), Some(_)) => return false,
            _ => return true,
        }
    }
}
