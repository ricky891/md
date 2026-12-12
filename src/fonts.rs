//! Use the operating system's own fonts for text and code.
//!
//! egui ships with Ubuntu Light and Hack. Those stay installed as fallbacks
//! (they also carry the emoji and icon glyphs), but text is drawn first with
//! the platform's UI font — San Francisco on macOS, Segoe UI on Windows,
//! Cantarell/Noto/Ubuntu on Linux — and code with its monospace font.

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// The platform UI font, best first. On current macOS the San Francisco
/// file registers itself as "System Font".
const UI_FAMILIES: &[&str] = &[
    "System Font",
    "SF Pro Text",
    "SF Pro",
    "Helvetica Neue",
    "Segoe UI Variable Text",
    "Segoe UI",
    "Cantarell",
    "Inter",
    "Noto Sans",
    "Ubuntu",
    "DejaVu Sans",
];

/// Monospace fonts, best first. macOS's built-in SF Mono is a variable font
/// whose default instance is Light, which egui can't change, so Menlo (a
/// true regular weight) comes before it unless SF Mono is installed as a
/// static font.
const MONO_FAMILIES: &[&str] = &[
    "SF Mono",
    "Menlo",
    "Cascadia Mono",
    "Consolas",
    "JetBrains Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

/// Where those fonts live on macOS, so the full system scan (~100 ms) can
/// usually be skipped.
#[cfg(target_os = "macos")]
const MACOS_FILES: &[&str] = &[
    "/System/Library/Fonts/SFNS.ttf",
    "/System/Library/Fonts/Menlo.ttc",
];

/// Font files larger than this are skipped (they would be held in memory).
const MAX_FONT_BYTES: u64 = 32 * 1024 * 1024;

/// A chosen font: its bytes, its index within a collection, and its name.
struct Chosen {
    bytes: Vec<u8>,
    index: u32,
    family: String,
}

/// Install the system fonts, keeping egui's bundled fonts as fallbacks.
pub(crate) fn install(ctx: &egui::Context) {
    let started = std::time::Instant::now();
    let (ui, mono) = choose();
    let mut fonts = FontDefinitions::default();
    for (chosen, key, family) in [
        (ui, "system-ui", FontFamily::Proportional),
        (mono, "system-mono", FontFamily::Monospace),
    ] {
        let Some(chosen) = chosen else {
            log::debug!("no system font for {family:?}; using the bundled one");
            continue;
        };
        log::debug!("{family:?} font: {}", chosen.family);
        let mut data = FontData::from_owned(chosen.bytes);
        data.index = chosen.index;
        fonts.font_data.insert(key.to_owned(), Arc::new(data));
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, key.to_owned());
    }
    // Icons (Phosphor), as a fallback font so they mix into ordinary labels.
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    log::debug!("fonts ready in {:?}", started.elapsed());
}

fn choose() -> (Option<Chosen>, Option<Chosen>) {
    #[cfg(target_os = "macos")]
    {
        let mut db = fontdb::Database::new();
        for file in MACOS_FILES {
            // A missing file just means falling back to the full scan.
            let _ = db.load_font_file(file);
        }
        if let (Some(ui), Some(mono)) = (pick(&db, UI_FAMILIES), pick(&db, MONO_FAMILIES)) {
            return (Some(ui), Some(mono));
        }
    }
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    (pick(&db, UI_FAMILIES), pick(&db, MONO_FAMILIES))
}

/// The best regular, upright face from `families` that can be read.
fn pick(db: &fontdb::Database, families: &[&str]) -> Option<Chosen> {
    families.iter().find_map(|wanted| {
        db.faces()
            .filter(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(wanted))
            })
            .filter(|face| {
                (350..=450).contains(&face.weight.0)
                    && face.style == fontdb::Style::Normal
                    && face.stretch == fontdb::Stretch::Normal
            })
            .find_map(|face| {
                let bytes = match &face.source {
                    fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => {
                        read_font(path)?
                    }
                    fontdb::Source::Binary(data) => data.as_ref().as_ref().to_vec(),
                };
                Some(Chosen {
                    bytes,
                    index: face.index,
                    family: (*wanted).to_owned(),
                })
            })
    })
}

fn read_font(path: &Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > MAX_FONT_BYTES {
        log::debug!("skipping large font file {}", path.display());
        return None;
    }
    std::fs::read(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_regular_face_by_preference() {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        // Every CI and developer machine has at least one of these.
        if let Some(mono) = pick(&db, MONO_FAMILIES) {
            assert!(mono.bytes.len() > 1024, "a real font file");
            assert!(MONO_FAMILIES.contains(&mono.family.as_str()));
        }
        assert!(pick(&db, &["Definitely Not A Real Font"]).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_uses_san_francisco_and_menlo() {
        let (ui, mono) = choose();
        assert_eq!(ui.map(|c| c.family).as_deref(), Some("System Font"));
        assert_eq!(mono.map(|c| c.family).as_deref(), Some("Menlo"));
    }
}
