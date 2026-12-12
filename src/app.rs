//! The egui application: layout, commands, theme, find, file handling.

use std::ops::Range;
use std::path::PathBuf;

use eframe::egui::{
    self, Color32, Key, KeyboardShortcut, Modifiers, RichText, TextStyle, Theme, ThemePreference,
    ViewportCommand, text::CCursor,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use crate::document::Document;
use crate::format::{self, Fmt};
use crate::history::{History, Snapshot};
use crate::menu::{Command, Mode};
use crate::watcher::FileWatcher;

const THEME_KEY: &str = "theme";
const RECENT_KEY: &str = "recent";
const MAX_RECENT: usize = 10;
const PREVIEW_MAX_WIDTH: f32 = 820.0;

const fn sc(mods: Modifiers, key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods, key)
}
const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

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
    (sc(CMD, Key::Comma), Command::Settings),
    (sc(CMD, Key::F), Command::Find),
    (sc(CMD_SHIFT, Key::G), Command::FindPrev),
    (sc(CMD, Key::G), Command::FindNext),
    (sc(CMD, Key::T), Command::ToggleTheme),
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
            Command::Quit => self.request(ctx, Pending::Quit),
            Command::Settings => self.settings_open = true,
            Command::Find => {
                self.find.open = true;
                self.find.focus = true;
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
            Command::SetMode(m) => self.mode = m,
            Command::CycleMode => self.mode = self.mode.next(),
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

        let key = (query.clone(), hash(&self.doc.text));
        if self.find.preview_key.as_ref() != Some(&key) {
            *self.cache.search_query_mut(&self.preview_id) = query;
            self.cache
                .update_search_matches(&self.preview_id, &self.doc.text);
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
                ui.separator();
                item(ui, "Quit", Command::Quit, &mut cmd);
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
                ui.selectable_value(&mut self.mode, mode, label)
                    .on_hover_text(hint(&ctx, &Command::SetMode(mode)));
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
        if self.mode == Mode::View {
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
            if ui.small_button("Done").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                self.find.open = false;
            }
        });
        if step != 0 {
            self.find.step(step);
            self.cache.go_to_match(&self.preview_id, step);
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let words = self.doc.text.split_whitespace().count();
            let lines = self.doc.text.lines().count().max(1);
            ui.weak(format!("{lines} lines · {words} words"));
            if self.doc.path.is_some() && !self.doc.exists_on_disk() {
                ui.weak("· new file (not yet saved)");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!(
                    "{} find · {} save · {} cycle mode",
                    hint(ui.ctx(), &Command::Find),
                    hint(ui.ctx(), &Command::Save),
                    hint(ui.ctx(), &Command::CycleMode)
                ));
            });
        });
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
        egui::ScrollArea::vertical()
            .id_salt("editor_scroll")
            .auto_shrink(false)
            .show(ui, |ui| {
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
    }

    fn preview(&mut self, ui: &mut egui::Ui, centered: bool) {
        let id = self.preview_id;
        let text = &self.doc.text;
        let cache = &mut self.cache;
        egui::ScrollArea::vertical()
            .id_salt("preview_scroll")
            .auto_shrink(false)
            .show(ui, |ui| {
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
                            ui.weak("Nothing to preview yet.");
                        } else {
                            CommonMarkViewer::new().show_with_id(id, ui, cache, text);
                        }
                    });
                });
                if !text.trim().is_empty() {
                    cache.apply_pending_scroll_delta(&id, ui);
                    let user_scrolled = ui.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO);
                    cache.sync_active_match(&id, user_scrolled);
                }
            });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved_changes")).show(ctx, |ui| {
            ui.set_max_width(360.0);
            ui.heading("Unsaved changes");
            ui.label(format!(
                "Do you want to save the changes to “{}”?",
                self.doc.file_name()
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(0);
                }
                if ui.button("Don't Save").clicked() {
                    choice = Some(1);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    choice = Some(2);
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

        self.settings_window(&ctx);
        self.confirm_dialog(&ctx);

        #[cfg(feature = "screenshot")]
        crate::screenshot::tick(&ctx);

        let sel = self.editor_sel(&ctx);
        let now = ctx.input(|i| i.time);
        self.history.observe(&self.doc.text, sel, now);

        self.theme_pref = ctx.options(|o| o.theme_preference);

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
    }
}

fn default_mode(doc: &Document) -> Mode {
    if doc.text.trim().is_empty() {
        Mode::Split
    } else {
        Mode::View
    }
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
    fn byte_ranges_map_to_char_ranges() {
        let text = "héllo wörld";
        let start = text.find("wörld").unwrap();
        let range = start..start + "wörld".len();
        let r = byte_to_char_ranges(text, std::slice::from_ref(&range));
        assert_eq!(r, vec![6..11]);
    }
}
