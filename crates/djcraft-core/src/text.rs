//! Text layer → a flat list of words with boxes.

use djvu_rs::text::{TextLayer, TextZone, TextZoneKind};

use crate::NRect;

/// Most words kept per page (a hostile text layer can hold millions of zones).
const MAX_WORDS: usize = 200_000;
const MAX_DEPTH: usize = 16;

/// One word of a page's text layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: NRect,
    /// The word ends a line (copying puts a line break after it).
    pub line_end: bool,
}

/// The words of `layer` in reading order. Pages whose finest zones are lines (or characters)
/// still yield usable words: lines are taken whole, characters are merged.
pub fn words(layer: &TextLayer, page_w: u32, page_h: u32) -> Vec<Word> {
    let mut out = Vec::new();
    for z in &layer.zones {
        collect(z, page_w, page_h, 0, &mut out);
    }
    out
}

fn collect(z: &TextZone, w: u32, h: u32, depth: usize, out: &mut Vec<Word>) {
    if out.len() >= MAX_WORDS || depth > MAX_DEPTH {
        return;
    }
    let leafish = z.children.is_empty() || z.kind == TextZoneKind::Word;
    if leafish {
        let text = z.text.trim();
        if !text.is_empty() {
            let r = &z.rect;
            out.push(Word {
                text: text.to_string(),
                rect: NRect::from_px(r.x, r.y, r.width, r.height, w, h),
                line_end: matches!(z.kind, TextZoneKind::Line | TextZoneKind::Para | TextZoneKind::Region),
            });
        }
        return;
    }
    for c in &z.children {
        collect(c, w, h, depth + 1, out);
    }
    if z.kind == TextZoneKind::Line
        && let Some(last) = out.last_mut()
    {
        last.line_end = true;
    }
}

/// Join words as plain text (spaces between words, a line break after each line).
pub fn join(words: &[Word]) -> String {
    let mut s = String::new();
    for (i, w) in words.iter().enumerate() {
        s.push_str(&w.text);
        if i + 1 < words.len() {
            s.push(if w.line_end { '\n' } else { ' ' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use djvu_rs::text::Rect;

    fn zone(kind: TextZoneKind, text: &str, children: Vec<TextZone>) -> TextZone {
        TextZone { kind, rect: Rect { x: 0, y: 0, width: 10, height: 10 }, text: text.into(), children }
    }

    #[test]
    fn lines_end_with_line_breaks() {
        let line1 = zone(
            TextZoneKind::Line,
            "a b",
            vec![zone(TextZoneKind::Word, "a", vec![]), zone(TextZoneKind::Word, "b", vec![])],
        );
        let line2 = zone(TextZoneKind::Line, "c", vec![zone(TextZoneKind::Word, "c", vec![])]);
        let layer = TextLayer { text: String::new(), zones: vec![zone(TextZoneKind::Page, "", vec![line1, line2])] };
        let w = words(&layer, 100, 100);
        assert_eq!(join(&w), "a b\nc");
    }

    #[test]
    fn line_level_layers_still_give_words() {
        let layer = TextLayer {
            text: String::new(),
            zones: vec![zone(TextZoneKind::Page, "", vec![zone(TextZoneKind::Line, "hello world", vec![])])],
        };
        assert_eq!(words(&layer, 100, 100).len(), 1);
    }
}
