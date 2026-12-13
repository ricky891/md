//! User preferences, persisted between launches as one typed record.

use std::path::{Path, PathBuf};

use eframe::egui::ThemePreference;
use serde::{Deserialize, Serialize};

/// Storage key. Bump the suffix if the format ever changes incompatibly.
const KEY: &str = "md.prefs.v1";
const MAX_RECENT: usize = 10;
pub(crate) const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 0.5..=3.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent on/off settings, not a state machine"
)]
pub(crate) struct Prefs {
    pub(crate) theme: ThemePreference,
    pub(crate) zoom: f32,
    /// Keep editor and preview aligned while scrolling in Split mode.
    pub(crate) sync_scroll: bool,
    /// Continue lists on Enter and indent list items with Tab.
    pub(crate) smart_lists: bool,
    pub(crate) show_format_bar: bool,
    /// Number the lines in the editor.
    pub(crate) line_numbers: bool,
    /// Fetch images from the web (badges and the like) for the preview.
    pub(crate) web_images: bool,
    /// Save edits automatically shortly after typing stops.
    pub(crate) auto_save: bool,
    /// Reopen the last session's documents when started without arguments.
    pub(crate) restore_session: bool,
    pub(crate) sidebar_open: bool,
    /// Which sidebar sections are expanded.
    pub(crate) sections: Sections,
    /// Recently opened files, most recent first.
    pub(crate) recent: Vec<PathBuf>,
    /// Documents and folder open when the app last quit.
    pub(crate) session: Session,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Sections {
    pub(crate) documents: bool,
    pub(crate) outline: bool,
    pub(crate) files: bool,
}

impl Default for Sections {
    fn default() -> Self {
        Self {
            documents: true,
            outline: true,
            files: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Session {
    pub(crate) files: Vec<PathBuf>,
    pub(crate) active: usize,
    pub(crate) folder: Option<PathBuf>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            zoom: 1.0,
            sync_scroll: true,
            smart_lists: true,
            show_format_bar: true,
            line_numbers: false,
            web_images: true,
            auto_save: false,
            restore_session: false,
            sidebar_open: true,
            sections: Sections::default(),
            recent: Vec::new(),
            session: Session::default(),
        }
    }
}

impl Prefs {
    /// Load saved preferences, falling back to defaults for anything
    /// missing or invalid.
    pub(crate) fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        let mut prefs: Self = storage
            .and_then(|s| eframe::get_value(s, KEY))
            .unwrap_or_default();
        if !ZOOM_RANGE.contains(&prefs.zoom) {
            prefs.zoom = 1.0;
        }
        prefs.recent.retain(|p| p.exists());
        prefs.recent.truncate(MAX_RECENT);
        prefs
    }

    pub(crate) fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, KEY, self);
    }

    /// Move `path` to the front of the recent-files list.
    pub(crate) fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_is_mru_and_bounded() {
        let mut p = Prefs::default();
        for i in 0..MAX_RECENT + 3 {
            p.add_recent(Path::new(&format!("{i}.md")));
        }
        p.add_recent(Path::new("5.md"));
        assert_eq!(p.recent.len(), MAX_RECENT);
        assert_eq!(p.recent[0], Path::new("5.md"));
        assert_eq!(
            p.recent.iter().filter(|r| *r == Path::new("5.md")).count(),
            1
        );
    }

    #[test]
    fn round_trips_and_tolerates_missing_fields() {
        let p = Prefs {
            zoom: 1.5,
            smart_lists: false,
            ..Prefs::default()
        };
        let s = ron::to_string(&p).unwrap();
        assert_eq!(ron::from_str::<Prefs>(&s).unwrap(), p);
        let partial: Prefs = ron::from_str("(zoom: 2.0)").unwrap();
        assert!((partial.zoom - 2.0).abs() < f32::EPSILON);
        assert!(partial.sync_scroll, "missing fields use defaults");
    }
}
