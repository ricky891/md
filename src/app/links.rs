//! Routing of links clicked in the preview.

use std::path::{Path, PathBuf};

/// Where a clicked link should go.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LinkTarget {
    /// Another markdown file: open it in md.
    Markdown(PathBuf),
    /// Some other local file: open it with the system's default app.
    LocalFile(PathBuf),
    /// Anything else (web links, mail): let the platform handle the URL.
    External,
}

/// Classify `url` relative to the document in `base_dir`.
pub(crate) fn classify(url: &str, base_dir: Option<&Path>) -> LinkTarget {
    match resolve_local(url, base_dir) {
        Some(path) if is_markdown(&path) => LinkTarget::Markdown(path),
        Some(path) => LinkTarget::LocalFile(path),
        None => LinkTarget::External,
    }
}

pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["md", "markdown", "mdown", "mkd"]
            .iter()
            .any(|m| e.eq_ignore_ascii_case(m))
    })
}

/// Resolve a link to an existing local file, relative to the document.
/// Returns `None` for web links, anchors and missing files.
fn resolve_local(url: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let url = url.strip_prefix("file://").unwrap_or(url);
    if url.is_empty() || url.starts_with('#') || url.contains("://") || url.starts_with("mailto:") {
        return None;
    }
    let path = percent_decode(url.split(['#', '?']).next()?);
    let path = Path::new(&path);
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base_dir?.join(path)
    };
    full.exists().then_some(full)
}

/// Decode `%XX` escapes (e.g. `%20`) in a link path.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_links() {
        let dir = std::env::temp_dir().join(format!("md-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("other doc.md"), "x").unwrap();
        std::fs::write(dir.join("pic.png"), "x").unwrap();

        assert_eq!(
            classify("other%20doc.md#intro", Some(&dir)),
            LinkTarget::Markdown(dir.join("other doc.md"))
        );
        assert_eq!(
            classify("pic.png", Some(&dir)),
            LinkTarget::LocalFile(dir.join("pic.png"))
        );
        for external in [
            "https://example.com",
            "#heading",
            "missing.md",
            "mailto:a@b.c",
        ] {
            assert_eq!(
                classify(external, Some(&dir)),
                LinkTarget::External,
                "{external}"
            );
        }
        assert_eq!(classify("other.md", None), LinkTarget::External);
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("100%"), "100%", "trailing % is kept");
        assert_eq!(percent_decode("%zz"), "%zz", "invalid escapes are kept");
    }
}
