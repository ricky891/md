//! User-facing commands, shared by keyboard shortcuts, the in-window
//! toolbar and the native macOS menu bar.

use eframe::egui::ThemePreference;

use crate::format::Fmt;

/// How the document is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    /// Rendered preview only.
    View,
    /// Source editor only.
    Edit,
    /// Editor and preview side by side.
    Split,
}

impl Mode {
    /// The next mode in the View → Edit → Split cycle.
    pub(crate) fn next(self) -> Self {
        match self {
            Mode::View => Mode::Edit,
            Mode::Edit => Mode::Split,
            Mode::Split => Mode::View,
        }
    }

    /// Whether the source editor is visible.
    pub(crate) fn shows_editor(self) -> bool {
        self != Mode::View
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    /// New untitled document in a new tab.
    New,
    Open,
    OpenFolder,
    OpenRecent(usize),
    Save,
    SaveAs,
    ExportHtml,
    /// Save as PDF (macOS; elsewhere, print through the browser).
    ExportPdf,
    Print,
    /// Close the current tab (the window, if it is the last one).
    Close,
    NextTab,
    PrevTab,
    ToggleSidebar,
    /// From the macOS View menu; elsewhere Settings has the switch.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ToggleLineNumbers,
    // Elsewhere the sidebar's own switcher does this.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ShowOutline,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ShowFiles,
    /// Quit the app. Only the macOS menu sends this; elsewhere the window's
    /// Close is the same thing for a single-window app.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Quit,
    Settings,
    Find,
    FindNext,
    FindPrev,
    Replace,
    SetMode(Mode),
    CycleMode,
    ToggleTheme,
    SetTheme(ThemePreference),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Undo,
    Redo,
    // Clipboard commands come from the macOS menu bar; elsewhere egui reads
    // the platform shortcuts directly.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Cut,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Copy,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Paste,
    Format(Fmt),
    /// Open the built-in user guide.
    Help,
    /// Open the issue tracker in the browser.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ReportIssue,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_cycle_visits_every_mode() {
        let mut m = Mode::View;
        let mut seen = vec![m];
        for _ in 0..2 {
            m = m.next();
            seen.push(m);
        }
        assert_eq!(seen, [Mode::View, Mode::Edit, Mode::Split]);
        assert_eq!(m.next(), Mode::View);
    }
}
