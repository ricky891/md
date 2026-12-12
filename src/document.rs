//! An open markdown document: its text, path, and saved state.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub struct Document {
    /// Where the document lives on disk. `None` for an untitled document.
    pub path: Option<PathBuf>,
    /// The current (possibly unsaved) text.
    pub text: String,
    /// The text as last loaded from or written to disk.
    saved_text: String,
}

impl Document {
    pub fn untitled() -> Self {
        Self {
            path: None,
            text: String::new(),
            saved_text: String::new(),
        }
    }

    /// Open `path`, or start an empty document bound to it if it does not exist.
    pub fn open_or_new(path: PathBuf) -> io::Result<Self> {
        match fs::read_to_string(&path) {
            Ok(text) => Ok(Self {
                path: Some(path),
                saved_text: text.clone(),
                text,
            }),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self {
                path: Some(path),
                text: String::new(),
                saved_text: String::new(),
            }),
            Err(err) => Err(io::Error::new(
                err.kind(),
                format!("cannot open {}: {err}", path.display()),
            )),
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }

    /// Whether the file exists on disk.
    pub fn exists_on_disk(&self) -> bool {
        self.path.as_deref().is_some_and(Path::exists)
    }

    pub fn file_name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_owned())
    }

    pub fn window_title(&self) -> String {
        let dirty = if self.is_dirty() { "• " } else { "" };
        format!("{dirty}{} — md", self.file_name())
    }

    /// Write the current text to `self.path`. Panics if there is no path.
    pub fn save(&mut self) -> io::Result<()> {
        let path = self.path.as_ref().expect("save called without a path");
        fs::write(path, &self.text)?;
        self.saved_text = self.text.clone();
        Ok(())
    }

    pub fn save_as(&mut self, path: PathBuf) -> io::Result<()> {
        self.path = Some(path);
        self.save()
    }

    /// Read the on-disk content and report whether it differs from what we
    /// last saved or loaded. Returns `None` if the file cannot be read.
    pub fn disk_differs(&self) -> Option<String> {
        let path = self.path.as_ref()?;
        let disk = fs::read_to_string(path).ok()?;
        (disk != self.saved_text).then_some(disk)
    }

    /// Accept new on-disk content as the saved baseline, updating the text too
    /// if there were no local edits.
    pub fn accept_disk(&mut self, disk: String) {
        if !self.is_dirty() {
            self.text = disk.clone();
        }
        self.saved_text = disk;
    }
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
        assert!(doc.text.is_empty());
        assert!(!doc.exists_on_disk());
        doc.text.push_str("# hi");
        assert!(doc.is_dirty());
        doc.save().unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "# hi");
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
        assert_eq!(doc.text, "b");
        assert!(!doc.is_dirty());
    }

    #[test]
    fn external_change_keeps_local_edits() {
        let path = tmp("dirty.md");
        fs::write(&path, "a").unwrap();
        let mut doc = Document::open_or_new(path.clone()).unwrap();
        doc.text = "mine".into();
        fs::write(&path, "theirs").unwrap();
        let disk = doc.disk_differs().unwrap();
        doc.accept_disk(disk);
        assert_eq!(doc.text, "mine");
        assert!(doc.is_dirty());
    }
}
