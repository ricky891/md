//! Find & replace state for the editor.
//!
//! Matching is literal and case-insensitive. Results are cached against the
//! query and the document revision, so the regex is only rebuilt and the
//! text only rescanned when one of them changes.

use std::ops::Range;

#[derive(Debug, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent UI flags, not a state machine"
)]
pub(crate) struct Find {
    pub(crate) open: bool,
    pub(crate) query: String,
    /// Request keyboard focus for the query field next frame.
    pub(crate) focus: bool,
    /// Show the replace row.
    pub(crate) replace_open: bool,
    pub(crate) replacement: String,
    /// Short feedback such as "Replaced 3".
    pub(crate) status: Option<String>,
    /// Scroll the editor to the active match next frame.
    pub(crate) scroll_editor: bool,
    /// Matches in the markdown source (byte ranges).
    matches: Vec<Range<usize>>,
    active: usize,
    /// `(query, revision)` the matches were computed for.
    computed_for: Option<(String, u64)>,
}

impl Find {
    /// Recompute matches if the query or the text changed.
    pub(crate) fn update(&mut self, text: &str, revision: u64) {
        let query = if self.open { self.query.as_str() } else { "" };
        if self
            .computed_for
            .as_ref()
            .is_some_and(|(q, r)| q == query && *r == revision)
        {
            return;
        }
        self.matches = find_all(text, query);
        if self.active >= self.matches.len() {
            self.active = 0;
        }
        self.computed_for = Some((query.to_owned(), revision));
    }

    pub(crate) fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }

    pub(crate) fn active(&self) -> usize {
        self.active
    }

    pub(crate) fn active_match(&self) -> Option<Range<usize>> {
        self.matches.get(self.active).cloned()
    }

    /// Move the active match by `delta`, wrapping around.
    pub(crate) fn step(&mut self, delta: isize) {
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        // n is far below isize::MAX (it counts matches in an in-memory string).
        let n = n as isize;
        self.active = (self.active as isize + delta).rem_euclid(n) as usize;
        self.scroll_editor = true;
    }

    /// Open the find bar and focus its query field.
    pub(crate) fn show(&mut self, replace: bool) {
        self.open = true;
        self.focus = true;
        self.replace_open |= replace;
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.replace_open = false;
        self.status = None;
    }
}

/// All case-insensitive, literal occurrences of `query` in `text`.
fn find_all(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    regex::RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
        .map(|re| re.find_iter(text).map(|m| m.range()).collect())
        .unwrap_or_default()
}

/// Replace every range (sorted, non-overlapping) with `with`.
pub(crate) fn replace_ranges(text: &str, ranges: &[Range<usize>], with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for r in ranges {
        out.push_str(&text[pos..r.start]);
        out.push_str(with);
        pos = r.end;
    }
    out.push_str(&text[pos..]);
    out
}

/// Convert sorted, non-overlapping byte ranges into char-index ranges.
pub(crate) fn byte_to_char_ranges(text: &str, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::with_capacity(ranges.len());
    let mut chars = 0;
    let mut byte = 0;
    for r in ranges {
        chars += text[byte..r.start].chars().count();
        let start = chars;
        chars += text[r.start..r.end].chars().count();
        out.push(start..chars);
        byte = r.end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(query: &str, text: &str) -> Find {
        let mut f = Find {
            open: true,
            query: query.into(),
            ..Default::default()
        };
        f.update(text, 0);
        f
    }

    #[test]
    fn case_insensitive_and_wraps() {
        let mut f = find("foo", "Foo bar foo FOO");
        assert_eq!(f.matches(), [0..3, 8..11, 12..15]);
        f.step(-1);
        assert_eq!(f.active(), 2);
        f.step(1);
        assert_eq!(f.active(), 0);
    }

    #[test]
    fn query_is_literal() {
        assert_eq!(find("a.b", "axb a.b").matches().to_vec(), vec![4..7]);
    }

    #[test]
    fn caches_until_query_or_revision_changes() {
        let mut f = find("a", "a a");
        assert_eq!(f.matches().len(), 2);
        f.update("a a a", 0); // same revision: cached
        assert_eq!(f.matches().len(), 2);
        f.update("a a a", 1);
        assert_eq!(f.matches().len(), 3);
        f.close();
        f.update("a a a", 1);
        assert!(f.matches().is_empty(), "closed find has no matches");
    }

    #[test]
    fn replaces_ranges() {
        assert_eq!(replace_ranges("a-b-c", &[1..2, 3..4], "+"), "a+b+c");
    }

    #[test]
    fn byte_ranges_map_to_char_ranges() {
        let text = "héllo wörld";
        let start = text.find("wörld").unwrap();
        let range = start..start + "wörld".len();
        assert_eq!(
            byte_to_char_ranges(text, std::slice::from_ref(&range)),
            vec![6..11]
        );
    }
}
