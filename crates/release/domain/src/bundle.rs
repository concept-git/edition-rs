use std::collections::{HashMap, HashSet};

use super::{ContentHash, PageFormat};

/// One bundle format: each entry names a path, a format, a content hash, and
/// its place in the table of contents. Page bytes stay in object storage.
pub struct Bundle {
    entries: Vec<BundleEntry>,
}

impl Bundle {
    pub fn entries(&self) -> &[BundleEntry] {
        &self.entries
    }
}

pub struct BundleEntry {
    path: String,
    format: PageFormat,
    content_hash: ContentHash,
    toc_position: Option<Vec<usize>>,
}

impl BundleEntry {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn format(&self) -> PageFormat {
        self.format
    }

    pub fn content_hash(&self) -> &str {
        self.content_hash.as_str()
    }

    pub fn toc_position(&self) -> Option<&[usize]> {
        self.toc_position.as_deref()
    }
}

pub struct DraftEntry {
    pub path: String,
    pub format: String,
    pub content_hash: String,
    pub toc_position: Option<Vec<usize>>,
}

pub struct ListedPage {
    pub page_id: String,
    pub path: String,
    pub format: String,
    pub content_hash: String,
    pub trashed: bool,
}

pub struct ListedNode {
    pub page_id: String,
    pub children: Vec<ListedNode>,
}

pub struct TocPlace {
    pub entry: usize,
    pub children: Vec<TocPlace>,
}

pub enum JobProgress {
    Resume,
    Finished,
}

pub fn progress(status: &str) -> Result<JobProgress, &'static str> {
    match status {
        "pending" | "failed" => Ok(JobProgress::Resume),
        "succeeded" => Ok(JobProgress::Finished),
        _ => Err("job status is invalid"),
    }
}

pub fn manifest(drafts: Vec<DraftEntry>) -> Result<Bundle, &'static str> {
    let mut entries = Vec::with_capacity(drafts.len());
    let mut paths = HashSet::new();
    let mut positions = HashMap::new();
    for draft in drafts {
        let path = PagePath::parse(&draft.path)?.into_string();
        if !paths.insert(path.clone()) {
            return Err("page path is invalid");
        }
        let format = PageFormat::parse(&draft.format)?;
        let content_hash = ContentHash::parse(&draft.content_hash)?;
        if let Some(position) = &draft.toc_position {
            if position.is_empty() || position.len() > 7 {
                return Err("toc position is invalid");
            }
            if positions.insert(position.clone(), entries.len()).is_some() {
                return Err("toc position is invalid");
            }
        }
        entries.push(BundleEntry {
            path,
            format,
            content_hash,
            toc_position: draft.toc_position,
        });
    }
    check_positions(&positions)?;
    Ok(Bundle { entries })
}

pub fn from_listing(pages: &[ListedPage], toc: &[ListedNode]) -> Result<Bundle, &'static str> {
    let mut by_id = HashMap::new();
    for page in pages {
        if page.trashed {
            continue;
        }
        if by_id.insert(page.page_id.clone(), page).is_some() {
            return Err("page id is invalid");
        }
    }
    let mut seen = HashSet::new();
    let mut drafts = Vec::new();
    place_nodes(toc, &[], &by_id, &mut seen, &mut drafts)?;
    for page in pages {
        if page.trashed || seen.contains(&page.page_id) {
            continue;
        }
        drafts.push(DraftEntry {
            path: page.path.clone(),
            format: page.format.clone(),
            content_hash: page.content_hash.clone(),
            toc_position: None,
        });
    }
    manifest(drafts)
}

pub fn toc_places(bundle: &Bundle) -> Result<Vec<TocPlace>, &'static str> {
    let mut indexed: Vec<(usize, &[usize])> = bundle
        .entries()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| entry.toc_position().map(|position| (index, position)))
        .collect();
    indexed.sort_by(|left, right| left.1.cmp(right.1).then(left.0.cmp(&right.0)));
    let mut roots = Vec::new();
    for (entry, position) in indexed {
        insert(&mut roots, position, entry)?;
    }
    Ok(roots)
}

fn place_nodes<'a>(
    nodes: &'a [ListedNode],
    prefix: &[usize],
    pages: &HashMap<String, &'a ListedPage>,
    seen: &mut HashSet<String>,
    drafts: &mut Vec<DraftEntry>,
) -> Result<(), &'static str> {
    if !nodes.is_empty() && prefix.len() >= 7 {
        return Err("table of contents is deeper than 7");
    }
    for (index, node) in nodes.iter().enumerate() {
        if !seen.insert(node.page_id.clone()) {
            return Err("toc page is invalid");
        }
        let Some(page) = pages.get(&node.page_id) else {
            return Err("toc page is invalid");
        };
        let mut position = prefix.to_vec();
        position.push(index);
        drafts.push(DraftEntry {
            path: page.path.clone(),
            format: page.format.clone(),
            content_hash: page.content_hash.clone(),
            toc_position: Some(position.clone()),
        });
        place_nodes(&node.children, &position, pages, seen, drafts)?;
    }
    Ok(())
}

fn insert(nodes: &mut Vec<TocPlace>, position: &[usize], entry: usize) -> Result<(), &'static str> {
    let (&index, rest) = position.split_first().ok_or("toc position is invalid")?;
    if rest.is_empty() {
        if nodes.len() != index {
            return Err("toc position is invalid");
        }
        nodes.push(TocPlace {
            entry,
            children: Vec::new(),
        });
        return Ok(());
    }
    let node = nodes.get_mut(index).ok_or("toc position is invalid")?;
    insert(&mut node.children, rest, entry)
}

fn check_positions(positions: &HashMap<Vec<usize>, usize>) -> Result<(), &'static str> {
    let mut children: HashMap<Vec<usize>, Vec<usize>> = HashMap::new();
    for position in positions.keys() {
        let parent = position[..position.len() - 1].to_vec();
        let index = position[position.len() - 1];
        if !parent.is_empty() && !positions.contains_key(&parent) {
            return Err("toc position is invalid");
        }
        children.entry(parent).or_default().push(index);
    }
    for indexes in children.values_mut() {
        indexes.sort_unstable();
        if indexes
            .iter()
            .enumerate()
            .any(|(expected, index)| *index != expected)
        {
            return Err("toc position is invalid");
        }
    }
    Ok(())
}

pub struct PagePath(String);

impl PagePath {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let path = raw.trim();
        if path.is_empty() {
            return Err("page path is required");
        }
        if path.chars().count() > 512
            || path.starts_with('/')
            || path.ends_with('/')
            || path.contains("//")
            || path.contains('\\')
            || path.chars().any(|c| c.is_control())
            || path
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return Err("page path is invalid");
        }
        Ok(Self(path.to_string()))
    }

    pub fn into_string(self) -> String {
        self.0
    }
}
