// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! "Hold Space and press an arrow key" selection.
//!
//! A terminal does not tell a program that a key is being held down. What we
//! do see is the stream of Space characters the keyboard produces while the
//! key is held (one at once, then after a pause a fast repeat) and the arrow
//! key that follows. This module decides from the timing whether the Spaces
//! in front of an arrow key were "Space held as a modifier" or ordinary typed
//! Spaces.

use std::time::{Duration, Instant};

use super::buffer::Pos;

/// Repeated keys arrive faster than this; nobody types Space that quickly.
const REPEAT_GAP: Duration = Duration::from_millis(150);
/// Two Spaces further apart than this were typed one after the other, not
/// produced by holding the key (the pause before key repeat starts is longer).
const MIN_REPEAT_DELAY: Duration = Duration::from_millis(200);
/// A pause longer than this ends the run of Spaces.
const MAX_REPEAT_DELAY: Duration = Duration::from_millis(1500);

/// The Spaces typed in a row since the last other key.
pub struct SpaceRun {
    /// Where the first Space was inserted.
    pub start: Pos,
    /// Number of undo steps before the first Space.
    pub undo_len: usize,
    times: Vec<Instant>,
}

impl SpaceRun {
    pub fn new(start: Pos, undo_len: usize, at: Instant) -> SpaceRun {
        SpaceRun {
            start,
            undo_len,
            times: vec![at],
        }
    }

    pub fn push(&mut self, at: Instant) {
        self.times.push(at);
    }

    pub fn count(&self) -> usize {
        self.times.len()
    }

    /// Would an arrow key arriving at `now` mean "Space is being held"?
    pub fn is_hold(&self, now: Instant, window: Duration) -> bool {
        let n = self.times.len();
        if now.saturating_duration_since(self.times[n - 1]) > window {
            return false;
        }
        if n == 1 {
            return true;
        }
        let gap = |i: usize| self.times[i + 1].saturating_duration_since(self.times[i]);
        // first gap: the pause before key repeat starts (or no gap at all if
        // the keys arrived in one burst over a slow connection)
        let first = gap(0);
        if first > MAX_REPEAT_DELAY {
            return false;
        }
        if n == 2 {
            return first >= MIN_REPEAT_DELAY || first < Duration::from_millis(15);
        }
        (1..n - 1).all(|i| gap(i) < REPEAT_GAP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(offsets_ms: &[u64]) -> (SpaceRun, Instant) {
        let t0 = Instant::now();
        let mut r = SpaceRun::new(Pos::new(0, 0), 0, t0 + Duration::from_millis(offsets_ms[0]));
        for o in &offsets_ms[1..] {
            r.push(t0 + Duration::from_millis(*o));
        }
        (r, t0)
    }

    const W: Duration = Duration::from_millis(350);

    #[test]
    fn space_then_arrow_quickly_is_a_hold() {
        let (r, t0) = run(&[0]);
        assert!(r.is_hold(t0 + Duration::from_millis(120), W));
        assert!(r.is_hold(t0 + Duration::from_millis(340), W));
    }

    #[test]
    fn space_then_arrow_later_is_typing() {
        let (r, t0) = run(&[0]);
        assert!(!r.is_hold(t0 + Duration::from_millis(600), W));
    }

    #[test]
    fn key_repeat_is_a_hold() {
        // first Space, 500 ms repeat delay, then a Space every 33 ms
        let (r, t0) = run(&[0, 500, 533, 566, 599, 632]);
        assert!(r.is_hold(t0 + Duration::from_millis(700), W));
        // repeat that has only just started
        let (r, t0) = run(&[0, 400]);
        assert!(r.is_hold(t0 + Duration::from_millis(450), W));
    }

    #[test]
    fn typed_spaces_are_not_a_hold() {
        // four Spaces typed by hand for indentation, then an arrow key
        let (r, t0) = run(&[0, 180, 360, 540]);
        assert!(!r.is_hold(t0 + Duration::from_millis(700), W));
        // double Space typed by hand
        let (r, t0) = run(&[0, 140]);
        assert!(!r.is_hold(t0 + Duration::from_millis(300), W));
        // held for a while, released, arrow pressed much later
        let (r, t0) = run(&[0, 500, 533, 566]);
        assert!(!r.is_hold(t0 + Duration::from_millis(1200), W));
    }
}
