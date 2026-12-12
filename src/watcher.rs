//! Watches files and folders for external changes.
//!
//! For a single file the parent directory is watched rather than the file
//! itself, so editors that save by writing a temp file and renaming it over
//! the original are still detected.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

pub(crate) struct FileWatcher {
    _watcher: RecommendedWatcher,
    changed: Arc<AtomicBool>,
}

impl std::fmt::Debug for FileWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileWatcher")
            .field("changed", &self.changed)
            .finish_non_exhaustive()
    }
}

impl FileWatcher {
    /// Watch one file. `on_change` is called (from a background thread)
    /// whenever the file may have changed.
    pub(crate) fn file(path: &Path, on_change: impl Fn() + Send + 'static) -> notify::Result<Self> {
        let target: PathBuf = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let target_name = target.file_name().map(OsStr::to_owned);
        let dir = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        Self::watch(&dir, RecursiveMode::NonRecursive, on_change, move |event| {
            !event.kind.is_access()
                && event
                    .paths
                    .iter()
                    .any(|p| p.file_name() == target_name.as_deref())
        })
    }

    /// Watch a folder tree for files and folders being added, removed or
    /// renamed (content edits are ignored).
    pub(crate) fn folder(
        root: &Path,
        on_change: impl Fn() + Send + 'static,
    ) -> notify::Result<Self> {
        Self::watch(root, RecursiveMode::Recursive, on_change, |event| {
            use notify::EventKind::{Create, Modify, Remove};
            use notify::event::ModifyKind;
            matches!(
                event.kind,
                Create(_) | Remove(_) | Modify(ModifyKind::Name(_))
            )
        })
    }

    fn watch(
        dir: &Path,
        mode: RecursiveMode,
        on_change: impl Fn() + Send + 'static,
        relevant: impl Fn(&notify::Event) -> bool + Send + 'static,
    ) -> notify::Result<Self> {
        let changed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&changed);
        let mut watcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
                Ok(event) if relevant(&event) => {
                    flag.store(true, Ordering::Release);
                    on_change();
                }
                Ok(_) => {}
                Err(e) => log::warn!("file watcher error: {e}"),
            })?;
        watcher.watch(dir, mode)?;
        Ok(Self {
            _watcher: watcher,
            changed,
        })
    }

    /// Returns true (once) if a change was observed since the last call.
    pub(crate) fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
}
