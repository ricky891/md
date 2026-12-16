//! The egui application: tabs, commands and the per-frame loop.
//!
//! Each open document is a [`tab::Tab`]; rendering lives in [`ui`]; focused
//! pieces of state live in their own modules ([`find`], [`prefs`],
//! [`scroll`], [`links`], [`keymap`]).

mod find;
mod keymap;
mod links;
mod prefs;
mod scroll;
mod tab;
mod ui;

use std::path::{Path, PathBuf};

use eframe::egui::{self, Theme, ThemePreference, ViewportCommand};

use self::links::LinkTarget;
use self::prefs::{Prefs, Session};
use self::tab::Tab;
use crate::command::{Command, Mode};
use crate::document::Document;
use crate::events::{self, AppEvent};
use crate::folder::{self, Node};
use crate::platform::{self, NativeUi, NativeUiState};
use crate::watcher::FileWatcher;

/// What to show at startup.
#[derive(Debug, Default)]
pub(crate) struct LaunchOptions {
    /// A document given on the command line.
    pub(crate) document: Option<Document>,
    /// A folder given on the command line.
    pub(crate) folder: Option<PathBuf>,
    // Overrides for scripted screenshots and testing.
    pub(crate) theme: Option<ThemePreference>,
    pub(crate) mode: Option<Mode>,
    /// Open the find bar with this query.
    pub(crate) find: Option<String>,
    pub(crate) sidebar: Option<bool>,
}

/// An action that would discard unsaved changes and so needs confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    CloseTab(u64),
    /// Quit, asking about each unsaved tab in turn.
    Quit,
}

/// An open folder: its markdown files and a watcher that keeps them current.
#[derive(Debug)]
pub(super) struct Folder {
    root: PathBuf,
    tree: Vec<Node>,
    watcher: Option<FileWatcher>,
}

impl Folder {
    fn open(root: PathBuf, ctx: &egui::Context) -> Self {
        let ctx = ctx.clone();
        let watcher = FileWatcher::folder(&root, move || ctx.request_repaint())
            .inspect_err(|e| log::warn!("can't watch {}: {e}", root.display()))
            .ok();
        Self {
            tree: folder::scan(&root),
            root,
            watcher,
        }
    }

    fn refresh_if_changed(&mut self) {
        if self.watcher.as_ref().is_some_and(FileWatcher::take_changed) {
            self.tree = folder::scan(&self.root);
        }
    }

    pub(super) fn name(&self) -> String {
        self.root.file_name().map_or_else(
            || self.root.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }
}

#[derive(Debug)]
pub(crate) struct MdApp {
    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: u64,
    prefs: Prefs,
    native: NativeUi,
    folder: Option<Folder>,
    /// Where the document is drawn (for placing the find card).
    content_rect: egui::Rect,
    pending: Option<Pending>,
    allow_close: bool,
    settings_open: bool,
    error: Option<String>,
    last_title: String,
    was_focused: bool,
}

impl MdApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, launch: LaunchOptions) -> Self {
        let ctx = &cc.egui_ctx;
        crate::fonts::install(ctx);
        crate::theme::install(ctx);
        egui_extras::install_image_loaders(ctx);
        crate::remote::install(ctx);
        crate::mermaid::install(ctx);
        let mut prefs = Prefs::load(cc.storage);
        if let Some(theme) = launch.theme {
            prefs.theme = theme;
        }
        if let Some(open) = launch.sidebar {
            prefs.sidebar_open = open;
        }
        ctx.set_theme(prefs.theme);
        // Zoom is handled as app commands so it shows in menus and persists.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.set_zoom_factor(prefs.zoom);

        let mut app = Self {
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 0,
            native: NativeUi::install(ctx),
            folder: None,
            content_rect: egui::Rect::NOTHING,
            pending: None,
            allow_close: false,
            settings_open: false,
            error: None,
            last_title: String::new(),
            was_focused: true,
            prefs,
        };

        let from_cli = launch.document.is_some() || launch.folder.is_some();
        if let Some(root) = launch.folder {
            app.open_folder(ctx, root);
        }
        if let Some(doc) = launch.document {
            app.add_tab(ctx, doc);
        }
        if !from_cli && app.prefs.restore_session {
            app.restore_session(ctx);
        }
        if app.tabs.is_empty() {
            app.add_tab(ctx, Document::untitled());
        }

        let tab = app.tab_mut();
        if let Some(mode) = launch.mode {
            tab.mode = mode;
        }
        if let Some(query) = launch.find {
            tab.find.open = true;
            tab.find.query = query;
        }
        app
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    // ----- tabs ------------------------------------------------------------

    /// Show `doc` in a new tab, reusing the current tab if it is blank.
    fn add_tab(&mut self, ctx: &egui::Context, doc: Document) {
        log::debug!("showing {}", doc.window_title());
        let tab = Tab::new(self.next_tab_id, doc, ctx);
        self.next_tab_id += 1;
        if self.tabs.get(self.active).is_some_and(Tab::is_blank) {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        self.remember_active();
    }

    /// Open `path`, switching to it if it is already open.
    fn open_path(&mut self, ctx: &egui::Context, path: &Path) {
        let canonical = path.canonicalize().ok();
        if let Some(i) = self.tabs.iter().position(|t| {
            t.doc
                .path()
                .and_then(|p| p.canonicalize().ok())
                .is_some_and(|p| Some(&p) == canonical.as_ref())
        }) {
            self.active = i;
            return;
        }
        if path.is_dir() {
            self.open_folder(ctx, path.to_path_buf());
            return;
        }
        match Document::open_or_new(path.to_path_buf()) {
            Ok(doc) => self.add_tab(ctx, doc),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn open_folder(&mut self, ctx: &egui::Context, root: PathBuf) {
        let root = root.canonicalize().unwrap_or(root);
        let readme = folder::default_document(&root);
        self.folder = Some(Folder::open(root, ctx));
        self.prefs.sections.files = true;
        self.prefs.sidebar_open = true;
        if let Some(readme) = readme
            && self.tabs.iter().all(Tab::is_blank)
        {
            self.open_path(ctx, &readme);
        }
    }

    /// Close a tab, asking first if it has unsaved changes.
    fn request_close_tab(&mut self, ctx: &egui::Context, id: u64) {
        match self.tabs.iter().find(|t| t.id == id) {
            Some(tab) if tab.doc.is_dirty() => self.pending = Some(Pending::CloseTab(id)),
            Some(_) => self.close_tab(ctx, id),
            None => {}
        }
    }

    fn close_tab(&mut self, ctx: &egui::Context, id: u64) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            // Closing the last tab closes the window.
            self.quit(ctx);
            self.add_tab(ctx, Document::untitled());
            return;
        }
        if self.active > i || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
    }

    fn cycle_tab(&mut self, delta: isize) {
        let n = self.tabs.len() as isize;
        self.active = (self.active as isize + delta).rem_euclid(n) as usize;
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.allow_close = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Continue a pending quit: ask about the next unsaved tab, or quit when
    /// there are none left.
    fn advance_quit(&mut self, ctx: &egui::Context) {
        if self.pending == Some(Pending::Quit) && !self.tabs.iter().any(|t| t.doc.is_dirty()) {
            self.pending = None;
            self.quit(ctx);
        }
    }

    /// Add the active document to the recent-files lists (ours and the OS's).
    fn remember_active(&mut self) {
        let tab = self.tab();
        if !tab.doc.exists_on_disk() {
            return;
        }
        let Some(path) = tab.doc.path().and_then(|p| p.canonicalize().ok()) else {
            return;
        };
        self.prefs.add_recent(&path);
        platform::note_recent(&path);
    }

    fn restore_session(&mut self, ctx: &egui::Context) {
        let Session {
            files,
            active,
            folder,
        } = std::mem::take(&mut self.prefs.session);
        if let Some(root) = folder.filter(|f| f.is_dir()) {
            self.open_folder(ctx, root);
        }
        let first_new = self.tabs.len();
        for path in files.iter().filter(|p| p.exists()) {
            self.open_path(ctx, path);
        }
        if self.tabs.len() > first_new {
            self.active = (first_new + active).min(self.tabs.len() - 1);
        }
    }

    fn session(&self) -> Session {
        let files: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|t| t.doc.path().filter(|_| t.doc.exists_on_disk()))
            .map(Path::to_path_buf)
            .collect();
        let active = self
            .tab()
            .doc
            .path()
            .and_then(|a| files.iter().position(|f| f == a))
            .unwrap_or(0);
        Session {
            files,
            active,
            folder: self.folder.as_ref().map(|f| f.root.clone()),
        }
    }

    // ----- commands --------------------------------------------------------

    fn run(&mut self, ctx: &egui::Context, cmd: Command) {
        match cmd {
            Command::New => self.add_tab(ctx, Document::untitled()),
            Command::ToggleLineNumbers => self.prefs.line_numbers = !self.prefs.line_numbers,
            Command::Help => {
                if let Some(i) = self
                    .tabs
                    .iter()
                    .position(|t| t.doc.builtin_title() == Some(crate::help::TITLE))
                {
                    self.active = i;
                } else {
                    self.add_tab(
                        ctx,
                        Document::builtin(crate::help::TITLE, crate::help::text()),
                    );
                }
            }
            Command::ReportIssue => ctx.open_url(egui::OpenUrl::new_tab(crate::help::ISSUES_URL)),
            Command::Open => {
                let mut dialog = rfd::FileDialog::new()
                    .add_filter("Markdown", crate::document::MARKDOWN_EXTENSIONS)
                    .add_filter("All files", &["*"]);
                if let Some(dir) = self.tab().base_dir() {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(paths) = dialog.pick_files() {
                    for path in paths {
                        self.open_path(ctx, &path);
                    }
                }
            }
            Command::OpenFolder => {
                if let Some(root) = rfd::FileDialog::new().pick_folder() {
                    self.open_folder(ctx, root);
                }
            }
            Command::OpenRecent(i) => {
                if let Some(path) = self.prefs.recent.get(i).cloned() {
                    self.open_path(ctx, &path);
                }
            }
            Command::Save => self.save_active(ctx, false),
            Command::SaveAs => self.save_active(ctx, true),
            Command::ExportHtml => self.export_html(),
            Command::ExportPdf => self.export_pdf(ctx),
            Command::Print => self.print(ctx),
            Command::Close => {
                let id = self.tab().id;
                self.request_close_tab(ctx, id);
            }
            Command::Quit => self.pending = Some(Pending::Quit),
            Command::NextTab => self.cycle_tab(1),
            Command::PrevTab => self.cycle_tab(-1),
            Command::ToggleSidebar => self.prefs.sidebar_open = !self.prefs.sidebar_open,
            Command::ShowOutline => {
                self.prefs.sidebar_open = true;
                self.prefs.sections.outline = true;
            }
            Command::ShowFiles => {
                self.prefs.sidebar_open = true;
                self.prefs.sections.files = true;
            }
            Command::Settings => {
                // The user may have changed the default app in Finder.
                platform::recheck_markdown_default();
                self.settings_open = true;
            }
            Command::Find => self.tab_mut().find.show(false),
            Command::Replace => {
                let tab = self.tab_mut();
                tab.find.show(true);
                if !tab.mode.shows_editor() {
                    tab.mode = Mode::Split;
                }
            }
            Command::FindNext | Command::FindPrev => {
                let delta = if cmd == Command::FindNext { 1 } else { -1 };
                let tab = self.tab_mut();
                if !tab.find.open {
                    tab.find.show(false);
                }
                tab.find_step(delta);
            }
            Command::SetMode(m) => self.tab_mut().set_mode(m),
            Command::CycleMode => {
                let tab = self.tab_mut();
                tab.set_mode(tab.mode.next());
            }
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
            Command::Paste => {
                if !self.try_paste_image(ctx) {
                    ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
                }
            }
            Command::Format(fmt) => self.tab_mut().apply_format(ctx, fmt),
            Command::Undo => self.tab_mut().undo(ctx),
            Command::Redo => self.tab_mut().redo(ctx),
        }
    }

    fn save_active(&mut self, ctx: &egui::Context, as_new: bool) {
        let tab = self.tab_mut();
        let result = if as_new {
            tab.save_as(ctx)
        } else {
            tab.save(ctx)
        };
        match result {
            Ok(true) => self.remember_active(),
            Ok(false) => {}
            Err(e) => self.error = Some(e),
        }
    }

    /// Paste a clipboard image into the editor. Returns whether it did.
    fn try_paste_image(&mut self, ctx: &egui::Context) -> bool {
        let tab = self.tab_mut();
        if !tab.mode.shows_editor() || tab.editor_id.is_none() {
            return false;
        }
        match tab.paste_image(ctx) {
            Ok(pasted) => pasted,
            Err(e) => {
                self.error = Some(e);
                true
            }
        }
    }

    /// Ask where to export the current document as `kind` (e.g. "HTML"),
    /// with extension `ext`. Returns the chosen path and the file stem.
    fn export_path(&self, kind: &str, ext: &str) -> Option<(PathBuf, String)> {
        let tab = self.tab();
        let name = tab.doc.file_name();
        let stem = Path::new(&name)
            .file_stem()
            .map_or_else(|| "export".into(), |s| s.to_string_lossy().into_owned());
        let mut dialog = rfd::FileDialog::new()
            .add_filter(kind, &[ext])
            .set_file_name(format!("{stem}.{ext}"));
        if let Some(dir) = tab.base_dir() {
            dialog = dialog.set_directory(dir);
        }
        dialog.save_file().map(|path| (path, stem))
    }

    fn export_html(&mut self) {
        let Some((path, stem)) = self.export_path("HTML", "html") else {
            return;
        };
        let tab = self.tab();
        // Relative links keep working when exported next to the document;
        // elsewhere, point them back at the document's folder.
        let base = tab
            .base_dir()
            .filter(|dir| path.parent() != Some(dir.as_path()));
        let page = crate::export::to_html(tab.doc.text(), &stem, base.as_deref(), false);
        if let Err(e) = crate::document::write_atomically(&path, page.as_bytes()) {
            self.error = Some(format!("Could not export: {e}"));
        }
    }

    /// Save the document as a PDF, laid out like the HTML export. Where
    /// that isn't supported, print through the browser instead (which can
    /// also save a PDF).
    fn export_pdf(&mut self, ctx: &egui::Context) {
        if !platform::CAN_EXPORT_PDF {
            self.print(ctx);
            return;
        }
        let Some((path, stem)) = self.export_path("PDF", "pdf") else {
            return;
        };
        let tab = self.tab();
        let page = crate::export::to_html(tab.doc.text(), &stem, tab.base_dir().as_deref(), false);
        let html =
            std::env::temp_dir().join(format!("md-pdf-{}-{}.html", std::process::id(), tab.id));
        match crate::document::write_atomically(&html, page.as_bytes()) {
            Ok(()) => platform::export_pdf(&html, &path),
            Err(e) => self.error = Some(format!("Could not export: {e}")),
        }
    }

    /// Print by opening a print-ready page in the default browser.
    fn print(&mut self, ctx: &egui::Context) {
        let tab = self.tab();
        let title = tab.doc.file_name();
        let page = crate::export::to_html(tab.doc.text(), &title, tab.base_dir().as_deref(), true);
        let path = std::env::temp_dir().join(format!("md-print-{}.html", std::process::id()));
        match crate::document::write_atomically(&path, page.as_bytes()) {
            Ok(()) => ctx.open_url(egui::OpenUrl::new_tab(format!("file://{}", path.display()))),
            Err(e) => self.error = Some(format!("Could not prepare printing: {e}")),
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
                AppEvent::OpenFile(path) => self.open_path(ctx, &path),
                AppEvent::PdfExported { path, result } => {
                    if let Err(e) = result {
                        let name = path.file_name().unwrap_or(path.as_os_str());
                        self.error =
                            Some(format!("Could not export {}: {e}", name.to_string_lossy()));
                    }
                }
            }
        }

        // Keys the editor would otherwise handle itself.
        if self.prefs.smart_lists {
            self.tab_mut().smart_list_keys(ctx);
        }
        let paste_key = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::V));
        if paste_key && self.tab().editor_has_focus(ctx) && self.try_paste_image(ctx) {
            ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::V);
                i.events.retain(|e| !matches!(e, egui::Event::Paste(_)));
            });
        }

        // Drag-and-drop files or folders onto the window to open them.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            self.open_path(ctx, &path);
        }

        // Intercept window close when there are unsaved changes.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.tabs.iter().any(|t| t.doc.is_dirty())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
    }

    /// Save edited documents shortly after typing stops, and when the window
    /// loses focus.
    fn auto_save(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let lost_focus = self.was_focused && !focused;
        self.was_focused = focused;
        if !self.prefs.auto_save {
            return;
        }
        let mut errors = Vec::new();
        for tab in &mut self.tabs {
            tab.observe_edits(now);
            let due = tab.auto_save_due(now)
                || (lost_focus && tab.doc.is_dirty() && tab.doc.path().is_some());
            if due && let Err(e) = tab.save(ctx) {
                errors.push(e);
            }
            if tab.doc.is_dirty() && tab.doc.path().is_some() {
                // Wake up again when the delay has passed.
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            }
        }
        if let Some(e) = errors.pop() {
            self.error = Some(e);
        }
    }

    /// Route links clicked this frame: markdown files open in md, other local
    /// files with the system's default app, everything else as a URL.
    fn handle_links(&mut self, ctx: &egui::Context) {
        let base = self.tab().base_dir();
        let mut open_md = Vec::new();
        ctx.output_mut(|o| {
            o.commands.retain_mut(|cmd| {
                let egui::OutputCommand::OpenUrl(open) = cmd else {
                    return true;
                };
                match links::classify(&open.url, base.as_deref()) {
                    LinkTarget::Markdown(path) => {
                        open_md.push(path);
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
        for path in open_md {
            self.open_path(ctx, &path);
        }
    }
}

impl eframe::App for MdApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        for tab in &mut self.tabs {
            tab.check_external_changes();
        }
        if let Some(folder) = &mut self.folder {
            folder.refresh_if_changed();
        }
        self.handle_input(&ctx);
        self.advance_quit(&ctx);
        let diagram_theme = match ctx.theme() {
            Theme::Dark => crate::mermaid::Theme::Dark,
            Theme::Light => crate::mermaid::Theme::Light,
        };
        self.tab_mut().update_derived(diagram_theme);

        let panes_before = self.tab().panes;
        self.show_panels(ui);
        if self.prefs.sync_scroll {
            self.tab_mut().sync_scroll(&ctx, &panes_before);
        }
        self.handle_links(&ctx);
        self.show_overlays(&ctx);

        #[cfg(feature = "screenshot")]
        crate::screenshot::tick(&ctx);

        let now = ctx.input(|i| i.time);
        let tab = self.tab_mut();
        let sel = tab.editor_sel(&ctx);
        tab.history
            .observe(tab.doc.revision(), tab.doc.text(), sel, now);
        self.auto_save(&ctx);

        self.prefs.theme = ctx.options(|o| o.theme_preference);
        self.prefs.zoom = ctx.zoom_factor();
        crate::remote::set_enabled(&ctx, self.prefs.web_images);
        self.native.sync(&NativeUiState {
            mode: self.tab().mode,
            theme: self.prefs.theme,
            line_numbers: self.prefs.line_numbers,
            recent: &self.prefs.recent,
        });

        let title = self.tab().doc.window_title();
        if title != self.last_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    #[cfg(feature = "screenshot")]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        crate::screenshot::drag(raw_input);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // Window geometry is persisted by eframe itself.
        self.prefs.session = self.session();
        self.prefs.save(storage);
    }
}
