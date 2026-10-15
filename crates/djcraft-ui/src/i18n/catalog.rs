//! Catalog file parser. Columns are separated by TAB: `context <TAB> source <TAB> translation`.
//! A bad line is skipped and reported (tests demand zero reports for shipped catalogs).

use std::collections::HashMap;

#[derive(Default)]
pub struct Catalog {
    plain: HashMap<String, &'static str>,
    plural: HashMap<String, Vec<String>>,
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn placeholders(s: &str) -> Vec<&str> {
    let mut v: Vec<&str> = s
        .match_indices('{')
        .filter_map(|(i, _)| s.get(i..).and_then(|r| r.find('}').and_then(|j| r.get(..=j))))
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

impl Catalog {
    pub fn parse(source: &'static str) -> (Catalog, Vec<String>) {
        let mut cat = Catalog::default();
        let mut errors = Vec::new();
        for (no, line) in source.lines().enumerate() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            let [context, src, dst] = cols[..] else {
                errors.push(format!("line {}: expected 3 TAB-separated columns, found {}", no + 1, cols.len()));
                continue;
            };
            let (src, dst) = (unescape(src), unescape(dst));
            if dst.is_empty() {
                errors.push(format!("line {}: empty translation", no + 1));
                continue;
            }
            if placeholders(&src) != placeholders(&dst) && context != "@plural" {
                errors.push(format!("line {}: placeholders differ: {src:?} → {dst:?}", no + 1));
                continue;
            }
            match context {
                "" => {
                    if cat.plain.insert(src.clone(), Box::leak(dst.into_boxed_str())).is_some() {
                        errors.push(format!("line {}: duplicate entry {src:?}", no + 1));
                    }
                }
                "@plural" => {
                    cat.plural.insert(src, dst.split('|').map(str::to_string).collect());
                }
                other => errors.push(format!("line {}: unknown context {other:?}", no + 1)),
            }
        }
        (cat, errors)
    }

    pub fn get(&self, s: &str) -> Option<&'static str> {
        self.plain.get(s).copied()
    }

    pub fn plural(&self, forms: &str) -> Option<&Vec<String>> {
        self.plural.get(forms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_reports() {
        let (c, e) = Catalog::parse(
            "# c\n\tOpen\tВідкрити\n\tPage {n}\tСторінка {n}\nbad line\n\tX {a}\tИкс\n@plural\t{n} page|{n} pages\t{n} сторінка|{n} сторінки|{n} сторінок\n",
        );
        assert_eq!(c.get("Open"), Some("Відкрити"));
        assert_eq!(c.get("Page {n}"), Some("Сторінка {n}"));
        assert_eq!(e.len(), 2, "{e:?}");
        assert_eq!(c.plural("{n} page|{n} pages").map(Vec::len), Some(3));
    }
}
