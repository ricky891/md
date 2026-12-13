//! The built-in user guide, opened from Help ▸ md Help, the sidebar or F1.

use std::sync::LazyLock;

/// The title the guide's document shows in the sidebar and header.
pub(crate) const TITLE: &str = "md Help";

/// Where to report problems.
pub(crate) const ISSUES_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");

const SOURCE: &str = include_str!("help.md");

/// The guide's Markdown, with key names for this platform.
pub(crate) fn text() -> &'static str {
    static TEXT: LazyLock<String> = LazyLock::new(|| render(cfg!(target_os = "macos")));
    &TEXT
}

fn render(macos: bool) -> String {
    let (cmd, shift, alt, help) = if macos {
        ("⌘", "⇧", "⌥", "⌘? or F1")
    } else {
        ("Ctrl+", "Shift+", "Alt+", "F1")
    };
    SOURCE
        .replace("{cmd}", cmd)
        .replace("{shift}", shift)
        .replace("{alt}", alt)
        .replace("{help}", help)
        .replace("{issues}", &format!("<{ISSUES_URL}>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_placeholder_is_filled() {
        for macos in [true, false] {
            let text = render(macos);
            for placeholder in ["{cmd}", "{shift}", "{alt}", "{help}", "{issues}"] {
                assert!(!text.contains(placeholder), "{placeholder} left in");
            }
        }
        assert!(render(false).contains("Ctrl+S"));
        assert!(render(true).contains("⌘S"));
    }

    /// Every link in the contents list points at a heading that exists.
    #[test]
    fn contents_links_resolve() {
        let text = text();
        let slugs: Vec<String> = text
            .lines()
            .filter_map(|l| l.strip_prefix("## "))
            .map(|h| {
                h.to_lowercase()
                    .chars()
                    .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
                    .collect::<String>()
                    .replace(' ', "-")
            })
            .collect();
        for line in text.lines() {
            if let Some(anchor) = line.split("](#").nth(1) {
                let anchor = anchor.trim_end_matches(')');
                assert!(
                    slugs.iter().any(|s| s == anchor),
                    "no heading for #{anchor}"
                );
            }
        }
    }
}
