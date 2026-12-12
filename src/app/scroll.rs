//! Scroll positions and Split-view scroll syncing.

use eframe::egui;

/// Scroll position of a pane, as of the last frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScrollInfo {
    pub(crate) offset: f32,
    pub(crate) max: f32,
    pub(crate) rect: egui::Rect,
}

impl Default for ScrollInfo {
    fn default() -> Self {
        Self {
            offset: 0.0,
            max: 0.0,
            rect: egui::Rect::NOTHING,
        }
    }
}

impl ScrollInfo {
    pub(crate) fn from_output<R>(out: &egui::scroll_area::ScrollAreaOutput<R>) -> Self {
        Self {
            offset: out.state.clamped_offset().y,
            max: (out.content_size.y - out.inner_rect.height()).max(0.0),
            rect: out.inner_rect,
        }
    }

    /// How far down the content we are, from 0 to 1.
    pub(crate) fn fraction(&self) -> f32 {
        if self.max > 0.0 {
            (self.offset / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn moved_since(&self, before: &Self) -> bool {
        (self.offset - before.offset).abs() > 0.5
    }
}

/// Both panes, this frame and last.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Panes {
    pub(crate) editor: ScrollInfo,
    pub(crate) preview: ScrollInfo,
}

/// Which pane the user is driving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leader {
    Editor,
    Preview,
}

/// A scroll offset to apply to one pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SyncTo {
    Editor(f32),
    Preview(f32),
}

/// If the leading pane moved, where should the other one go?
/// Proportional sync: the same fraction of the way down.
pub(crate) fn sync(before: &Panes, now: &Panes, leader: Option<Leader>) -> Option<SyncTo> {
    match leader? {
        Leader::Editor if now.editor.moved_since(&before.editor) => {
            Some(SyncTo::Preview(now.editor.fraction() * now.preview.max))
        }
        Leader::Preview if now.preview.moved_since(&before.preview) => {
            Some(SyncTo::Editor(now.preview.fraction() * now.editor.max))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(offset: f32, max: f32) -> ScrollInfo {
        ScrollInfo {
            offset,
            max,
            rect: egui::Rect::NOTHING,
        }
    }

    #[test]
    fn leader_moves_follower_proportionally() {
        let before = Panes {
            editor: pane(0.0, 1000.0),
            preview: pane(0.0, 400.0),
        };
        let now = Panes {
            editor: pane(500.0, 1000.0),
            ..before
        };
        assert_eq!(
            sync(&before, &now, Some(Leader::Editor)),
            Some(SyncTo::Preview(200.0))
        );
        assert_eq!(
            sync(&before, &now, Some(Leader::Preview)),
            None,
            "preview didn't move"
        );
        assert_eq!(sync(&before, &now, None), None);
    }

    #[test]
    fn short_content_has_zero_fraction() {
        assert!(pane(10.0, 0.0).fraction().abs() < f32::EPSILON);
    }
}
