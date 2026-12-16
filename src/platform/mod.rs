//! Platform integration behind one small, cross-platform API.
//!
//! macOS gets a native menu bar, Finder "Open With" support and the system
//! recent-documents list (shown in the Dock menu). Other platforms use the
//! defaults; the rest of the app never needs `#[cfg]` for these.

use std::path::{Path, PathBuf};

use eframe::egui::{self, ThemePreference};

use crate::command::Mode;

#[cfg(target_os = "macos")]
mod macos;

/// Run the app's event loop.
///
/// On macOS the event loop is created here so the "open documents" handler
/// can be installed before launch finishes; otherwise the file that launched
/// the app would be lost.
pub(crate) fn run(
    app_name: &str,
    options: eframe::NativeOptions,
    app_creator: eframe::AppCreator<'_>,
) -> eframe::Result {
    #[cfg(target_os = "macos")]
    {
        macos::run(app_name, options, app_creator)
    }
    #[cfg(not(target_os = "macos"))]
    {
        eframe::run_native(app_name, options, app_creator)
    }
}

/// State mirrored into native UI such as the macOS menu bar.
#[derive(Debug)]
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "only macOS has native UI to mirror into")
)]
pub(crate) struct NativeUiState<'a> {
    pub(crate) mode: Mode,
    pub(crate) theme: ThemePreference,
    pub(crate) line_numbers: bool,
    pub(crate) recent: &'a [PathBuf],
}

/// Native UI owned by the app (the macOS menu bar; nothing elsewhere).
#[derive(Debug, Default)]
pub(crate) struct NativeUi {
    #[cfg(target_os = "macos")]
    menu_bar: Option<macos::menu::MenuBar>,
}

impl NativeUi {
    /// Install native UI. Call once the app has finished launching.
    pub(crate) fn install(ctx: &egui::Context) -> Self {
        crate::events::set_waker(ctx);
        Self {
            #[cfg(target_os = "macos")]
            menu_bar: macos::menu::MenuBar::install(),
        }
    }

    /// Keep native UI (checkmarks, recent files) in sync with the app.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(clippy::unused_self, reason = "no native UI on this platform")
    )]
    pub(crate) fn sync(&mut self, state: &NativeUiState<'_>) {
        #[cfg(target_os = "macos")]
        if let Some(bar) = &mut self.menu_bar {
            bar.sync(state);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = state;
    }
}

/// Whether [`export_pdf`] works here (macOS only).
pub(crate) const CAN_EXPORT_PDF: bool = cfg!(target_os = "macos");

/// Print the HTML page at `html` (a temporary file, removed afterwards) to
/// the PDF file `pdf`. The result arrives later as
/// [`crate::events::AppEvent::PdfExported`]. Only call this where
/// [`CAN_EXPORT_PDF`] is true; elsewhere it reports an error.
pub(crate) fn export_pdf(html: &Path, pdf: &Path) {
    #[cfg(target_os = "macos")]
    macos::pdf::export(html, pdf);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = std::fs::remove_file(html);
        crate::events::post(crate::events::AppEvent::PdfExported {
            path: pdf.to_owned(),
            result: Err("not supported on this platform".to_owned()),
        });
    }
}

/// Remember `path` in the OS recent-documents list, where there is one.
pub(crate) fn note_recent(path: &Path) {
    #[cfg(target_os = "macos")]
    macos::note_recent(path);
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// Clear the OS recent-documents list, where there is one.
pub(crate) fn clear_recent() {
    #[cfg(target_os = "macos")]
    macos::clear_recent();
}

/// Whether md opens Markdown files by default.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "only macOS can report a default app")
)]
pub(crate) enum DefaultApp {
    /// Not something md can check or change here (another OS, an older
    /// macOS, or md running outside its app bundle).
    Unavailable,
    /// md is the default.
    Yes,
    /// Another app is the default, or none is set.
    No,
    /// A change was asked for and the system hasn't answered yet.
    Pending,
    /// The system refused the change.
    Failed(String),
}

/// Whether md is the default app for Markdown files. Cached; see
/// [`recheck_markdown_default`].
pub(crate) fn markdown_default() -> DefaultApp {
    #[cfg(target_os = "macos")]
    {
        macos::markdown_default()
    }
    #[cfg(not(target_os = "macos"))]
    {
        DefaultApp::Unavailable
    }
}

/// Ask the system to make md the default app for Markdown files. The
/// answer arrives later; [`markdown_default`] reports it.
pub(crate) fn make_markdown_default() {
    #[cfg(target_os = "macos")]
    macos::make_markdown_default();
}

/// Forget the cached answer, e.g. because the user may have changed the
/// default in Finder since.
pub(crate) fn recheck_markdown_default() {
    #[cfg(target_os = "macos")]
    macos::recheck_markdown_default();
}
