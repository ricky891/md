//! The egui application: layout, commands, theme, find, file handling.

use std::ops::Range;
use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Color32, Key, KeyboardShortcut, Modifiers, RichText, TextStyle, Theme, ThemePreference,
    ViewportCommand, text::CCursor,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use crate::document::Document;
use crate::format::{self, Fmt};
use crate::history::{History, Snapshot};
use crate::html;
use crate::menu::{Command, Mode};
use crate::watcher::FileWatcher;

const THEME_KEY: &str = "theme";
const RECENT_KEY: &str = "recent";
const ZOOM_KEY: &str = "zoom";
const SYNC_SCROLL_KEY: &str = "sync_scroll";
const SMART_LISTS_KEY: &str = "smart_lists";
const FORMAT_BAR_KEY: &str = "format_bar";
/// Average adult silent reading speed, for the status bar estimate.
const WORDS_PER_MINUTE: usize = 230;
const MAX_RECENT: usize = 10;
const PREVIEW_MAX_WIDTH: f32 = 820.0;

const fn sc(mods: Modifiers, key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods, key)
}
const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const CMD_ALT: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);

/// Keyboard shortcuts handled inside egui. On macOS the native menu bar
/// claims these keys first and sends the same commands.
/// Shift variants come before their unshifted counterparts.
const SHORTCUTS: &[(KeyboardShortcut, Command)] = &[
    // Consumed before the editor sees them, replacing egui's own text undo.
    (sc(CMD_SHIFT, Key::Z), Command::Redo),
    (sc(CMD, Key::Z), Command::Undo),
    (sc(CMD, Key::Y), Command::Redo),
    (sc(CMD_SHIFT, Key::S), Command::SaveAs),
    (sc(CMD, Key::S), Command::Save),
    (sc(CMD, Key::N), Command::New),
    (sc(CMD, Key::O), Command::Open),
    (sc(CMD, Key::W), Command::Close),
    (sc(CMD, Key::Comma), Command::Settings),
    (sc(CMD_ALT, Key::F), Command::Replace),
    (sc(CMD, Key::F), Command::Find),
    (sc(CMD_SHIFT, Key::G), Command::FindPrev),
    (sc(CMD, Key::G), Command::FindNext),
    (sc(CMD, Key::T), Command::ToggleTheme),
    (sc(CMD, Key::Plus), Command::ZoomIn),
    (sc(CMD, Key::Equals), Command::ZoomIn),
    (sc(CMD, Key::Minus), Command::ZoomOut),
    (sc(CMD, Key::Num0), Command::ZoomReset),
    (sc(CMD, Key::E), Command::CycleMode),
    (sc(CMD, Key::Num1), Command::SetMode(Mode::View)),
    (sc(CMD, Key::Num2), Command::SetMode(Mode::Edit)),
    (sc(CMD, Key::Num3), Command::SetMode(Mode::Split)),
    (sc(CMD, Key::B), Command::Format(Fmt::Bold)),
    (sc(CMD, Key::I), Command::Format(Fmt::Italic)),
    (sc(CMD_SHIFT, Key::X), Command::Format(Fmt::Strike)),
    (sc(CMD, Key::K), Command::Format(Fmt::Link)),
];

fn hint(ctx: &egui::Context, cmd: &Command) -> String {
    SHORTCUTS
        .iter()
        .find(|(_, c)| c == cmd)
        .map(|(s, _)| ctx.format_shortcut(s))
        .unwrap_or_default()
}

impl Mode {
    fn next(self) -> Self {
        match self {
            Mode::View => Mode::Edit,
            Mode::Edit => Mode::Split,
            Mode::Split => Mode::View,
        }
    }
}

/// An action that would discard unsaved changes and so needs confirmation.
#[derive(Clone, Debug)]
enum Pending {
    New,
    Open(Option<PathBuf>),
    Quit,
}

/// Find bar state.
#[derive(Default)]
struct Find {
    open: bool,
    query: String,
    /// Request keyboard focus for the query field next frame.
    focus: bool,
    /// Matches in the markdown source (byte ranges), for the editor.
    matches: Vec<Range<usize>>,
    active: usize,
    /// Scroll the editor to the active match next frame.
    scroll_editor: bool,
    /// What the preview search was last computed for.
    preview_key: Option<(String, u64)>,
    /// Show the replace row.
    replace_open: bool,
    replacement: String,
    /// Short feedback such as "Replaced 3".
    status: Option<String>,
}

/// User preferences shown in the Settings window.
struct Settings {
    /// Keep editor and preview aligned while scrolling in Split mode.
    sync_scroll: bool,
    /// Continue lists on Enter and indent list items with Tab.
    smart_lists: bool,
    show_format_bar: bool,
}

/// Scroll position of a pane, as of the last frame.
#[derive(Clone, Copy)]
struct ScrollInfo {
    offset: f32,
    max: f32,
    rect: egui::Rect,
}

impl Default for ScrollInfo {
    fn default() -> Self {
        Self {
            offset: 0.0,
            max: 0.0,
            rect: egui::Rect::NOTHING,
        }
    }
}

impl ScrollInfo {
    fn fraction(&self) -> f32 {
        if self.max > 0.0 {
            (self.offset / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

impl Find {
    fn recompute(&mut self, text: &str) {
        self.matches.clear();
        if self.query.is_empty() {
            return;
        }
        let Ok(re) = regex::RegexBuilder::new(&regex::escape(&self.query))
            .case_insensitive(true)
            .build()
        else {
            return;
        };
        self.matches = re.find_iter(text).map(|m| m.range()).collect();
        if self.active >= self.matches.len() {
            self.active = 0;
        }
    }

    fn step(&mut self, delta: isize) {
        let n = self.matches.len() as isize;
        if n > 0 {
            self.active = (self.active as isize + delta).rem_euclid(n) as usize;
            self.scroll_editor = true;
        }
    }
}

pub struct MdApp {
    doc: Document,
    mode: Mode,
    cache: CommonMarkCache,
    preview_id: egui::Id,
    watcher: Option<FileWatcher>,
    /// Disk content that changed while we had unsaved edits.
    conflict: Option<String>,
    pending: Option<Pending>,
    allow_close: bool,
    error: Option<String>,
    last_title: String,
    /// Snapshot of the theme preference, for `save` (which has no context).
    theme_pref: ThemePreference,
    /// Recently opened files, most recent first.
    recent: Vec<PathBuf>,
    settings_open: bool,
    find: Find,
    /// Widget id of the editor's TextEdit (known after it is first shown).
    editor_id: Option<egui::Id>,
    history: History,
    settings: Settings,
    /// Text shown in the preview, keyed by a hash of the source.
    preview_text: (Option<u64>, String),
    /// Snapshot of the zoom factor, for `save`.
    zoom: f32,
    /// Move keyboard focus to the editor next frame.
    focus_editor: bool,
    editor_scroll: ScrollInfo,
    preview_scroll: ScrollInfo,
    /// Scroll offsets to apply next frame (scroll sync).
    set_editor_scroll: Option<f32>,
    set_preview_scroll: Option<f32>,
    #[cfg(target_os = "macos")]
    menu_bar: Option<crate::menu::macos::MenuBar>,
}

impl MdApp {
    pub fn new(cc: &eframe::CreationContext<'_>, doc: Document) -> Self {
        let pref = cc
            .storage
            .and_then(|s| s.get_string(THEME_KEY))
            .map(|s| match s.as_str() {
                "light" => ThemePreference::Light,
                "dark" => ThemePreference::Dark,
                _ => ThemePreference::System,
            })
            .unwrap_or(ThemePreference::System);
        let pref = match std::env::var("MD_THEME").as_deref() {
            Ok("light") => ThemePreference::Light,
            Ok("dark") => ThemePreference::Dark,
            Ok("system") => ThemePreference::System,
            _ => pref,
        };
        cc.egui_ctx.set_theme(pref);
        crate::open_files::set_context(&cc.egui_ctx);

        let mode = match std::env::var("MD_MODE").as_deref() {
            Ok("view") => Mode::View,
            Ok("edit") => Mode::Edit,
            Ok("split") => Mode::Split,
            _ => default_mode(&doc),
        };

        let storage = cc.storage;
        let flag = |key: &str, default: bool| {
            storage
                .and_then(|s| s.get_string(key))
                .map_or(default, |v| v == "true")
        };
        let settings = Settings {
            sync_scroll: flag(SYNC_SCROLL_KEY, true),
            smart_lists: flag(SMART_LISTS_KEY, true),
            show_format_bar: flag(FORMAT_BAR_KEY, true),
        };
        let zoom = storage
            .and_then(|s| s.get_string(ZOOM_KEY))
            .and_then(|z| z.parse::<f32>().ok())
            .filter(|z| (0.5..=3.0).contains(z))
            .unwrap_or(1.0);
        // Zoom is handled as app commands so it shows in menus and persists.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.set_zoom_factor(zoom);

        let history = History::new(&doc.text);
        let mut app = Self {
            doc,
            mode,
            cache: CommonMarkCache::default(),
            preview_id: egui::Id::unique("md-preview"),
            watcher: None,
            conflict: None,
            pending: None,
            allow_close: false,
            error: None,
            last_title: String::new(),
            theme_pref: pref,
            recent: cc
                .storage
                .and_then(|s| s.get_string(RECENT_KEY))
                .map(|s| {
                    s.lines()
                        .map(PathBuf::from)
                        .filter(|p| p.exists())
                        .collect()
                })
                .unwrap_or_default(),
            settings_open: false,
            find: Find::default(),
            editor_id: None,
            history,
            settings,
            preview_text: (None, String::new()),
            zoom,
            focus_editor: false,
            editor_scroll: ScrollInfo::default(),
            preview_scroll: ScrollInfo::default(),
            // egui persists scroll offsets across launches; a freshly opened
            // document should start at the top.
            set_editor_scroll: Some(0.0),
            set_preview_scroll: Some(0.0),
            #[cfg(target_os = "macos")]
            menu_bar: crate::menu::macos::MenuBar::install(&cc.egui_ctx),
        };
        #[cfg(feature = "screenshot")]
        if let Ok(q) = std::env::var("MD_FIND") {
            app.find.open = true;
            app.find.query = q;
        }
        app.rewatch(&cc.egui_ctx);
        app.remember_current();
        app
    }

    // ----- file operations -------------------------------------------------

    fn rewatch(&mut self, ctx: &egui::Context) {
        self.watcher = self.doc.path.as_deref().and_then(|path| {
            let ctx = ctx.clone();
            FileWatcher::new(path, move || ctx.request_repaint()).ok()
        });
    }

    /// Add the current document to the recent-files lists (ours and the OS's).
    fn remember_current(&mut self) {
        if !self.doc.exists_on_disk() {
            return;
        }
        let Some(path) = self.doc.path.as_deref().and_then(|p| p.canonicalize().ok()) else {
            return;
        };
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path.clone());
        self.recent.truncate(MAX_RECENT);
        crate::open_files::note_recent(&path);
    }

    fn set_doc(&mut self, ctx: &egui::Context, doc: Document) {
        if std::env::var_os("MD_LOG").is_some() {
            eprintln!("md: showing {}", doc.window_title());
        }
        self.mode = default_mode(&doc);
        self.history = History::new(&doc.text);
        self.set_editor_scroll = Some(0.0);
        self.set_preview_scroll = Some(0.0);
        self.doc = doc;
        self.conflict = None;
        self.cache = CommonMarkCache::default();
        self.find.preview_key = None;
        self.rewatch(ctx);
        self.remember_current();
    }

    /// Save; returns true on success. Prompts for a path if untitled.
    fn save(&mut self, ctx: &egui::Context) -> bool {
        if self.doc.path.is_none() {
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
        if let Some(dir) = self.doc.path.as_deref().and_then(|p| p.parent()) {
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
        let Some(w) = &self.watcher else { return };
        if !w.take_changed() {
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
                if let Some(path) = self.recent.get(i).cloned() {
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
            Command::Find => {
                self.find.open = true;
                self.find.focus = true;
            }
            Command::Replace => {
                self.find.open = true;
                self.find.replace_open = true;
                self.find.focus = true;
                if self.mode == Mode::View {
                    self.mode = Mode::Split;
                }
            }
            Command::FindNext | Command::FindPrev => {
                let delta = if cmd == Command::FindNext { 1 } else { -1 };
                if !self.find.open {
                    self.find.open = true;
                    self.find.focus = true;
                }
                self.find.step(delta);
                self.cache.go_to_match(&self.preview_id, delta);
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

    /// Apply a markdown formatting action to the editor's selection.
    fn apply_format(&mut self, ctx: &egui::Context, fmt: Fmt) {
        if self.mode == Mode::View || self.editor_id.is_none() {
            return;
        }
        let sel = self.editor_sel(ctx);
        let edit = format::apply(fmt, &self.doc.text, sel.clone());
        self.apply_edit(ctx, sel, edit, true);
    }

    /// Replace the document text with an edit as one undo step.
    fn apply_edit(
        &mut self,
        ctx: &egui::Context,
        sel: Range<usize>,
        edit: format::Edit,
        focus: bool,
    ) {
        let before = Snapshot {
            text: std::mem::replace(&mut self.doc.text, edit.text),
            sel,
        };
        self.history.record(
            before,
            Snapshot {
                text: self.doc.text.clone(),
                sel: edit.sel.clone(),
            },
        );
        self.set_editor_sel(ctx, edit.sel);
        if focus && let Some(id) = self.editor_id {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        if mode != self.mode && mode != Mode::View {
            self.focus_editor = true;
        }
        self.mode = mode;
    }

    /// Replace the active editor match and move to the next one.
    fn replace_one(&mut self, ctx: &egui::Context) {
        let Some(range) = self.find.matches.get(self.find.active).cloned() else {
            return;
        };
        let sel = self.editor_sel(ctx);
        let mut text = self.doc.text.clone();
        text.replace_range(range.clone(), &self.find.replacement);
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
            false,
        );
        self.find.recompute(&self.doc.text);
        self.find.scroll_editor = true;
        self.find.status = None;
    }

    fn replace_all(&mut self, ctx: &egui::Context) {
        let n = self.find.matches.len();
        if n == 0 {
            return;
        }
        let sel = self.editor_sel(ctx);
        let mut text = self.doc.text.clone();
        for range in self.find.matches.iter().rev() {
            text.replace_range(range.clone(), &self.find.replacement);
        }
        let caret = sel.start.min(text.chars().count());
        self.apply_edit(
            ctx,
            sel,
            format::Edit {
                text,
                sel: caret..caret,
            },
            false,
        );
        self.find.recompute(&self.doc.text);
        self.find.status = Some(format!("Replaced {n}"));
    }

    /// The editor's current selection, in chars.
    fn editor_sel(&self, ctx: &egui::Context) -> Range<usize> {
        let end = self.doc.text.chars().count();
        self.editor_id
            .and_then(|id| egui::TextEdit::load_state(ctx, id))
            .and_then(|s| s.cursor.char_range())
            .map_or(end..end, |r| {
                let (a, b): (usize, usize) = (r.primary.index.into(), r.secondary.index.into());
                a.min(b)..a.max(b)
            })
    }

    /// Set the editor's selection and give it focus.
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
        if self.mode != Mode::View {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    /// Smart list editing: Enter continues lists, Tab/Shift+Tab indents.
    /// Runs before the editor sees the keys, and only consumes them when it
    /// actually does something.
    fn smart_list_keys(&mut self, ctx: &egui::Context) {
        if !self.settings.smart_lists || self.mode == Mode::View {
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
        let sel = self.editor_sel(ctx);
        let edit = if enter && sel.is_empty() {
            format::continue_list(&self.doc.text, sel.start)
                .inspect(|_| _ = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)))
        } else if tab || shift_tab {
            let mods = if shift_tab {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            format::indent(&self.doc.text, sel.clone(), shift_tab)
                .inspect(|_| _ = ctx.input_mut(|i| i.consume_key(mods, Key::Tab)))
        } else {
            None
        };
        if let Some(edit) = edit {
            self.apply_edit(ctx, sel, edit, true);
        }
    }

    fn restore(&mut self, ctx: &egui::Context, snap: Option<Snapshot>) {
        if let Some(snap) = snap {
            self.doc.text = snap.text;
            self.set_editor_sel(ctx, snap.sel);
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let mut cmds: Vec<Command> = ctx.input_mut(|i| {
            SHORTCUTS
                .iter()
                .filter(|(s, _)| i.consume_shortcut(s))
                .map(|(_, c)| c.clone())
                .collect()
        });
        cmds.extend(crate::menu::drain());
        for cmd in cmds {
            self.run(ctx, cmd);
        }
        self.smart_list_keys(ctx);

        // Files sent by the OS ("Open With", double-click in Finder).
        if let Some(path) = crate::open_files::take_latest() {
            self.request(ctx, Pending::Open(Some(path)));
        }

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

    /// Keep editor and preview search results in sync with the query/text.
    fn update_find(&mut self) {
        let query = if self.find.open {
            self.find.query.clone()
        } else {
            String::new()
        };
        self.find
            .recompute(if self.find.open { &self.doc.text } else { "" });

        let text_hash = hash(&self.doc.text);
        if self.preview_text.0 != Some(text_hash) {
            self.preview_text = (Some(text_hash), html::simplify(&self.doc.text).into_owned());
        }
        let key = (query.clone(), text_hash);
        if self.find.preview_key.as_ref() != Some(&key) {
            *self.cache.search_query_mut(&self.preview_id) = query;
            self.cache
                .update_search_matches(&self.preview_id, &self.preview_text.1);
            self.find.preview_key = Some(key);
        }
    }

    // ----- ui --------------------------------------------------------------

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut cmd = None;
        ui.horizontal(|ui| {
            ui.menu_button("File", |ui| {
                let item =
                    |ui: &mut egui::Ui, label: &str, c: Command, out: &mut Option<Command>| {
                        let h = hint(&ctx, &c);
                        if ui.add(egui::Button::new(label).shortcut_text(h)).clicked() {
                            *out = Some(c);
                        }
                    };
                item(ui, "New", Command::New, &mut cmd);
                item(ui, "Open…", Command::Open, &mut cmd);
                ui.add_enabled_ui(!self.recent.is_empty(), |ui| {
                    ui.menu_button("Open Recent", |ui| {
                        for (i, path) in self.recent.iter().enumerate() {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            if ui
                                .button(name)
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                cmd = Some(Command::OpenRecent(i));
                            }
                        }
                        ui.separator();
                        if ui.button("Clear Menu").clicked() {
                            self.recent.clear();
                            crate::open_files::clear_recent();
                        }
                    });
                });
                ui.separator();
                item(ui, "Save", Command::Save, &mut cmd);
                item(ui, "Save As…", Command::SaveAs, &mut cmd);
                ui.separator();
                item(ui, "Find…", Command::Find, &mut cmd);
                item(ui, "Find and Replace…", Command::Replace, &mut cmd);
                ui.separator();
                item(ui, "Close", Command::Close, &mut cmd);
            });
            if ui
                .button("Settings")
                .on_hover_text(hint(&ctx, &Command::Settings))
                .clicked()
            {
                self.settings_open = !self.settings_open;
            }
            ui.separator();

            for (mode, label) in [
                (Mode::View, "View"),
                (Mode::Edit, "Edit"),
                (Mode::Split, "Split"),
            ] {
                if ui
                    .selectable_label(self.mode == mode, label)
                    .on_hover_text(hint(&ctx, &Command::SetMode(mode)))
                    .clicked()
                {
                    cmd = Some(Command::SetMode(mode));
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = self.doc.file_name();
                let label = if self.doc.is_dirty() {
                    format!("• {name}")
                } else {
                    name
                };
                let resp = ui.label(RichText::new(label).strong());
                if let Some(p) = &self.doc.path {
                    resp.on_hover_text(p.display().to_string());
                }
            });
        });
        if let Some(c) = cmd {
            self.run(&ctx, c);
        }
    }

    /// Formatting buttons shown above the editor (Edit and Split modes).
    fn format_bar(&mut self, ui: &mut egui::Ui) {
        if self.mode == Mode::View || !self.settings.show_format_bar {
            return;
        }
        let ctx = ui.ctx().clone();
        let mut chosen = None;
        let mut undo_redo = None;
        let tip = |fmt: Fmt| {
            let h = hint(&ctx, &Command::Format(fmt));
            if h.is_empty() {
                fmt.label().to_owned()
            } else {
                format!("{} ({h})", fmt.label())
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let can_undo = self.history.can_undo();
            let can_redo = self.history.can_redo();
            if ui
                .add_enabled(can_undo, egui::Button::new("⟲"))
                .on_hover_text(format!("Undo ({})", hint(&ctx, &Command::Undo)))
                .clicked()
            {
                undo_redo = Some(Command::Undo);
            }
            if ui
                .add_enabled(can_redo, egui::Button::new("⟳"))
                .on_hover_text(format!("Redo ({})", hint(&ctx, &Command::Redo)))
                .clicked()
            {
                undo_redo = Some(Command::Redo);
            }
            ui.separator();
            ui.menu_button("¶ Heading", |ui| {
                for (level, size) in [
                    (1u8, 22.0),
                    (2, 19.0),
                    (3, 17.0),
                    (4, 15.0),
                    (5, 14.0),
                    (6, 13.0),
                ] {
                    let text = RichText::new(format!("Heading {level}"))
                        .size(size)
                        .strong();
                    if ui.button(text).clicked() {
                        chosen = Some(Fmt::Heading(level));
                    }
                }
                ui.separator();
                if ui.button("Paragraph").clicked() {
                    chosen = Some(Fmt::Heading(0));
                }
            })
            .response
            .on_hover_text("Heading level");
            ui.separator();
            let buttons: [&[(Fmt, RichText)]; 4] = [
                &[
                    (Fmt::Bold, RichText::new("B").strong()),
                    (Fmt::Italic, RichText::new("I").italics()),
                    (Fmt::Strike, RichText::new("S").strikethrough()),
                    (Fmt::Code, RichText::new("</>").monospace()),
                ],
                &[
                    (Fmt::Link, RichText::new("🔗")),
                    (Fmt::Image, RichText::new("🖼")),
                ],
                &[
                    (Fmt::BulletList, RichText::new("•")),
                    (Fmt::NumberedList, RichText::new("1.")),
                    (Fmt::TaskList, RichText::new("☑")),
                    (Fmt::Quote, RichText::new("“")),
                ],
                &[
                    (Fmt::CodeBlock, RichText::new("{ }").monospace()),
                    (Fmt::Table, RichText::new("⊞")),
                    (Fmt::Rule, RichText::new("—")),
                    (Fmt::Footnote, RichText::new("[^]").monospace()),
                ],
            ];
            for (g, group) in buttons.iter().enumerate() {
                if g > 0 {
                    ui.separator();
                }
                for (fmt, label) in group.iter() {
                    if ui.button(label.clone()).on_hover_text(tip(*fmt)).clicked() {
                        chosen = Some(*fmt);
                    }
                }
            }
        });
        if let Some(fmt) = chosen {
            self.apply_format(&ctx, fmt);
        }
        if let Some(cmd) = undo_redo {
            self.run(&ctx, cmd);
        }
    }

    fn find_bar(&mut self, ui: &mut egui::Ui) {
        if !self.find.open {
            return;
        }
        let (count, active) = if self.mode == Mode::View {
            (
                self.cache.search_ranges(&self.preview_id).len(),
                self.cache.active_match(&self.preview_id),
            )
        } else {
            (self.find.matches.len(), Some(self.find.active))
        };
        let mut step = 0isize;
        ui.horizontal(|ui| {
            ui.label("Find");
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.find.query)
                    .id_salt("find_query")
                    .hint_text("Search…")
                    .desired_width(240.0),
            );
            if self.find.focus {
                resp.request_focus();
                self.find.focus = false;
            }
            if resp.changed() {
                self.find.scroll_editor = true;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                step = if ui.input(|i| i.modifiers.shift) {
                    -1
                } else {
                    1
                };
                resp.request_focus();
            }
            let label = match (count, active) {
                (0, _) if self.find.query.is_empty() => String::new(),
                (0, _) => "No matches".to_owned(),
                (n, Some(a)) => format!("{} of {n}", a + 1),
                (n, None) => format!("{n} matches"),
            };
            ui.weak(label);
            if ui.small_button("Previous").clicked() {
                step = -1;
            }
            if ui.small_button("Next").clicked() {
                step = 1;
            }
            if self.mode != Mode::View {
                ui.toggle_value(&mut self.find.replace_open, "Replace")
                    .on_hover_text(hint(ui.ctx(), &Command::Replace));
            }
            if ui.small_button("Done").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                self.find.open = false;
                self.find.replace_open = false;
                self.find.status = None;
                self.focus_editor = self.mode != Mode::View;
            }
        });
        let mut replace = None;
        if self.find.replace_open && self.mode != Mode::View {
            ui.horizontal(|ui| {
                // Line up with the find field.
                let w = ui.fonts_mut(|f| {
                    f.layout_no_wrap("Find".into(), egui::FontId::default(), Color32::WHITE)
                        .size()
                        .x
                });
                ui.add_space(w + ui.spacing().item_spacing.x);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.find.replacement)
                        .id_salt("find_replacement")
                        .hint_text("Replace with…")
                        .desired_width(240.0),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    replace = Some(false);
                    resp.request_focus();
                }
                let any = !self.find.matches.is_empty();
                if ui
                    .add_enabled(any, egui::Button::new("Replace").small())
                    .clicked()
                {
                    replace = Some(false);
                }
                if ui
                    .add_enabled(any, egui::Button::new("Replace All").small())
                    .clicked()
                {
                    replace = Some(true);
                }
                if let Some(status) = &self.find.status {
                    ui.weak(status);
                }
            });
        }
        match replace {
            Some(false) => self.replace_one(&ui.ctx().clone()),
            Some(true) => self.replace_all(&ui.ctx().clone()),
            None => {}
        }
        if step != 0 {
            self.find.step(step);
            self.cache.go_to_match(&self.preview_id, step);
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut zoom_reset = false;
        ui.horizontal(|ui| {
            let mut parts = Vec::new();
            if self.mode != Mode::View {
                let caret = self.editor_sel(&ctx).end;
                let (line, col) = line_col(&self.doc.text, caret);
                parts.push(format!("Ln {line}, Col {col}"));
            }
            let words = self.doc.text.split_whitespace().count();
            parts.push(format!(
                "{words} {}",
                if words == 1 { "word" } else { "words" }
            ));
            if words > 0 {
                let minutes = words.div_ceil(WORDS_PER_MINUTE);
                parts.push(format!("{minutes} min read"));
            }
            if self.doc.path.is_some() && !self.doc.exists_on_disk() {
                parts.push("new file, not saved yet".to_owned());
            }
            ui.weak(parts.join(" · "));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let zoom = (ctx.zoom_factor() * 100.0).round() as i32;
                if zoom != 100
                    && ui
                        .small_button(format!("{zoom}%"))
                        .on_hover_text(format!("Reset zoom ({})", hint(&ctx, &Command::ZoomReset)))
                        .clicked()
                {
                    zoom_reset = true;
                }
                ui.weak(format!(
                    "{} find · {} save",
                    hint(&ctx, &Command::Find),
                    hint(&ctx, &Command::Save),
                ));
            });
        });
        if zoom_reset {
            ctx.set_zoom_factor(1.0);
        }
    }

    fn banners(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = self.error.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, err);
                if ui.small_button("Dismiss").clicked() {
                    self.error = None;
                }
            });
        }
        if self.conflict.is_some() {
            ui.horizontal(|ui| {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "The file changed on disk and you have unsaved edits.",
                );
                if ui.small_button("Reload from disk").clicked()
                    && let Some(disk) = self.conflict.take()
                {
                    self.doc.accept_disk(disk.clone());
                    let before = Snapshot {
                        text: std::mem::replace(&mut self.doc.text, disk),
                        sel: 0..0,
                    };
                    let after = Snapshot {
                        text: self.doc.text.clone(),
                        sel: 0..0,
                    };
                    self.history.record(before, after);
                }
                if ui.small_button("Keep mine").clicked()
                    && let Some(disk) = self.conflict.take()
                {
                    self.doc.accept_disk(disk);
                }
            });
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let mut theme_cmd = None;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(260.0);
                ui.strong("Appearance");
                let mut pref = ctx.options(|o| o.theme_preference);
                ui.horizontal(|ui| {
                    ui.radio_value(&mut pref, ThemePreference::System, "System");
                    ui.radio_value(&mut pref, ThemePreference::Light, "Light");
                    ui.radio_value(&mut pref, ThemePreference::Dark, "Dark");
                });
                if pref != ctx.options(|o| o.theme_preference) {
                    theme_cmd = Some(Command::SetTheme(pref));
                }
                ui.weak(format!(
                    "{} toggles light/dark at any time.",
                    hint(ctx, &Command::ToggleTheme)
                ));

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Zoom");
                    let mut zoom = ctx.zoom_factor();
                    let slider = egui::Slider::new(&mut zoom, 0.5..=3.0)
                        .step_by(0.1)
                        .custom_formatter(|z, _| format!("{:.0}%", z * 100.0));
                    if ui.add(slider).changed() {
                        ctx.set_zoom_factor(zoom);
                    }
                    if ui.small_button("Reset").clicked() {
                        ctx.set_zoom_factor(1.0);
                    }
                });

                ui.add_space(8.0);
                ui.strong("Editor");
                ui.checkbox(
                    &mut self.settings.show_format_bar,
                    "Show formatting toolbar",
                );
                ui.checkbox(
                    &mut self.settings.smart_lists,
                    "Continue lists on Enter, indent with Tab",
                );
                ui.checkbox(
                    &mut self.settings.sync_scroll,
                    "Sync scrolling in Split view",
                );
            });
        self.settings_open = open;
        if let Some(cmd) = theme_cmd {
            self.run(ctx, cmd);
        }
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let find = &mut self.find;
        let text = &mut self.doc.text;
        let editor_id = &mut self.editor_id;
        let focus_editor = std::mem::take(&mut self.focus_editor);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("editor_scroll")
            .auto_shrink(false);
        if let Some(y) = self.set_editor_scroll.take() {
            area = area.vertical_scroll_offset(y);
        }
        let out = area.show(ui, |ui| {
            let rows = (ui.available_height() / ui.text_style_height(&TextStyle::Monospace))
                .floor()
                .max(1.0) as usize;
            let out = egui::TextEdit::multiline(text)
                .id_salt("editor")
                .font(TextStyle::Monospace)
                .code_editor()
                .frame(egui::Frame::NONE)
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                .lock_focus(true)
                .show(ui);
            *editor_id = Some(out.response.id);
            if focus_editor {
                out.response.request_focus();
            }

            if !find.open || find.matches.is_empty() {
                return;
            }
            // Highlight matches over the text.
            let dark = ui.visuals().dark_mode;
            let (fill, active_fill) = if dark {
                (
                    Color32::from_rgba_unmultiplied(255, 200, 0, 50),
                    Color32::from_rgba_unmultiplied(255, 160, 0, 130),
                )
            } else {
                (
                    Color32::from_rgba_unmultiplied(255, 210, 0, 90),
                    Color32::from_rgba_unmultiplied(255, 140, 0, 150),
                )
            };
            let galley = &out.galley;
            let origin = out.galley_pos.to_vec2();
            let painter = ui.painter_at(out.text_clip_rect);
            let char_ranges = byte_to_char_ranges(text, &find.matches);
            for (i, r) in char_ranges.iter().enumerate() {
                let a = galley.pos_from_cursor(CCursor::new(r.start));
                let b = galley.pos_from_cursor(CCursor::new(r.end));
                let color = if i == find.active { active_fill } else { fill };
                let rects = if (a.min.y - b.min.y).abs() < 1.0 {
                    vec![egui::Rect::from_min_max(
                        a.min,
                        egui::pos2(b.min.x, a.max.y),
                    )]
                } else {
                    // Match wraps onto the next row.
                    vec![
                        egui::Rect::from_min_max(a.min, egui::pos2(galley.rect.max.x, a.max.y)),
                        egui::Rect::from_min_max(egui::pos2(0.0, b.min.y), b.max),
                    ]
                };
                for rect in rects {
                    let rect = rect.translate(origin);
                    painter.rect_filled(rect, 2.0, color);
                    if i == find.active && find.scroll_editor {
                        ui.scroll_to_rect(rect, Some(egui::Align::Center));
                    }
                }
            }
            find.scroll_editor = false;
        });
        self.editor_scroll = scroll_info(&out);
    }

    fn preview(&mut self, ui: &mut egui::Ui, centered: bool) {
        let id = self.preview_id;
        // The displayable version of the document (HTML rewritten).
        let text = &self.preview_text.1;
        let cache = &mut self.cache;
        let mode = self.mode;
        let mut area = egui::ScrollArea::vertical()
            .id_salt("preview_scroll")
            .auto_shrink(false);
        if let Some(y) = self.set_preview_scroll.take() {
            area = area.vertical_scroll_offset(y);
        }
        let out = area.show(ui, |ui| {
            let avail = ui.available_width();
            let width = if centered {
                avail.min(PREVIEW_MAX_WIDTH)
            } else {
                avail
            };
            let pad = ((avail - width) / 2.0).max(0.0);
            ui.horizontal_top(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    if text.trim().is_empty() {
                        empty_state(ui, mode);
                    } else {
                        CommonMarkViewer::new()
                            .enable_scroll_to_heading(true)
                            .show_with_id(id, ui, cache, text);
                    }
                });
            });
            if !text.trim().is_empty() {
                cache.apply_pending_scroll_delta(&id, ui);
                let user_scrolled = ui.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO);
                cache.sync_active_match(&id, user_scrolled);
            }
        });
        self.preview_scroll = scroll_info(&out);
    }

    /// In Split mode, scroll the other pane to match the one being scrolled.
    fn sync_scroll(&mut self, ctx: &egui::Context, before: (ScrollInfo, ScrollInfo)) {
        if self.mode != Mode::Split || !self.settings.sync_scroll {
            return;
        }
        let pointer = ctx.pointer_hover_pos();
        let over = |r: egui::Rect| pointer.is_some_and(|p| r.contains(p));
        let (ed, pv) = (self.editor_scroll, self.preview_scroll);
        let moved = |a: ScrollInfo, b: ScrollInfo| (a.offset - b.offset).abs() > 0.5;
        let editor_leads = over(ed.rect)
            || (!over(pv.rect)
                && self
                    .editor_id
                    .is_some_and(|id| ctx.memory(|m| m.has_focus(id))));
        if editor_leads && moved(ed, before.0) {
            self.set_preview_scroll = Some(ed.fraction() * pv.max);
            ctx.request_repaint();
        } else if over(pv.rect) && moved(pv, before.1) {
            self.set_editor_scroll = Some(pv.fraction() * ed.max);
            ctx.request_repaint();
        }
    }

    /// Route clicked links: other markdown files open in md, other local
    /// files open with the system default app, web links go to the browser.
    fn handle_links(&mut self, ctx: &egui::Context) {
        let base = self
            .doc
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let mut open_md = None;
        ctx.output_mut(|o| {
            o.commands.retain_mut(|cmd| {
                let egui::OutputCommand::OpenUrl(open) = cmd else {
                    return true;
                };
                match resolve_local_link(&open.url, base.as_deref()) {
                    Some(path) if is_markdown(&path) => {
                        open_md = Some(path);
                        false
                    }
                    Some(path) => {
                        open.url = format!("file://{}", path.display());
                        true
                    }
                    None => true,
                }
            });
        });
        if let Some(path) = open_md {
            self.request(ctx, Pending::Open(Some(path)));
        }
    }

    /// Overlay shown while files are dragged over the window.
    fn drop_overlay(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let rect = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("drop_overlay"),
        ));
        let v = ctx.global_style().visuals.clone();
        painter.rect_filled(rect, 0.0, v.extreme_bg_color.gamma_multiply(0.85));
        painter.rect_stroke(
            rect.shrink(12.0),
            12.0,
            egui::Stroke::new(2.0, v.selection.stroke.color),
            egui::StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Drop to open",
            egui::FontId::proportional(24.0),
            v.strong_text_color(),
        );
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved_changes")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new(format!(
                    "Do you want to save the changes you made to “{}”?",
                    self.doc.file_name()
                ))
                .strong(),
            );
            ui.add_space(4.0);
            ui.weak("Your changes will be lost if you don't save them.");
            ui.add_space(12.0);
            // Destructive option on the left; Cancel and the default (Save)
            // on the right, as in standard save dialogs.
            ui.horizontal(|ui| {
                if ui.button("Don't Save").clicked() {
                    choice = Some(1);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save = egui::Button::new(
                        RichText::new("Save").color(ui.visuals().selection.stroke.color),
                    )
                    .fill(ui.visuals().selection.bg_fill);
                    if ui.add(save).clicked() {
                        choice = Some(0);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(2);
                    }
                });
            });
            ui.input(|i| {
                if i.key_pressed(Key::Enter) {
                    choice = Some(0);
                } else if i.key_pressed(Key::Escape) {
                    choice = Some(2);
                } else if i.modifiers.command && i.key_pressed(Key::D) {
                    choice = Some(1); // Cmd+D = Don't Save (macOS convention)
                }
            });
        });
        match choice {
            Some(0) => {
                self.pending = None;
                if self.save(ctx) {
                    self.perform(ctx, action);
                }
            }
            Some(1) => {
                self.pending = None;
                self.perform(ctx, action);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }
}

impl eframe::App for MdApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.check_external_changes();
        self.handle_input(&ctx);
        self.update_find();

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(2.0);
            self.toolbar(ui);
            self.format_bar(ui);
            self.find_bar(ui);
            self.banners(ui);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));

        let scroll_before = (self.editor_scroll, self.preview_scroll);
        match self.mode {
            Mode::View => {
                egui::CentralPanel::default().show(ui, |ui| self.preview(ui, true));
            }
            Mode::Edit => {
                egui::CentralPanel::default().show(ui, |ui| self.editor(ui));
            }
            Mode::Split => {
                let half = ui.available_width() / 2.0;
                egui::Panel::left("editor_panel")
                    .resizable(true)
                    .default_size(half)
                    .size_range(200.0..=(ui.available_width() - 200.0).max(200.0))
                    .show(ui, |ui| self.editor(ui));
                egui::CentralPanel::default().show(ui, |ui| self.preview(ui, false));
            }
        }

        self.sync_scroll(&ctx, scroll_before);
        self.handle_links(&ctx);

        self.settings_window(&ctx);
        self.confirm_dialog(&ctx);
        self.drop_overlay(&ctx);

        #[cfg(feature = "screenshot")]
        crate::screenshot::tick(&ctx);

        let sel = self.editor_sel(&ctx);
        let now = ctx.input(|i| i.time);
        self.history.observe(&self.doc.text, sel, now);

        self.theme_pref = ctx.options(|o| o.theme_preference);
        self.zoom = ctx.zoom_factor();

        #[cfg(target_os = "macos")]
        if let Some(bar) = &mut self.menu_bar {
            bar.sync(self.mode, self.theme_pref, &self.recent);
        }

        let title = self.doc.window_title();
        if title != self.last_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // Window geometry is persisted by eframe itself.
        let pref = match self.theme_pref {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        };
        storage.set_string(THEME_KEY, pref.to_owned());
        let recent: Vec<String> = self
            .recent
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        storage.set_string(RECENT_KEY, recent.join("\n"));
        storage.set_string(ZOOM_KEY, self.zoom.to_string());
        storage.set_string(SYNC_SCROLL_KEY, self.settings.sync_scroll.to_string());
        storage.set_string(SMART_LISTS_KEY, self.settings.smart_lists.to_string());
        storage.set_string(FORMAT_BAR_KEY, self.settings.show_format_bar.to_string());
    }
}

fn default_mode(doc: &Document) -> Mode {
    if doc.text.trim().is_empty() {
        Mode::Split
    } else {
        Mode::View
    }
}

fn scroll_info<R>(out: &egui::scroll_area::ScrollAreaOutput<R>) -> ScrollInfo {
    ScrollInfo {
        offset: out.state.clamped_offset().y,
        max: (out.content_size.y - out.inner_rect.height()).max(0.0),
        rect: out.inner_rect,
    }
}

/// Helpful first-run content instead of a blank preview.
fn empty_state(ui: &mut egui::Ui, mode: Mode) {
    let ctx = ui.ctx().clone();
    ui.add_space(24.0);
    ui.heading("Nothing here yet");
    ui.add_space(6.0);
    if mode == Mode::View {
        ui.label(format!(
            "Switch to Edit ({}) or Split ({}) to start writing.",
            hint(&ctx, &Command::SetMode(Mode::Edit)),
            hint(&ctx, &Command::SetMode(Mode::Split)),
        ));
    } else {
        ui.label("Start typing Markdown on the left; the preview updates as you go.");
    }
    ui.add_space(6.0);
    ui.weak(format!(
        "Open a file with {}, or drop one onto this window.",
        hint(&ctx, &Command::Open)
    ));
}

/// 1-based line and column of a char index.
fn line_col(text: &str, caret: usize) -> (usize, usize) {
    let mut line = 1;
    let mut col = 1;
    for c in text.chars().take(caret) {
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "mdown" | "mkd"
        )
    })
}

/// Resolve a link to an existing local file, relative to the document.
/// Returns `None` for web links, anchors and missing files.
fn resolve_local_link(url: &str, base: Option<&Path>) -> Option<PathBuf> {
    let url = url.strip_prefix("file://").unwrap_or(url);
    if url.is_empty() || url.starts_with('#') || url.contains("://") || url.starts_with("mailto:") {
        return None;
    }
    let path = percent_decode(url.split(['#', '?']).next()?);
    let path = Path::new(&path);
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base?.join(path)
    };
    full.exists().then_some(full)
}

/// Decode `%XX` escapes (e.g. `%20`) in a link path.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Convert sorted, non-overlapping byte ranges into char-index ranges.
fn byte_to_char_ranges(text: &str, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::with_capacity(ranges.len());
    let mut chars = 0;
    let mut byte = 0;
    for r in ranges {
        chars += text[byte..r.start].chars().count();
        let start = chars;
        chars += text[r.start..r.end].chars().count();
        out.push(start..chars);
        byte = r.end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_is_case_insensitive_and_wraps() {
        let mut f = Find {
            open: true,
            query: "foo".into(),
            ..Default::default()
        };
        f.recompute("Foo bar foo FOO");
        assert_eq!(f.matches, vec![0..3, 8..11, 12..15]);
        f.step(-1);
        assert_eq!(f.active, 2);
        f.step(1);
        assert_eq!(f.active, 0);
    }

    #[test]
    fn find_treats_query_literally() {
        let mut f = Find {
            open: true,
            query: "a.b".into(),
            ..Default::default()
        };
        f.recompute("axb a.b");
        assert_eq!(f.matches, vec![4..7]);
    }

    #[test]
    fn line_col_counts_from_one() {
        assert_eq!(line_col("ab\ncd", 0), (1, 1));
        assert_eq!(line_col("ab\ncd", 4), (2, 2));
    }

    #[test]
    fn local_links_resolve_relative_to_document() {
        let dir = std::env::temp_dir().join(format!("md-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("other doc.md"), "x").unwrap();
        let got = resolve_local_link("other%20doc.md#intro", Some(&dir)).unwrap();
        assert_eq!(got, dir.join("other doc.md"));
        assert!(is_markdown(&got));
        assert!(resolve_local_link("https://example.com", Some(&dir)).is_none());
        assert!(resolve_local_link("#heading", Some(&dir)).is_none());
        assert!(resolve_local_link("missing.md", Some(&dir)).is_none());
    }

    #[test]
    fn byte_ranges_map_to_char_ranges() {
        let text = "héllo wörld";
        let start = text.find("wörld").unwrap();
        let range = start..start + "wörld".len();
        let r = byte_to_char_ranges(text, std::slice::from_ref(&range));
        assert_eq!(r, vec![6..11]);
    }
}
