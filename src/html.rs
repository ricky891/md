//! Make raw HTML in markdown displayable.
//!
//! The preview can't render HTML, so instead of showing raw tags it rewrites
//! common ones into their markdown equivalents (`<kbd>`, `<b>`, `<em>`,
//! `<br>`, `<h1>`…) and drops the rest, keeping their text. This roughly
//! matches what GitHub shows. Only the preview uses this; the source is never
//! changed.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::LazyLock;

use pulldown_cmark::{Event, Options, Parser, Tag};
use regex::Regex;

static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(/?)([a-z][a-z0-9]*)\b[^>]*?(/?)>|<!--.*?-->").unwrap());
static ATTR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\b([a-z-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#).unwrap()
});
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<a\b[^>]*?\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>(.*?)</a\s*>"#)
        .unwrap()
});
static HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)^\s*<h([1-6])\b[^>]*>(.*?)</h[1-6]>\s*$").unwrap());

/// Rewrite HTML in `src` for display. Borrows when there's nothing to change.
pub(crate) fn simplify(src: &str) -> Cow<'_, str> {
    if !src.contains('<') {
        return Cow::Borrowed(src);
    }
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for (event, range) in Parser::new_ext(src, options).into_offset_iter() {
        match event {
            Event::InlineHtml(tag) => edits.push((range, inline_tag(&tag).into_owned())),
            // A whole HTML block at once, so that elements spread over its
            // lines (a row of badges, say) stay together. The block's own
            // `Html` line events overlap it and are skipped below.
            Event::Start(Tag::HtmlBlock) => {
                let replacement = html_block(&src[range.clone()]);
                edits.push((range, replacement));
            }
            Event::Html(block) => edits.push((range, html_block(&block))),
            _ => {}
        }
    }
    if edits.is_empty() {
        return Cow::Borrowed(src);
    }
    let mut out = String::with_capacity(src.len());
    let mut pos = 0;
    for (range, replacement) in edits {
        if range.start < pos {
            continue; // overlapping events: keep the first
        }
        out.push_str(&src[pos..range.start]);
        out.push_str(&replacement);
        pos = range.end;
    }
    out.push_str(&src[pos..]);
    Cow::Owned(out)
}

/// Markdown for a single inline tag such as `<kbd>`, `</em>` or `<img>`.
fn inline_tag(tag: &str) -> Cow<'static, str> {
    let Some(caps) = TAG.captures(tag) else {
        return Cow::Borrowed("");
    };
    let name = caps.get(2).map_or("", |m| m.as_str()).to_ascii_lowercase();
    Cow::Borrowed(match name.as_str() {
        "img" => return Cow::Owned(image(tag)),
        "kbd" | "code" | "samp" => "`",
        "b" | "strong" => "**",
        "i" | "em" => "*",
        "s" | "del" | "strike" => "~~",
        // Two trailing spaces + newline is a hard line break.
        "br" => "  \n",
        _ => "",
    })
}

/// `<img src="x" alt="y" width="96">` → `![y](<x#md-size=96x>)`; the size
/// fragment is read by the image loader in `remote.rs`.
fn image(tag: &str) -> String {
    let attr = |name: &str| {
        ATTR.captures_iter(tag)
            .find(|c| c[1].eq_ignore_ascii_case(name))
            .and_then(|c| c.get(2).or_else(|| c.get(3)).or_else(|| c.get(4)))
            .map(|m| m.as_str().to_owned())
    };
    // Plain numbers or pixels only; percentages and the like are ignored.
    let px = |name: &str| {
        attr(name)
            .map(|v| v.trim().trim_end_matches("px").to_owned())
            .filter(|v| v.parse::<f32>().is_ok_and(|n| n > 0.0))
    };
    let size = match (px("width"), px("height")) {
        (None, None) => String::new(),
        (w, h) => format!(
            "{}{}x{}",
            crate::remote::SIZE_FRAGMENT,
            w.unwrap_or_default(),
            h.unwrap_or_default()
        ),
    };
    match attr("src") {
        // Spaces would end the link destination; angle brackets allow them.
        Some(src) => format!(
            "![{}](<{}{}>)",
            attr("alt").unwrap_or_default().replace(['[', ']'], ""),
            src,
            size
        ),
        None => String::new(),
    }
}

/// Rewrite one line/chunk of a block-level HTML element.
fn html_block(block: &str) -> String {
    // `<a href="x">…</a>` → `[…](x)`, so linked badges stay links.
    let block = LINK.replace_all(block, |c: &regex::Captures<'_>| {
        let href = c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3));
        // No angle brackets here: the tag pass below would take `<x>` for a tag.
        let href = href.map_or("", |m| m.as_str()).replace(' ', "%20");
        format!("[{}]({href})", &c[4])
    });
    let mut out = String::new();
    for line in block.split_inclusive('\n') {
        let (body, nl) = match line.strip_suffix('\n') {
            Some(b) => (b, "\n"),
            None => (line, ""),
        };
        if let Some(caps) = HEADING.captures(body) {
            let level: usize = caps[1].parse().unwrap_or(1);
            let text = strip_tags(&caps[2]);
            let _ = write!(out, "\n{} {}\n", "#".repeat(level), text.trim());
        } else {
            let text = TAG.replace_all(body, |c: &regex::Captures<'_>| {
                let name = c.get(2).map_or("", |m| m.as_str()).to_ascii_lowercase();
                match name.as_str() {
                    "br" => "  \n".to_owned(),
                    // Block-level breaks become paragraph breaks.
                    "p" | "div" | "details" | "summary" | "li" | "tr" => "\n".to_owned(),
                    _ => inline_tag(&c[0]).into_owned(),
                }
            });
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                out.push_str(trimmed);
            }
        }
        out.push_str(nl);
    }
    // Keep the result separate from neighbouring markdown.
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
    out
}

fn strip_tags(s: &str) -> String {
    TAG.replace_all(s, |c: &regex::Captures<'_>| inline_tag(&c[0]).into_owned())
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_without_html() {
        assert!(matches!(simplify("# hi\n\ntext"), Cow::Borrowed(_)));
    }

    #[test]
    fn inline_tags_become_markdown() {
        assert_eq!(
            simplify("Press <kbd>Cmd</kbd>+<kbd>S</kbd> now"),
            "Press `Cmd`+`S` now"
        );
        assert_eq!(simplify("a <b>bold</b> <em>it</em>"), "a **bold** *it*");
        assert_eq!(simplify("x <span class=\"y\">z</span>"), "x z");
    }

    #[test]
    fn code_is_left_alone() {
        let src = "Use `<kbd>` here\n\n```\n<b>raw</b>\n```\n";
        assert_eq!(simplify(src), src);
    }

    #[test]
    fn html_blocks_keep_text() {
        let src =
            "<h1 align=\"center\">md</h1>\n\n<p align=\"center\">\n  A viewer.\n</p>\n\nAfter";
        let out = simplify(src);
        assert!(out.contains("# md"), "{out}");
        assert!(out.contains("A viewer."), "{out}");
        assert!(!out.contains('<'), "{out}");
        assert!(out.ends_with("After"));
    }

    #[test]
    fn images_become_markdown_images() {
        assert_eq!(
            simplify(r#"<img src="a b.png" alt="Logo" width="96">"#).trim(),
            "![Logo](<a b.png#md-size=96x>)"
        );
        assert_eq!(
            simplify(r#"<img src="x.png" height="20px" width="50%">"#).trim(),
            "![](<x.png#md-size=x20>)"
        );
        let picture =
            "<picture>\n  <source srcset=\"dark.png\">\n  <img src='light.png'>\n</picture>\n";
        let out = simplify(picture);
        assert!(out.contains("![](<light.png>)"), "{out}");
        assert!(!out.contains("dark.png"), "{out}");
    }

    /// A centred row of linked badges stays one row of links.
    #[test]
    fn badge_rows_stay_together() {
        let src = "<p align=\"center\">\n  <a href=\"https://ci\"><img src=\"https://ci/badge.svg\" alt=\"CI\"></a>\n  <img src=\"https://lic\" alt=\"MIT\">\n</p>\n\nAfter";
        let out = simplify(src);
        assert!(
            out.contains("[![CI](<https://ci/badge.svg>)](https://ci)\n![MIT](<https://lic>)"),
            "{out}"
        );
        assert!(out.ends_with("After"), "{out}");
    }

    #[test]
    fn comments_are_dropped() {
        assert!(!simplify("<!-- note -->\n\ntext").contains("note"));
    }
}
