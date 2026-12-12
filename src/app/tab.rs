//! One open document and everything that belongs to it: undo history,
//! find state, preview cache, scroll positions and its file watcher.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Key, Modifiers, text::CCursor};
use egui_commonmark::CommonMarkCache;

use super::find::{self, Find};
use super::scroll::{self, Leader, Panes, ScrollInfo, SyncTo};
use crate::command::Mode;
use crate::document::Document;
use crate::format::{self, Fmt};
use crate::history::{History, Snapshot};
use crate::mermaid;
use crate::preview::{self, Heading, Rendered};
use crate::watcher::FileWatcher;

/// Seconds of inactivity before an auto-save.
const AUTO_SAVE_DELAY: f64 = 1.0;

/// A value derived from the document, recomputed only when its key (the
/// document revision, plus anything else it depends on) changes.
#[derive(Debug)]
pub(super) struct Cached<K, T> {
    key: Option<K>,
    value: T,
}

// Not derived: that would needlessly require `K: Default`.
impl<K, T: Default> Default for Cached<K, T> {
    fn default() -> Self {
        Self {
            key: None,
            value: T::default(),
        }
    }
}

impl<K: PartialEq, T> Cached<K, T> {
    fn get(&mut self, key: K, compute: impl FnOnce() -> T) -> &T {
        if self.key.as_ref() != Some(&key) {
            self.value = compute();
            self.key = Some(key);
        }
        &self.value
    }
}

#[derive(Debug)]
pub(super) struct Tab {
    pub(super) id: u64,
    pub(super) doc: Document,
    pub(super) mode: Mode,
    pub(super) history: History,
    pub(super) find: Find,
    watcher: Option<FileWatcher>,

    // Preview
    pub(super) md_cache: CommonMarkCache,
    pub(super) preview_id: egui::Id,
    /// The preview, keyed by revision and diagram theme.
    rendered: Cached<(u64, mermaid::Theme), Rendered>,
    /// `(query, revision, theme)` the preview's search highlights were built for.
    preview_search_for: Option<(String, u64, mermaid::Theme)>,
    word_count: Cached<u64, usize>,

    // Editor
    /// Widget id of the editor (known after it is first shown).
    pub(super) editor_id: Option<egui::Id>,
    /// Move keyboard focus to the editor next frame.
    pub(super) focus_editor: bool,
    /// Char index to scroll the editor to next frame (outline jumps).
    pub(super) editor_jump: Option<usize>,

    // Scrolling
    pub(super) panes: Panes,
    pub(super) scroll_editor_to: Option<f32>,
    pub(super) scroll_preview_to: Option<f32>,

    /// Disk content that changed while we had unsaved edits.
    pub(super) conflict: Option<String>,
    /// `(revision, time)` of the last observed edit, for auto-save.
    last_edit: (u64, f64),
}

impl Tab {
    pub(super) fn new(id: u64, doc: Document, ctx: &egui::Context) -> Self {
        let mut tab = Self {
            id,
            mode: default_mode(&doc),
            history: History::new(doc.text()),
            last_edit: (doc.revision(), 0.0),
            doc,
            find: Find::default(),
            watcher: None,
            md_cache: CommonMarkCache::default(),
            preview_id: egui::Id::unique(("md-preview", id)),
            rendered: Cached::default(),
            preview_search_for: None,
            word_count: Cached::default(),
            editor_id: None,
            focus_editor: false,
            editor_jump: None,
            panes: Panes::default(),
            // egui persists scroll offsets; a new tab starts at the top.
            scroll_editor_to: Some(0.0),
            scroll_preview_to: Some(0.0),
            conflict: None,
        };
        tab.rewatch(ctx);
        tab
    }

    /// An untitled, unedited, empty document that can be replaced.
    pub(super) fn is_blank(&self) -> bool {
        self.doc.path().is_none() && !self.doc.is_dirty() && self.doc.text().is_empty()
    }

    pub(super) fn title(&self) -> String {
        let name = self.doc.file_name();
        if self.doc.is_dirty() {
            format!("• {name}")
        } else {
            name
        }
    }

    /// The folder relative links and images resolve against.
    pub(super) fn base_dir(&self) -> Option<PathBuf> {
        self.doc
            .path()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
    }

    // ----- files -----------------------------------------------------------

    pub(super) fn rewatch(&mut self, ctx: &egui::Context) {
        self.watcher = self.doc.path().and_then(|path| {
            let ctx = ctx.clone();
            FileWatcher::file(path, move || ctx.request_repaint())
                .inspect_err(|e| log::warn!("can't watch {}: {e}", path.display()))
                .ok()
        });
    }

    /// Save, asking for a path if untitled. `Ok(false)` if the user cancelled.
    pub(super) fn save(&mut self, ctx: &egui::Context) -> Result<bool, String> {
        if self.doc.path().is_none() {
            return self.save_as(ctx);
        }
        let existed = self.doc.exists_on_disk();
        self.doc
            .save()
            .map_err(|e| format!("Could not save {}: {e}", self.doc.file_name()))?;
        self.conflict = None;
        if !existed {
            self.rewatch(ctx);
        }
        Ok(true)
    }

    pub(super) fn save_as(&mut self, ctx: &egui::Context) -> Result<bool, String> {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown", "mdown", "txt"])
            .set_file_name(self.doc.file_name());
        if let Some(dir) = self.doc.path().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return Ok(false);
        };
        self.doc
            .save_as(path)
            .map_err(|e| format!("Could not save: {e}"))?;
        self.conflict = None;
        self.rewatch(ctx);
        Ok(true)
    }

    pub(super) fn check_external_changes(&mut self) {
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

    /// Note edits as they happen, for auto-save timing.
    pub(super) fn observe_edits(&mut self, now: f64) {
        if self.last_edit.0 != self.doc.revision() {
            self.last_edit = (self.doc.revision(), now);
        }
    }

    /// Whether this tab should be auto-saved now.
    pub(super) fn auto_save_due(&self, now: f64) -> bool {
        self.doc.is_dirty()
            && self.doc.path().is_some()
            && now - self.last_edit.1 >= AUTO_SAVE_DELAY
    }

    // ----- derived data ----------------------------------------------------

    /// Bring derived data (search results, preview text) up to date.
    pub(super) fn update_derived(&mut self, theme: mermaid::Theme) {
        let revision = self.doc.revision();
        self.find.update(self.doc.text(), revision);
        let doc = &self.doc;
        let rendered = self
            .rendered
            .get((revision, theme), || preview::render(doc.text(), theme));
        let query = if self.find.open {
            self.find.query.as_str()
        } else {
            ""
        };
        let up_to_date = self
            .preview_search_for
            .as_ref()
            .is_some_and(|(q, r, t)| q == query && *r == revision && *t == theme);
        if !up_to_date {
            *self.md_cache.search_query_mut(&self.preview_id) = query.to_owned();
            self.md_cache
                .update_search_matches(&self.preview_id, &rendered.text);
            self.preview_search_for = Some((query.to_owned(), revision, theme));
        }
    }

    /// The preview as of the last `update_derived`.
    pub(super) fn rendered(&self) -> &Rendered {
        &self.rendered.value
    }

    /// The viewer cache and the rendered preview, borrowed together.
    pub(super) fn preview_parts(&mut self) -> (&mut CommonMarkCache, &Rendered) {
        (&mut self.md_cache, &self.rendered.value)
    }

    pub(super) fn word_count(&mut self) -> usize {
        let doc = &self.doc;
        *self
            .word_count
            .get(doc.revision(), || doc.text().split_whitespace().count())
    }

    // ----- editing ---------------------------------------------------------

    /// The editor's current selection, in chars (end of text if unknown).
    pub(super) fn editor_sel(&self, ctx: &egui::Context) -> Range<usize> {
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
    pub(super) fn set_editor_sel(&self, ctx: &egui::Context, sel: Range<usize>) {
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

    /// Replace the text with an edit as one undo step, and move the editor's
    /// selection to the edit's.
    pub(super) fn apply_edit(
        &mut self,
        ctx: &egui::Context,
        sel: Range<usize>,
        edit: format::Edit,
    ) {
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

    /// Insert `text` at the caret (replacing any selection).
    pub(super) fn insert_at_caret(&mut self, ctx: &egui::Context, text: &str) {
        let sel = self.editor_sel(ctx);
        let src = self.doc.text();
        let start = char_to_byte(src, sel.start);
        let end = char_to_byte(src, sel.end);
        let new_text = format!("{}{text}{}", &src[..start], &src[end..]);
        let caret = sel.start + text.chars().count();
        self.apply_edit(
            ctx,
            sel,
            format::Edit {
                text: new_text,
                sel: caret..caret,
            },
        );
    }

    pub(super) fn apply_format(&mut self, ctx: &egui::Context, fmt: Fmt) {
        if !self.mode.shows_editor() || self.editor_id.is_none() {
            return;
        }
        let sel = self.editor_sel(ctx);
        let edit = format::apply(fmt, self.doc.text(), sel.clone());
        self.apply_edit(ctx, sel, edit);
    }

    pub(super) fn undo(&mut self, ctx: &egui::Context) {
        let snap = self.history.undo();
        self.restore(ctx, snap);
    }

    pub(super) fn redo(&mut self, ctx: &egui::Context) {
        let snap = self.history.redo();
        self.restore(ctx, snap);
    }

    fn restore(&mut self, ctx: &egui::Context, snap: Option<Snapshot>) {
        if let Some(snap) = snap {
            self.doc.set_text(snap.text);
            self.set_editor_sel(ctx, snap.sel);
        }
    }

    pub(super) fn set_mode(&mut self, mode: Mode) {
        if mode != self.mode && mode.shows_editor() {
            self.focus_editor = true;
        }
        self.mode = mode;
    }

    // ----- find & replace ----------------------------------------------------

    pub(super) fn find_step(&mut self, delta: isize) {
        self.find.step(delta);
        self.md_cache.go_to_match(&self.preview_id, delta);
    }

    /// Replace the active match and move on to the next one.
    pub(super) fn replace_one(&mut self, ctx: &egui::Context) {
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

    pub(super) fn replace_all(&mut self, ctx: &egui::Context) {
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

    // ----- keys handled before the editor sees them -----------------------------

    /// Smart list editing: Enter continues lists, Tab/Shift+Tab indents.
    /// Only consumes the keys when it actually does something.
    pub(super) fn smart_list_keys(&mut self, ctx: &egui::Context) {
        if !self.editor_has_focus(ctx) {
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
        let (edit, mods, key) = if enter {
            let edit = sel
                .is_empty()
                .then(|| format::continue_list(self.doc.text(), sel.start))
                .flatten();
            (edit, Modifiers::NONE, Key::Enter)
        } else {
            let mods = if shift_tab {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            (
                format::indent(self.doc.text(), sel.clone(), shift_tab),
                mods,
                Key::Tab,
            )
        };
        if let Some(edit) = edit {
            ctx.input_mut(|i| i.consume_key(mods, key));
            self.apply_edit(ctx, sel, edit);
        }
    }

    pub(super) fn editor_has_focus(&self, ctx: &egui::Context) -> bool {
        self.mode.shows_editor()
            && self
                .editor_id
                .is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
    }

    /// If the clipboard holds an image (and no text), save it next to the
    /// document and insert a link to it. Returns `Ok(false)` if there was no
    /// image to paste.
    pub(super) fn paste_image(&mut self, ctx: &egui::Context) -> Result<bool, String> {
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        if clipboard.get_text().is_ok_and(|t| !t.is_empty()) {
            return Ok(false);
        }
        let Ok(image) = clipboard.get_image() else {
            return Ok(false);
        };
        let Some(doc_path) = self.doc.path() else {
            return Err("Save the document first, so pasted images have a folder to go in.".into());
        };
        let dir = doc_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("assets"), |p| p.join("assets"));
        let stem = doc_path
            .file_stem()
            .map_or_else(|| "image".into(), |s| s.to_string_lossy().into_owned());
        let path = unique_image_path(&dir, &stem);
        let png = encode_png(image.width, image.height, &image.bytes)
            .map_err(|e| format!("Could not encode the pasted image: {e}"))?;
        std::fs::create_dir_all(&dir)
            .and_then(|()| crate::document::write_atomically(&path, &png))
            .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let link = format!(
            "![](assets/{})",
            name.unwrap_or_default().replace(' ', "%20")
        );
        self.insert_at_caret(ctx, &link);
        log::debug!("pasted image to {}", path.display());
        Ok(true)
    }

    // ----- navigation --------------------------------------------------------

    /// Scroll the visible panes to an outline heading.
    pub(super) fn jump_to(&mut self, ctx: &egui::Context, heading: &Heading) {
        if self.mode != Mode::Edit {
            self.md_cache
                .scroll_to_heading(&self.preview_id, Some(heading.slug.clone()));
        }
        if self.mode.shows_editor()
            && let Some(offset) = heading.source_offset
        {
            let caret = self.doc.text()[..offset].chars().count();
            self.set_editor_sel(ctx, caret..caret);
            self.editor_jump = Some(caret);
        }
    }

    /// In Split mode, scroll the other pane to match the one being scrolled.
    pub(super) fn sync_scroll(&mut self, ctx: &egui::Context, before: &Panes) {
        if self.mode != Mode::Split {
            return;
        }
        let pointer = ctx.pointer_hover_pos();
        let over = |info: &ScrollInfo| pointer.is_some_and(|p| info.rect.contains(p));
        let leader = if over(&self.panes.editor) {
            Some(Leader::Editor)
        } else if over(&self.panes.preview) {
            Some(Leader::Preview)
        } else if self.editor_has_focus(ctx) {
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
}

pub(super) fn default_mode(doc: &Document) -> Mode {
    if doc.text().trim().is_empty() {
        Mode::Split
    } else {
        Mode::View
    }
}

fn char_to_byte(text: &str, c: usize) -> usize {
    text.char_indices().nth(c).map_or(text.len(), |(b, _)| b)
}

/// `dir/<stem>-<timestamp>.png`, made unique if needed.
fn unique_image_path(dir: &Path, stem: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // Bounded: a folder won't hold this many images pasted in one second.
    (0..10_000)
        .map(|i| {
            let suffix = if i == 0 {
                String::new()
            } else {
                format!("-{i}")
            };
            dir.join(format!("{stem}-{stamp}{suffix}.png"))
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{stem}-{stamp}.png")))
}

/// Encode RGBA pixels as PNG.
fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, png::EncodingError> {
    let mut out = Vec::new();
    let to_u32 = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let mut enc = png::Encoder::new(&mut out, to_u32(width), to_u32(height));
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trips() {
        let pixels = [255, 0, 0, 255, 0, 255, 0, 255];
        let data = encode_png(2, 1, &pixels).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(data));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(&buf[..8], &pixels);
    }

    #[test]
    fn image_paths_are_unique() {
        let dir = std::env::temp_dir().join(format!("md-paste-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = unique_image_path(&dir, "notes");
        std::fs::write(&first, "x").unwrap();
        let second = unique_image_path(&dir, "notes");
        assert_ne!(first, second);
        assert!(second.to_string_lossy().ends_with("-1.png"));
    }
}
