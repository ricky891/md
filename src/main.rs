//! `md` — a lightweight markdown viewer and editor.

mod app;
mod command;
mod document;
mod events;
mod format;
mod history;
mod html;
mod platform;
#[cfg(feature = "screenshot")]
mod screenshot;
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
    after_help = "Examples:\n  md README.md    open a file\n  md notes.md     new file, created on first save\n  md              start with an empty document"
)]
struct Cli {
    /// Markdown file to open. If it does not exist, an empty document is
    /// opened and will be created at this path on first save.
    file: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_logging();

    let doc = match cli.file.map(Document::open_or_new).transpose() {
        Ok(doc) => doc.unwrap_or_else(Document::untitled),
        Err(err) => {
            eprintln!("md: {err}");
            return ExitCode::FAILURE;
        }
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(doc.window_title())
            .with_app_id("md")
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([400.0, 300.0]),
        ..Default::default()
    };
    let launch = launch_options_from_env();
    let app_creator: eframe::AppCreator<'_> =
        Box::new(move |cc| Ok(Box::new(MdApp::new(cc, doc, launch))));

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
