//! An open markdown document: its text, path, and saved state.

use std::cell::Cell;
use std::fs;
use std::io::{self, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};

use eframe::egui::{TextBuffer, text::CharIndex};

/// File extensions treated as markdown.
pub(crate) const MARKDOWN_EXTENSIONS: &[&str] = &["md", "markdown", "mdown", "mkd"];

/// Whether `path` has a markdown file extension.
pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        MARKDOWN_EXTENSIONS
            .iter()
            .any(|m| e.eq_ignore_ascii_case(m))
    })
}

#[derive(Debug)]
pub(crate) struct Document {
    /// Where the document lives on disk. `None` for an untitled document.
    path: Option<PathBuf>,
    /// Shown instead of "Untitled" for a built-in document without a path.
    title: Option<&'static str>,
    /// The current (possibly unsaved) text.
    text: String,
    /// The text as last loaded from or written to disk.
    saved_text: String,
    /// Bumped on every change to `text`; lets callers cache derived data.
    revision: u64,
    /// `(revision, dirty)` from the last `is_dirty` call.
    dirty_cache: Cell<(u64, bool)>,
}

impl Document {
    pub(crate) fn untitled() -> Self {
        Self::with_text(None, String::new())
    }

    /// A built-in document (such as the user guide): unsaved, unmodified,
    /// and named `title` until saved somewhere.
    pub(crate) fn builtin(title: &'static str, text: &str) -> Self {
        Self {
            title: Some(title),
            ..Self::with_text(None, text.to_owned())
        }
    }

    /// The built-in document's title, while it has no path.
    pub(crate) fn builtin_title(&self) -> Option<&'static str> {
        self.title.filter(|_| self.path.is_none())
    }

    fn with_text(path: Option<PathBuf>, text: String) -> Self {
        Self {
            path,
            title: None,
            saved_text: text.clone(),
            text,
            revision: 0,
            dirty_cache: Cell::new((0, false)),
        }
    }

    /// Open `path`, or start an empty document bound to it if it does not exist.
    pub(crate) fn open_or_new(path: PathBuf) -> io::Result<Self> {
        match fs::read_to_string(&path) {
            Ok(text) => Ok(Self::with_text(Some(path), text)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                Ok(Self::with_text(Some(path), String::new()))
            }
            Err(err) => Err(io::Error::new(
                err.kind(),
                format!("cannot open {}: {err}", path.display()),
            )),
        }
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Changes whenever the text changes.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// Replace the whole text.
    pub(crate) fn set_text(&mut self, text: String) {
        if text != self.text {
            self.text = text;
            self.revision += 1;
        }
    }

    pub(crate) fn is_dirty(&self) -> bool {
        let (rev, dirty) = self.dirty_cache.get();
        if rev == self.revision {
            return dirty;
        }
        let dirty = self.text != self.saved_text;
        self.dirty_cache.set((self.revision, dirty));
        dirty
    }

    /// Whether the file exists on disk.
    pub(crate) fn exists_on_disk(&self) -> bool {
        self.path.as_deref().is_some_and(Path::exists)
    }

    pub(crate) fn file_name(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map_or_else(
            || self.title.unwrap_or("Untitled").to_owned(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    pub(crate) fn window_title(&self) -> String {
        let dirty = if self.is_dirty() { "• " } else { "" };
        format!("{dirty}{} — md", self.file_name())
    }

    /// Write the text to the document's path.
    pub(crate) fn save(&mut self) -> io::Result<()> {
        let path = self.path.as_deref().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "document has no file path")
        })?;
        write_atomically(path, self.text.as_bytes())?;
        self.mark_saved();
        Ok(())
    }

    /// Bind the document to `path` and save it there.
    pub(crate) fn save_as(&mut self, path: PathBuf) -> io::Result<()> {
        write_atomically(&path, self.text.as_bytes())?;
        self.path = Some(path);
        self.mark_saved();
        Ok(())
    }

    fn mark_saved(&mut self) {
        self.saved_text.clone_from(&self.text);
        self.dirty_cache.set((self.revision, false));
    }

    /// The on-disk content, if it differs from what we last saved or loaded.
    /// `None` if it is unchanged or cannot be read.
    pub(crate) fn disk_differs(&self) -> Option<String> {
        let disk = fs::read_to_string(self.path.as_deref()?).ok()?;
        (disk != self.saved_text).then_some(disk)
    }

    /// Accept new on-disk content as the saved baseline, also replacing the
    /// text if there were no local edits.
    pub(crate) fn accept_disk(&mut self, disk: String) {
        if !self.is_dirty() {
            self.set_text(disk.clone());
        }
        self.saved_text = disk;
        // The baseline changed, so dirtiness must be recomputed.
        self.dirty_cache.set((u64::MAX, false));
    }
}

/// The editor edits the document directly, so every keystroke goes through
/// here and bumps the revision.
impl TextBuffer for Document {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        &self.text
    }

    fn insert_text(&mut self, text: &str, char_index: CharIndex) -> usize {
        self.revision += 1;
        self.text.insert_text(text, char_index)
    }

    fn delete_char_range(&mut self, char_range: Range<CharIndex>) {
        self.revision += 1;
        self.text.delete_char_range(char_range);
    }

    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
}

/// Write `contents` to `path` without ever leaving a half-written file:
/// write a temporary file next to it, flush it to disk, then rename it over
/// the original. Symlinks are followed and existing permissions kept.
pub(crate) fn write_atomically(path: &Path, contents: &[u8]) -> io::Result<()> {
    // Replace the symlink's target, not the symlink itself.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = target
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let tmp = dir.join(format!(
        ".{}.md-save-{}",
        name.to_string_lossy(),
        std::process::id()
    ));

    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(contents)?;
        if let Ok(meta) = fs::metadata(&target) {
            file.set_permissions(meta.permissions())?;
        }
        file.sync_all()?;
        fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        // Best effort: don't leave the temporary file behind.
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("md-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn missing_file_opens_empty_and_creates_on_save() {
        let path = tmp("new.md");
        let _ = fs::remove_file(&path);
        let mut doc = Document::open_or_new(path.clone()).unwrap();
        assert_eq!(doc.text(), "");
        assert!(!doc.exists_on_disk());
        doc.set_text("# hi".into());
        assert!(doc.is_dirty());
        doc.save().unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "# hi");
    }

    #[test]
    fn untitled_save_is_an_error_not_a_panic() {
        let mut doc = Document::untitled();
        assert_eq!(doc.save().unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn edits_bump_revision_and_undoing_them_is_clean() {
        let mut doc = Document::with_text(None, "ab".into());
        let r0 = doc.revision();
        doc.insert_text("c", CharIndex(2));
        assert!(doc.revision() > r0);
        assert!(doc.is_dirty());
        doc.delete_char_range(CharIndex(2)..CharIndex(3));
        assert!(!doc.is_dirty(), "back to the saved text");
    }

    #[cfg(unix)]
    #[test]
    fn save_keeps_permissions_and_follows_symlinks() {
        use std::os::unix::fs::PermissionsExt as _;
        let real = tmp("real.md");
        let link = tmp("link.md");
        fs::write(&real, "old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let mut doc = Document::open_or_new(link.clone()).unwrap();
        doc.set_text("new".into());
        doc.save().unwrap();

        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn detects_external_change() {
        let path = tmp("ext.md");
        fs::write(&path, "a").unwrap();
        let mut doc = Document::open_or_new(path.clone()).unwrap();
        assert!(doc.disk_differs().is_none());
        fs::write(&path, "b").unwrap();
        let disk = doc.disk_differs().unwrap();
        doc.accept_disk(disk);
        assert_eq!(doc.text(), "b");
        assert!(!doc.is_dirty());
    }

    #[test]
    fn external_change_keeps_local_edits() {
        let path = tmp("dirty.md");
        fs::write(&path, "a").unwrap();
        let mut doc = Document::open_or_new(path.clone()).unwrap();
        doc.set_text("mine".into());
        fs::write(&path, "theirs").unwrap();
        let disk = doc.disk_differs().unwrap();
        doc.accept_disk(disk);
        assert_eq!(doc.text(), "mine");
        assert!(doc.is_dirty());
    }
}
