//! Document-level undo/redo.
//!
//! Typing is grouped: consecutive changes less than [`GROUP_SECS`] apart
//! become one undo step. Toolbar formatting and other discrete edits are
//! always their own step.

use std::ops::Range;

const GROUP_SECS: f64 = 1.0;
const MAX_STEPS: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub text: String,
    /// Selection in chars.
    pub sel: Range<usize>,
}

pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    current: Snapshot,
    last_change: f64,
    /// Start a new undo step on the next change, even if typing quickly.
    break_next: bool,
}

impl History {
    pub fn new(text: &str) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            current: Snapshot {
                text: text.to_owned(),
                sel: 0..0,
            },
            last_change: f64::NEG_INFINITY,
            break_next: true,
        }
    }

    /// Note the editor's state; call every frame. Records an undo step when
    /// the text changed since the last call.
    pub fn observe(&mut self, text: &str, sel: Range<usize>, now: f64) {
        if text == self.current.text {
            self.current.sel = sel;
            return;
        }
        let grouped = !self.break_next && now - self.last_change < GROUP_SECS;
        if !grouped {
            self.push_undo(self.current.clone());
        }
        self.redo.clear();
        self.current = Snapshot {
            text: text.to_owned(),
            sel,
        };
        self.last_change = now;
        self.break_next = false;
    }

    /// Record a discrete edit (e.g. toolbar formatting) as its own step.
    pub fn record(&mut self, before: Snapshot, after: Snapshot) {
        if before.text == after.text {
            return;
        }
        self.push_undo(before);
        self.redo.clear();
        self.current = after;
        self.break_next = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Returns the state to restore, if any.
    pub fn undo(&mut self) -> Option<Snapshot> {
        let prev = self.undo.pop()?;
        self.redo
            .push(std::mem::replace(&mut self.current, prev.clone()));
        self.break_next = true;
        Some(prev)
    }

    pub fn redo(&mut self) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.undo
            .push(std::mem::replace(&mut self.current, next.clone()));
        self.break_next = true;
        Some(next)
    }

    fn push_undo(&mut self, snap: Snapshot) {
        self.undo.push(snap);
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(t: &str) -> Snapshot {
        Snapshot {
            text: t.into(),
            sel: 0..0,
        }
    }

    #[test]
    fn groups_fast_typing() {
        let mut h = History::new("");
        h.observe("a", 1..1, 0.0);
        h.observe("ab", 2..2, 0.3);
        h.observe("abc", 3..3, 0.6);
        // Pause, then more typing → second group.
        h.observe("abc d", 5..5, 3.0);
        assert_eq!(h.undo().unwrap().text, "abc");
        assert_eq!(h.undo().unwrap().text, "");
        assert!(h.undo().is_none());
        assert_eq!(h.redo().unwrap().text, "abc");
        assert_eq!(h.redo().unwrap().text, "abc d");
        assert!(h.redo().is_none());
    }

    #[test]
    fn record_is_its_own_step_and_clears_redo() {
        let mut h = History::new("x");
        h.observe("xy", 2..2, 0.0);
        h.record(snap("xy"), snap("**xy**"));
        h.observe("**xy**z", 7..7, 0.1); // typing right after: new step
        assert_eq!(h.undo().unwrap().text, "**xy**");
        assert_eq!(h.undo().unwrap().text, "xy");
        h.observe("xyQ", 3..3, 5.0);
        assert!(!h.can_redo());
        assert_eq!(h.undo().unwrap().text, "xy");
    }

    #[test]
    fn undo_restores_selection() {
        let mut h = History::new("abc");
        h.observe("abc", 1..2, 0.0);
        h.record(
            Snapshot {
                text: "abc".into(),
                sel: 1..2,
            },
            snap("a**b**c"),
        );
        assert_eq!(h.undo().unwrap().sel, 1..2);
    }
}
