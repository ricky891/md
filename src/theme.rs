//! Colours, shapes and type sizes.
//!
//! The look is calm and quiet: warm neutral greys, a slightly darker
//! sidebar, frameless controls that only show a fill on hover, generous
//! rounding and soft shadows on floating cards.
//!
//! Every text/background pair is checked against the WCAG 2.2 contrast
//! minimum (4.5:1) in the tests below. egui has no font weights — bold is
//! drawn in the "strong" colour — so body text is a step softer than the
//! strong colour, which keeps **bold** visibly different from plain text.
//!
//! The app's controls use a compact type scale; documents use a larger,
//! more readable one (see [`document_text`]).

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Theme, Vec2,
};

/// Colours for one theme.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    /// The document area and header.
    pub(crate) bg: Color32,
    /// The sidebar.
    pub(crate) sidebar: Color32,
    /// Floating cards: find bar, menus, dialogs.
    pub(crate) card: Color32,
    /// Fill under the pointer.
    pub(crate) hover: Color32,
    /// Fill of the selected row or toggle.
    pub(crate) selected: Color32,
    /// Body text.
    pub(crate) fg: Color32,
    /// Headings, **bold**, titles and active controls.
    pub(crate) strong: Color32,
    /// Secondary text: section headers, status bar, blockquotes, hints.
    pub(crate) muted: Color32,
    pub(crate) link: Color32,
    /// Warm accent for focus, the unsaved dot and the primary button.
    pub(crate) accent: Color32,
    pub(crate) border: Color32,
    /// Code blocks.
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
    bg: Color32::from_rgb(0xfa, 0xf9, 0xf5),
    sidebar: Color32::from_rgb(0xf2, 0xf0, 0xe8),
    card: Color32::from_rgb(0xff, 0xff, 0xff),
    hover: Color32::from_rgb(0xea, 0xe7, 0xde),
    selected: Color32::from_rgb(0xe2, 0xdf, 0xd4),
    fg: Color32::from_rgb(0x3a, 0x39, 0x35),
    strong: Color32::from_rgb(0x14, 0x14, 0x13),
    muted: Color32::from_rgb(0x5f, 0x5d, 0x56),
    link: Color32::from_rgb(0x1f, 0x5f, 0xc4),
    accent: Color32::from_rgb(0xc1, 0x5f, 0x3c),
    border: Color32::from_rgb(0xe0, 0xdd, 0xd2),
    code_bg: Color32::from_rgb(0xf0, 0xee, 0xe6),
    inline_code_bg: Color32::from_rgb(0xeb, 0xe8, 0xdf),
    find_match: Color32::from_rgba_unmultiplied_const(255, 210, 0, 90),
    find_active: Color32::from_rgba_unmultiplied_const(255, 140, 0, 150),
};

pub(crate) const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x26, 0x26, 0x24),
    sidebar: Color32::from_rgb(0x1f, 0x1e, 0x1d),
    card: Color32::from_rgb(0x30, 0x30, 0x2e),
    hover: Color32::from_rgb(0x34, 0x33, 0x30),
    selected: Color32::from_rgb(0x3d, 0x3c, 0x38),
    fg: Color32::from_rgb(0xd9, 0xd7, 0xcf),
    strong: Color32::from_rgb(0xff, 0xff, 0xff),
    muted: Color32::from_rgb(0xae, 0xac, 0xa4),
    link: Color32::from_rgb(0x8c, 0xb4, 0xff),
    accent: Color32::from_rgb(0xd9, 0x77, 0x57),
    border: Color32::from_rgb(0x3c, 0x3b, 0x37),
    code_bg: Color32::from_rgb(0x1f, 0x1e, 0x1d),
    inline_code_bg: Color32::from_rgb(0x36, 0x35, 0x31),
    find_match: Color32::from_rgba_unmultiplied_const(255, 200, 0, 50),
    find_active: Color32::from_rgba_unmultiplied_const(255, 160, 0, 130),
};

/// Text sizes for the app's controls (points).
const UI_BODY: f32 = 14.0;
const UI_SMALL: f32 = 12.0;
const UI_MONO: f32 = 13.0;
const UI_HEADING: f32 = 20.0;

/// Text sizes for documents: 16 pt body, code at ~85%. The heading size is
/// the `#` level; `egui_commonmark` steps the other levels down evenly
/// towards the body size (28, 26, 24, 22, 20, 18).
const DOC_BODY: f32 = 16.0;
const DOC_MONO: f32 = 14.0;
const DOC_HEADING: f32 = 28.0;
/// Space between paragraphs and other blocks in a document.
const DOC_BLOCK_SPACING: f32 = 8.0;

/// Corner rounding, in points.
pub(crate) const RADIUS: u8 = 8;
pub(crate) const CARD_RADIUS: u8 = 12;

/// Apply the palettes, shapes and UI type scale to both themes.
pub(crate) fn install(ctx: &egui::Context) {
    for (theme, palette) in [(Theme::Light, &LIGHT), (Theme::Dark, &DARK)] {
        ctx.style_mut_of(theme, |style| apply(style, palette));
    }
}

fn apply(style: &mut egui::Style, p: &Palette) {
    let radius = CornerRadius::same(RADIUS);
    let shadow_alpha = if p.bg == DARK.bg { 90 } else { 28 };
    let v = &mut style.visuals;
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(CARD_RADIUS);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow = Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(shadow_alpha),
    };
    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(shadow_alpha),
    };
    v.extreme_bg_color = p.code_bg;
    v.text_edit_bg_color = Some(p.card);
    v.faint_bg_color = p.code_bg;
    v.code.bg_color = p.inline_code_bg;
    v.hyperlink_color = p.link;
    v.weak_text_color = Some(p.muted);
    v.selection.bg_fill = p.selected;
    v.selection.stroke = Stroke::new(1.0, p.strong);
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;

    let w = &mut v.widgets;
    w.noninteractive.fg_stroke.color = p.fg;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.corner_radius = radius;
    // Controls are frameless until hovered.
    w.inactive.fg_stroke.color = p.fg;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_fill = p.card;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.corner_radius = radius;
    w.hovered.fg_stroke.color = p.strong;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;
    w.active.fg_stroke.color = p.strong;
    w.active.weak_bg_fill = p.selected;
    w.active.bg_fill = p.selected;
    w.active.bg_stroke = Stroke::NONE;
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;
    w.open.fg_stroke.color = p.strong;
    w.open.weak_bg_fill = p.selected;
    w.open.bg_fill = p.selected;
    w.open.bg_stroke = Stroke::NONE;
    w.open.corner_radius = radius;

    let s = &mut style.spacing;
    s.item_spacing = Vec2::new(8.0, 6.0);
    s.button_padding = Vec2::new(8.0, 4.0);
    s.interact_size.y = 26.0;
    s.menu_margin = Margin::same(6);
    s.window_margin = Margin::same(16);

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
            for (bg_name, bg) in [
                ("page", p.bg),
                ("sidebar", p.sidebar),
                ("card", p.card),
                ("hovered row", p.hover),
                ("selected row", p.selected),
            ] {
                for (what, fg) in [("body", p.fg), ("strong", p.strong), ("muted", p.muted)] {
                    let ratio = contrast(fg, bg);
                    assert!(ratio >= 4.5, "{name} {what} on {bg_name}: {ratio:.2}:1");
                }
            }
            for (what, fg, bg) in [
                ("link", p.link, p.bg),
                ("body on code", p.fg, p.code_bg),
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

    /// The sidebar, page and hover states must be visibly different.
    #[test]
    fn surfaces_are_distinguishable() {
        for (name, p) in [("light", LIGHT), ("dark", DARK)] {
            for (a, b, what) in [
                (p.sidebar, p.bg, "sidebar vs page"),
                (p.hover, p.sidebar, "hover vs sidebar"),
                (p.selected, p.hover, "selected vs hover"),
            ] {
                assert_ne!(a, b, "{name}: {what}");
                assert!(contrast(a, b) >= 1.05, "{name}: {what} too similar");
            }
        }
    }

    // egui_commonmark interpolates h2..h6 between the heading and body
    // sizes, so the gap between them sets how distinct the levels are.
    const _: () = assert!(DOC_HEADING > DOC_BODY * 1.5);
    const _: () = assert!(DOC_MONO < DOC_BODY);
}
