//! Keyboard shortcuts handled inside egui.
//!
//! On macOS the native menu bar claims these keys first and sends the same
//! commands, so both paths behave identically.

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};

use crate::command::{Command, Mode};
use crate::format::Fmt;

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const CMD_ALT: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const CTRL_SHIFT: Modifiers = Modifiers::CTRL.plus(Modifiers::SHIFT);

const fn sc(mods: Modifiers, key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods, key)
}

/// Shortcut → command. egui matches modifiers loosely (extra Shift/Alt are
/// ignored), so variants with more modifiers must come before the plain
/// ones they extend.
pub(crate) const SHORTCUTS: &[(KeyboardShortcut, Command)] = &[
    // Consumed before the editor sees them, replacing egui's own text undo.
    (sc(CMD_SHIFT, Key::Z), Command::Redo),
    (sc(CMD, Key::Z), Command::Undo),
    (sc(CMD, Key::Y), Command::Redo),
    (sc(CMD_SHIFT, Key::S), Command::SaveAs),
    (sc(CMD, Key::S), Command::Save),
    (sc(CMD, Key::N), Command::New),
    (sc(CMD_SHIFT, Key::O), Command::OpenFolder),
    (sc(CMD, Key::O), Command::Open),
    (sc(CMD_SHIFT, Key::E), Command::ExportHtml),
    (sc(CMD, Key::P), Command::Print),
    (sc(CTRL_SHIFT, Key::Tab), Command::PrevTab),
    (sc(Modifiers::CTRL, Key::Tab), Command::NextTab),
    (sc(CMD_SHIFT, Key::OpenBracket), Command::PrevTab),
    (sc(CMD_SHIFT, Key::CloseBracket), Command::NextTab),
    (sc(CMD, Key::Backslash), Command::ToggleSidebar),
    (sc(CMD, Key::W), Command::Close),
    (sc(CMD, Key::Comma), Command::Settings),
    (sc(CMD_ALT, Key::F), Command::Replace),
    (sc(CMD, Key::F), Command::Find),
    (sc(CMD_SHIFT, Key::G), Command::FindPrev),
    (sc(CMD, Key::G), Command::FindNext),
    (sc(CMD, Key::T), Command::ToggleTheme),
    (sc(CMD, Key::Plus), Command::ZoomIn),
    (sc(CMD, Key::Equals), Command::ZoomIn),
    (sc(CMD, Key::Minus), Command::ZoomOut),
    (sc(CMD, Key::Num0), Command::ZoomReset),
    (sc(CMD, Key::E), Command::CycleMode),
    (sc(CMD, Key::Num1), Command::SetMode(Mode::View)),
    (sc(CMD, Key::Num2), Command::SetMode(Mode::Edit)),
    (sc(CMD, Key::Num3), Command::SetMode(Mode::Split)),
    (sc(CMD_SHIFT, Key::X), Command::Format(Fmt::Strike)),
    (sc(CMD, Key::B), Command::Format(Fmt::Bold)),
    (sc(CMD, Key::I), Command::Format(Fmt::Italic)),
    (sc(CMD, Key::K), Command::Format(Fmt::Link)),
    (sc(Modifiers::NONE, Key::F1), Command::Help),
];

/// Consume this frame's shortcut key presses, returning their commands.
pub(crate) fn take_commands(ctx: &egui::Context) -> Vec<Command> {
    ctx.input_mut(|i| {
        SHORTCUTS
            .iter()
            .filter(|(s, _)| i.consume_shortcut(s))
            .map(|&(_, c)| c)
            .collect()
    })
}

/// Human-readable shortcut for `cmd` ("Cmd+S", "Ctrl+S"), or "" if none.
pub(crate) fn hint(ctx: &egui::Context, cmd: Command) -> String {
    SHORTCUTS
        .iter()
        .find(|&&(_, c)| c == cmd)
        .map(|(s, _)| ctx.format_shortcut(s))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shortcut must not be shadowed by an earlier one with a subset of
    /// its modifiers (egui ignores extra Shift/Alt when matching).
    #[test]
    fn no_shortcut_is_shadowed() {
        for (i, (later, _)) in SHORTCUTS.iter().enumerate() {
            for (earlier, _) in &SHORTCUTS[..i] {
                let shadows = earlier.logical_key == later.logical_key
                    && later.modifiers.contains(earlier.modifiers)
                    && earlier.modifiers != later.modifiers;
                assert!(!shadows, "{earlier:?} shadows {later:?}");
            }
        }
    }

    #[test]
    fn no_duplicate_shortcuts() {
        for (i, (a, _)) in SHORTCUTS.iter().enumerate() {
            for (b, _) in &SHORTCUTS[i + 1..] {
                assert_ne!(a, b, "duplicate shortcut");
            }
        }
    }
}
