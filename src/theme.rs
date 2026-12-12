//! Colours and type sizes.
//!
//! Colours follow GitHub's Markdown palette (Primer), with every text/
//! background pair checked against the WCAG 2.2 contrast minimum (4.5:1) in
//! the tests below. egui has no font weights — bold is drawn in the "strong"
//! colour — so body text is a step lighter than the strong colour, which
//! keeps **bold** visibly different from plain text.
//!
//! The app's controls use a compact type scale; documents use a larger,
//! more readable one (see [`document_text`]).

use eframe::egui::{self, Color32, FontFamily, FontId, TextStyle, Theme};

/// Colours for one theme.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    pub(crate) bg: Color32,
    /// Body text.
    pub(crate) fg: Color32,
    /// Headings, **bold** and focused controls.
    pub(crate) strong: Color32,
    /// Secondary text: status bar, blockquotes, hints.
    pub(crate) muted: Color32,
    pub(crate) link: Color32,
    pub(crate) border: Color32,
    /// Fields and code blocks.
    pub(crate) code_bg: Color32,
    pub(crate) inline_code_bg: Color32,
    /// Find highlights, in the editor and the preview.
    pub(crate) find_match: Color32,
    pub(crate) find_active: Color32,
}

impl Palette {
    /// The palette for the theme `ui` is drawn in.
    pub(crate) fn of(ui: &egui::Ui) -> &'static Palette {
        if ui.visuals().dark_mode {
            &DARK
        } else {
            &LIGHT
        }
    }
}

pub(crate) const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xff, 0xff, 0xff),
    fg: Color32::from_rgb(0x32, 0x39, 0x41),
    strong: Color32::from_rgb(0x00, 0x00, 0x00),
    muted: Color32::from_rgb(0x59, 0x63, 0x6e),
    link: Color32::from_rgb(0x09, 0x69, 0xda),
    border: Color32::from_rgb(0xd1, 0xd9, 0xe0),
    code_bg: Color32::from_rgb(0xf6, 0xf8, 0xfa),
    inline_code_bg: Color32::from_rgb(0xef, 0xf1, 0xf3),
    find_match: Color32::from_rgba_unmultiplied_const(255, 210, 0, 90),
    find_active: Color32::from_rgba_unmultiplied_const(255, 140, 0, 150),
};

pub(crate) const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x0d, 0x11, 0x17),
    fg: Color32::from_rgb(0xc9, 0xd1, 0xd9),
    strong: Color32::from_rgb(0xff, 0xff, 0xff),
    muted: Color32::from_rgb(0x91, 0x98, 0xa1),
    link: Color32::from_rgb(0x44, 0x93, 0xf8),
    border: Color32::from_rgb(0x3d, 0x44, 0x4d),
    code_bg: Color32::from_rgb(0x15, 0x1b, 0x23),
    inline_code_bg: Color32::from_rgb(0x26, 0x2c, 0x36),
    find_match: Color32::from_rgba_unmultiplied_const(255, 200, 0, 50),
    find_active: Color32::from_rgba_unmultiplied_const(255, 160, 0, 130),
};

/// Text sizes for the app's controls (points).
const UI_BODY: f32 = 14.0;
const UI_SMALL: f32 = 11.5;
const UI_MONO: f32 = 13.0;
const UI_HEADING: f32 = 20.0;

/// Text sizes for documents, as GitHub renders them: 16 pt body, code at
/// ~85%. The heading size is the `#` level; `egui_commonmark` steps the other
/// levels down evenly towards the body size (28, 26, 24, 22, 20, 18).
const DOC_BODY: f32 = 16.0;
const DOC_MONO: f32 = 14.0;
const DOC_HEADING: f32 = 28.0;
/// Space between paragraphs and other blocks in a document.
const DOC_BLOCK_SPACING: f32 = 8.0;

/// Apply the palettes and UI type scale to both themes.
pub(crate) fn install(ctx: &egui::Context) {
    for (theme, palette) in [(Theme::Light, &LIGHT), (Theme::Dark, &DARK)] {
        ctx.style_mut_of(theme, |style| apply(style, palette));
    }
}

fn apply(style: &mut egui::Style, p: &Palette) {
    let v = &mut style.visuals;
    v.panel_fill = p.bg;
    v.window_fill = p.bg;
    v.extreme_bg_color = p.code_bg;
    v.faint_bg_color = p.code_bg;
    v.code.bg_color = p.inline_code_bg;
    v.hyperlink_color = p.link;
    v.weak_text_color = Some(p.muted);
    v.window_stroke.color = p.border;
    v.widgets.noninteractive.fg_stroke.color = p.fg;
    v.widgets.noninteractive.bg_stroke.color = p.border;
    v.widgets.inactive.fg_stroke.color = p.fg;
    v.widgets.hovered.fg_stroke.color = p.strong;
    v.widgets.active.fg_stroke.color = p.strong;
    v.widgets.open.fg_stroke.color = p.strong;

    set_sizes(style, UI_BODY, UI_MONO, UI_HEADING);
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(UI_BODY));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(UI_SMALL));
}

fn set_sizes(style: &mut egui::Style, body: f32, mono: f32, heading: f32) {
    let ts = &mut style.text_styles;
    ts.insert(TextStyle::Body, FontId::new(body, FontFamily::Proportional));
    ts.insert(
        TextStyle::Monospace,
        FontId::new(mono, FontFamily::Monospace),
    );
    ts.insert(
        TextStyle::Heading,
        FontId::new(heading, FontFamily::Proportional),
    );
}

/// Switch `ui` to the document type scale (for the preview).
pub(crate) fn document_text(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    set_sizes(style, DOC_BODY, DOC_MONO, DOC_HEADING);
    style.spacing.item_spacing.y = DOC_BLOCK_SPACING;
}

/// Switch `ui` to the editor's text size.
pub(crate) fn editor_text(ui: &mut egui::Ui) {
    set_sizes(ui.style_mut(), DOC_BODY, DOC_MONO, DOC_HEADING);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f64 {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// WCAG 2.2 SC 1.4.3: text needs 4.5:1 against what it sits on.
    #[test]
    fn text_meets_wcag_contrast() {
        for (name, p) in [("light", LIGHT), ("dark", DARK)] {
            for (what, fg, bg) in [
                ("body", p.fg, p.bg),
                ("strong", p.strong, p.bg),
                ("muted", p.muted, p.bg),
                ("link", p.link, p.bg),
                ("body on code", p.fg, p.code_bg),
                ("muted on code", p.muted, p.code_bg),
                ("inline code", p.fg, p.inline_code_bg),
            ] {
                let ratio = contrast(fg, bg);
                assert!(ratio >= 4.5, "{name} {what}: {ratio:.2}:1");
            }
        }
    }

    /// Bold is only a colour, so it must stand out from body text.
    #[test]
    fn bold_is_distinguishable_from_body() {
        for (name, p) in [("light", LIGHT), ("dark", DARK)] {
            let ratio = contrast(p.strong, p.fg);
            assert!(ratio >= 1.4, "{name}: strong vs body only {ratio:.2}:1");
        }
    }

    // egui_commonmark interpolates h2..h6 between the heading and body
    // sizes, so the gap between them sets how distinct the levels are.
    const _: () = assert!(DOC_HEADING > DOC_BODY * 1.5);
    const _: () = assert!(DOC_MONO < DOC_BODY);
}
