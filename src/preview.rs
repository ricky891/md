//! Turns markdown source into what the preview shows.
//!
//! Steps:
//! 1. Split off YAML (`---`) or TOML (`+++`) front matter, shown separately
//!    as a table.
//! 2. Rewrite raw HTML into displayable markdown ([`crate::html`]).
//! 3. Turn Mermaid diagrams into images ([`crate::mermaid`]).
//! 4. Give every heading a GitHub-style anchor (`{#slug}`), so outline
//!    clicks and `[link](#section)` jumps work, and collect the outline.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// Parser options shared by the preview and HTML export.
pub(crate) fn parser_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Rendered {
    /// Markdown to hand to the viewer.
    pub(crate) text: String,
    pub(crate) front_matter: Option<FrontMatter>,
    pub(crate) outline: Vec<Heading>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FrontMatter {
    /// Top-level `key: value` pairs, in order. Nested values are kept as text.
    pub(crate) entries: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heading {
    /// 1–6.
    pub(crate) level: u8,
    pub(crate) title: String,
    /// Anchor used by the preview (`#slug`).
    pub(crate) slug: String,
    /// Byte offset of the heading line in the source, when it maps to one.
    pub(crate) source_offset: Option<usize>,
}

/// Build the preview for `src`, drawing Mermaid diagrams in `theme`.
pub(crate) fn render(src: &str, theme: crate::mermaid::Theme) -> Rendered {
    let (front_matter, body_start) = split_front_matter(src);
    let body = &src[body_start..];
    let simplified = crate::html::simplify(body);
    let with_diagrams = crate::mermaid::rewrite_for_preview(&simplified, theme);
    let (text, mut outline) = add_heading_anchors(&with_diagrams);
    map_to_source(&mut outline, body, body_start);
    Rendered {
        text,
        front_matter,
        outline,
    }
}

/// `src` without front matter but with heading anchors, for HTML export
/// (raw HTML is kept, since browsers render it).
pub(crate) fn export_markdown(src: &str) -> String {
    add_heading_anchors(&crate::mermaid::rewrite_for_export(body(src))).0
}

/// `src` without its front matter.
fn body(src: &str) -> &str {
    &src[split_front_matter(src).1..]
}

// ----- front matter ---------------------------------------------------------

/// Returns the parsed front matter and the byte offset where the body starts.
fn split_front_matter(src: &str) -> (Option<FrontMatter>, usize) {
    let src_no_bom = src.strip_prefix('\u{feff}').unwrap_or(src);
    for (fence, sep) in [("---", ':'), ("+++", '=')] {
        let Some(rest) = src_no_bom
            .strip_prefix(fence)
            .and_then(|r| r.strip_prefix("\r\n").or_else(|| r.strip_prefix('\n')))
        else {
            continue;
        };
        // `rest` is a suffix of `src`, so this is where it starts in `src`.
        let rest_start = src.len() - rest.len();
        // Find the closing fence on its own line.
        let mut pos = 0;
        for line in rest.split_inclusive('\n') {
            if line.trim_end() == fence {
                let entries = parse_entries(&rest[..pos], sep);
                return (Some(entries), rest_start + pos + line.len());
            }
            pos += line.len();
        }
    }
    (None, 0)
}

fn parse_entries(block: &str, sep: char) -> FrontMatter {
    let mut entries: Vec<(String, String)> = Vec::new();
    for line in block.lines() {
        let top_level = !line.starts_with([' ', '\t', '-']) && !line.trim().is_empty();
        match line.split_once(sep) {
            Some((key, value)) if top_level && !key.trim().is_empty() => {
                entries.push((key.trim().to_owned(), unquote(value.trim()).to_owned()));
            }
            _ => {
                // Continuation of a nested or multi-line value.
                if let Some((_, value)) = entries.last_mut()
                    && !line.trim().is_empty()
                {
                    if !value.is_empty() {
                        value.push_str(", ");
                    }
                    value.push_str(unquote(line.trim().trim_start_matches("- ")));
                }
            }
        }
    }
    FrontMatter { entries }
}

fn unquote(s: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = s.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
            return inner;
        }
    }
    s
}

// ----- headings -------------------------------------------------------------

/// GitHub-style heading slug: lowercase, punctuation removed, spaces → `-`.
pub(crate) fn slugify(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// Makes slugs unique the way GitHub does: `intro`, `intro-1`, `intro-2`.
#[derive(Default)]
struct SlugSet(HashMap<String, usize>);

impl SlugSet {
    fn unique(&mut self, base: String) -> String {
        let n = self.0.entry(base.clone()).or_insert(0);
        let slug = if *n == 0 { base } else { format!("{base}-{n}") };
        *n += 1;
        slug
    }
}

struct RawHeading {
    level: u8,
    title: String,
    explicit_id: Option<String>,
    /// Byte range of the heading in the parsed text.
    range: Range<usize>,
}

fn headings(text: &str) -> Vec<RawHeading> {
    let mut out = Vec::new();
    let mut current: Option<RawHeading> = None;
    for (event, range) in Parser::new_ext(text, parser_options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, id, .. }) => {
                current = Some(RawHeading {
                    level: heading_level(level),
                    title: String::new(),
                    explicit_id: id.map(|id| id.to_string()),
                    range,
                });
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some(h) = &mut current {
                    h.title.push_str(&t);
                }
            }
            Event::End(TagEnd::Heading(_)) => out.extend(current.take()),
            _ => {}
        }
    }
    out
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Append `{#slug}` to every ATX heading without an explicit id.
fn add_heading_anchors(text: &str) -> (String, Vec<Heading>) {
    let mut slugs = SlugSet::default();
    let mut out = String::with_capacity(text.len() + 64);
    let mut pos = 0;
    let mut outline = Vec::new();
    for h in headings(text) {
        let slug = if let Some(id) = h.explicit_id {
            id
        } else {
            {
                let slug = slugs.unique(slugify(&h.title));
                // The heading's first line; setext headings span two lines and
                // their underline can't take attributes, so skip those.
                let line_end = text[h.range.start..h.range.end]
                    .find('\n')
                    .map_or(h.range.end, |i| h.range.start + i);
                let line = &text[h.range.start..line_end];
                if line.trim_start().starts_with('#') && !slug.is_empty() {
                    let insert_at = h.range.start + line.trim_end().len();
                    out.push_str(&text[pos..insert_at]);
                    let _ = write!(out, " {{#{slug}}}");
                    pos = insert_at;
                }
                slug
            }
        };
        outline.push(Heading {
            level: h.level,
            title: h.title.trim().to_owned(),
            slug,
            source_offset: None,
        });
    }
    out.push_str(&text[pos..]);
    (out, outline)
}

/// Fill in `source_offset` by matching headings in the original source, in
/// order and by title (HTML-derived headings may have no source match).
fn map_to_source(outline: &mut [Heading], body: &str, body_start: usize) {
    let source = headings(body);
    let mut next = 0;
    for heading in outline {
        if let Some(i) = source[next..]
            .iter()
            .position(|s| s.title.trim() == heading.title)
        {
            heading.source_offset = Some(body_start + source[next + i].range.start);
            next += i + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIGHT: crate::mermaid::Theme = crate::mermaid::Theme::Light;

    #[test]
    fn yaml_front_matter_is_split_and_parsed() {
        let src = "---\ntitle: \"Hello\"\ntags:\n  - a\n  - b\ndraft: false\n---\n# Body\n";
        let r = render(src, LIGHT);
        let fm = r.front_matter.unwrap();
        assert_eq!(
            fm.entries,
            vec![
                ("title".into(), "Hello".into()),
                ("tags".into(), "a, b".into()),
                ("draft".into(), "false".into()),
            ]
        );
        assert!(r.text.starts_with("# Body"), "{:?}", r.text);
        assert_eq!(body(src), "# Body\n");
    }

    #[test]
    fn toml_front_matter() {
        let r = render("+++\ntitle = 'Hi'\n+++\ntext", LIGHT);
        assert_eq!(
            r.front_matter.unwrap().entries,
            vec![("title".into(), "Hi".into())]
        );
        assert_eq!(r.text, "text");
    }

    #[test]
    fn a_leading_rule_is_not_front_matter() {
        let r = render("---\n\nJust a rule above.\n", LIGHT);
        assert!(r.front_matter.is_none());
        assert!(r.text.contains("Just a rule"));
    }

    #[test]
    fn headings_get_unique_github_slugs() {
        let r = render(
            "# Hello, World!\n\n## Intro\n\n## Intro\n\n### `code` here {#custom}\n",
            LIGHT,
        );
        let slugs: Vec<_> = r.outline.iter().map(|h| h.slug.as_str()).collect();
        assert_eq!(slugs, ["hello-world", "intro", "intro-1", "custom"]);
        assert!(
            r.text.contains("# Hello, World! {#hello-world}"),
            "{}",
            r.text
        );
        assert!(r.text.contains("## Intro {#intro-1}"));
        assert_eq!(r.outline[3].title, "code here");
        assert_eq!(r.outline[3].level, 3);
    }

    #[test]
    fn outline_maps_to_source_offsets() {
        let src = "---\na: b\n---\n# One\ntext\n## Two\n";
        let r = render(src, LIGHT);
        let offsets: Vec<_> = r.outline.iter().map(|h| h.source_offset).collect();
        assert_eq!(
            offsets,
            [
                Some(src.find("# One").unwrap()),
                Some(src.find("## Two").unwrap())
            ]
        );
    }

    #[test]
    fn mermaid_blocks_become_diagrams() {
        let r = render(
            "# Flow\n\n```mermaid\nflowchart LR\n  A --> B\n```\n",
            LIGHT,
        );
        assert!(
            r.text.contains("![Mermaid diagram](mermaid://"),
            "{}",
            r.text
        );
        assert_eq!(r.outline.len(), 1);
    }

    #[test]
    fn headings_in_code_blocks_are_ignored() {
        let r = render("```\n# not a heading\n```\n# Real\n", LIGHT);
        assert_eq!(r.outline.len(), 1);
        assert!(r.text.contains("# not a heading\n"), "code untouched");
    }
}
