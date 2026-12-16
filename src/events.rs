//! Inbox for events that arrive outside egui's input: native menu clicks and
//! files the OS asks us to open.
//!
//! These come from platform callbacks (Objective-C methods on macOS) that
//! cannot capture state, so the inbox is a process-wide queue. The UI drains
//! it at the start of every frame; posting wakes the UI.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use eframe::egui;

use crate::command::Command;

#[derive(Debug)]
pub(crate) enum AppEvent {
    /// Run a command (e.g. a native menu item was chosen).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Command(Command),
    /// Open this file ("Open With", double-click in Finder, Dock menu).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    OpenFile(PathBuf),
    /// An "Export as PDF" finished.
    PdfExported {
        path: PathBuf,
        result: Result<(), String>,
    },
}

static INBOX: Mutex<Vec<AppEvent>> = Mutex::new(Vec::new());
static WAKER: OnceLock<egui::Context> = OnceLock::new();

fn inbox() -> MutexGuard<'static, Vec<AppEvent>> {
    // A panic while holding the lock leaves plain data behind; keep going.
    INBOX
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Queue an event and wake the UI.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn post(event: AppEvent) {
    log::debug!("event: {event:?}");
    inbox().push(event);
    if let Some(ctx) = WAKER.get() {
        ctx.request_repaint();
    }
}

/// Wake the UI without queueing anything, e.g. after background state changed.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn wake() {
    if let Some(ctx) = WAKER.get() {
        ctx.request_repaint();
    }
}

/// Take all queued events, oldest first.
pub(crate) fn drain() -> Vec<AppEvent> {
    std::mem::take(&mut *inbox())
}

/// Register the context to repaint when events arrive.
pub(crate) fn set_waker(ctx: &egui::Context) {
    // Only the first registration matters; there is one UI context.
    let _ = WAKER.set(ctx.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drains_in_order() {
        post(AppEvent::OpenFile("a.md".into()));
        post(AppEvent::Command(Command::Save));
        let events = drain();
        assert!(matches!(events[0], AppEvent::OpenFile(ref p) if p == &PathBuf::from("a.md")));
        assert!(matches!(events[1], AppEvent::Command(Command::Save)));
        assert!(drain().is_empty());
    }
}
