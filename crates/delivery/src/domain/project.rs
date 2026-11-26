//! Which published pages may replace the copy a reader already has.

pub struct Copy {
    pub path: String,
    pub format: String,
    pub revision: i64,
    pub content_hash: String,
    pub trashed: bool,
}

pub enum ServedRelease {
    Complete,
}

pub fn copies(mut pages: Vec<Copy>) -> Result<Vec<Copy>, &'static str> {
    pages.sort_by(|left, right| left.path.cmp(&right.path));
    for pair in pages.windows(2) {
        if pair[0].path == pair[1].path {
            return Err("a release page path is repeated");
        }
    }
    if pages
        .iter()
        .any(|page| page.path.is_empty() || page.content_hash.is_empty() || page.format.is_empty())
    {
        return Err("a release page is missing its path");
    }
    Ok(pages)
}

/// The reader switches only when every page of the candidate was copied.
pub fn serve(written: usize, expected: usize) -> Result<ServedRelease, &'static str> {
    if written != expected {
        return Err("published pages are incomplete");
    }
    Ok(ServedRelease::Complete)
}

#[cfg(test)]
mod tests {
    use super::{Copy, ServedRelease, copies, serve};

    #[test]
    fn an_incomplete_copy_is_not_served() {
        assert!(serve(1, 2).is_err());
        assert!(matches!(serve(2, 2), Ok(ServedRelease::Complete)));
        assert!(matches!(serve(0, 0), Ok(ServedRelease::Complete)));
    }

    #[test]
    fn copies_reject_a_repeated_path() {
        let pages = vec![copy("guide/start"), copy("notes/keep"), copy("guide/start")];
        assert!(copies(pages).is_err());
    }

    fn copy(path: &str) -> Copy {
        Copy {
            path: path.to_string(),
            format: "markdown".to_string(),
            revision: 1,
            content_hash: "abc".to_string(),
            trashed: false,
        }
    }
}
