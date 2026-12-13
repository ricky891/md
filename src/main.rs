//! `md` — a lightweight markdown viewer and editor.

mod app;
mod command;
mod document;
mod events;
mod export;
mod folder;
mod fonts;
mod format;
mod help;
mod history;
mod html;
mod mermaid;
mod platform;
mod preview;
mod remote;
#[cfg(feature = "screenshot")]
mod screenshot;
mod theme;
mod watcher;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use eframe::egui::{self, ThemePreference};

use crate::app::{LaunchOptions, MdApp};
use crate::command::Mode;
use crate::document::Document;

/// A lightweight markdown viewer and editor.
#[derive(Parser, Debug)]
#[command(
    name = "md",
    version,
    about,
    after_help = "Examples:\n  md README.md    open a file\n  md notes.md     new file, created on first save\n  md docs/        browse a folder of markdown files\n  md              start with an empty document"
)]
struct Cli {
    /// Markdown file or folder to open. A file that does not exist is
    /// created on first save.
    path: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_logging();

    let mut launch = launch_options_from_env();
    match cli.path {
        Some(dir) if dir.is_dir() => launch.folder = Some(dir),
        Some(file) => match Document::open_or_new(file) {
            Ok(doc) => launch.document = Some(doc),
            Err(err) => {
                eprintln!("md: {err}");
                return ExitCode::FAILURE;
            }
        },
        None => {}
    }
    let title = launch
        .document
        .as_ref()
        .map_or_else(|| "md".to_owned(), Document::window_title);

    let viewport = egui::ViewportBuilder::default();
    // macOS: draw under a transparent title bar so the window buttons sit
    // inside the app's own header and sidebar.
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title(title)
            .with_app_id("md")
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([480.0, 320.0])
            .with_icon(app_icon()),
        ..Default::default()
    };
    let app_creator: eframe::AppCreator<'_> =
        Box::new(move |cc| Ok(Box::new(MdApp::new(cc, launch))));

    match platform::run("md", options, app_creator) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("md: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Startup overrides from the environment, used for scripted screenshots:
/// `MD_THEME` (light|dark|system), `MD_MODE` (view|edit|split), `MD_FIND`.
fn launch_options_from_env() -> LaunchOptions {
    let var = |name| std::env::var(name).ok();
    LaunchOptions {
        theme: var("MD_THEME").and_then(|v| match v.as_str() {
            "light" => Some(ThemePreference::Light),
            "dark" => Some(ThemePreference::Dark),
            "system" => Some(ThemePreference::System),
            _ => None,
        }),
        mode: var("MD_MODE").and_then(|v| match v.as_str() {
            "view" => Some(Mode::View),
            "edit" => Some(Mode::Edit),
            "split" => Some(Mode::Split),
            _ => None,
        }),
        find: var("MD_FIND"),
        sidebar: var("MD_SIDEBAR").map(|v| v != "0" && v != "false"),
        ..LaunchOptions::default()
    }
}

/// Log warnings to stderr; set `MD_LOG=1` (or `MD_LOG=debug`) for more.
fn init_logging() {
    struct StderrLogger;

    impl log::Log for StderrLogger {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            metadata.level() <= log::max_level()
        }

        fn log(&self, record: &log::Record<'_>) {
            // Only our own messages; dependencies are noisy at debug level.
            if self.enabled(record.metadata()) && record.target().starts_with("md") {
                eprintln!("md: {}: {}", record.level(), record.args());
            }
        }

        fn flush(&self) {}
    }

    let level = match std::env::var("MD_LOG").as_deref() {
        Ok("trace") => log::LevelFilter::Trace,
        Ok("info") => log::LevelFilter::Info,
        Ok(_) => log::LevelFilter::Debug,
        Err(_) => log::LevelFilter::Warn,
    };
    if log::set_logger(&StderrLogger).is_ok() {
        log::set_max_level(level);
    }
}

/// The app's own icon. Without one, eframe shows its default egui logo in
/// the Dock and taskbar, even when md runs from its app bundle.
fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-512.png"))
        .expect("the bundled icon is a valid PNG")
}

#[cfg(test)]
mod tests {
    #[test]
    fn app_icon_decodes() {
        let icon = super::app_icon();
        assert_eq!((icon.width, icon.height), (512, 512));
    }
}
