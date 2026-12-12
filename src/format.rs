//! Markdown formatting actions for the editor toolbar.
//!
//! Each action takes the text and the selection (as char indices) and returns
//! the edited text plus the new selection. Pure functions, so they're easy to
//! test and independent of the UI.

use std::fmt::Write as _;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fmt {
    /// Heading level 1–6; 0 turns the line back into a paragraph.
    Heading(u8),
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    Image,
    BulletList,
    NumberedList,
    TaskList,
    Quote,
    CodeBlock,
    Table,
    Rule,
    Footnote,
}

impl Fmt {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Fmt::Heading(0) => "Paragraph",
            Fmt::Heading(_) => "Heading",
            Fmt::Bold => "Bold",
            Fmt::Italic => "Italic",
            Fmt::Strike => "Strikethrough",
            Fmt::Code => "Inline code",
            Fmt::Link => "Link",
            Fmt::Image => "Image",
            Fmt::BulletList => "Bulleted list",
            Fmt::NumberedList => "Numbered list",
            Fmt::TaskList => "Task list",
            Fmt::Quote => "Quote",
            Fmt::CodeBlock => "Code block",
            Fmt::Table => "Table",
            Fmt::Rule => "Horizontal rule",
            Fmt::Footnote => "Footnote",
        }
    }
}

/// Result of a formatting action.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub(crate) text: String,
    /// New selection, in chars.
    pub(crate) sel: Range<usize>,
}

pub(crate) fn apply(fmt: Fmt, text: &str, sel: Range<usize>) -> Edit {
    let sel = sel.start.min(sel.end)..sel.start.max(sel.end);
    let b = |c: usize| char_to_byte(text, c);
    let bsel = b(sel.start)..b(sel.end);
    match fmt {
        Fmt::Bold => wrap(text, bsel, "**", "**", "bold text"),
        Fmt::Italic => wrap(text, bsel, "*", "*", "italic text"),
        Fmt::Strike => wrap(text, bsel, "~~", "~~", "struck text"),
        Fmt::Code => wrap(text, bsel, "`", "`", "code"),
        Fmt::Link => link(text, bsel, false),
        Fmt::Image => link(text, bsel, true),
        Fmt::Heading(level) => map_lines(text, bsel, |line, _| {
            let body = strip_heading(line);
            // Markdown has six heading levels; 0 means plain paragraph.
            match level.min(6) {
                0 => body.to_owned(),
                n => format!("{} {body}", "#".repeat(usize::from(n))),
            }
        }),
        Fmt::BulletList => toggle_prefix(text, bsel, |_| "- ".to_owned(), is_bullet),
        Fmt::NumberedList => toggle_prefix(text, bsel, |i| format!("{}. ", i + 1), is_numbered),
        Fmt::TaskList => toggle_prefix(text, bsel, |_| "- [ ] ".to_owned(), is_task),
        Fmt::Quote => toggle_prefix(
            text,
            bsel,
            |_| "> ".to_owned(),
            |l| l.starts_with("> ").then_some(2),
        ),
        Fmt::CodeBlock => {
            let selected = &text[bsel.clone()];
            let body = if selected.is_empty() {
                "code"
            } else {
                selected
            };
            block(
                text,
                bsel,
                &format!("```\n{body}\n```"),
                Some(4..4 + body.len()),
            )
        }
        Fmt::Table => block(
            text,
            bsel,
            "| Column 1 | Column 2 |\n|----------|----------|\n| Cell     | Cell     |",
            Some(2..10),
        ),
        Fmt::Rule => block(text, bsel, "---", None),
        Fmt::Footnote => footnote(text, bsel),
    }
}

fn char_to_byte(text: &str, c: usize) -> usize {
    text.char_indices().nth(c).map_or(text.len(), |(b, _)| b)
}

fn byte_to_char(text: &str, b: usize) -> usize {
    text[..b].chars().count()
}

fn finish(text: String, sel: Range<usize>) -> Edit {
    let sel = byte_to_char(&text, sel.start)..byte_to_char(&text, sel.end);
    Edit { text, sel }
}

/// Wrap the selection in `open`/`close`, or unwrap it if already wrapped.
fn wrap(text: &str, sel: Range<usize>, open: &str, close: &str, placeholder: &str) -> Edit {
    let inner = &text[sel.clone()];
    // Unwrap if the markers sit just outside the selection.
    if sel.start >= open.len()
        && text[..sel.start].ends_with(open)
        && text[sel.end..].starts_with(close)
    {
        let mut out = String::with_capacity(text.len());
        out.push_str(&text[..sel.start - open.len()]);
        out.push_str(inner);
        out.push_str(&text[sel.end + close.len()..]);
        let start = sel.start - open.len();
        return finish(out, start..start + inner.len());
    }
    // Unwrap if the markers are inside the selection.
    if inner.len() >= open.len() + close.len() && inner.starts_with(open) && inner.ends_with(close)
    {
        let stripped = &inner[open.len()..inner.len() - close.len()];
        let out = format!("{}{stripped}{}", &text[..sel.start], &text[sel.end..]);
        return finish(out, sel.start..sel.start + stripped.len());
    }
    let body = if inner.is_empty() { placeholder } else { inner };
    let out = format!(
        "{}{open}{body}{close}{}",
        &text[..sel.start],
        &text[sel.end..]
    );
    let start = sel.start + open.len();
    finish(out, start..start + body.len())
}

fn link(text: &str, sel: Range<usize>, image: bool) -> Edit {
    let inner = &text[sel.clone()];
    let looks_like_url = inner.starts_with("http://") || inner.starts_with("https://");
    let bang = if image { "!" } else { "" };
    let (label, url) = match (inner.is_empty(), looks_like_url) {
        (true, _) => (if image { "alt text" } else { "link text" }, "https://"),
        (false, true) => (if image { "alt text" } else { "link text" }, inner),
        (false, false) => (inner, "https://"),
    };
    let out = format!(
        "{}{bang}[{label}]({url}){}",
        &text[..sel.start],
        &text[sel.end..]
    );
    // Select the URL when the label was given, otherwise the label.
    let label_start = sel.start + bang.len() + 1;
    let new_sel = if inner.is_empty() || looks_like_url {
        label_start..label_start + label.len()
    } else {
        let url_start = label_start + label.len() + 2;
        url_start..url_start + url.len()
    };
    finish(out, new_sel)
}

/// Byte range of the full lines touched by `sel`.
fn line_span(text: &str, sel: &Range<usize>) -> Range<usize> {
    let start = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    // A selection ending right after a newline doesn't include the next line.
    let end_probe = if sel.end > sel.start && text[..sel.end].ends_with('\n') {
        sel.end - 1
    } else {
        sel.end
    };
    let end = text[end_probe..]
        .find('\n')
        .map_or(text.len(), |i| end_probe + i);
    start..end.max(start)
}

/// Rewrite every line touched by the selection, then select those lines.
fn map_lines(text: &str, sel: Range<usize>, f: impl Fn(&str, usize) -> String) -> Edit {
    let span = line_span(text, &sel);
    let lines: Vec<String> = text[span.clone()]
        .split('\n')
        .enumerate()
        .map(|(i, l)| f(l, i))
        .collect();
    let replaced = lines.join("\n");
    let out = format!("{}{replaced}{}", &text[..span.start], &text[span.end..]);
    let new_sel = if sel.is_empty() && lines.len() == 1 {
        // Keep a caret at the end of the edited line.
        let end = span.start + replaced.len();
        end..end
    } else {
        span.start..span.start + replaced.len()
    };
    finish(out, new_sel)
}

/// Add `prefix` to each line, or remove it if every line already has one.
fn toggle_prefix(
    text: &str,
    sel: Range<usize>,
    prefix: impl Fn(usize) -> String,
    existing: impl Fn(&str) -> Option<usize>,
) -> Edit {
    let span = line_span(text, &sel);
    let all_have = text[span.clone()]
        .split('\n')
        .filter(|l| !l.trim().is_empty())
        .all(|l| existing(l).is_some())
        && !text[span.clone()].trim().is_empty();
    map_lines(text, sel, |line, i| {
        if all_have {
            existing(line).map_or(line.to_owned(), |n| line[n..].to_owned())
        } else {
            // Replace a different list marker rather than stacking them.
            let body = [is_task, is_bullet, is_numbered]
                .iter()
                .find_map(|f| f(line))
                .map_or(line, |n| &line[n..]);
            format!("{}{body}", prefix(i))
        }
    })
}

fn strip_heading(line: &str) -> &str {
    let hashes = line.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
        &line[hashes + 1..]
    } else {
        line
    }
}

fn is_task(l: &str) -> Option<usize> {
    ["- [ ] ", "- [x] ", "- [X] "]
        .iter()
        .find(|p| l.starts_with(*p))
        .map(|p| p.len())
}

fn is_bullet(l: &str) -> Option<usize> {
    if is_task(l).is_some() {
        return None;
    }
    ["- ", "* ", "+ "]
        .iter()
        .find(|p| l.starts_with(*p))
        .map(|p| p.len())
}

fn is_numbered(l: &str) -> Option<usize> {
    let digits = l.chars().take_while(char::is_ascii_digit).count();
    (digits > 0 && l[digits..].starts_with(". ")).then_some(digits + 2)
}

/// Insert a block on its own lines, replacing the selection.
/// `select` is relative to the start of `block`.
fn block(text: &str, sel: Range<usize>, block: &str, select: Option<Range<usize>>) -> Edit {
    let before = &text[..sel.start];
    let after = &text[sel.end..];
    let lead = match before {
        "" => "",
        b if b.ends_with("\n\n") => "",
        b if b.ends_with('\n') => "\n",
        _ => "\n\n",
    };
    let trail = match after {
        "" => "\n",
        a if a.starts_with("\n\n") => "",
        a if a.starts_with('\n') => "\n",
        _ => "\n\n",
    };
    let out = format!("{before}{lead}{block}{trail}{after}");
    let base = before.len() + lead.len();
    let new_sel = if let Some(r) = select {
        base + r.start..base + r.end
    } else {
        let end = base + block.len() + trail.len();
        end..end
    };
    finish(out, new_sel)
}

fn footnote(text: &str, sel: Range<usize>) -> Edit {
    // Next unused footnote number. There are at most as many used numbers
    // as "[^" occurrences, so one of these is always free.
    let used = text.matches("[^").count();
    let n = (1..=used + 1)
        .find(|n| !text.contains(&format!("[^{n}]")))
        .unwrap_or(used + 1);
    let marker = format!("[^{n}]");
    let inner = &text[sel.clone()];
    let mut out = format!("{}{inner}{marker}{}", &text[..sel.start], &text[sel.end..]);
    let sep = if out.ends_with("\n\n") {
        ""
    } else if out.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    out.push_str(sep);
    let def_start = out.len() + marker.len() + 2;
    let _ = writeln!(out, "{marker}: Footnote text.");
    finish(out, def_start..def_start + "Footnote text.".len())
}

// ----- editor helpers (Enter / Tab inside lists) -----------------------------

/// The list or quote marker at the start of a line: (indent, marker) byte lengths.
fn line_marker(line: &str) -> Option<(usize, usize)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let marker = is_task(rest)
        .or_else(|| is_bullet(rest))
        .or_else(|| is_numbered(rest))
        .or_else(|| rest.starts_with("> ").then_some(2))?;
    Some((indent, marker))
}

/// What Enter should insert to continue the list or quote the caret is in.
/// Returns `None` when Enter should behave normally.
///
/// On an empty item (just a marker), the marker is removed instead, which
/// ends the list, as in most markdown editors.
pub(crate) fn continue_list(text: &str, caret: usize) -> Option<Edit> {
    let b = char_to_byte(text, caret);
    let start = text[..b].rfind('\n').map_or(0, |i| i + 1);
    let end = text[b..].find('\n').map_or(text.len(), |i| b + i);
    let line = &text[start..end];
    let (indent, marker) = line_marker(line)?;
    let content_start = start + indent + marker;
    if b < content_start {
        return None;
    }
    if line[indent + marker..].trim().is_empty() {
        // Empty item: drop the marker and leave a blank line.
        let out = format!("{}{}", &text[..start], &text[end..]);
        return Some(finish(out, start..start));
    }
    let m = &line[indent..indent + marker];
    let next = if is_task(m).is_some() {
        "- [ ] ".to_owned()
    } else if let Some(n) = m.strip_suffix(". ").and_then(|d| d.parse::<u64>().ok()) {
        format!("{}. ", n + 1)
    } else {
        m.to_owned()
    };
    let insert = format!("\n{}{next}", &line[..indent]);
    let out = format!("{}{insert}{}", &text[..b], &text[b..]);
    let caret = b + insert.len();
    Some(finish(out, caret..caret))
}

/// Indent (or outdent) the lines touched by the selection.
/// Applies to list items and multi-line selections; returns `None` otherwise
/// so Tab behaves normally.
pub(crate) fn indent(text: &str, sel: Range<usize>, outdent: bool) -> Option<Edit> {
    let sel = sel.start.min(sel.end)..sel.start.max(sel.end);
    let bsel = char_to_byte(text, sel.start)..char_to_byte(text, sel.end);
    let span = line_span(text, &bsel);
    let multi = text[span.clone()].contains('\n');
    if !multi && line_marker(&text[span.clone()]).is_none() {
        return None;
    }
    let mut out_lines = Vec::new();
    // Byte delta applied to the first line, for keeping a caret in place.
    let mut first_delta: isize = 0;
    for (i, line) in text[span.clone()].split('\n').enumerate() {
        // Nested list items align with the parent's content: 3 for "1. ".
        let unit = match line_marker(line) {
            Some((ind, m)) if is_numbered(&line[ind..]).is_some() && m >= 3 => 3,
            _ => 2,
        };
        let new = if outdent {
            let spaces = line.len() - line.trim_start_matches(' ').len();
            let n = if line.starts_with('\t') {
                1
            } else {
                spaces.min(unit)
            };
            line[n..].to_owned()
        } else if line.trim().is_empty() {
            line.to_owned()
        } else {
            format!("{}{line}", " ".repeat(unit))
        };
        if i == 0 {
            first_delta = new.len() as isize - line.len() as isize;
        }
        out_lines.push(new);
    }
    let replaced = out_lines.join("\n");
    let out = format!("{}{replaced}{}", &text[..span.start], &text[span.end..]);
    let new_sel = if sel.is_empty() && !multi {
        let c = (bsel.start as isize + first_delta).max(span.start as isize) as usize;
        c..c
    } else {
        span.start..span.start + replaced.len()
    };
    Some(finish(out, new_sel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(fmt: Fmt, text: &str, sel: Range<usize>) -> (String, String) {
        let e = apply(fmt, text, sel);
        let selected: String = e
            .text
            .chars()
            .skip(e.sel.start)
            .take(e.sel.end - e.sel.start)
            .collect();
        (e.text, selected)
    }

    #[test]
    fn bold_wraps_and_unwraps() {
        assert_eq!(
            run(Fmt::Bold, "a word b", 2..6),
            ("a **word** b".into(), "word".into())
        );
        assert_eq!(
            run(Fmt::Bold, "a **word** b", 4..8),
            ("a word b".into(), "word".into())
        );
        assert_eq!(
            run(Fmt::Bold, "a **word** b", 2..10),
            ("a word b".into(), "word".into())
        );
    }

    #[test]
    fn empty_selection_inserts_placeholder() {
        assert_eq!(
            run(Fmt::Italic, "ab", 1..1),
            ("a*italic text*b".into(), "italic text".into())
        );
    }

    #[test]
    fn handles_multibyte_text() {
        assert_eq!(
            run(Fmt::Code, "é x é", 2..3),
            ("é `x` é".into(), "x".into())
        );
    }

    #[test]
    fn heading_replaces_level() {
        assert_eq!(run(Fmt::Heading(2), "# Title", 3..3).0, "## Title");
        assert_eq!(run(Fmt::Heading(0), "### Title", 0..0).0, "Title");
        assert_eq!(run(Fmt::Heading(1), "one\ntwo", 5..5).0, "one\n# two");
    }

    #[test]
    fn lists_toggle_across_lines() {
        assert_eq!(run(Fmt::BulletList, "a\nb", 0..3).0, "- a\n- b");
        assert_eq!(run(Fmt::BulletList, "- a\n- b", 0..7).0, "a\nb");
        assert_eq!(run(Fmt::NumberedList, "a\nb", 0..3).0, "1. a\n2. b");
        assert_eq!(run(Fmt::TaskList, "- a", 0..0).0, "- [ ] a");
        assert_eq!(run(Fmt::Quote, "q", 0..0).0, "> q");
    }

    #[test]
    fn link_selects_url_when_label_given() {
        assert_eq!(
            run(Fmt::Link, "see docs", 4..8),
            ("see [docs](https://)".into(), "https://".into())
        );
        assert_eq!(
            run(Fmt::Image, "", 0..0),
            ("![alt text](https://)".into(), "alt text".into())
        );
    }

    #[test]
    fn blocks_get_blank_lines() {
        assert_eq!(run(Fmt::Rule, "a", 1..1).0, "a\n\n---\n");
        assert_eq!(
            run(Fmt::CodeBlock, "x", 0..1),
            ("```\nx\n```\n".into(), "x".into())
        );
    }

    #[test]
    fn enter_continues_lists() {
        let t = "- one";
        let e = continue_list(t, 5).unwrap();
        assert_eq!(e.text, "- one\n- ");
        assert_eq!(e.sel, 8..8);
        assert_eq!(continue_list("3. x", 4).unwrap().text, "3. x\n4. ");
        assert_eq!(
            continue_list("- [x] done", 10).unwrap().text,
            "- [x] done\n- [ ] "
        );
        assert_eq!(continue_list("  > q", 5).unwrap().text, "  > q\n  > ");
        // Splitting an item in the middle carries the rest onto the new item.
        assert_eq!(continue_list("- ab", 3).unwrap().text, "- a\n- b");
    }

    #[test]
    fn enter_on_empty_item_ends_list() {
        let e = continue_list("- a\n- ", 6).unwrap();
        assert_eq!(e.text, "- a\n");
        assert_eq!(e.sel, 4..4);
    }

    #[test]
    fn enter_outside_lists_is_default() {
        assert!(continue_list("plain", 5).is_none());
        assert!(continue_list("- x", 1).is_none()); // caret inside the marker
    }

    #[test]
    fn tab_indents_list_items() {
        let e = indent("- a", 3..3, false).unwrap();
        assert_eq!(e.text, "  - a");
        assert_eq!(e.sel, 5..5);
        assert_eq!(indent("1. a", 0..0, false).unwrap().text, "   1. a");
        assert_eq!(indent("    - a", 7..7, true).unwrap().text, "  - a");
        assert_eq!(indent("x\ny", 0..3, false).unwrap().text, "  x\n  y");
        assert!(indent("plain", 2..2, false).is_none());
    }

    #[test]
    fn footnote_picks_next_number() {
        let (t, sel) = run(Fmt::Footnote, "a[^1]\n\n[^1]: x\n", 5..5);
        assert!(t.contains("a[^1][^2]"));
        assert!(t.ends_with("[^2]: Footnote text.\n"));
        assert_eq!(sel, "Footnote text.");
    }
}
