//! `md` — a lightweight markdown viewer/editor.

mod app;
mod document;
mod format;
mod history;
mod html;
mod menu;
mod open_files;
#[cfg(feature = "screenshot")]
mod screenshot;
mod watcher;

use std::path::PathBuf;

use clap::Parser;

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

fn main() -> eframe::Result {
    let cli = Cli::parse();

    let doc = match cli.file {
        Some(path) => match document::Document::open_or_new(path) {
            Ok(doc) => doc,
            Err(err) => {
                eprintln!("md: {err}");
                std::process::exit(1);
            }
        },
        None => document::Document::untitled(),
    };

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(doc.window_title())
            .with_app_id("md")
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([400.0, 300.0]),
        ..Default::default()
    };

    let app_creator: eframe::AppCreator<'_> =
        Box::new(move |cc| Ok(Box::new(app::MdApp::new(cc, doc))));

    run(options, app_creator)
}

#[cfg(not(target_os = "macos"))]
fn run(options: eframe::NativeOptions, app_creator: eframe::AppCreator<'_>) -> eframe::Result {
    eframe::run_native("md", options, app_creator)
}

/// On macOS we own the event loop so a custom application delegate can be
/// installed before launch finishes, letting Finder's "Open With" reach us.
#[cfg(target_os = "macos")]
fn run(options: eframe::NativeOptions, app_creator: eframe::AppCreator<'_>) -> eframe::Result {
    let event_loop = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
        .build()
        .map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    open_files::macos::install();
    let mut app = eframe::create_native("md", options, app_creator, &event_loop);
    event_loop.run_app(&mut app)?;
    Ok(())
}
