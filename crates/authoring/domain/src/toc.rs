//! A table of contents is at most seven layers. Roots are layer 1.

pub const MAX_DEPTH: usize = 7;

pub struct TocShape {
    pub children: Vec<TocShape>,
}

pub fn within_seven(roots: &[TocShape]) -> bool {
    roots.iter().all(|node| fits(node, 1))
}

fn fits(node: &TocShape, depth: usize) -> bool {
    depth <= MAX_DEPTH && node.children.iter().all(|child| fits(child, depth + 1))
}
