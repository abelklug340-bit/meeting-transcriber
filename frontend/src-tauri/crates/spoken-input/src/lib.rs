//! Global key bindings, paste and microphone-in-use detection for SpOken.
//!
//! The matching logic lives in [`combo`] and is platform independent. The
//! `platform` module supplies the operating-system pieces: a low-level
//! keyboard and mouse listener, a paste keystroke, and a check for whether
//! another application is using the microphone.

pub mod capture;
pub mod carry;
pub mod combo;
pub mod meeting;
pub mod report;
pub mod sound;
pub mod text;

#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(not(any(windows, target_os = "macos")))]
#[path = "other.rs"]
mod platform;

use combo::{Action, Binding, Key, Matcher, Outcome};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long a modifier-only binding must be held alone before it starts.
pub const HOLD_DELAY_MS: u64 = 220;
/// Marks keystrokes we generate ourselves so the listener ignores them.
pub(crate) const INJECT_MARK: usize = 0x5350_4F4B; // "SPOK"

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListenerStatus {
    Running,
    /// The operating system has not granted the permission the listener needs.
    NeedsPermission,
    NotStarted,
    Unsupported,
    Failed(String),
}

pub(crate) struct Engine {
    matcher: Mutex<Matcher>,
    tx: Mutex<Sender<Action>>,
    started: Instant,
    status: Mutex<ListenerStatus>,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();

pub(crate) fn engine() -> Option<&'static Engine> {
    ENGINE.get()
}

impl Engine {
    pub(crate) fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn send(&self, actions: Vec<Action>) {
        if actions.is_empty() {
            return;
        }
        if let Ok(tx) = self.tx.lock() {
            for action in actions {
                let _ = tx.send(action);
            }
        }
    }

    /// Feed one key event through the matcher. Called from the platform
    /// listener; must stay fast.
    pub(crate) fn handle_key(&self, key: Key, pressed: bool) -> Outcome {
        let now = self.now_ms();
        let mut outcome = match self.matcher.lock() {
            Ok(mut m) => m.on_key(key, pressed, now),
            Err(_) => return Outcome::default(),
        };
        self.send(std::mem::take(&mut outcome.actions));
        outcome
    }

    pub(crate) fn set_status(&self, status: ListenerStatus) {
        if let Ok(mut s) = self.status.lock() {
            *s = status;
        }
    }

    #[allow(dead_code)] // used by the Windows listener only
    pub(crate) fn uses_mouse(&self) -> bool {
        self.matcher.lock().map(|m| m.uses_mouse()).unwrap_or(false)
    }
}

/// Start the listener. `on_action` is called on a background thread. Calling
/// this more than once has no further effect.
pub fn start(on_action: impl Fn(Action) + Send + 'static) {
    let (tx, rx) = mpsc::channel::<Action>();
    let fresh = ENGINE
        .set(Engine {
            matcher: Mutex::new(Matcher::new(platform::is_modifier, HOLD_DELAY_MS)),
            tx: Mutex::new(tx),
            started: Instant::now(),
            status: Mutex::new(ListenerStatus::NotStarted),
        })
        .is_ok();
    if !fresh {
        return;
    }

    std::thread::Builder::new()
        .name("spoken-input-dispatch".into())
        .spawn(move || {
            while let Ok(action) = rx.recv() {
                on_action(action);
            }
        })
        .ok();

    std::thread::Builder::new()
        .name("spoken-input-tick".into())
        .spawn(|| {
            let Some(engine) = engine() else { return };
            let mut ticks: u32 = 0;
            loop {
                std::thread::sleep(Duration::from_millis(30));
                ticks = ticks.wrapping_add(1);
                let now = engine.now_ms();
                let actions = match engine.matcher.lock() {
                    Ok(mut m) => {
                        let mut actions = m.on_tick(now);
                        if ticks % 33 == 0 && m.keys_down() > 0 {
                            actions.extend(m.prune(now, 2000, platform::os_is_down));
                        }
                        actions
                    }
                    Err(_) => Vec::new(),
                };
                engine.send(actions);
            }
        })
        .ok();

    platform::spawn_listener();
}

pub fn status() -> ListenerStatus {
    match engine() {
        Some(e) => e.status.lock().map(|s| s.clone()).unwrap_or(ListenerStatus::NotStarted),
        None => ListenerStatus::NotStarted,
    }
}

/// Replace the active bindings.
pub fn set_bindings(bindings: Vec<Binding>) {
    if let Some(e) = engine() {
        let actions = e.matcher.lock().map(|mut m| m.set_bindings(bindings)).unwrap_or_default();
        e.send(actions);
        platform::bindings_changed();
    }
}

/// The next keys pressed are reported as `Action::Captured` and hidden from
/// other applications.
pub fn begin_capture() {
    if let Some(e) = engine() {
        let actions = e.matcher.lock().map(|mut m| m.begin_capture()).unwrap_or_default();
        e.send(actions);
        platform::bindings_changed();
    }
}

pub fn cancel_capture() {
    if let Some(e) = engine() {
        if let Ok(mut m) = e.matcher.lock() {
            m.cancel_capture();
        }
        platform::bindings_changed();
    }
}

/// Number of keys currently held, as far as the listener knows.
pub fn keys_down() -> usize {
    engine().and_then(|e| e.matcher.lock().ok().map(|m| m.keys_down())).unwrap_or(0)
}

pub fn key_name(key: Key) -> String {
    platform::key_name(key)
}

/// A readable name such as "Ctrl + Space", modifiers first.
pub fn combo_name(keys: &[Key]) -> String {
    let mut sorted: Vec<Key> = keys.to_vec();
    sorted.sort_by_key(|k| (!platform::is_modifier(*k), platform::name_order(*k), *k));
    sorted.dedup();
    sorted.iter().map(|k| key_name(*k)).collect::<Vec<_>>().join(" + ")
}

/// Bindings offered as one-click choices on this system, the default first.
pub fn key_presets() -> Vec<Vec<Key>> {
    platform::key_presets()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComboCheck {
    /// Set when the combination cannot be used, with the reason.
    pub refused: Option<String>,
    /// Set when the combination works but has a side effect worth knowing.
    pub warning: Option<String>,
}

pub fn check_combo(keys: &[Key]) -> ComboCheck {
    let mut check = ComboCheck::default();
    if keys.is_empty() {
        check.refused = Some("No key was pressed.".into());
        return check;
    }
    if let Some(reason) = platform::reserved_reason(keys) {
        check.refused = Some(reason.into());
        return check;
    }
    let all_plain = keys.iter().all(|k| !platform::is_modifier(*k));
    if all_plain && keys.iter().any(|k| platform::is_typing_key(*k)) {
        check.warning = Some(
            "This key will stop typing normally while SpOken is running. Add a modifier such as Ctrl if that gets in the way."
                .into(),
        );
        if keys.len() > 1 {
            check.warning = Some(
                "The first of these keys you press will still do its normal job, such as typing its letter. A combination with Ctrl, Alt, Shift or the Windows key avoids that."
                    .into(),
            );
        }
    } else if keys.iter().filter(|k| !platform::is_modifier(**k)).count() > 1 {
        check.warning = Some(
            "Hold the modifier first. Only the last key you press is hidden from other apps, so the others may still do their normal job."
                .into(),
        );
    } else if let Some(warning) = platform::combo_warning(keys) {
        check.warning = Some(warning.into());
    }
    check
}

/// Send the system paste keystroke (Ctrl+V, or Cmd+V on a Mac) to whichever
/// application has the keyboard.
pub fn send_paste() -> Result<(), String> {
    platform::send_paste()
}

/// Insert Unicode text into the focused application without replacing its clipboard.
pub fn insert_text(text: &str) -> Result<(), String> { platform::insert_text(text) }

/// Give the calling thread the priority an audio thread needs, on systems
/// where it has to be asked for. Call it from the microphone callback
/// itself. Returns whether the priority was raised.
pub fn raise_audio_thread() -> bool {
    platform::raise_audio_thread()
}

/// Whether the permission needed to listen for keys and paste has been
/// granted. Always true where no permission is needed.
pub fn input_permission_granted() -> bool {
    platform::input_permission_granted()
}

/// Names of other applications using the microphone right now. `None` when
/// this cannot be determined on this system. On a Mac the application cannot
/// be identified, so a single generic entry is returned.
pub fn mic_users() -> Option<Vec<String>> {
    platform::mic_users()
}
