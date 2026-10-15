//! The document outline (DjVu `NAVM` bookmarks) with targets resolved to pages.

use djvu_rs::DjVuBookmark;

use crate::{Document, LinkTarget, limits};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineItem {
    pub title: String,
    /// The page it opens (0-based), or `None` for an external or broken target.
    pub page: Option<usize>,
    pub children: Vec<OutlineItem>,
}

pub(crate) fn build(doc: &Document, marks: &[DjVuBookmark], depth: usize) -> Vec<OutlineItem> {
    if depth >= limits::MAX_OUTLINE_DEPTH {
        return Vec::new();
    }
    marks
        .iter()
        .map(|m| OutlineItem {
            title: clean_title(&m.title),
            page: match doc.resolve_url(&m.url) {
                Some(LinkTarget::Page(p)) => Some(p),
                _ => None,
            },
            children: build(doc, &m.children, depth + 1),
        })
        .collect()
}

/// Titles come from the file: drop control characters and keep them to a sane length.
fn clean_title(t: &str) -> String {
    let s: String = t.chars().map(|c| if c.is_control() { ' ' } else { c }).take(500).collect();
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn titles_lose_control_chars() {
        assert_eq!(super::clean_title(" Розділ\u{0}1\n "), "Розділ 1");
    }
}
