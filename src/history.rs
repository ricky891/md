//! Document-level undo/redo.
//!
//! Typing is grouped: consecutive changes less than [`GROUP_SECS`] apart
//! become one undo step. Toolbar formatting and other discrete edits are
//! always their own step.
//!
//! Each step stores a full snapshot of the text, which keeps the logic
//! simple and correct. Memory is bounded by both a step count and a byte
//! budget, so huge documents keep fewer steps rather than growing without
//! limit.

use std::collections::VecDeque;
use std::ops::Range;

const GROUP_SECS: f64 = 1.0;
const MAX_STEPS: usize = 500;
/// Total bytes of text kept across all undo snapshots.
const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) text: String,
    /// Selection in chars.
    pub(crate) sel: Range<usize>,
}

#[derive(Debug)]
pub(crate) struct History {
    /// Oldest first.
    undo: VecDeque<Snapshot>,
    undo_bytes: usize,
    redo: Vec<Snapshot>,
    current: Snapshot,
    /// Document revision `current` corresponds to.
    current_revision: Option<u64>,
    last_change: f64,
    /// Start a new undo step on the next change, even if typing quickly.
    break_next: bool,
}

impl History {
    pub(crate) fn new(text: &str) -> Self {
        Self {
            undo: VecDeque::new(),
            undo_bytes: 0,
            redo: Vec::new(),
            current: Snapshot {
                text: text.to_owned(),
                sel: 0..0,
            },
            current_revision: None,
            last_change: f64::NEG_INFINITY,
            break_next: true,
        }
    }

    /// Note the editor's state; call every frame. Records an undo step when
    /// the text changed since the last call. The text is only compared when
    /// `revision` changed, so unchanged frames are cheap.
    pub(crate) fn observe(&mut self, revision: u64, text: &str, sel: Range<usize>, now: f64) {
        let unchanged = self.current_revision == Some(revision) || text == self.current.text;
        self.current_revision = Some(revision);
        if unchanged {
            self.current.sel = sel;
            return;
        }
        let grouped = !self.break_next && now - self.last_change < GROUP_SECS;
        let new = Snapshot {
            text: text.to_owned(),
            sel,
        };
        let previous = std::mem::replace(&mut self.current, new);
        if !grouped {
            self.push_undo(previous);
        }
        self.redo.clear();
        self.last_change = now;
        self.break_next = false;
    }

    /// Record a discrete edit (e.g. toolbar formatting) as its own step.
    pub(crate) fn record(&mut self, before: Snapshot, after: Snapshot) {
        if before.text == after.text {
            return;
        }
        self.push_undo(before);
        self.redo.clear();
        self.current = after;
        self.break_next = true;
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Step back. Returns the state to restore, if any.
    pub(crate) fn undo(&mut self) -> Option<Snapshot> {
        let prev = self.undo.pop_back()?;
        self.undo_bytes -= prev.text.len();
        self.redo
            .push(std::mem::replace(&mut self.current, prev.clone()));
        self.break_next = true;
        Some(prev)
    }

    /// Step forward again. Returns the state to restore, if any.
    pub(crate) fn redo(&mut self) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        let prev = std::mem::replace(&mut self.current, next.clone());
        self.push_undo(prev);
        self.break_next = true;
        Some(next)
    }

    fn push_undo(&mut self, snap: Snapshot) {
        self.undo_bytes += snap.text.len();
        self.undo.push_back(snap);
        while self.undo.len() > MAX_STEPS || (self.undo_bytes > MAX_BYTES && self.undo.len() > 1) {
            if let Some(old) = self.undo.pop_front() {
                self.undo_bytes -= old.text.len();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh revision number per call, as the document would produce.
    fn rev() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    fn snap(t: &str) -> Snapshot {
        Snapshot {
            text: t.into(),
            sel: 0..0,
        }
    }

    #[test]
    fn groups_fast_typing() {
        let mut h = History::new("");
        h.observe(rev(), "a", 1..1, 0.0);
        h.observe(rev(), "ab", 2..2, 0.3);
        h.observe(rev(), "abc", 3..3, 0.6);
        // Pause, then more typing → second group.
        h.observe(rev(), "abc d", 5..5, 3.0);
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
        h.observe(rev(), "xy", 2..2, 0.0);
        h.record(snap("xy"), snap("**xy**"));
        h.observe(rev(), "**xy**z", 7..7, 0.1); // typing right after: new step
        assert_eq!(h.undo().unwrap().text, "**xy**");
        assert_eq!(h.undo().unwrap().text, "xy");
        h.observe(rev(), "xyQ", 3..3, 5.0);
        assert!(!h.can_redo());
        assert_eq!(h.undo().unwrap().text, "xy");
    }

    #[test]
    fn undo_restores_selection() {
        let mut h = History::new("abc");
        h.observe(rev(), "abc", 1..2, 0.0);
        h.record(
            Snapshot {
                text: "abc".into(),
                sel: 1..2,
            },
            snap("a**b**c"),
        );
        assert_eq!(h.undo().unwrap().sel, 1..2);
    }

    #[test]
    fn step_limit_drops_oldest() {
        let mut h = History::new("");
        for i in 0..MAX_STEPS + 10 {
            h.record(snap(&i.to_string()), snap(&(i + 1).to_string()));
        }
        assert_eq!(h.undo.len(), MAX_STEPS);
        assert_eq!(h.undo.front().unwrap().text, "10");
        assert_eq!(
            h.undo_bytes,
            h.undo.iter().map(|s| s.text.len()).sum::<usize>()
        );
    }

    #[test]
    fn byte_budget_bounds_memory() {
        let big = "x".repeat(MAX_BYTES / 3 + 1);
        let mut h = History::new("");
        for i in 0..5 {
            h.record(snap(&format!("{big}{i}")), snap(&format!("{big}{}", i + 1)));
        }
        assert!(h.undo_bytes <= MAX_BYTES);
        assert_eq!(h.undo.len(), 2);
    }
}
