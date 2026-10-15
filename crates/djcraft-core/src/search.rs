//! Full-text search over a page's words. A match may span several words ("швидкого підрахунку");
//! each hit carries one box per word it touches.

use crate::{NRect, Word};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    pub query: String,
    pub match_case: bool,
    pub whole_words: bool,
}

/// One occurrence of the query.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub page: usize,
    pub rects: Vec<NRect>,
    /// A little text around the match, for the results list.
    pub context: String,
}

/// Most hits reported per page.
const MAX_HITS_PER_PAGE: usize = 1000;

fn fold(s: &str, match_case: bool) -> Vec<char> {
    if match_case { s.chars().collect() } else { s.chars().flat_map(char::to_lowercase).collect() }
}

pub fn search_page(page: usize, words: &[Word], opts: &SearchOptions) -> Vec<SearchHit> {
    let needle = fold(opts.query.trim(), opts.match_case);
    // Collapse runs of whitespace in the query to single spaces, like the haystack.
    let mut q: Vec<char> = Vec::with_capacity(needle.len());
    for c in needle {
        let c = if c.is_whitespace() { ' ' } else { c };
        if !(c == ' ' && q.last() == Some(&' ')) {
            q.push(c);
        }
    }
    if q.is_empty() {
        return Vec::new();
    }
    // Haystack: words joined by single spaces; `owner[i]` is the word of char i (None = separator).
    let mut hay: Vec<char> = Vec::new();
    let mut owner: Vec<Option<usize>> = Vec::new();
    for (wi, w) in words.iter().enumerate() {
        if wi > 0 {
            hay.push(' ');
            owner.push(None);
        }
        for c in fold(&w.text, opts.match_case) {
            hay.push(c);
            owner.push(Some(wi));
        }
    }
    let mut hits = Vec::new();
    let mut i = 0;
    while i + q.len() <= hay.len() {
        if hay.get(i..i + q.len()) == Some(&q[..]) && (!opts.whole_words || is_whole(&hay, i, q.len())) {
            let mut idx: Vec<usize> = owner.get(i..i + q.len()).unwrap_or(&[]).iter().flatten().copied().collect();
            idx.dedup();
            let rects = idx.iter().filter_map(|&w| words.get(w)).map(|w| w.rect).collect();
            hits.push(SearchHit { page, rects, context: context(words, &idx) });
            if hits.len() >= MAX_HITS_PER_PAGE {
                break;
            }
            i += q.len();
        } else {
            i += 1;
        }
    }
    hits
}

fn is_whole(hay: &[char], start: usize, len: usize) -> bool {
    let before = start.checked_sub(1).and_then(|p| hay.get(p)).is_none_or(|c| !c.is_alphanumeric());
    let after = hay.get(start + len).is_none_or(|c| !c.is_alphanumeric());
    before && after
}

fn context(words: &[Word], idx: &[usize]) -> String {
    let (Some(&first), Some(&last)) = (idx.first(), idx.last()) else { return String::new() };
    let from = first.saturating_sub(4);
    let to = (last + 5).min(words.len());
    words.get(from..to).unwrap_or(&[]).iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(text: &str) -> Vec<Word> {
        text.split(' ').map(|t| Word { text: t.into(), rect: NRect::default(), line_end: false }).collect()
    }

    fn q(s: &str) -> SearchOptions {
        SearchOptions { query: s.into(), ..Default::default() }
    }

    #[test]
    fn finds_case_insensitive_cyrillic() {
        let w = ws("Система швидкого підрахунку Трахтенберга");
        let h = search_page(3, &w, &q("ШВИДКОГО"));
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].page, 3);
        assert_eq!(h[0].rects.len(), 1);
    }

    #[test]
    fn phrase_spans_words() {
        let w = ws("один два три два три");
        let h = search_page(0, &w, &q("два  три"));
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].rects.len(), 2);
    }

    #[test]
    fn whole_words_and_case() {
        let w = ws("Cat concatenate cat");
        let o = SearchOptions { query: "cat".into(), whole_words: true, match_case: true };
        assert_eq!(search_page(0, &w, &o).len(), 1);
        assert_eq!(search_page(0, &w, &q("cat")).len(), 3);
    }

    #[test]
    fn empty_query_finds_nothing() {
        assert!(search_page(0, &ws("a b"), &q("   ")).is_empty());
    }
}
