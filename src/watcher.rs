//! Watches the open file for external changes.
//!
//! The parent directory is watched rather than the file itself, so editors
//! that save by writing a temp file and renaming it over the original are
//! still detected.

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
    /// Start watching `path`. `on_change` is called (from a background thread)
    /// whenever the file may have changed.
    pub(crate) fn new(path: &Path, on_change: impl Fn() + Send + 'static) -> notify::Result<Self> {
        let target: PathBuf = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let target_name = target.file_name().map(OsStr::to_owned);
        let dir = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);

        let changed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&changed);

        let mut watcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                let event = match res {
                    Ok(event) => event,
                    Err(e) => {
                        log::warn!("file watcher error: {e}");
                        return;
                    }
                };
                if event.kind.is_access() {
                    return;
                }
                let relevant = event
                    .paths
                    .iter()
                    .any(|p| p.file_name() == target_name.as_deref());
                if relevant {
                    flag.store(true, Ordering::Release);
                    on_change();
                }
            })?;
        watcher.watch(&dir, RecursiveMode::NonRecursive)?;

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
