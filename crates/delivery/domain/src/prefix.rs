use super::CanonicalPath;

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
        incoming.iter().any(|right| {
            match (CanonicalPath::parse(left), CanonicalPath::parse(right)) {
                (Some(left), Some(right)) => left.overlaps_prefix(&right),
                _ => false,
            }
        })
    }) {
        return Err(MountRefusal::PathPrefix);
    }
    Ok(())
}
