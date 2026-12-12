//! Rendering: panels, bars, editor, preview, dialogs and overlays.

use eframe::egui::{self, Color32, Key, RichText, TextStyle, ThemePreference, text::CCursor};
use egui_commonmark::CommonMarkViewer;

use super::keymap::hint;
use super::prefs::ZOOM_RANGE;
use super::scroll::ScrollInfo;
use super::{MdApp, find};
use crate::command::{Command, Mode};
use crate::format::Fmt;
use crate::platform;

/// Average adult silent reading speed, for the status bar estimate.
const WORDS_PER_MINUTE: usize = 230;
/// Readable line length for the centered preview in View mode.
const PREVIEW_MAX_WIDTH: f32 = 820.0;

impl MdApp {
    /// Toolbars, status bar, and the editor/preview for the current mode.
    pub(super) fn show_panels(&mut self, ui: &mut egui::Ui) {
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
    }

    /// Windows and overlays drawn above the panels.
    pub(super) fn show_overlays(&mut self, ctx: &egui::Context) {
        self.settings_window(ctx);
        self.confirm_dialog(ctx);
        drop_overlay(ctx);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut cmd = None;
        let item = |ui: &mut egui::Ui, label: &str, c: Command, out: &mut Option<Command>| {
            if ui
                .add(egui::Button::new(label).shortcut_text(hint(&ctx, c)))
                .clicked()
            {
                *out = Some(c);
            }
        };
        ui.horizontal(|ui| {
            ui.menu_button("File", |ui| {
                item(ui, "New", Command::New, &mut cmd);
                item(ui, "Open…", Command::Open, &mut cmd);
                ui.add_enabled_ui(!self.prefs.recent.is_empty(), |ui| {
                    ui.menu_button("Open Recent", |ui| {
                        for (i, path) in self.prefs.recent.iter().enumerate() {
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
                            self.prefs.recent.clear();
                            platform::clear_recent();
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
                .on_hover_text(hint(&ctx, Command::Settings))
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
                    .on_hover_text(hint(&ctx, Command::SetMode(mode)))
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
                if let Some(p) = self.doc.path() {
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
        if !self.mode.shows_editor() || !self.prefs.show_format_bar {
            return;
        }
        let ctx = ui.ctx().clone();
        let mut cmd = None;
        let tip = |label: &str, c: Command| match hint(&ctx, c) {
            h if h.is_empty() => label.to_owned(),
            h => format!("{label} ({h})"),
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (enabled, glyph, label, c) in [
                (self.history.can_undo(), "⟲", "Undo", Command::Undo),
                (self.history.can_redo(), "⟳", "Redo", Command::Redo),
            ] {
                if ui
                    .add_enabled(enabled, egui::Button::new(glyph))
                    .on_hover_text(tip(label, c))
                    .clicked()
                {
                    cmd = Some(c);
                }
            }
            ui.separator();
            ui.menu_button("¶ Heading", |ui| {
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
                        cmd = Some(Command::Format(Fmt::Heading(level)));
                    }
                }
                ui.separator();
                if ui.button("Paragraph").clicked() {
                    cmd = Some(Command::Format(Fmt::Heading(0)));
                }
            })
            .response
            .on_hover_text("Heading level");
            ui.separator();
            let groups: [&[(Fmt, RichText)]; 4] = [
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
            for (g, group) in groups.iter().enumerate() {
                if g > 0 {
                    ui.separator();
                }
                for (fmt, glyph) in *group {
                    let c = Command::Format(*fmt);
                    if ui
                        .button(glyph.clone())
                        .on_hover_text(tip(fmt.label(), c))
                        .clicked()
                    {
                        cmd = Some(c);
                    }
                }
            }
        });
        if let Some(c) = cmd {
            self.run(&ctx, c);
        }
    }

    fn find_bar(&mut self, ui: &mut egui::Ui) {
        if !self.find.open {
            return;
        }
        let ctx = ui.ctx().clone();
        let (count, active) = if self.mode.shows_editor() {
            (self.find.matches().len(), Some(self.find.active()))
        } else {
            (
                self.md_cache.search_ranges(&self.preview_id).len(),
                self.md_cache.active_match(&self.preview_id),
            )
        };
        let mut step = 0isize;
        let label_width = ui.horizontal(|ui| {
            let label = ui.label("Find");
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.find.query)
                    .id_salt("find_query")
                    .hint_text("Search…")
                    .desired_width(240.0),
            );
            if std::mem::take(&mut self.find.focus) {
                resp.request_focus();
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
            let summary = match (count, active) {
                (0, _) if self.find.query.is_empty() => String::new(),
                (0, _) => "No matches".to_owned(),
                (n, Some(a)) => format!("{} of {n}", a + 1),
                (n, None) => format!("{n} matches"),
            };
            ui.weak(summary);
            if ui.small_button("Previous").clicked() {
                step = -1;
            }
            if ui.small_button("Next").clicked() {
                step = 1;
            }
            if self.mode.shows_editor() {
                ui.toggle_value(&mut self.find.replace_open, "Replace")
                    .on_hover_text(hint(&ctx, Command::Replace));
            }
            if ui.small_button("Done").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                self.find.close();
                self.focus_editor = self.mode.shows_editor();
            }
            label.rect.width()
        });

        let mut replace = None;
        if self.find.replace_open && self.mode.shows_editor() {
            ui.horizontal(|ui| {
                // Line the field up with the find field above.
                ui.add_space(label_width.inner + ui.spacing().item_spacing.x);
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
                let any = !self.find.matches().is_empty();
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
            Some(false) => self.replace_one(&ctx),
            Some(true) => self.replace_all(&ctx),
            None => {}
        }
        if step != 0 {
            self.find_step(step);
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut parts = Vec::new();
        if self.mode.shows_editor() {
            let (line, col) = line_col(self.doc.text(), self.editor_sel(&ctx).end);
            parts.push(format!("Ln {line}, Col {col}"));
        }
        let words = self.word_count();
        parts.push(format!(
            "{words} {}",
            if words == 1 { "word" } else { "words" }
        ));
        if words > 0 {
            parts.push(format!("{} min read", words.div_ceil(WORDS_PER_MINUTE)));
        }
        if self.doc.path().is_some() && !self.doc.exists_on_disk() {
            parts.push("new file, not saved yet".to_owned());
        }

        ui.horizontal(|ui| {
            ui.weak(parts.join(" · "));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let zoom = (ctx.zoom_factor() * 100.0).round();
                if (zoom - 100.0).abs() > f32::EPSILON
                    && ui
                        .small_button(format!("{zoom}%"))
                        .on_hover_text(format!("Reset zoom ({})", hint(&ctx, Command::ZoomReset)))
                        .clicked()
                {
                    ctx.set_zoom_factor(1.0);
                }
                ui.weak(format!(
                    "{} find · {} save",
                    hint(&ctx, Command::Find),
                    hint(&ctx, Command::Save),
                ));
            });
        });
    }

    fn banners(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.error {
            let mut dismiss = false;
            ui.horizontal(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, err);
                dismiss = ui.small_button("Dismiss").clicked();
            });
            if dismiss {
                self.error = None;
            }
        }
        if self.conflict.is_some() {
            let (mut reload, mut keep) = (false, false);
            ui.horizontal(|ui| {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "The file changed on disk and you have unsaved edits.",
                );
                reload = ui.small_button("Reload from disk").clicked();
                keep = ui.small_button("Keep mine").clicked();
            });
            if let Some(disk) = (reload || keep).then(|| self.conflict.take()).flatten() {
                let ctx = ui.ctx().clone();
                let sel = self.editor_sel(&ctx);
                self.doc.accept_disk(disk.clone());
                if reload {
                    // Undoable, like any other edit.
                    self.apply_edit(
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

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let mut cmd = None;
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
                    cmd = Some(Command::SetTheme(pref));
                }
                ui.weak(format!(
                    "{} toggles light/dark at any time.",
                    hint(ctx, Command::ToggleTheme)
                ));

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Zoom");
                    let mut zoom = ctx.zoom_factor();
                    let slider = egui::Slider::new(&mut zoom, ZOOM_RANGE)
                        .step_by(0.1)
                        .custom_formatter(|z, _| format!("{:.0}%", z * 100.0));
                    if ui.add(slider).changed() {
                        ctx.set_zoom_factor(zoom);
                    }
                    if ui.small_button("Reset").clicked() {
                        cmd = Some(Command::ZoomReset);
                    }
                });

                ui.add_space(8.0);
                ui.strong("Editor");
                ui.checkbox(&mut self.prefs.show_format_bar, "Show formatting toolbar");
                ui.checkbox(
                    &mut self.prefs.smart_lists,
                    "Continue lists on Enter, indent with Tab",
                );
                ui.checkbox(&mut self.prefs.sync_scroll, "Sync scrolling in Split view");
            });
        self.settings_open = open;
        if let Some(cmd) = cmd {
            self.run(ctx, cmd);
        }
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let focus = std::mem::take(&mut self.focus_editor);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("editor_scroll")
            .auto_shrink(false);
        if let Some(y) = self.scroll_editor_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let (doc, find) = (&mut self.doc, &mut self.find);
        let out = area.show(ui, |ui| {
            let rows = (ui.available_height() / ui.text_style_height(&TextStyle::Monospace))
                .floor()
                .max(1.0) as usize;
            let out = egui::TextEdit::multiline(doc)
                .id_salt("editor")
                .font(TextStyle::Monospace)
                .code_editor()
                .frame(egui::Frame::NONE)
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                .lock_focus(true)
                .show(ui);
            if focus {
                out.response.request_focus();
            }
            if find.open {
                highlight_matches(ui, &out, doc.text(), find);
            }
            out.response.id
        });
        self.editor_id = Some(out.inner);
        self.panes.editor = ScrollInfo::from_output(&out);
    }

    fn preview(&mut self, ui: &mut egui::Ui, centered: bool) {
        let mut area = egui::ScrollArea::vertical()
            .id_salt("preview_scroll")
            .auto_shrink(false);
        if let Some(y) = self.scroll_preview_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let id = self.preview_id;
        let mode = self.mode;
        // Kept up to date by `update_derived` at the start of the frame.
        let text = &self.preview_text.value;
        let cache = &mut self.md_cache;
        let out = area.show(ui, |ui| {
            let avail = ui.available_width();
            let width = if centered {
                avail.min(PREVIEW_MAX_WIDTH)
            } else {
                avail
            };
            ui.horizontal_top(|ui| {
                ui.add_space(((avail - width) / 2.0).max(0.0));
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
        self.panes.preview = ScrollInfo::from_output(&out);
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        #[derive(Clone, Copy)]
        enum Choice {
            Save,
            Discard,
            Cancel,
        }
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
                    choice = Some(Choice::Discard);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save = egui::Button::new(
                        RichText::new("Save").color(ui.visuals().selection.stroke.color),
                    )
                    .fill(ui.visuals().selection.bg_fill);
                    if ui.add(save).clicked() {
                        choice = Some(Choice::Save);
                    }
                    if ui.button("Cancel").clicked() {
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
        let Some(choice) = choice else { return };
        self.pending = None;
        match choice {
            Choice::Save => {
                if self.save(ctx) {
                    self.perform(ctx, action);
                }
            }
            Choice::Discard => self.perform(ctx, action),
            Choice::Cancel => {}
        }
    }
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
    let (fill, active_fill) = if ui.visuals().dark_mode {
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
    let scroll = std::mem::take(&mut find.scroll_editor);
    for (i, r) in find::byte_to_char_ranges(text, find.matches())
        .into_iter()
        .enumerate()
    {
        let a = galley.pos_from_cursor(CCursor::new(r.start));
        let b = galley.pos_from_cursor(CCursor::new(r.end));
        let active = i == find.active();
        let rects = if (a.min.y - b.min.y).abs() < 1.0 {
            vec![egui::Rect::from_min_max(
                a.min,
                egui::pos2(b.min.x, a.max.y),
            )]
        } else {
            // The match wraps onto the next row.
            vec![
                egui::Rect::from_min_max(a.min, egui::pos2(galley.rect.max.x, a.max.y)),
                egui::Rect::from_min_max(egui::pos2(0.0, b.min.y), b.max),
            ]
        };
        for rect in rects {
            let rect = rect.translate(origin);
            painter.rect_filled(rect, 2.0, if active { active_fill } else { fill });
            if active && scroll {
                ui.scroll_to_rect(rect, Some(egui::Align::Center));
            }
        }
    }
}

/// Helpful first-run content instead of a blank preview.
fn empty_state(ui: &mut egui::Ui, mode: Mode) {
    let ctx = ui.ctx().clone();
    ui.add_space(24.0);
    ui.heading("Nothing here yet");
    ui.add_space(6.0);
    if mode.shows_editor() {
        ui.label("Start typing Markdown on the left; the preview updates as you go.");
    } else {
        ui.label(format!(
            "Switch to Edit ({}) or Split ({}) to start writing.",
            hint(&ctx, Command::SetMode(Mode::Edit)),
            hint(&ctx, Command::SetMode(Mode::Split)),
        ));
    }
    ui.add_space(6.0);
    ui.weak(format!(
        "Open a file with {}, or drop one onto this window.",
        hint(&ctx, Command::Open)
    ));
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
    fn line_col_counts_from_one() {
        assert_eq!(line_col("ab\ncd", 0), (1, 1));
        assert_eq!(line_col("ab\ncd", 4), (2, 2));
    }
}
