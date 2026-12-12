//! The egui application: state, commands and the per-frame loop.
//!
//! Rendering lives in [`ui`]; focused pieces of state live in their own
//! modules ([`find`], [`prefs`], [`scroll`], [`links`], [`keymap`]).

mod find;
mod keymap;
mod links;
mod prefs;
mod scroll;
mod ui;

use std::ops::Range;
use std::path::PathBuf;

use eframe::egui::{self, Key, Modifiers, Theme, ThemePreference, ViewportCommand, text::CCursor};
use egui_commonmark::CommonMarkCache;

use self::find::Find;
use self::links::LinkTarget;
use self::prefs::Prefs;
use self::scroll::{Leader, Panes, ScrollInfo, SyncTo};
use crate::command::{Command, Mode};
use crate::document::Document;
use crate::events::{self, AppEvent};
use crate::format::{self, Fmt};
use crate::history::{History, Snapshot};
use crate::html;
use crate::platform::{self, NativeUi, NativeUiState};
use crate::watcher::FileWatcher;

/// Overrides for the initial state, parsed once at startup (used for
/// scripted screenshots and testing).
#[derive(Debug, Default)]
pub(crate) struct LaunchOptions {
    pub(crate) theme: Option<ThemePreference>,
    pub(crate) mode: Option<Mode>,
    /// Open the find bar with this query.
    pub(crate) find: Option<String>,
}

/// An action that would discard unsaved changes and so needs confirmation.
#[derive(Clone, Debug)]
enum Pending {
    New,
    Open(Option<PathBuf>),
    Quit,
}

/// A value derived from the document text, recomputed only when the
/// document's revision changes.
#[derive(Debug, Default)]
struct Cached<T> {
    revision: Option<u64>,
    value: T,
}

impl<T> Cached<T> {
    fn get(&mut self, revision: u64, compute: impl FnOnce() -> T) -> &T {
        if self.revision != Some(revision) {
            self.value = compute();
            self.revision = Some(revision);
        }
        &self.value
    }

    fn invalidate(&mut self) {
        self.revision = None;
    }
}

#[derive(Debug)]
pub(crate) struct MdApp {
    doc: Document,
    mode: Mode,
    prefs: Prefs,
    history: History,
    find: Find,
    watcher: Option<FileWatcher>,
    native: NativeUi,

    // Preview
    md_cache: CommonMarkCache,
    preview_id: egui::Id,
    /// The document with HTML rewritten for display.
    preview_text: Cached<String>,
    /// `(query, revision)` the preview's search highlights were built for.
    preview_search_for: Option<(String, u64)>,
    word_count: Cached<usize>,

    // Editor
    /// Widget id of the editor (known after it is first shown).
    editor_id: Option<egui::Id>,
    /// Move keyboard focus to the editor next frame.
    focus_editor: bool,

    // Scrolling
    panes: Panes,
    /// Offsets to apply next frame (scroll sync, new documents).
    scroll_editor_to: Option<f32>,
    scroll_preview_to: Option<f32>,

    // Dialogs and banners
    pending: Option<Pending>,
    allow_close: bool,
    settings_open: bool,
    /// Disk content that changed while we had unsaved edits.
    conflict: Option<String>,
    error: Option<String>,
    last_title: String,
}

impl MdApp {
    pub(crate) fn new(
        cc: &eframe::CreationContext<'_>,
        doc: Document,
        launch: LaunchOptions,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        let mut prefs = Prefs::load(cc.storage);
        if let Some(theme) = launch.theme {
            prefs.theme = theme;
        }
        ctx.set_theme(prefs.theme);
        // Zoom is handled as app commands so it shows in menus and persists.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.set_zoom_factor(prefs.zoom);

        let mut find = Find::default();
        if let Some(query) = launch.find {
            find.open = true;
            find.query = query;
        }

        let mut app = Self {
            mode: launch.mode.unwrap_or_else(|| default_mode(&doc)),
            history: History::new(doc.text()),
            doc,
            prefs,
            find,
            watcher: None,
            native: NativeUi::install(ctx),
            md_cache: CommonMarkCache::default(),
            preview_id: egui::Id::unique("md-preview"),
            preview_text: Cached::default(),
            preview_search_for: None,
            word_count: Cached::default(),
            editor_id: None,
            focus_editor: false,
            panes: Panes::default(),
            // egui persists scroll offsets across launches; a freshly opened
            // document should start at the top.
            scroll_editor_to: Some(0.0),
            scroll_preview_to: Some(0.0),
            pending: None,
            allow_close: false,
            settings_open: false,
            conflict: None,
            error: None,
            last_title: String::new(),
        };
        app.rewatch(ctx);
        app.remember_current();
        app
    }

    // ----- files -----------------------------------------------------------

    fn rewatch(&mut self, ctx: &egui::Context) {
        self.watcher = self.doc.path().and_then(|path| {
            let ctx = ctx.clone();
            FileWatcher::new(path, move || ctx.request_repaint())
                .inspect_err(|e| log::warn!("can't watch {}: {e}", path.display()))
                .ok()
        });
    }

    /// Add the current document to the recent-files lists (ours and the OS's).
    fn remember_current(&mut self) {
        if !self.doc.exists_on_disk() {
            return;
        }
        let Some(path) = self.doc.path().and_then(|p| p.canonicalize().ok()) else {
            return;
        };
        self.prefs.add_recent(&path);
        platform::note_recent(&path);
    }

    fn set_doc(&mut self, ctx: &egui::Context, doc: Document) {
        log::debug!("showing {}", doc.window_title());
        self.mode = default_mode(&doc);
        self.history = History::new(doc.text());
        self.doc = doc;
        self.conflict = None;
        self.md_cache = CommonMarkCache::default();
        self.preview_text.invalidate();
        self.word_count.invalidate();
        self.preview_search_for = None;
        self.scroll_editor_to = Some(0.0);
        self.scroll_preview_to = Some(0.0);
        self.rewatch(ctx);
        self.remember_current();
    }

    /// Save; returns true on success. Prompts for a path if untitled.
    fn save(&mut self, ctx: &egui::Context) -> bool {
        if self.doc.path().is_none() {
            return self.save_as(ctx);
        }
        let existed = self.doc.exists_on_disk();
        match self.doc.save() {
            Ok(()) => {
                self.conflict = None;
                if !existed {
                    self.rewatch(ctx);
                    self.remember_current();
                }
                true
            }
            Err(e) => {
                self.error = Some(format!("Could not save: {e}"));
                false
            }
        }
    }

    fn save_as(&mut self, ctx: &egui::Context) -> bool {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown", "mdown", "txt"])
            .set_file_name(self.doc.file_name());
        if let Some(dir) = self.doc.path().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return false;
        };
        match self.doc.save_as(path) {
            Ok(()) => {
                self.conflict = None;
                self.rewatch(ctx);
                self.remember_current();
                true
            }
            Err(e) => {
                self.error = Some(format!("Could not save: {e}"));
                false
            }
        }
    }

    /// Run an action, asking first if it would discard unsaved changes.
    fn request(&mut self, ctx: &egui::Context, action: Pending) {
        if self.doc.is_dirty() {
            self.pending = Some(action);
        } else {
            self.perform(ctx, action);
        }
    }

    fn perform(&mut self, ctx: &egui::Context, action: Pending) {
        match action {
            Pending::New => self.set_doc(ctx, Document::untitled()),
            Pending::Open(path) => {
                let path = path.or_else(|| {
                    rfd::FileDialog::new()
                        .add_filter("Markdown", &["md", "markdown", "mdown", "txt"])
                        .add_filter("All files", &["*"])
                        .pick_file()
                });
                if let Some(path) = path {
                    match Document::open_or_new(path) {
                        Ok(doc) => self.set_doc(ctx, doc),
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
            }
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn check_external_changes(&mut self) {
        if !self.watcher.as_ref().is_some_and(FileWatcher::take_changed) {
            return;
        }
        if let Some(disk) = self.doc.disk_differs() {
            if self.doc.is_dirty() {
                self.conflict = Some(disk);
            } else {
                self.doc.accept_disk(disk);
            }
        }
    }

    // ----- commands --------------------------------------------------------

    fn run(&mut self, ctx: &egui::Context, cmd: Command) {
        match cmd {
            Command::New => self.request(ctx, Pending::New),
            Command::Open => self.request(ctx, Pending::Open(None)),
            Command::OpenRecent(i) => {
                if let Some(path) = self.prefs.recent.get(i).cloned() {
                    self.request(ctx, Pending::Open(Some(path)));
                }
            }
            Command::Save => {
                self.save(ctx);
            }
            Command::SaveAs => {
                self.save_as(ctx);
            }
            // Single-window app: closing the window quits, after the usual prompt.
            Command::Close | Command::Quit => self.request(ctx, Pending::Quit),
            Command::Settings => self.settings_open = true,
            Command::Find => self.find.show(false),
            Command::Replace => {
                self.find.show(true);
                if !self.mode.shows_editor() {
                    self.mode = Mode::Split;
                }
            }
            Command::FindNext | Command::FindPrev => {
                let delta = if cmd == Command::FindNext { 1 } else { -1 };
                if !self.find.open {
                    self.find.show(false);
                }
                self.find_step(delta);
            }
            Command::SetMode(m) => self.set_mode(m),
            Command::CycleMode => self.set_mode(self.mode.next()),
            Command::ZoomIn => egui::gui_zoom::zoom_in(ctx),
            Command::ZoomOut => egui::gui_zoom::zoom_out(ctx),
            Command::ZoomReset => ctx.set_zoom_factor(1.0),
            Command::ToggleTheme => {
                let next = match ctx.theme() {
                    Theme::Dark => Theme::Light,
                    Theme::Light => Theme::Dark,
                };
                ctx.set_theme(next);
            }
            Command::SetTheme(pref) => ctx.set_theme(pref),
            Command::Cut => ctx.send_viewport_cmd(ViewportCommand::RequestCut),
            Command::Copy => ctx.send_viewport_cmd(ViewportCommand::RequestCopy),
            Command::Paste => ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            Command::Format(fmt) => self.apply_format(ctx, fmt),
            Command::Undo => {
                let snap = self.history.undo();
                self.restore(ctx, snap);
            }
            Command::Redo => {
                let snap = self.history.redo();
                self.restore(ctx, snap);
            }
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        if mode != self.mode && mode.shows_editor() {
            self.focus_editor = true;
        }
        self.mode = mode;
    }

    fn find_step(&mut self, delta: isize) {
        self.find.step(delta);
        self.md_cache.go_to_match(&self.preview_id, delta);
    }

    // ----- editing ---------------------------------------------------------

    /// Apply a markdown formatting action to the editor's selection.
    fn apply_format(&mut self, ctx: &egui::Context, fmt: Fmt) {
        if !self.mode.shows_editor() || self.editor_id.is_none() {
            return;
        }
        let sel = self.editor_sel(ctx);
        let edit = format::apply(fmt, self.doc.text(), sel.clone());
        self.apply_edit(ctx, sel, edit);
    }

    /// Replace the document text with an edit as one undo step, and move the
    /// editor's selection to the edit's.
    fn apply_edit(&mut self, ctx: &egui::Context, sel: Range<usize>, edit: format::Edit) {
        let before = Snapshot {
            text: self.doc.text().to_owned(),
            sel,
        };
        self.doc.set_text(edit.text);
        let after = Snapshot {
            text: self.doc.text().to_owned(),
            sel: edit.sel.clone(),
        };
        self.history.record(before, after);
        self.set_editor_sel(ctx, edit.sel);
    }

    /// Replace the active match and move on to the next one.
    fn replace_one(&mut self, ctx: &egui::Context) {
        let Some(range) = self.find.active_match() else {
            return;
        };
        let sel = self.editor_sel(ctx);
        let text = find::replace_ranges(
            self.doc.text(),
            std::slice::from_ref(&range),
            &self.find.replacement,
        );
        let caret = text[..range.start + self.find.replacement.len()]
            .chars()
            .count();
        self.apply_edit(
            ctx,
            sel,
            format::Edit {
                text,
                sel: caret..caret,
            },
        );
        self.find.update(self.doc.text(), self.doc.revision());
        self.find.scroll_editor = true;
        self.find.status = None;
    }

    fn replace_all(&mut self, ctx: &egui::Context) {
        let n = self.find.matches().len();
        if n == 0 {
            return;
        }
        let sel = self.editor_sel(ctx);
        let text =
            find::replace_ranges(self.doc.text(), self.find.matches(), &self.find.replacement);
        let caret = sel.start.min(text.chars().count());
        self.apply_edit(
            ctx,
            sel,
            format::Edit {
                text,
                sel: caret..caret,
            },
        );
        self.find.update(self.doc.text(), self.doc.revision());
        self.find.status = Some(format!("Replaced {n}"));
    }

    fn restore(&mut self, ctx: &egui::Context, snap: Option<Snapshot>) {
        if let Some(snap) = snap {
            self.doc.set_text(snap.text);
            self.set_editor_sel(ctx, snap.sel);
        }
    }

    /// The editor's current selection, in chars (end of text if unknown).
    fn editor_sel(&self, ctx: &egui::Context) -> Range<usize> {
        self.editor_id
            .and_then(|id| egui::TextEdit::load_state(ctx, id))
            .and_then(|s| s.cursor.char_range())
            .map_or_else(
                || {
                    let end = self.doc.text().chars().count();
                    end..end
                },
                |r| {
                    let (a, b): (usize, usize) = (r.primary.index.into(), r.secondary.index.into());
                    a.min(b)..a.max(b)
                },
            )
    }

    /// Set the editor's selection, focusing the editor if it is visible.
    fn set_editor_sel(&self, ctx: &egui::Context, sel: Range<usize>) {
        let Some(id) = self.editor_id else { return };
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                CCursor::new(sel.start),
                CCursor::new(sel.end),
            )));
        state.store(ctx, id);
        if self.mode.shows_editor() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    /// Smart list editing: Enter continues lists, Tab/Shift+Tab indents.
    /// Runs before the editor sees the keys, and only consumes them when it
    /// actually does something.
    fn smart_list_keys(&mut self, ctx: &egui::Context) {
        if !self.prefs.smart_lists || !self.mode.shows_editor() {
            return;
        }
        let Some(id) = self.editor_id else { return };
        if !ctx.memory(|m| m.has_focus(id)) {
            return;
        }
        let (enter, tab, shift_tab) = ctx.input(|i| {
            (
                i.key_pressed(Key::Enter) && i.modifiers.is_none(),
                i.key_pressed(Key::Tab) && i.modifiers.is_none(),
                i.key_pressed(Key::Tab) && i.modifiers.shift_only(),
            )
        });
        if !(enter || tab || shift_tab) {
            return;
        }
        let sel = self.editor_sel(ctx);
        let (edit, key) = if enter {
            let edit = sel
                .is_empty()
                .then(|| format::continue_list(self.doc.text(), sel.start))
                .flatten();
            (edit, (Modifiers::NONE, Key::Enter))
        } else {
            let mods = if shift_tab {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            (
                format::indent(self.doc.text(), sel.clone(), shift_tab),
                (mods, Key::Tab),
            )
        };
        if let Some(edit) = edit {
            ctx.input_mut(|i| i.consume_key(key.0, key.1));
            self.apply_edit(ctx, sel, edit);
        }
    }

    // ----- per-frame plumbing -----------------------------------------------

    fn handle_input(&mut self, ctx: &egui::Context) {
        for cmd in keymap::take_commands(ctx) {
            self.run(ctx, cmd);
        }
        for event in events::drain() {
            match event {
                AppEvent::Command(cmd) => self.run(ctx, cmd),
                AppEvent::OpenFile(path) => self.request(ctx, Pending::Open(Some(path))),
            }
        }
        self.smart_list_keys(ctx);

        // Drag-and-drop a file onto the window to open it.
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(path) = dropped {
            self.request(ctx, Pending::Open(Some(path)));
        }

        // Intercept window close when there are unsaved changes.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.doc.is_dirty()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
    }

    /// Bring derived data (search results, preview text) up to date.
    fn update_derived(&mut self) {
        let revision = self.doc.revision();
        self.find.update(self.doc.text(), revision);

        let doc = &self.doc;
        let preview = self
            .preview_text
            .get(revision, || html::simplify(doc.text()).into_owned());
        let query = if self.find.open {
            self.find.query.as_str()
        } else {
            ""
        };
        let up_to_date = self
            .preview_search_for
            .as_ref()
            .is_some_and(|(q, r)| q == query && *r == revision);
        if !up_to_date {
            *self.md_cache.search_query_mut(&self.preview_id) = query.to_owned();
            self.md_cache
                .update_search_matches(&self.preview_id, preview);
            self.preview_search_for = Some((query.to_owned(), revision));
        }
    }

    /// In Split mode, scroll the other pane to match the one being scrolled.
    fn sync_scroll(&mut self, ctx: &egui::Context, before: &Panes) {
        if self.mode != Mode::Split || !self.prefs.sync_scroll {
            return;
        }
        let pointer = ctx.pointer_hover_pos();
        let over = |info: &ScrollInfo| pointer.is_some_and(|p| info.rect.contains(p));
        let editor_focused = self
            .editor_id
            .is_some_and(|id| ctx.memory(|m| m.has_focus(id)));
        let leader = if over(&self.panes.editor) {
            Some(Leader::Editor)
        } else if over(&self.panes.preview) {
            Some(Leader::Preview)
        } else if editor_focused {
            Some(Leader::Editor)
        } else {
            None
        };
        match scroll::sync(before, &self.panes, leader) {
            Some(SyncTo::Editor(y)) => self.scroll_editor_to = Some(y),
            Some(SyncTo::Preview(y)) => self.scroll_preview_to = Some(y),
            None => return,
        }
        ctx.request_repaint();
    }

    /// Route links clicked this frame: markdown files open in md, other local
    /// files with the system's default app, everything else as a URL.
    fn handle_links(&mut self, ctx: &egui::Context) {
        let base = self.doc.path().and_then(|p| p.parent()).map(PathBuf::from);
        let mut open_md = None;
        ctx.output_mut(|o| {
            o.commands.retain_mut(|cmd| {
                let egui::OutputCommand::OpenUrl(open) = cmd else {
                    return true;
                };
                match links::classify(&open.url, base.as_deref()) {
                    LinkTarget::Markdown(path) => {
                        open_md = Some(path);
                        false
                    }
                    LinkTarget::LocalFile(path) => {
                        open.url = format!("file://{}", path.display());
                        true
                    }
                    LinkTarget::External => true,
                }
            });
        });
        if let Some(path) = open_md {
            self.request(ctx, Pending::Open(Some(path)));
        }
    }

    fn word_count(&mut self) -> usize {
        let doc = &self.doc;
        *self
            .word_count
            .get(doc.revision(), || doc.text().split_whitespace().count())
    }
}

impl eframe::App for MdApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.check_external_changes();
        self.handle_input(&ctx);
        self.update_derived();

        let panes_before = self.panes;
        self.show_panels(ui);
        self.sync_scroll(&ctx, &panes_before);
        self.handle_links(&ctx);
        self.show_overlays(&ctx);

        #[cfg(feature = "screenshot")]
        crate::screenshot::tick(&ctx);

        let sel = self.editor_sel(&ctx);
        let now = ctx.input(|i| i.time);
        self.history
            .observe(self.doc.revision(), self.doc.text(), sel, now);

        self.prefs.theme = ctx.options(|o| o.theme_preference);
        self.prefs.zoom = ctx.zoom_factor();
        self.native.sync(&NativeUiState {
            mode: self.mode,
            theme: self.prefs.theme,
            recent: &self.prefs.recent,
        });

        let title = self.doc.window_title();
        if title != self.last_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // Window geometry is persisted by eframe itself.
        self.prefs.save(storage);
    }
}

fn default_mode(doc: &Document) -> Mode {
    if doc.text().trim().is_empty() {
        Mode::Split
    } else {
        Mode::View
    }
}
