use super::{CanonicalPath, ReleasedPage, find};

pub struct Hop {
    pub from_path: String,
    pub to_path: String,
}

pub enum Hit<'a> {
    Moved {
        to_path: String,
    },
    Page {
        page: &'a ReleasedPage,
        path: String,
    },
}

/// Old paths redirect. Page bytes still come from `pages`, the served release.
pub fn resolve<'a>(pages: &'a [ReleasedPage], hops: &[Hop], raw: &str) -> Option<Hit<'a>> {
    let path = CanonicalPath::parse(raw)?;
    if let Some(hop) = hops
        .iter()
        .find(|hop| hop.from_path == path.as_str() && hop.to_path != path.as_str())
    {
        if find(pages, &hop.from_path)
            .or_else(|| find(pages, &hop.to_path))
            .is_some()
        {
            return Some(Hit::Moved {
                to_path: hop.to_path.clone(),
            });
        }
    }
    if let Some(page) = find(pages, path.as_str()) {
        return Some(Hit::Page {
            page,
            path: page.path.clone(),
        });
    }
    let hop = hops.iter().find(|hop| hop.to_path == path.as_str())?;
    let page = find(pages, &hop.to_path).or_else(|| find(pages, &hop.from_path))?;
    Some(Hit::Page {
        page,
        path: path.into_string(),
    })
}
