//! Export to a standalone HTML page, and printing via the browser.

use std::path::Path;

use pulldown_cmark::{Parser, html};

use crate::preview;

/// A complete HTML document for `src`.
///
/// `base_dir` makes relative links and images resolve when the page is
/// opened from elsewhere (used for printing from a temporary file).
pub(crate) fn to_html(src: &str, title: &str, base_dir: Option<&Path>, print: bool) -> String {
    let markdown = preview::export_markdown(src);
    let mut body = String::with_capacity(markdown.len() * 3 / 2);
    html::push_html(
        &mut body,
        Parser::new_ext(&markdown, preview::parser_options()),
    );

    let base = base_dir
        .map(|d| format!("<base href=\"file://{}/\">\n", escape(&d.to_string_lossy())))
        .unwrap_or_default();
    let print_script = if print {
        "<script>window.addEventListener('load', () => window.print());</script>\n"
    } else {
        ""
    };
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"generator\" content=\"md {version}\">\n{base}<title>{title}</title>\n\
         <style>{STYLE}</style>\n{print_script}</head>\n<body>\n<main>\n{body}</main>\n</body>\n</html>\n",
        version = env!("CARGO_PKG_VERSION"),
        title = escape(title),
    )
}

/// Escape text for HTML element content and attribute values.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Readable defaults, light and dark, close to GitHub's rendering.
const STYLE: &str = r#"
:root { color-scheme: light dark; --fg: #1f2328; --muted: #59636e; --bg: #ffffff;
  --border: #d1d9e0; --code-bg: #f6f8fa; --link: #0969da; }
@media (prefers-color-scheme: dark) { :root { --fg: #e6edf3; --muted: #9198a1;
  --bg: #0d1117; --border: #3d444d; --code-bg: #151b23; --link: #4493f8; } }
html { background: var(--bg); color: var(--fg); }
body { margin: 0; font: 16px/1.6 -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif; }
main { max-width: 820px; margin: 0 auto; padding: 32px 16px 64px; }
h1, h2 { border-bottom: 1px solid var(--border); padding-bottom: .3em; }
h1, h2, h3, h4, h5, h6 { line-height: 1.25; margin: 1.5em 0 .6em; }
a { color: var(--link); }
img { max-width: 100%; }
code, pre { font: 85%/1.45 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  background: var(--code-bg); border-radius: 6px; }
code { padding: .2em .4em; }
pre { padding: 16px; overflow: auto; }
pre code { padding: 0; background: none; font-size: 100%; }
blockquote { margin: 0; padding: 0 1em; color: var(--muted); border-left: .25em solid var(--border); }
table { border-collapse: collapse; display: block; overflow: auto; }
th, td { border: 1px solid var(--border); padding: 6px 13px; }
hr { border: 0; border-top: 1px solid var(--border); margin: 24px 0; }
kbd { font: 11px ui-monospace, monospace; padding: 3px 5px; border: 1px solid var(--border);
  border-radius: 6px; background: var(--code-bg); }
li input[type=checkbox] { margin-right: .4em; }
.mermaid { margin: 16px 0; text-align: center; }
.mermaid svg { max-width: 100%; height: auto; background: #fff; border-radius: 6px; }
.footnote-definition { font-size: 90%; color: var(--muted); }
@media print { :root { --fg: #000; --bg: #fff; } main { max-width: none; padding: 0; }
  a { color: inherit; } pre, blockquote, table, img, .mermaid { break-inside: avoid; }
  html { -webkit-print-color-adjust: exact; print-color-adjust: exact; }
  pre { white-space: pre-wrap; overflow: visible; }
  /* Keep a heading with what follows: an invisible block below it must fit on
     the same page (WebKit ignores break-after: avoid). */
  h1, h2, h3, h4, h5, h6 { break-after: avoid; break-inside: avoid; }
  h1::after, h2::after, h3::after, h4::after, h5::after, h6::after {
    content: ""; display: block; height: 8em; margin-bottom: -8em; } }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_a_standalone_page() {
        let src =
            "---\ntitle: x\n---\n# Hello, World!\n\n| a |\n|---|\n| b |\n\nPress <kbd>K</kbd>.\n";
        let page = to_html(src, "Notes & <stuff>", None, false);
        assert!(page.starts_with("<!doctype html>"));
        assert!(page.contains("<title>Notes &amp; &lt;stuff&gt;</title>"));
        assert!(page.contains("<h1 id=\"hello-world\">"), "{page}");
        assert!(page.contains("<table>"));
        assert!(page.contains("<kbd>K</kbd>"), "raw HTML is kept");
        assert!(!page.contains("title: x"), "front matter is dropped");
        assert!(!page.contains("window.print"));
    }

    #[test]
    fn mermaid_is_inlined_as_svg() {
        let page = to_html(
            "```mermaid\nflowchart LR\n  A --> B\n```\n",
            "t",
            None,
            false,
        );
        assert!(page.contains("<div class=\"mermaid\"><svg"), "{page}");
        assert!(!page.contains("language-mermaid"));
    }

    #[test]
    fn print_page_has_base_and_print_script() {
        let page = to_html("hi", "t", Some(Path::new("/docs/a b")), true);
        assert!(page.contains("<base href=\"file:///docs/a b/\">"));
        assert!(page.contains("window.print()"));
    }
}
