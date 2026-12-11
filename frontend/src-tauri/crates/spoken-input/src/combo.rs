//! Key-binding matching. Pure logic with no operating-system calls, so it can
//! be unit tested anywhere.
//!
//! A binding is a set of keys that must all be held with nothing else held.
//! Bindings made only of modifier keys (a lone Control, say) start after a
//! short hold, so ordinary shortcuts such as Ctrl+C never trigger them.

use std::collections::{BTreeMap, BTreeSet};

/// A key or mouse button. Keyboard keys use the platform's own key code;
/// mouse buttons are `MOUSE_BASE + button number`.
pub type Key = u32;
pub const MOUSE_BASE: Key = 0x1000;

pub fn is_mouse(key: Key) -> bool {
    key >= MOUSE_BASE
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub id: u32,
    pub keys: BTreeSet<Key>,
}

impl Binding {
    pub fn new(id: u32, keys: &[Key]) -> Self {
        Self { id, keys: keys.iter().copied().collect() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// The binding is now held.
    Start(u32),
    /// A held binding was released.
    Stop(u32),
    /// A modifier-only binding was pressed and released quickly.
    Tap(u32),
    /// Capture mode: the keys chosen so far, sent as each one is pressed.
    Capturing(Vec<Key>),
    /// Capture mode finished with these keys.
    Captured(Vec<Key>),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Hide this event from other applications.
    pub swallow: bool,
    /// The event completed a binding (the platform may need to mask the key).
    pub engaged: bool,
    pub actions: Vec<Action>,
}

/// After every key is let go, capture waits this long for another key, so a
/// combination can also be pressed one key after another.
pub const CAPTURE_SETTLE_MS: u64 = 700;
/// Capture also ends this long after the last key event of any kind, so a key
/// whose release is never reported cannot leave it waiting forever. Longer
/// than the slowest key-repeat delay, so a held combination is not cut short.
pub const CAPTURE_IDLE_MS: u64 = 1500;
/// The most keys one binding can hold.
pub const CAPTURE_MAX_KEYS: usize = 4;

struct Pending {
    id: u32,
    deadline_ms: u64,
}

pub struct Matcher {
    is_modifier: fn(Key) -> bool,
    hold_delay_ms: u64,
    bindings: Vec<Binding>,
    /// Keys currently held, with the time each was pressed.
    down: BTreeMap<Key, u64>,
    swallowed: BTreeSet<Key>,
    active: Option<u32>,
    pending: Option<Pending>,
    capturing: bool,
    /// Every key pressed since capture began.
    capture_best: BTreeSet<Key>,
    /// The capture keys still held.
    capture_keys: BTreeSet<Key>,
    capture_deadline_ms: Option<u64>,
    capture_last_event_ms: u64,
}

impl Matcher {
    pub fn new(is_modifier: fn(Key) -> bool, hold_delay_ms: u64) -> Self {
        Self {
            is_modifier,
            hold_delay_ms,
            bindings: Vec::new(),
            down: BTreeMap::new(),
            swallowed: BTreeSet::new(),
            active: None,
            pending: None,
            capturing: false,
            capture_best: BTreeSet::new(),
            capture_keys: BTreeSet::new(),
            capture_deadline_ms: None,
            capture_last_event_ms: 0,
        }
    }

    /// Replace the bindings. A binding that is held right now is released.
    pub fn set_bindings(&mut self, bindings: Vec<Binding>) -> Vec<Action> {
        let mut actions = Vec::new();
        if let Some(id) = self.active.take() {
            actions.push(Action::Stop(id));
        }
        self.pending = None;
        self.bindings = bindings.into_iter().filter(|b| !b.keys.is_empty()).collect();
        actions
    }

    pub fn uses_mouse(&self) -> bool {
        self.capturing || self.bindings.iter().any(|b| b.keys.iter().any(|k| is_mouse(*k)))
    }

    pub fn begin_capture(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        if let Some(id) = self.active.take() {
            actions.push(Action::Stop(id));
        }
        self.pending = None;
        self.capturing = true;
        self.capture_best.clear();
        self.capture_keys.clear();
        self.capture_deadline_ms = None;
        actions
    }

    pub fn cancel_capture(&mut self) {
        self.capturing = false;
        self.capture_best.clear();
        self.capture_keys.clear();
        self.capture_deadline_ms = None;
    }

    pub fn is_capturing(&self) -> bool {
        self.capturing
    }

    /// Number of keys currently held (as far as we know).
    pub fn keys_down(&self) -> usize {
        self.down.len()
    }

    fn binding(&self, id: u32) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.id == id)
    }

    fn exact_match(&self) -> Option<&Binding> {
        self.bindings
            .iter()
            .find(|b| b.keys.len() == self.down.len() && b.keys.iter().all(|k| self.down.contains_key(k)))
    }

    pub fn on_key(&mut self, key: Key, pressed: bool, now_ms: u64) -> Outcome {
        if self.capturing {
            return self.on_capture_key(key, pressed, now_ms);
        }
        let mut out = Outcome::default();

        if pressed {
            if self.down.contains_key(&key) {
                // Auto-repeat of a key that is already held.
                out.swallow = self.swallowed.contains(&key);
                return out;
            }
            self.down.insert(key, now_ms);

            if self.active.is_some() {
                return out;
            }
            match self.exact_match().map(|b| (b.id, b.keys.iter().all(|k| (self.is_modifier)(*k)))) {
                Some((id, true)) => {
                    self.pending = Some(Pending { id, deadline_ms: now_ms + self.hold_delay_ms });
                    out.engaged = true;
                }
                Some((id, false)) => {
                    self.pending = None;
                    self.active = Some(id);
                    out.engaged = true;
                    out.actions.push(Action::Start(id));
                    if !(self.is_modifier)(key) {
                        out.swallow = true;
                        self.swallowed.insert(key);
                    }
                }
                None => {
                    // Another key joined a held modifier: it is an ordinary shortcut.
                    self.pending = None;
                }
            }
        } else {
            self.down.remove(&key);
            out.swallow = self.swallowed.remove(&key);

            if let Some(id) = self.active {
                if self.binding(id).map_or(true, |b| b.keys.contains(&key)) {
                    self.active = None;
                    out.actions.push(Action::Stop(id));
                }
            }
            if let Some(p) = &self.pending {
                let id = p.id;
                if self.binding(id).map_or(true, |b| b.keys.contains(&key)) {
                    self.pending = None;
                    out.actions.push(Action::Tap(id));
                }
            }
        }
        out
    }

    fn on_capture_key(&mut self, key: Key, pressed: bool, now_ms: u64) -> Outcome {
        let mut out = Outcome::default();
        self.capture_last_event_ms = now_ms;
        if pressed {
            self.down.insert(key, now_ms);
            self.capture_keys.insert(key);
            self.swallowed.insert(key);
            self.capture_deadline_ms = None;
            if self.capture_best.len() < CAPTURE_MAX_KEYS && self.capture_best.insert(key) {
                out.actions.push(Action::Capturing(self.capture_best.iter().copied().collect()));
            }
            out.swallow = true;
            out.engaged = true;
        } else {
            self.down.remove(&key);
            out.swallow = self.swallowed.remove(&key);
            if self.capture_keys.remove(&key) && self.capture_keys.is_empty() && !self.capture_best.is_empty() {
                self.capture_deadline_ms = Some(now_ms + CAPTURE_SETTLE_MS);
            }
        }
        out
    }

    /// Call regularly. Starts a modifier-only binding once it has been held
    /// alone for the hold delay.
    pub fn on_tick(&mut self, now_ms: u64) -> Vec<Action> {
        let mut actions = Vec::new();
        let settled = self.capture_deadline_ms.map_or(false, |deadline| now_ms >= deadline);
        let idle = !self.capture_best.is_empty() && now_ms >= self.capture_last_event_ms + CAPTURE_IDLE_MS;
        if self.capturing && (settled || idle) {
            let keys: Vec<Key> = self.capture_best.iter().copied().collect();
            self.cancel_capture();
            actions.push(Action::Captured(keys));
            return actions;
        }
        if let Some(p) = &self.pending {
            if now_ms >= p.deadline_ms {
                let id = p.id;
                self.pending = None;
                if self.exact_match().map(|b| b.id) == Some(id) {
                    self.active = Some(id);
                    actions.push(Action::Start(id));
                }
            }
        }
        actions
    }

    /// Forget keys the operating system says are no longer held. Guards
    /// against a missed release (for example across a lock screen), which
    /// would otherwise stop every binding from matching. Only keys held for
    /// longer than `min_age_ms` and not hidden by us are checked.
    pub fn prune(&mut self, now_ms: u64, min_age_ms: u64, os_is_down: impl Fn(Key) -> bool) -> Vec<Action> {
        let stale: Vec<Key> = self
            .down
            .iter()
            .filter(|(k, since)| {
                now_ms.saturating_sub(**since) >= min_age_ms && !self.swallowed.contains(k) && !os_is_down(**k)
            })
            .map(|(k, _)| *k)
            .collect();
        let mut actions = Vec::new();
        for key in stale {
            actions.extend(self.on_key(key, false, now_ms).actions.into_iter().filter(|a| !matches!(a, Action::Tap(_))));
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Key = 1;
    const SHIFT: Key = 2;
    const WIN: Key = 3;
    const SPACE: Key = 10;
    const C: Key = 11;
    const F9: Key = 12;
    const SIDE: Key = MOUSE_BASE + 4;

    fn is_mod(k: Key) -> bool {
        k < 10
    }

    fn matcher(bindings: Vec<Binding>) -> Matcher {
        let mut m = Matcher::new(is_mod, 200);
        m.set_bindings(bindings);
        m
    }

    #[test]
    fn single_key_starts_stops_and_is_hidden() {
        let mut m = matcher(vec![Binding::new(1, &[F9])]);
        let down = m.on_key(F9, true, 0);
        assert!(down.swallow);
        assert_eq!(down.actions, vec![Action::Start(1)]);
        // auto-repeat stays hidden and does nothing
        let rep = m.on_key(F9, true, 30);
        assert!(rep.swallow && rep.actions.is_empty());
        let up = m.on_key(F9, false, 500);
        assert!(up.swallow);
        assert_eq!(up.actions, vec![Action::Stop(1)]);
    }

    #[test]
    fn combination_hides_only_the_non_modifier() {
        let mut m = matcher(vec![Binding::new(1, &[CTRL, SPACE])]);
        let ctrl = m.on_key(CTRL, true, 0);
        assert!(!ctrl.swallow && ctrl.actions.is_empty());
        let space = m.on_key(SPACE, true, 10);
        assert!(space.swallow);
        assert_eq!(space.actions, vec![Action::Start(1)]);
        let up = m.on_key(CTRL, false, 300);
        assert!(!up.swallow);
        assert_eq!(up.actions, vec![Action::Stop(1)]);
        assert!(m.on_key(SPACE, false, 310).swallow);
    }

    #[test]
    fn lone_modifier_needs_a_hold() {
        let mut m = matcher(vec![Binding::new(1, &[CTRL])]);
        let down = m.on_key(CTRL, true, 0);
        assert!(!down.swallow && down.engaged && down.actions.is_empty());
        assert!(m.on_tick(100).is_empty());
        assert_eq!(m.on_tick(200), vec![Action::Start(1)]);
        assert_eq!(m.on_key(CTRL, false, 900).actions, vec![Action::Stop(1)]);
    }

    #[test]
    fn ctrl_c_does_not_trigger_a_ctrl_binding() {
        let mut m = matcher(vec![Binding::new(1, &[CTRL])]);
        m.on_key(CTRL, true, 0);
        let c = m.on_key(C, true, 50);
        assert!(!c.swallow && c.actions.is_empty());
        assert!(m.on_tick(400).is_empty());
        assert!(m.on_key(C, false, 420).actions.is_empty());
        assert!(m.on_key(CTRL, false, 430).actions.is_empty());
    }

    #[test]
    fn quick_press_of_a_modifier_is_a_tap() {
        let mut m = matcher(vec![Binding::new(1, &[WIN])]);
        m.on_key(WIN, true, 0);
        assert_eq!(m.on_key(WIN, false, 80).actions, vec![Action::Tap(1)]);
        assert!(m.on_tick(400).is_empty());
    }

    #[test]
    fn extra_key_held_first_blocks_the_binding() {
        let mut m = matcher(vec![Binding::new(1, &[F9])]);
        m.on_key(SHIFT, true, 0);
        let f9 = m.on_key(F9, true, 10);
        assert!(!f9.swallow && f9.actions.is_empty());
    }

    #[test]
    fn two_bindings_are_told_apart() {
        let mut m = matcher(vec![Binding::new(1, &[CTRL]), Binding::new(2, &[CTRL, SHIFT])]);
        m.on_key(CTRL, true, 0);
        m.on_key(SHIFT, true, 50);
        assert_eq!(m.on_tick(260), vec![Action::Start(2)]);
        assert_eq!(m.on_key(SHIFT, false, 600).actions, vec![Action::Stop(2)]);
    }

    #[test]
    fn mouse_side_button_works_and_is_hidden() {
        let mut m = matcher(vec![Binding::new(7, &[SIDE])]);
        assert!(m.uses_mouse());
        let down = m.on_key(SIDE, true, 0);
        assert!(down.swallow);
        assert_eq!(down.actions, vec![Action::Start(7)]);
        assert_eq!(m.on_key(SIDE, false, 100).actions, vec![Action::Stop(7)]);
    }

    #[test]
    fn capture_returns_the_largest_set_held_and_hides_everything() {
        let mut m = matcher(vec![Binding::new(1, &[F9])]);
        m.begin_capture();
        assert!(m.uses_mouse());
        assert!(m.on_key(CTRL, true, 0).swallow);
        assert!(m.on_key(SHIFT, true, 10).swallow);
        assert!(m.on_key(SPACE, true, 20).swallow);
        assert!(m.on_key(SPACE, false, 30).actions.is_empty());
        assert!(m.on_key(SHIFT, false, 40).actions.is_empty());
        let last = m.on_key(CTRL, false, 50);
        assert!(last.swallow && last.actions.is_empty());
        assert!(m.on_tick(50 + CAPTURE_SETTLE_MS - 1).is_empty());
        assert_eq!(m.on_tick(50 + CAPTURE_SETTLE_MS), vec![Action::Captured(vec![CTRL, SHIFT, SPACE])]);
        assert!(!m.is_capturing());
        // bindings work again afterwards
        assert_eq!(m.on_key(F9, true, 100).actions, vec![Action::Start(1)]);
    }

    #[test]
    fn capture_of_one_key() {
        let mut m = matcher(vec![]);
        m.begin_capture();
        assert_eq!(m.on_key(WIN, true, 0).actions, vec![Action::Capturing(vec![WIN])]);
        assert!(m.on_key(WIN, false, 10).actions.is_empty());
        assert_eq!(m.on_tick(10 + CAPTURE_SETTLE_MS), vec![Action::Captured(vec![WIN])]);
    }

    #[test]
    fn capture_accepts_keys_pressed_one_after_another() {
        let mut m = matcher(vec![]);
        m.begin_capture();
        m.on_key(CTRL, true, 0);
        m.on_key(CTRL, false, 100);
        // The second key arrives before the capture settles.
        assert_eq!(m.on_key(SPACE, true, 400).actions, vec![Action::Capturing(vec![CTRL, SPACE])]);
        assert!(m.on_tick(100 + CAPTURE_SETTLE_MS).is_empty());
        m.on_key(SPACE, false, 500);
        assert_eq!(m.on_tick(500 + CAPTURE_SETTLE_MS), vec![Action::Captured(vec![CTRL, SPACE])]);
    }

    #[test]
    fn capture_of_two_ordinary_keys_and_a_limit_of_four() {
        let mut m = matcher(vec![]);
        m.begin_capture();
        for (at, key) in [C, F9, SPACE, CTRL, SHIFT].into_iter().enumerate() {
            m.on_key(key, true, at as u64);
        }
        for key in [C, F9, SPACE, CTRL, SHIFT] {
            m.on_key(key, false, 20);
        }
        assert_eq!(m.on_tick(20 + CAPTURE_SETTLE_MS), vec![Action::Captured(vec![CTRL, SPACE, C, F9])]);
        // The chosen pair then works as a binding, whichever key goes down first.
        m.set_bindings(vec![Binding::new(1, &[C, F9])]);
        assert!(m.on_key(F9, true, 2000).actions.is_empty());
        assert_eq!(m.on_key(C, true, 2010).actions, vec![Action::Start(1)]);
        assert_eq!(m.on_key(F9, false, 2500).actions, vec![Action::Stop(1)]);
    }

    #[test]
    fn capture_finishes_even_if_a_release_is_never_reported() {
        let mut m = matcher(vec![]);
        m.begin_capture();
        m.on_key(CTRL, true, 0);
        m.on_key(WIN, true, 50);
        // Only one of the two releases ever arrives.
        m.on_key(CTRL, false, 300);
        assert!(m.on_tick(300 + CAPTURE_IDLE_MS - 1).is_empty());
        assert_eq!(m.on_tick(300 + CAPTURE_IDLE_MS), vec![Action::Captured(vec![CTRL, WIN])]);
        assert!(!m.is_capturing());
    }

    #[test]
    fn capture_is_not_cut_short_while_held_keys_repeat() {
        let mut m = matcher(vec![]);
        m.begin_capture();
        m.on_key(CTRL, true, 0);
        // The held key repeats every 400 ms for three seconds.
        for at in (400..=3000).step_by(400) {
            m.on_key(CTRL, true, at);
            assert!(m.on_tick(at + 399).is_empty(), "ended early at {at}");
        }
        m.on_key(SPACE, true, 3100);
        m.on_key(SPACE, false, 3200);
        m.on_key(CTRL, false, 3210);
        assert_eq!(m.on_tick(3210 + CAPTURE_SETTLE_MS), vec![Action::Captured(vec![CTRL, SPACE])]);
    }

    #[test]
    fn two_modifiers_work_in_either_order_and_leave_shortcuts_alone() {
        for (first, second) in [(CTRL, WIN), (WIN, CTRL)] {
            let mut m = matcher(vec![Binding::new(1, &[CTRL, WIN])]);
            assert!(m.on_key(first, true, 0).actions.is_empty());
            let completed = m.on_key(second, true, 10);
            assert!(completed.engaged && !completed.swallow && completed.actions.is_empty());
            assert!(m.on_tick(100).is_empty());
            assert_eq!(m.on_tick(10 + 200), vec![Action::Start(1)]);
            assert_eq!(m.on_key(first, false, 900).actions, vec![Action::Stop(1)]);
            assert!(m.on_key(second, false, 910).actions.is_empty());
        }
        // Ctrl + Windows + another key is a system shortcut, not dictation.
        let mut m = matcher(vec![Binding::new(1, &[CTRL, WIN])]);
        m.on_key(CTRL, true, 0);
        m.on_key(WIN, true, 10);
        assert!(m.on_key(C, true, 60).actions.is_empty());
        assert!(m.on_tick(400).is_empty());
        m.on_key(C, false, 420);
        m.on_key(WIN, false, 430);
        m.on_key(CTRL, false, 440);
        assert!(m.on_tick(900).is_empty());
    }

    #[test]
    fn changing_bindings_releases_a_held_one() {
        let mut m = matcher(vec![Binding::new(1, &[F9])]);
        m.on_key(F9, true, 0);
        assert_eq!(m.set_bindings(vec![]), vec![Action::Stop(1)]);
        // the release of the hidden key is still hidden
        assert!(m.on_key(F9, false, 10).swallow);
    }

    #[test]
    fn prune_recovers_from_a_missed_release() {
        let mut m = matcher(vec![Binding::new(1, &[F9])]);
        m.on_key(SHIFT, true, 0); // release never arrives
        assert!(m.on_key(F9, true, 5000).actions.is_empty());
        m.on_key(F9, false, 5010);
        m.prune(6000, 2000, |_| false);
        assert_eq!(m.keys_down(), 0);
        assert_eq!(m.on_key(F9, true, 6100).actions, vec![Action::Start(1)]);
    }

    #[test]
    fn prune_stops_a_held_modifier_binding_whose_release_was_missed() {
        let mut m = matcher(vec![Binding::new(1, &[CTRL])]);
        m.on_key(CTRL, true, 0);
        assert_eq!(m.on_tick(200), vec![Action::Start(1)]);
        assert_eq!(m.prune(3000, 2000, |_| false), vec![Action::Stop(1)]);
    }

    #[test]
    fn prune_leaves_recent_and_really_held_keys() {
        let mut m = matcher(vec![]);
        m.on_key(SHIFT, true, 0);
        m.prune(500, 2000, |_| false);
        assert_eq!(m.keys_down(), 1);
        m.prune(5000, 2000, |_| true);
        assert_eq!(m.keys_down(), 1);
    }
}
