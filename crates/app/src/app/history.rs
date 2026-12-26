//! Undo and redo for the look, the crop and the trim.

use std::time::{Duration, Instant};

use gpui_kit::*;
use zyan_engine::edit::Edit;
use zyan_engine::render::Params;

use super::Zyan;

/// How many steps are kept.
const CAP: usize = 100;
/// Changes that keep coming (a slider drag, a colour sweep) within this long of each other are one step.
const MERGE: Duration = Duration::from_millis(500);

/// Everything undo can bring back.
#[derive(Clone)]
pub(super) struct Snapshot {
    pub params: Params,
    pub edit: Edit,
}

/// The two stacks. `T` is whatever a step restores.
pub(super) struct History<T> {
    undo: Vec<T>,
    redo: Vec<T>,
    /// When the last change that counts as ongoing was seen.
    last: Option<Instant>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        History { undo: Vec::new(), redo: Vec::new(), last: None }
    }
}

impl<T> History<T> {
    /// Call with the state *before* a change. A `continuous` change joins the step before it when it follows closely.
    pub fn checkpoint(&mut self, before: T, continuous: bool, now: Instant) {
        let joins = continuous && self.last.is_some_and(|t| now.duration_since(t) < MERGE);
        self.last = continuous.then_some(now);
        if joins {
            return;
        }
        self.redo.clear();
        self.undo.push(before);
        if self.undo.len() > CAP {
            self.undo.remove(0);
        }
    }

    /// The state to go back to, given the current one (which becomes the redo step).
    pub fn undo(&mut self, current: T) -> Option<T> {
        let back = self.undo.pop()?;
        self.redo.push(current);
        self.last = None;
        Some(back)
    }

    pub fn redo(&mut self, current: T) -> Option<T> {
        let forward = self.redo.pop()?;
        self.undo.push(current);
        self.last = None;
        Some(forward)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

impl Zyan {
    fn snapshot(&self) -> Snapshot {
        Snapshot { params: self.params.clone(), edit: self.edit }
    }

    /// Records the state before a change. `continuous` is for things that fire many times in a row.
    pub(super) fn checkpoint(&mut self, continuous: bool) {
        let before = self.snapshot();
        self.history.checkpoint(before, continuous, Instant::now());
    }

    fn restore(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        self.params = snapshot.params;
        self.edit = snapshot.edit;
        self.sync_inputs(window, cx);
        self.zoom.update(cx, |s, cx| s.set_value(self.edit.crop.zoom as f32, window, cx));
        self.push_params();
        self.push_edit();
        cx.notify();
    }

    pub(super) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.snapshot();
        if let Some(back) = self.history.undo(current) {
            self.restore(back, window, cx);
        }
    }

    pub(super) fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.snapshot();
        if let Some(forward) = self.history.redo(current) {
            self.restore(forward, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    // not `super::*`: that would pull in gpui's own `#[test]` macro
    use std::time::{Duration, Instant};

    use super::History;

    fn at(ms: u64, base: Instant) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn undo_and_redo_walk_the_steps() {
        let (mut h, t) = (History::default(), Instant::now());
        h.checkpoint(1, false, t);
        h.checkpoint(2, false, t);
        assert_eq!(h.undo(3), Some(2));
        assert_eq!(h.undo(2), Some(1));
        assert_eq!(h.undo(1), None);
        assert_eq!(h.redo(1), Some(2));
        assert_eq!(h.redo(2), Some(3));
        assert_eq!(h.redo(3), None);
    }

    #[test]
    fn a_new_change_drops_the_redo_steps() {
        let (mut h, t) = (History::default(), Instant::now());
        h.checkpoint(1, false, t);
        h.undo(2);
        assert!(h.can_redo());
        h.checkpoint(1, false, t);
        assert!(!h.can_redo());
    }

    #[test]
    fn a_drag_is_one_step() {
        let (mut h, t) = (History::default(), Instant::now());
        // the first event of a drag checkpoints, the ones that follow closely join it
        for (i, ms) in [0, 40, 90, 200, 450, 800].into_iter().enumerate() {
            h.checkpoint(i, true, at(ms, t));
        }
        assert_eq!(h.undo(99), Some(0));
        assert_eq!(h.undo(0), None);
    }

    #[test]
    fn a_pause_starts_a_new_step() {
        let (mut h, t) = (History::default(), Instant::now());
        h.checkpoint(1, true, at(0, t));
        h.checkpoint(2, true, at(900, t));
        assert_eq!(h.undo(3), Some(2));
        assert_eq!(h.undo(2), Some(1));
    }

    #[test]
    fn a_discrete_change_always_counts_and_ends_the_merge() {
        let (mut h, t) = (History::default(), Instant::now());
        h.checkpoint(1, true, at(0, t));
        h.checkpoint(2, false, at(10, t));
        h.checkpoint(3, true, at(20, t));
        assert_eq!(h.undo(4), Some(3));
        assert_eq!(h.undo(3), Some(2));
        assert_eq!(h.undo(2), Some(1));
    }

    #[test]
    fn keeps_the_last_hundred_steps() {
        let (mut h, t) = (History::default(), Instant::now());
        for i in 0..150 {
            h.checkpoint(i, false, t);
        }
        let mut n = 0;
        let mut cur = 150;
        while let Some(back) = h.undo(cur) {
            cur = back;
            n += 1;
        }
        assert_eq!((n, cur), (100, 50));
    }
}
