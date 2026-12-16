//! Rendering: sidebar, header, document panes, find card, dialogs.
//!
//! Layout: a full-height sidebar (documents, outline, folder, settings) on
//! the left; on the right a slim header (title, document menu, mode switch,
//! find and theme), the editor and/or preview, and a quiet status line.
//! Controls are frameless icons that only show a fill on hover; floating
//! things (find, dialogs, menus) are rounded cards with a soft shadow.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, Color32, Frame, Key, Layout, Margin, PointerButton, RichText, Sense,
    TextStyle, TextWrapMode, ThemePreference, Vec2, ViewportCommand, WidgetText, pos2,
    text::CCursor, vec2,
};
use egui_commonmark::CommonMarkViewer;
use egui_phosphor::regular as icon;

use super::find;
use super::keymap::hint;
use super::scroll::ScrollInfo;
use super::tab::Tab;
use super::{MdApp, Pending};
use crate::command::{Command, Mode};
use crate::folder::Node;
use crate::format::Fmt;
use crate::platform;
use crate::preview::{FrontMatter, Heading};
use crate::theme::{CARD_RADIUS, Palette, RADIUS};

/// Average adult silent reading speed, for the status line estimate.
const WORDS_PER_MINUTE: usize = 230;
/// Readable line length for the centered preview in View mode.
const PREVIEW_MAX_WIDTH: f32 = 760.0;
/// Height of the header and the sidebar's top row. On macOS the window
/// buttons sit in this strip, vertically centred.
const HEADER_HEIGHT: f32 = 32.0;
/// Room for the macOS window buttons at the left of the top strip.
const WINDOW_BUTTONS: f32 = if cfg!(target_os = "macos") { 72.0 } else { 0.0 };
const ICON_SIZE: f32 = 16.0;
const ROW_HEIGHT: f32 = 28.0;
/// Zoom levels offered in Settings (the shortcuts step by 10%).
const ZOOM_PRESETS: &[f32] = &[0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

impl MdApp {
    /// Sidebar, header, status line and the document panes.
    pub(super) fn show_panels(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = Palette::of(ui);
        if self.prefs.sidebar_open {
            egui::Panel::left("sidebar")
                .resizable(true)
                .default_size(260.0)
                .size_range(200.0..=440.0)
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(p.sidebar)
                        .inner_margin(Margin::symmetric(8, 0)),
                )
                .show(ui, |ui| self.sidebar(ui));
        }
        egui::Panel::top("header")
            .exact_size(HEADER_HEIGHT + 8.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("status")
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(14, 4)),
            )
            .show(ui, |ui| self.status_bar(ui));

        let options = EditorOptions {
            format_bar: self.prefs.show_format_bar,
            line_numbers: self.prefs.line_numbers,
        };
        let mut cmd = None;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg))
            .show(ui, |ui| {
                self.content_rect = ui.max_rect();
                self.banners(ui);
                let tab = self.tab_mut();
                match tab.mode {
                    Mode::View => preview(tab, ui, true),
                    Mode::Edit => cmd = editor_pane(tab, ui, options, true),
                    Mode::Split => {
                        let half = ui.available_width() / 2.0;
                        egui::Panel::left(("editor_panel", tab.id))
                            .resizable(true)
                            .default_size(half)
                            .size_range(240.0..=(ui.available_width() - 240.0).max(240.0))
                            .frame(Frame::new().fill(p.bg))
                            .show(ui, |ui| cmd = editor_pane(tab, ui, options, false));
                        preview(tab, ui, false);
                    }
                }
            });
        if let Some(cmd) = cmd {
            self.run(&ctx, cmd);
        }
    }

    /// Floating cards and dialogs drawn above the panels.
    pub(super) fn show_overlays(&mut self, ctx: &egui::Context) {
        self.find_card(ctx);
        self.settings_window(ctx);
        self.confirm_dialog(ctx);
        drop_overlay(ctx);
    }

    // ----- header ----------------------------------------------------------------

    fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        window_drag_area(ui, "header");
        let mut cmd = None;
        ui.horizontal_centered(|ui| {
            if !self.prefs.sidebar_open {
                ui.add_space(WINDOW_BUTTONS);
                if icon_button(
                    ui,
                    icon::SIDEBAR_SIMPLE,
                    "Show sidebar",
                    &ctx,
                    Command::ToggleSidebar,
                )
                .clicked()
                {
                    cmd = Some(Command::ToggleSidebar);
                }
            }

            let tab = self.tab();
            let title = ui.label(RichText::new(tab.doc.file_name()).strong());
            if let Some(path) = tab.doc.path() {
                title.on_hover_text(path.display().to_string());
            }
            if tab.doc.is_dirty() {
                unsaved_dot(ui).on_hover_text("Unsaved changes");
            }
            ui.menu_button(RichText::new(icon::DOTS_THREE).size(ICON_SIZE), |ui| {
                self.document_menu(ui, &mut cmd);
            })
            .response
            .on_hover_text("Document");

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (theme_icon, theme_tip) = if ui.visuals().dark_mode {
                    (icon::SUN, "Light mode")
                } else {
                    (icon::MOON, "Dark mode")
                };
                if icon_button(ui, theme_icon, theme_tip, &ctx, Command::ToggleTheme).clicked() {
                    cmd = Some(Command::ToggleTheme);
                }
                if icon_button(ui, icon::MAGNIFYING_GLASS, "Find", &ctx, Command::Find).clicked() {
                    cmd = Some(Command::Find);
                }
                ui.add_space(4.0);
                if let Some(mode) = mode_switch(ui, self.tab().mode, &ctx) {
                    cmd = Some(Command::SetMode(mode));
                }
            });
        });
        if let Some(c) = cmd {
            self.run(&ctx, c);
        }
    }

    /// File actions, behind the "⋯" next to the title.
    fn document_menu(&mut self, ui: &mut egui::Ui, cmd: &mut Option<Command>) {
        let ctx = ui.ctx().clone();
        let item =
            |ui: &mut egui::Ui, glyph: &str, label: &str, c: Command, out: &mut Option<Command>| {
                let text = format!("{glyph}  {label}");
                if ui
                    .add(egui::Button::new(text).shortcut_text(hint(&ctx, c)))
                    .clicked()
                {
                    *out = Some(c);
                    ui.close();
                }
            };
        item(ui, icon::FILE_PLUS, "New", Command::New, cmd);
        item(ui, icon::FOLDER_OPEN, "Open…", Command::Open, cmd);
        item(ui, icon::FOLDER, "Open Folder…", Command::OpenFolder, cmd);
        ui.add_enabled_ui(!self.prefs.recent.is_empty(), |ui| {
            ui.menu_button(
                format!("{}  Open Recent", icon::CLOCK_COUNTER_CLOCKWISE),
                |ui| {
                    for (i, path) in self.prefs.recent.iter().enumerate() {
                        if ui
                            .button(file_name(path))
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            *cmd = Some(Command::OpenRecent(i));
                        }
                    }
                    ui.separator();
                    if ui.button("Clear Menu").clicked() {
                        self.prefs.recent.clear();
                        platform::clear_recent();
                    }
                },
            );
        });
        ui.separator();
        item(ui, icon::FLOPPY_DISK, "Save", Command::Save, cmd);
        item(ui, icon::FLOPPY_DISK_BACK, "Save As…", Command::SaveAs, cmd);
        item(
            ui,
            icon::EXPORT,
            "Export as HTML…",
            Command::ExportHtml,
            cmd,
        );
        item(
            ui,
            icon::FILE_PDF,
            "Export as PDF…",
            Command::ExportPdf,
            cmd,
        );
        item(ui, icon::PRINTER, "Print…", Command::Print, cmd);
        ui.separator();
        item(ui, icon::MAGNIFYING_GLASS, "Find…", Command::Find, cmd);
        item(ui, icon::SWAP, "Find and Replace…", Command::Replace, cmd);
        ui.separator();
        item(ui, icon::X, "Close", Command::Close, cmd);
    }

    // ----- sidebar -------------------------------------------------------------------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut cmd = None;

        // Top strip: room for the window buttons, then actions on the right.
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), HEADER_HEIGHT + 8.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                window_drag_area(ui, "sidebar_top");
                if icon_button(
                    ui,
                    icon::SIDEBAR_SIMPLE,
                    "Hide sidebar",
                    &ctx,
                    Command::ToggleSidebar,
                )
                .clicked()
                {
                    cmd = Some(Command::ToggleSidebar);
                }
                if icon_button(ui, icon::NOTE_PENCIL, "New document", &ctx, Command::New).clicked()
                {
                    cmd = Some(Command::New);
                }
            },
        );

        egui::Panel::bottom("sidebar_footer")
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin::symmetric(0, 8)))
            .show(ui, |ui| {
                if row(ui, "Help", Some(icon::QUESTION), false, 0.0)
                    .on_hover_text(hint(&ctx, Command::Help))
                    .clicked()
                {
                    cmd = Some(Command::Help);
                }
                let open = self.settings_open;
                if row(ui, "Settings", Some(icon::GEAR_SIX), open, 0.0)
                    .on_hover_text(hint(&ctx, Command::Settings))
                    .clicked()
                {
                    if !open {
                        platform::recheck_markdown_default();
                    }
                    self.settings_open = !open;
                }
            });

        egui::ScrollArea::vertical()
            .id_salt("sidebar_scroll")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                self.documents_section(ui);
                self.outline_section(ui);
                if let Some(c) = self.files_section(ui) {
                    cmd = Some(c);
                }
            });

        if let Some(c) = cmd {
            self.run(&ctx, c);
        }
    }

    fn documents_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !section_header(ui, "Documents", &mut self.prefs.sections.documents) {
            return;
        }
        let (mut select, mut close) = (None, None);
        for (i, tab) in self.tabs.iter().enumerate() {
            let selected = i == self.active;
            let resp = row(ui, &tab.doc.file_name(), None, selected, 0.0);
            let resp = match tab.doc.path() {
                Some(p) => resp.on_hover_text(p.display().to_string()),
                None => resp,
            };
            if resp.clicked() {
                select = Some(i);
            }
            if resp.middle_clicked() {
                close = Some(tab.id);
            }
            // Trailing: close button on hover, otherwise the unsaved dot.
            let trailing = egui::Rect::from_center_size(
                resp.rect.right_center() - vec2(14.0, 0.0),
                Vec2::splat(20.0),
            );
            if ui.rect_contains_pointer(resp.rect) {
                let x = close_button(ui, trailing, egui::Id::unique(("close-doc", tab.id)));
                if x.on_hover_text(format!("Close ({})", hint(&ctx, Command::Close)))
                    .clicked()
                {
                    close = Some(tab.id);
                }
            } else if tab.doc.is_dirty() {
                let accent = Palette::of(ui).accent;
                ui.painter().circle_filled(trailing.center(), 3.5, accent);
            }
        }
        if let Some(i) = select {
            self.active = i;
        }
        if let Some(id) = close {
            self.request_close_tab(&ctx, id);
        }
    }

    fn outline_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(10.0);
        if !section_header(ui, "Outline", &mut self.prefs.sections.outline) {
            return;
        }
        let outline = self.tab().rendered().outline.clone();
        if outline.is_empty() {
            hint_text(ui, "No headings yet");
            return;
        }
        let min_level = outline.iter().map(|h| h.level).min().unwrap_or(1);
        let mut clicked: Option<Heading> = None;
        for heading in &outline {
            let indent = f32::from(heading.level - min_level) * 14.0;
            if row(ui, &heading.title, None, false, indent)
                .on_hover_text(&heading.title)
                .clicked()
            {
                clicked = Some(heading.clone());
            }
        }
        if let Some(heading) = clicked {
            self.tab_mut().jump_to(&ctx, &heading);
        }
    }

    fn files_section(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        ui.add_space(10.0);
        let title = self
            .folder
            .as_ref()
            .map_or_else(|| "Folder".to_owned(), super::Folder::name);
        if !section_header(ui, &title, &mut self.prefs.sections.files) {
            return None;
        }
        let Some(folder) = &self.folder else {
            return row(ui, "Open folder…", Some(icon::FOLDER_PLUS), false, 0.0)
                .on_hover_text(hint(ui.ctx(), Command::OpenFolder))
                .clicked()
                .then_some(Command::OpenFolder);
        };
        if folder.tree.is_empty() {
            hint_text(ui, "No markdown files here");
            return None;
        }
        let active = self.tab().doc.path().and_then(|p| p.canonicalize().ok());
        let clicked = file_tree(ui, &folder.tree, active.as_deref(), 0.0);
        if let Some(path) = clicked {
            let ctx = ui.ctx().clone();
            self.open_path(&ctx, &path);
        }
        None
    }

    // ----- status line -----------------------------------------------------------

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut parts = Vec::new();
        let tab = self.tab_mut();
        if tab.mode.shows_editor() {
            let (line, col) = line_col(tab.doc.text(), tab.editor_sel(&ctx).end);
            parts.push(format!("Ln {line}, Col {col}"));
        }
        let words = tab.word_count();
        parts.push(format!(
            "{words} {}",
            if words == 1 { "word" } else { "words" }
        ));
        if words > 0 {
            parts.push(format!("{} min read", words.div_ceil(WORDS_PER_MINUTE)));
        }
        if tab.doc.path().is_some() && !tab.doc.exists_on_disk() {
            parts.push("new file".to_owned());
        }
        if self.prefs.auto_save {
            parts.push("auto-save".to_owned());
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new(parts.join("  ·  ")).small().weak());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let zoom = (ctx.zoom_factor() * 100.0).round();
                if (zoom - 100.0).abs() > f32::EPSILON
                    && ui
                        .add(egui::Button::new(RichText::new(format!("{zoom}%")).small()))
                        .on_hover_text(format!("Reset zoom ({})", hint(&ctx, Command::ZoomReset)))
                        .clicked()
                {
                    ctx.set_zoom_factor(1.0);
                }
            });
        });
    }

    // ----- banners -----------------------------------------------------------------

    fn banners(&mut self, ui: &mut egui::Ui) {
        let p = Palette::of(ui);
        let banner =
            |ui: &mut egui::Ui, glyph: &str, color: Color32, add: &mut dyn FnMut(&mut egui::Ui)| {
                Frame::new()
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(RADIUS)
                    .inner_margin(Margin::symmetric(12, 8))
                    .outer_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(glyph).color(color).size(ICON_SIZE));
                            add(ui);
                        });
                    });
            };
        if let Some(err) = self.error.clone() {
            let mut dismiss = false;
            banner(
                ui,
                icon::WARNING_CIRCLE,
                ui.visuals().error_fg_color,
                &mut |ui| {
                    ui.label(&err);
                    dismiss = ui.button("Dismiss").clicked();
                },
            );
            if dismiss {
                self.error = None;
            }
        }
        if self.tab().conflict.is_some() {
            let (mut reload, mut keep) = (false, false);
            banner(ui, icon::WARNING, ui.visuals().warn_fg_color, &mut |ui| {
                ui.label("This file changed on disk while you have unsaved edits.");
                reload = ui.button("Reload from disk").clicked();
                keep = ui.button("Keep mine").clicked();
            });
            let ctx = ui.ctx().clone();
            let tab = self.tab_mut();
            if let Some(disk) = (reload || keep).then(|| tab.conflict.take()).flatten() {
                let sel = tab.editor_sel(&ctx);
                tab.doc.accept_disk(disk.clone());
                if reload {
                    // Undoable, like any other edit.
                    tab.apply_edit(
                        &ctx,
                        sel,
                        crate::format::Edit {
                            text: disk,
                            sel: 0..0,
                        },
                    );
                }
            }
        }
    }

    // ----- find card ---------------------------------------------------------------

    fn find_card(&mut self, ctx: &egui::Context) {
        if !self.tab().find.open || !self.content_rect.is_positive() {
            return;
        }
        let pos = self.content_rect.right_top() + vec2(-16.0, 8.0);
        egui::Area::new(egui::Id::unique("find_card"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                card(ui).show(ui, |ui| {
                    ui.set_width(400.0);
                    find_rows(self.tab_mut(), ui);
                });
            });
    }

    // ----- settings ---------------------------------------------------------------

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut cmd = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("settings"))
            .frame(card_frame(ctx).inner_margin(Margin::same(20)))
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Settings").strong().size(17.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new(icon::X).size(ICON_SIZE)))
                            .on_hover_text("Close  Esc")
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(8.0);

                settings_heading(ui, "Appearance");
                let mut pref = ctx.options(|o| o.theme_preference);
                settings_row(ui, "Theme", |ui| {
                    for (value, label) in [
                        (ThemePreference::Dark, "Dark"),
                        (ThemePreference::Light, "Light"),
                        (ThemePreference::System, "System"),
                    ] {
                        ui.selectable_value(&mut pref, value, label);
                    }
                });
                if pref != ctx.options(|o| o.theme_preference) {
                    cmd = Some(Command::SetTheme(pref));
                }
                // Presets, not a slider: zoom rescales the whole window, so
                // a slider would move away from the pointer mid-drag.
                settings_row(ui, "Zoom", |ui| {
                    let current = ctx.zoom_factor();
                    let percent = |z: f32| format!("{:.0}%", z * 100.0);
                    egui::ComboBox::from_id_salt("zoom")
                        .selected_text(percent(current))
                        .width(80.0)
                        .show_ui(ui, |ui| {
                            for &z in ZOOM_PRESETS {
                                let selected = (z - current).abs() < 0.01;
                                if ui.selectable_label(selected, percent(z)).clicked() {
                                    ctx.set_zoom_factor(z);
                                }
                            }
                        });
                });

                ui.add_space(10.0);
                settings_heading(ui, "Editor");
                toggle_row(
                    ui,
                    "Formatting toolbar",
                    None,
                    &mut self.prefs.show_format_bar,
                );
                toggle_row(ui, "Line numbers", None, &mut self.prefs.line_numbers);
                toggle_row(
                    ui,
                    "Smart lists",
                    Some("Enter continues a list; Tab indents it."),
                    &mut self.prefs.smart_lists,
                );
                toggle_row(
                    ui,
                    "Sync scrolling",
                    Some("Keep the editor and preview aligned in Split view."),
                    &mut self.prefs.sync_scroll,
                );

                ui.add_space(10.0);
                settings_heading(ui, "Files");
                toggle_row(
                    ui,
                    "Auto-save",
                    Some("Save a second after you stop typing."),
                    &mut self.prefs.auto_save,
                );
                toggle_row(
                    ui,
                    "Reopen last session",
                    Some("When md starts without a file or folder."),
                    &mut self.prefs.restore_session,
                );
                toggle_row(
                    ui,
                    "Web images",
                    Some("Show images from the internet, such as badges."),
                    &mut self.prefs.web_images,
                );
                default_app_row(ui);
            });
        if close || modal.should_close() {
            self.settings_open = false;
        }
        if let Some(cmd) = cmd {
            self.run(ctx, cmd);
        }
    }

    // ----- unsaved-changes dialog ------------------------------------------------------

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        #[derive(Clone, Copy)]
        enum Choice {
            Save,
            Discard,
            Cancel,
        }
        let Some(pending) = self.pending else {
            return;
        };
        let target = match pending {
            Pending::CloseTab(id) => self.tabs.iter().position(|t| t.id == id),
            Pending::Quit => self.tabs.iter().position(|t| t.doc.is_dirty()),
        };
        let Some(index) = target else {
            if matches!(pending, Pending::CloseTab(_)) {
                self.pending = None;
            }
            return;
        };
        // Show the document being asked about.
        self.active = index;
        let name = self.tabs[index].doc.file_name();
        let others = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, t)| *i != index && t.doc.is_dirty())
            .count();

        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved_changes"))
            .frame(card_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(
                    RichText::new(format!("Save changes to “{name}”?"))
                        .strong()
                        .size(16.0),
                );
                ui.add_space(4.0);
                ui.label(RichText::new("Your changes will be lost if you don't save them.").weak());
                if pending == Pending::Quit && others > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{others} other document{} also {} unsaved changes.",
                            if others == 1 { "" } else { "s" },
                            if others == 1 { "has" } else { "have" },
                        ))
                        .weak(),
                    );
                }
                ui.add_space(14.0);
                // Destructive option on the left; Cancel and the default
                // (Save) on the right, as in standard save dialogs.
                ui.horizontal(|ui| {
                    if secondary_button(ui, "Don't Save").clicked() {
                        choice = Some(Choice::Discard);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, "Save").clicked() {
                            choice = Some(Choice::Save);
                        }
                        if secondary_button(ui, "Cancel").clicked() {
                            choice = Some(Choice::Cancel);
                        }
                    });
                });
                ui.input(|i| {
                    if i.key_pressed(Key::Enter) {
                        choice = Some(Choice::Save);
                    } else if i.key_pressed(Key::Escape) {
                        choice = Some(Choice::Cancel);
                    } else if i.modifiers.command && i.key_pressed(Key::D) {
                        choice = Some(Choice::Discard); // Cmd+D: macOS convention
                    }
                });
            });

        let id = self.tabs[index].id;
        let closing_tab = matches!(pending, Pending::CloseTab(_));
        match choice {
            None => {}
            Some(Choice::Cancel) => self.pending = None,
            Some(Choice::Discard) => {
                if closing_tab {
                    self.pending = None;
                }
                self.close_tab(ctx, id);
            }
            Some(Choice::Save) => match self.tabs[index].save(ctx) {
                Ok(true) if closing_tab => {
                    self.pending = None;
                    self.close_tab(ctx, id);
                }
                // When quitting, `advance_quit` moves on to the next document.
                Ok(true) => {}
                Ok(false) => self.pending = None,
                Err(e) => {
                    self.error = Some(e);
                    self.pending = None;
                }
            },
        }
    }
}

// ----- building blocks --------------------------------------------------------------

/// Empty space here drags the window; a double-click zooms it.
fn window_drag_area(ui: &mut egui::Ui, salt: &str) {
    let resp = ui.interact(
        ui.max_rect(),
        ui.scope_id().with(salt),
        Sense::click_and_drag(),
    );
    if resp.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if resp.double_clicked() {
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
}

/// A frameless icon button with a tooltip naming it and its shortcut.
fn icon_button(
    ui: &mut egui::Ui,
    glyph: &str,
    label: &str,
    ctx: &egui::Context,
    cmd: Command,
) -> egui::Response {
    let shortcut = hint(ctx, cmd);
    let tip = if shortcut.is_empty() {
        label.to_owned()
    } else {
        format!("{label}  {shortcut}")
    };
    ui.add(egui::Button::new(RichText::new(glyph).size(ICON_SIZE)).min_size(Vec2::splat(28.0)))
        .on_hover_text(tip)
}

/// A small "×" drawn from strokes, so it sits exactly in the middle of
/// `rect` (a font glyph sits on the text baseline instead).
fn close_button(ui: &mut egui::Ui, rect: egui::Rect, id: egui::Id) -> egui::Response {
    let p = Palette::of(ui);
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
    let color = if resp.hovered() {
        ui.painter().rect_filled(rect, 5.0, p.hover);
        p.strong
    } else {
        p.muted
    };
    let c = rect.center();
    let arm = 4.0;
    let stroke = egui::Stroke::new(1.5, color);
    ui.painter()
        .line_segment([c - vec2(arm, arm), c + vec2(arm, arm)], stroke);
    ui.painter()
        .line_segment([c + vec2(-arm, arm), c + vec2(arm, -arm)], stroke);
    resp
}

/// View / Edit / Split as a compact segmented control.
fn mode_switch(ui: &mut egui::Ui, current: Mode, ctx: &egui::Context) -> Option<Mode> {
    let p = Palette::of(ui);
    let mut chosen = None;
    Frame::new()
        .fill(p.sidebar)
        .corner_radius(RADIUS)
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // Right-to-left layout: add in reverse.
            for (mode, glyph, label) in [
                (Mode::Split, icon::COLUMNS, "Split"),
                (Mode::Edit, icon::PENCIL_SIMPLE, "Edit"),
                (Mode::View, icon::EYE, "View"),
            ] {
                let selected = current == mode;
                let text = RichText::new(glyph).size(ICON_SIZE);
                let text = if selected { text.color(p.strong) } else { text };
                let resp = ui
                    .add(
                        egui::Button::selectable(selected, text)
                            .min_size(vec2(28.0, 20.0))
                            .fill(if selected {
                                p.card
                            } else {
                                Color32::TRANSPARENT
                            }),
                    )
                    .on_hover_text(format!("{label}  {}", hint(ctx, Command::SetMode(mode))));
                if resp.clicked() {
                    chosen = Some(mode);
                }
            }
        });
    chosen
}

/// A full-width sidebar row: rounded fill when selected or hovered.
fn row(
    ui: &mut egui::Ui,
    text: &str,
    glyph: Option<&str>,
    selected: bool,
    indent: f32,
) -> egui::Response {
    let p = Palette::of(ui);
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if selected {
            p.selected
        } else if resp.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, RADIUS, fill);
        let mut x = rect.left() + 10.0 + indent;
        if let Some(glyph) = glyph {
            ui.painter().text(
                pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                glyph,
                egui::FontId::proportional(ICON_SIZE - 1.0),
                p.muted,
            );
            x += 22.0;
        }
        let color = if selected { p.strong } else { p.fg };
        let galley = WidgetText::from(text).into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            (rect.right() - x - 26.0).max(10.0),
            TextStyle::Body,
        );
        let pos = pos2(x, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, color);
    }
    resp
}

/// A small, muted section title that folds its section. Returns whether
/// the section is open.
fn section_header(ui: &mut egui::Ui, title: &str, open: &mut bool) -> bool {
    let p = Palette::of(ui);
    let caret = if *open {
        icon::CARET_DOWN
    } else {
        icon::CARET_RIGHT
    };
    let text = RichText::new(format!("{title}  {caret}"))
        .small()
        .color(p.muted);
    let resp = ui.add(egui::Button::new(text).frame(false));
    if resp.clicked() {
        *open = !*open;
    }
    *open
}

fn hint_text(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(RichText::new(text).small().weak());
    });
}

fn settings_heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).small().weak());
    ui.add_space(2.0);
}

/// A label on the left, controls on the right.
fn settings_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

/// "Open Markdown files with md by default", where the OS lets md check
/// and change that (macOS 12+, running from md.app).
fn default_app_row(ui: &mut egui::Ui) {
    use platform::DefaultApp;
    let state = platform::markdown_default();
    if state == DefaultApp::Unavailable {
        return;
    }
    let description = match &state {
        DefaultApp::Yes => "Markdown files open in md.".to_owned(),
        DefaultApp::Failed(why) => why.clone(),
        _ => "Open Markdown files in md when you double-click them.".to_owned(),
    };
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label("Default app");
            ui.label(RichText::new(description).small().weak());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| match state {
            DefaultApp::Yes => {
                ui.label(RichText::new(icon::CHECK).size(ICON_SIZE).weak());
            }
            DefaultApp::Pending => {
                ui.spinner();
            }
            _ => {
                if secondary_button(ui, "Make default").clicked() {
                    platform::make_markdown_default();
                }
            }
        });
    });
}

/// A setting with an on/off switch, and an optional description below.
fn toggle_row(ui: &mut egui::Ui, label: &str, description: Option<&str>, on: &mut bool) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(label);
            if let Some(d) = description {
                ui.label(RichText::new(d).small().weak());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            toggle(ui, on, label);
        });
    });
}

/// An iOS-style switch.
fn toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    let p = Palette::of(ui);
    let size = vec2(34.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    // Announced to screen readers as a switch with its setting's name.
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *on, label)
    });
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let off_fill = p
            .muted
            .gamma_multiply(if resp.hovered() { 0.6 } else { 0.45 });
        let fill = egui::lerp(egui::Rgba::from(off_fill)..=egui::Rgba::from(p.accent), t);
        let radius = rect.height() / 2.0;
        ui.painter().rect_filled(rect, radius, Color32::from(fill));
        let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
        ui.painter()
            .circle_filled(pos2(knob_x, rect.center().y), radius - 2.5, Color32::WHITE);
    }
    resp
}

fn unsaved_dot(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 3.5, Palette::of(ui).accent);
    resp
}

fn card_frame(ctx: &egui::Context) -> Frame {
    let style = ctx.global_style();
    Frame::new()
        .fill(style.visuals.window_fill)
        .stroke(style.visuals.window_stroke)
        .corner_radius(CARD_RADIUS)
        .shadow(style.visuals.window_shadow)
        .inner_margin(Margin::same(14))
}

fn card(ui: &egui::Ui) -> Frame {
    card_frame(ui.ctx()).inner_margin(Margin::symmetric(10, 8))
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = Palette::of(ui);
    ui.add(
        egui::Button::new(RichText::new(text).color(p.bg))
            .fill(p.strong)
            .min_size(vec2(72.0, 28.0)),
    )
}

fn secondary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = Palette::of(ui);
    ui.add(
        egui::Button::new(text)
            .stroke(egui::Stroke::new(1.0, p.border))
            .min_size(vec2(72.0, 28.0)),
    )
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Folder tree rows; returns the file clicked.
fn file_tree(
    ui: &mut egui::Ui,
    nodes: &[Node],
    active: Option<&Path>,
    indent: f32,
) -> Option<PathBuf> {
    let mut clicked = None;
    for node in nodes {
        match node {
            Node::Dir {
                name,
                path,
                children,
            } => {
                let id = ui.scope_id().with(("dir", path));
                let default_open = active.is_some_and(|a| a.starts_with(path));
                let mut open = ui.data_mut(|d| *d.get_temp_mut_or(id, default_open));
                let caret = if open {
                    icon::CARET_DOWN
                } else {
                    icon::CARET_RIGHT
                };
                if row(ui, name, Some(caret), false, indent).clicked() {
                    open = !open;
                    ui.data_mut(|d| d.insert_temp(id, open));
                }
                if open && let Some(p) = file_tree(ui, children, active, indent + 14.0) {
                    clicked = Some(p);
                }
            }
            Node::File { name, path } => {
                let is_active = active == Some(path.as_path());
                if row(ui, name, Some(icon::FILE_TEXT), is_active, indent)
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    clicked = Some(path.clone());
                }
            }
        }
    }
    clicked
}

// ----- editor ------------------------------------------------------------------------

/// Which optional parts of the editor are shown.
#[derive(Clone, Copy)]
struct EditorOptions {
    format_bar: bool,
    line_numbers: bool,
}

/// The editor with its formatting toolbar. Returns a toolbar command.
fn editor_pane(
    tab: &mut Tab,
    ui: &mut egui::Ui,
    options: EditorOptions,
    roomy: bool,
) -> Option<Command> {
    let cmd = if options.format_bar {
        let cmd = format_bar(tab, ui);
        let p = Palette::of(ui);
        let y = ui.cursor().top();
        ui.painter()
            .hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, p.border));
        cmd
    } else {
        None
    };
    editor(tab, ui, roomy, options.line_numbers);
    cmd
}

/// One item in the formatting toolbar.
#[derive(Clone, Copy)]
enum Tool {
    Command(&'static str, &'static str, Command),
    Heading,
    Gap,
}

const TOOLS: &[Tool] = &[
    Tool::Command(icon::ARROW_COUNTER_CLOCKWISE, "Undo", Command::Undo),
    Tool::Command(icon::ARROW_CLOCKWISE, "Redo", Command::Redo),
    Tool::Gap,
    Tool::Heading,
    Tool::Gap,
    Tool::Command(icon::TEXT_B, "Bold", Command::Format(Fmt::Bold)),
    Tool::Command(icon::TEXT_ITALIC, "Italic", Command::Format(Fmt::Italic)),
    Tool::Command(
        icon::TEXT_STRIKETHROUGH,
        "Strikethrough",
        Command::Format(Fmt::Strike),
    ),
    Tool::Command(icon::CODE, "Inline code", Command::Format(Fmt::Code)),
    Tool::Gap,
    Tool::Command(icon::LINK, "Link", Command::Format(Fmt::Link)),
    Tool::Command(icon::IMAGE, "Image", Command::Format(Fmt::Image)),
    Tool::Gap,
    Tool::Command(
        icon::LIST_BULLETS,
        "Bulleted list",
        Command::Format(Fmt::BulletList),
    ),
    Tool::Command(
        icon::LIST_NUMBERS,
        "Numbered list",
        Command::Format(Fmt::NumberedList),
    ),
    Tool::Command(
        icon::CHECK_SQUARE,
        "Task list",
        Command::Format(Fmt::TaskList),
    ),
    Tool::Command(icon::QUOTES, "Quote", Command::Format(Fmt::Quote)),
    Tool::Gap,
    Tool::Command(
        icon::CODE_BLOCK,
        "Code block",
        Command::Format(Fmt::CodeBlock),
    ),
    Tool::Command(icon::TABLE, "Table", Command::Format(Fmt::Table)),
    Tool::Command(icon::MINUS, "Horizontal rule", Command::Format(Fmt::Rule)),
    Tool::Command(
        icon::TEXT_SUPERSCRIPT,
        "Footnote",
        Command::Format(Fmt::Footnote),
    ),
];

const TOOL_WIDTH: f32 = 30.0;
const HEADING_TOOL_WIDTH: f32 = 46.0;
const TOOL_GAP: f32 = 8.0;

/// Formatting icons above the editor, on one line. Tools that don't fit go
/// into a "⋯" overflow menu.
fn format_bar(tab: &Tab, ui: &mut egui::Ui) -> Option<Command> {
    let ctx = ui.ctx().clone();
    let mut cmd = None;
    let tip = |label: &str, c: Command| match hint(&ctx, c) {
        h if h.is_empty() => label.to_owned(),
        h => format!("{label}  {h}"),
    };
    let enabled = |c: Command| match c {
        Command::Undo => tab.history.can_undo(),
        Command::Redo => tab.history.can_redo(),
        _ => true,
    };
    let heading_menu = |ui: &mut egui::Ui, cmd: &mut Option<Command>| {
        for (level, size) in [
            (1, 22.0),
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
                *cmd = Some(Command::Format(Fmt::Heading(level)));
            }
        }
        ui.separator();
        if ui.button("Paragraph").clicked() {
            *cmd = Some(Command::Format(Fmt::Heading(0)));
        }
    };
    Frame::new()
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                // Leave room for the overflow button.
                let budget = ui.available_width() - TOOL_WIDTH - TOOL_GAP;
                let mut used = 0.0;
                let mut overflow_from = TOOLS.len();
                for (i, tool) in TOOLS.iter().enumerate() {
                    let width = match tool {
                        Tool::Command(..) => TOOL_WIDTH,
                        Tool::Heading => HEADING_TOOL_WIDTH,
                        Tool::Gap => TOOL_GAP,
                    };
                    if used + width > budget {
                        overflow_from = i;
                        break;
                    }
                    used += width;
                    match *tool {
                        Tool::Command(glyph, label, c) => {
                            let button = egui::Button::new(RichText::new(glyph).size(ICON_SIZE))
                                .min_size(Vec2::splat(28.0));
                            if ui
                                .add_enabled(enabled(c), button)
                                .on_hover_text(tip(label, c))
                                .clicked()
                            {
                                cmd = Some(c);
                            }
                        }
                        Tool::Heading => {
                            let text =
                                RichText::new(format!("{} {}", icon::TEXT_H, icon::CARET_DOWN))
                                    .size(ICON_SIZE);
                            ui.menu_button(text, |ui| heading_menu(ui, &mut cmd))
                                .response
                                .on_hover_text("Heading");
                        }
                        Tool::Gap => ui.add_space(TOOL_GAP),
                    }
                }
                let rest: Vec<Tool> = TOOLS[overflow_from..]
                    .iter()
                    .copied()
                    .filter(|t| !matches!(t, Tool::Gap))
                    .collect();
                if !rest.is_empty() {
                    ui.add_space(TOOL_GAP);
                    ui.menu_button(RichText::new(icon::DOTS_THREE).size(ICON_SIZE), |ui| {
                        for tool in rest {
                            match tool {
                                Tool::Command(glyph, label, c) => {
                                    let button = egui::Button::new(format!("{glyph}  {label}"))
                                        .shortcut_text(hint(&ctx, c));
                                    if ui.add_enabled(enabled(c), button).clicked() {
                                        cmd = Some(c);
                                        ui.close();
                                    }
                                }
                                Tool::Heading => {
                                    ui.menu_button(format!("{}  Heading", icon::TEXT_H), |ui| {
                                        heading_menu(ui, &mut cmd);
                                    });
                                }
                                Tool::Gap => {}
                            }
                        }
                    })
                    .response
                    .on_hover_text("More formatting");
                }
            });
        });
    cmd
}

fn editor(tab: &mut Tab, ui: &mut egui::Ui, roomy: bool, line_numbers: bool) {
    let focus = std::mem::take(&mut tab.focus_editor);
    let jump = tab.editor_jump.take();
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("editor_scroll", tab.id))
        .auto_shrink(false);
    if let Some(y) = tab.scroll_editor_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    let (doc, find) = (&mut tab.doc, &mut tab.find);
    let id = tab.id;
    let mut margin = if roomy {
        Margin::symmetric(32, 16)
    } else {
        Margin::symmetric(16, 12)
    };
    let out = area.show(ui, |ui| {
        crate::theme::editor_text(ui);
        // Line numbers go in a gutter that replaces most of the left margin.
        let gutter = line_numbers.then(|| gutter_width(ui, doc.text()));
        if let Some(width) = gutter {
            margin.left = i8::try_from((width + 8.0).round() as i32).unwrap_or(i8::MAX);
        }
        Frame::new()
            .inner_margin(margin)
            .show(ui, |ui| {
                let rows = (ui.available_height() / ui.text_style_height(&TextStyle::Monospace))
                    .floor()
                    .max(1.0) as usize;
                let out = egui::TextEdit::multiline(doc)
                    .id_salt(("editor", id))
                    .font(TextStyle::Monospace)
                    .code_editor()
                    .frame(Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .lock_focus(true)
                    .show(ui);
                if focus {
                    out.response.request_focus();
                }
                if let Some(caret) = jump {
                    let rect = out
                        .galley
                        .pos_from_cursor(CCursor::new(caret))
                        .translate(out.galley_pos.to_vec2());
                    ui.scroll_to_rect(rect, Some(Align::TOP));
                }
                if find.open {
                    highlight_matches(ui, &out, doc.text(), find);
                }
                if gutter.is_some() {
                    paint_line_numbers(ui, &out);
                }
                out.response.id
            })
            .inner
    });
    tab.editor_id = Some(out.inner);
    tab.panes.editor = ScrollInfo::from_output(&out);
}

/// Space for the widest line number plus a little padding.
fn gutter_width(ui: &egui::Ui, text: &str) -> f32 {
    let lines = text.bytes().filter(|&b| b == b'\n').count() + 1;
    let digits = lines.to_string().len().max(2);
    let font = TextStyle::Monospace.resolve(ui.style());
    let sample = ui
        .painter()
        .layout_no_wrap("0".repeat(digits), font, Color32::PLACEHOLDER);
    sample.size().x + 8.0
}

/// Number each line to the left of the editor. A line that wraps is
/// numbered once, on its first row; the caret's line is highlighted.
fn paint_line_numbers(ui: &egui::Ui, out: &egui::text_edit::TextEditOutput) {
    let p = Palette::of(ui);
    let font = TextStyle::Monospace.resolve(ui.style());
    let rows: Vec<(usize, bool)> = out
        .galley
        .rows
        .iter()
        .map(|r| (r.char_count_including_newline().0, r.ends_with_newline))
        .collect();
    let caret = out
        .response
        .has_focus()
        .then_some(out.cursor_range)
        .flatten()
        .map(|r| r.primary.index.0);
    let (numbers, caret_line) = number_rows(&rows, caret);
    let right = out.galley_pos.x - 12.0;
    for (row, number) in out.galley.rows.iter().zip(numbers) {
        let Some(line) = number else { continue };
        let color = if caret_line == Some(line) {
            p.fg
        } else {
            p.muted.gamma_multiply(0.7)
        };
        ui.painter().text(
            pos2(right, out.galley_pos.y + row.min_y()),
            Align2::RIGHT_TOP,
            line.to_string(),
            font.clone(),
            color,
        );
    }
}

/// For galley rows given as `(chars including newline, ends with newline)`:
/// the line number each row starts (`None` for a wrapped continuation), and
/// the line holding character index `caret`.
fn number_rows(
    rows: &[(usize, bool)],
    caret: Option<usize>,
) -> (Vec<Option<usize>>, Option<usize>) {
    let mut numbers = Vec::with_capacity(rows.len());
    let mut caret_line = None;
    let (mut line, mut starts_line, mut chars) = (1, true, 0);
    for &(count, ends_with_newline) in rows {
        numbers.push(starts_line.then_some(line));
        if let Some(c) = caret {
            // The last row also owns the position just past its end.
            let inside = c < chars + count || (!ends_with_newline && c == chars + count);
            if caret_line.is_none() && inside {
                caret_line = Some(line);
            }
        }
        chars += count;
        starts_line = ends_with_newline;
        if ends_with_newline {
            line += 1;
        }
    }
    (numbers, caret_line)
}

// ----- preview -----------------------------------------------------------------------

fn preview(tab: &mut Tab, ui: &mut egui::Ui, centered: bool) {
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("preview_scroll", tab.id))
        .auto_shrink(false);
    if let Some(y) = tab.scroll_preview_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    let id = tab.preview_id;
    let mode = tab.mode;
    let tab_id = tab.id;
    // Relative image paths resolve against the document's folder.
    let image_base = tab.base_dir().map_or_else(
        || "file://".to_owned(),
        |dir| format!("file://{}/", dir.display()),
    );
    let (cache, rendered) = tab.preview_parts();
    let out = area.show(ui, |ui| {
        let gutter = if centered { 32.0 } else { 24.0 };
        let avail = ui.available_width() - 2.0 * gutter;
        let width = if centered {
            avail.min(PREVIEW_MAX_WIDTH)
        } else {
            avail
        };
        ui.add_space(if centered { 24.0 } else { 12.0 });
        ui.horizontal_top(|ui| {
            ui.add_space(gutter + ((avail - width) / 2.0).max(0.0));
            ui.vertical(|ui| {
                ui.set_width(width);
                crate::theme::document_text(ui);
                if let Some(fm) = &rendered.front_matter {
                    front_matter(ui, fm, tab_id);
                }
                if rendered.text.trim().is_empty() {
                    if rendered.front_matter.is_none() {
                        empty_state(ui, mode);
                    }
                } else {
                    let palette = Palette::of(ui);
                    CommonMarkViewer::new()
                        // Neutral syntax themes that sit well on the warm palette.
                        .syntax_theme_dark("base16-eighties.dark")
                        .syntax_theme_light("InspiredGitHub")
                        .enable_scroll_to_heading(true)
                        .search_match_color(palette.find_match)
                        .search_active_match_color(palette.find_active)
                        .default_implicit_uri_scheme(image_base.as_str())
                        .max_image_width(Some(width as usize))
                        .show_with_id(id, ui, cache, &rendered.text);
                }
                ui.add_space(32.0);
            });
        });
        if !rendered.text.trim().is_empty() {
            cache.apply_pending_scroll_delta(&id, ui);
            let user_scrolled = ui.input(|i| i.smooth_scroll_delta != Vec2::ZERO);
            cache.sync_active_match(&id, user_scrolled);
        }
    });
    tab.panes.preview = ScrollInfo::from_output(&out);
}

/// Front matter as a small key/value table above the document.
fn front_matter(ui: &mut egui::Ui, fm: &FrontMatter, tab_id: u64) {
    let p = Palette::of(ui);
    Frame::new()
        .fill(p.code_bg)
        .corner_radius(RADIUS)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new(("front_matter_grid", tab_id))
                .num_columns(2)
                .spacing([20.0, 4.0])
                .show(ui, |ui| {
                    for (key, value) in &fm.entries {
                        ui.label(RichText::new(key).small().color(p.muted));
                        ui.add(egui::Label::new(RichText::new(value).small()).wrap());
                        ui.end_row();
                    }
                });
        });
    ui.add_space(12.0);
}

/// Paint find matches over the editor text, scrolling to the active one.
fn highlight_matches(
    ui: &mut egui::Ui,
    out: &egui::text_edit::TextEditOutput,
    text: &str,
    find: &mut find::Find,
) {
    if find.matches().is_empty() {
        return;
    }
    let palette = Palette::of(ui);
    let (fill, active_fill) = (palette.find_match, palette.find_active);
    let galley = &out.galley;
    let origin = out.galley_pos.to_vec2();
    let painter = ui.painter_at(out.text_clip_rect);
    let scroll = std::mem::take(&mut find.scroll_editor);
    for (i, r) in find::byte_to_char_ranges(text, find.matches())
        .into_iter()
        .enumerate()
    {
        let a = galley.pos_from_cursor(CCursor::new(r.start));
        let b = galley.pos_from_cursor(CCursor::new(r.end));
        let active = i == find.active();
        let rects = if (a.min.y - b.min.y).abs() < 1.0 {
            vec![egui::Rect::from_min_max(a.min, pos2(b.min.x, a.max.y))]
        } else {
            // The match wraps onto the next row.
            vec![
                egui::Rect::from_min_max(a.min, pos2(galley.rect.max.x, a.max.y)),
                egui::Rect::from_min_max(pos2(0.0, b.min.y), b.max),
            ]
        };
        for rect in rects {
            let rect = rect.translate(origin);
            painter.rect_filled(rect, 2.0, if active { active_fill } else { fill });
            if active && scroll {
                ui.scroll_to_rect(rect, Some(Align::Center));
            }
        }
    }
}

// ----- find rows ---------------------------------------------------------------------

/// The contents of the floating find card.
fn find_rows(tab: &mut Tab, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let p = Palette::of(ui);
    let (count, active) = if tab.mode.shows_editor() {
        (tab.find.matches().len(), Some(tab.find.active()))
    } else {
        (
            tab.md_cache.search_ranges(&tab.preview_id).len(),
            tab.md_cache.active_match(&tab.preview_id),
        )
    };
    let mut step = 0isize;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(icon::MAGNIFYING_GLASS)
                .size(ICON_SIZE)
                .color(p.muted),
        );
        let resp = ui.add(
            egui::TextEdit::singleline(&mut tab.find.query)
                .id_salt(("find_query", tab.id))
                .hint_text("Find")
                .frame(Frame::NONE)
                .align(Align2::LEFT_CENTER)
                .desired_width(170.0),
        );
        if std::mem::take(&mut tab.find.focus) {
            resp.request_focus();
        }
        if resp.changed() {
            tab.find.scroll_editor = true;
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            step = if ui.input(|i| i.modifiers.shift) {
                -1
            } else {
                1
            };
            resp.request_focus();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let small_icon = |ui: &mut egui::Ui, glyph: &str| {
                ui.add(
                    egui::Button::new(RichText::new(glyph).size(14.0)).min_size(Vec2::splat(24.0)),
                )
            };
            if small_icon(ui, icon::X)
                .on_hover_text("Close  Esc")
                .clicked()
                || ui.input(|i| i.key_pressed(Key::Escape))
            {
                tab.find.close();
                tab.focus_editor = tab.mode.shows_editor();
            }
            if tab.mode.shows_editor() {
                let on = tab.find.replace_open;
                let text = RichText::new(icon::SWAP).size(14.0);
                if ui
                    .add(egui::Button::selectable(on, text).min_size(Vec2::splat(24.0)))
                    .on_hover_text(format!("Replace  {}", hint(&ctx, Command::Replace)))
                    .clicked()
                {
                    tab.find.replace_open = !on;
                }
            }
            if small_icon(ui, icon::CARET_DOWN)
                .on_hover_text(format!("Next  {}", hint(&ctx, Command::FindNext)))
                .clicked()
            {
                step = 1;
            }
            if small_icon(ui, icon::CARET_UP)
                .on_hover_text(format!("Previous  {}", hint(&ctx, Command::FindPrev)))
                .clicked()
            {
                step = -1;
            }
            let summary = match (count, active) {
                (0, _) if tab.find.query.is_empty() => String::new(),
                (0, _) => "No results".to_owned(),
                (n, Some(a)) => format!("{} of {n}", a + 1),
                (n, None) => format!("{n}"),
            };
            ui.label(RichText::new(summary).small().weak());
        });
    });

    let mut replace = None;
    if tab.find.replace_open && tab.mode.shows_editor() {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::SWAP).size(ICON_SIZE).color(p.muted));
            let resp = ui.add(
                egui::TextEdit::singleline(&mut tab.find.replacement)
                    .id_salt(("find_replacement", tab.id))
                    .hint_text("Replace")
                    .frame(Frame::NONE)
                    .align(Align2::LEFT_CENTER)
                    .desired_width(170.0),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                replace = Some(false);
                resp.request_focus();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let any = !tab.find.matches().is_empty();
                if ui
                    .add_enabled(any, egui::Button::new(RichText::new("All").small()))
                    .clicked()
                {
                    replace = Some(true);
                }
                if ui
                    .add_enabled(any, egui::Button::new(RichText::new("Replace").small()))
                    .clicked()
                {
                    replace = Some(false);
                }
                if let Some(status) = &tab.find.status {
                    ui.label(RichText::new(status).small().weak());
                }
            });
        });
    }
    match replace {
        Some(false) => tab.replace_one(&ctx),
        Some(true) => tab.replace_all(&ctx),
        None => {}
    }
    if step != 0 {
        tab.find_step(step);
    }
}

// ----- misc --------------------------------------------------------------------------

/// Helpful first-run content instead of a blank preview.
fn empty_state(ui: &mut egui::Ui, mode: Mode) {
    let ctx = ui.ctx().clone();
    let p = Palette::of(ui);
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icon::NOTE_PENCIL).size(36.0).color(p.muted));
        ui.add_space(8.0);
        ui.label(RichText::new("Nothing here yet").heading().color(p.strong));
        ui.add_space(4.0);
        if mode.shows_editor() {
            ui.label(
                RichText::new("Start typing Markdown — the preview updates as you go.").weak(),
            );
        } else {
            ui.label(
                RichText::new(format!(
                    "Switch to Edit ({}) or Split ({}) to start writing.",
                    hint(&ctx, Command::SetMode(Mode::Edit)),
                    hint(&ctx, Command::SetMode(Mode::Split)),
                ))
                .weak(),
            );
        }
        ui.label(
            RichText::new(format!(
                "Open a file with {} or a folder with {}, or drop one here.",
                hint(&ctx, Command::Open),
                hint(&ctx, Command::OpenFolder),
            ))
            .weak(),
        );
    });
}

/// Overlay shown while files are dragged over the window.
fn drop_overlay(ctx: &egui::Context) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("drop_overlay"),
    ));
    let style = ctx.global_style();
    let v = &style.visuals;
    painter.rect_filled(rect, 0.0, v.panel_fill.gamma_multiply(0.92));
    painter.rect_stroke(
        rect.shrink(16.0),
        CARD_RADIUS,
        egui::Stroke::new(2.0, v.text_cursor.stroke.color),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("{}  Drop to open", icon::FILE_ARROW_DOWN),
        egui::FontId::proportional(22.0),
        v.strong_text_color(),
    );
}

/// 1-based line and column of a char index.
fn line_col(text: &str, caret: usize) -> (usize, usize) {
    text.chars().take(caret).fold((1, 1), |(line, col), c| {
        if c == '\n' {
            (line + 1, 1)
        } else {
            (line, col + 1)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_lines_not_wrapped_rows() {
        // "ab\n" | "cdef" wrapped as "cd" + "ef\n" | "" (empty last line)
        let rows = [(3, true), (2, false), (3, true), (0, false)];
        let (numbers, _) = number_rows(&rows, None);
        assert_eq!(numbers, [Some(1), Some(2), None, Some(3)]);
    }

    #[test]
    fn finds_the_caret_line() {
        let rows = [(3, true), (2, false), (3, true), (0, false)];
        assert_eq!(number_rows(&rows, Some(0)).1, Some(1));
        assert_eq!(number_rows(&rows, Some(2)).1, Some(1), "end of line 1");
        assert_eq!(number_rows(&rows, Some(3)).1, Some(2));
        assert_eq!(number_rows(&rows, Some(6)).1, Some(2), "wrapped part");
        assert_eq!(
            number_rows(&rows, Some(8)).1,
            Some(3),
            "after the final newline"
        );
        // Single line without a newline: the caret at the very end.
        assert_eq!(number_rows(&[(4, false)], Some(4)).1, Some(1));
    }

    #[test]
    fn line_col_counts_from_one() {
        assert_eq!(line_col("ab\ncd", 0), (1, 1));
        assert_eq!(line_col("ab\ncd", 4), (2, 2));
    }
}
