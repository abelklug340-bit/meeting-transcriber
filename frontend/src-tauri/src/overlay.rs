//! A small always-on-top window that never takes the keyboard. It shows the
//! dictation indicator and the "call detected" prompt.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const LABEL: &str = "overlay";
const PILL_SIZE: (f64, f64) = (340.0, 64.0);
const PROMPT_SIZE: (f64, f64) = (400.0, 150.0);

/// Bumped on every change so a delayed hide never hides something newer.
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn create(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
        .title("SpOken")
        .inner_size(PILL_SIZE.0, PILL_SIZE.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        // Must never take the keyboard: dictated text is pasted into
        // whichever window the user was typing in.
        .focused(false)
        .focusable(false)
        .accept_first_mouse(true)
        .visible(false)
        .build();
    if let Err(error) = built {
        log::error!("Could not create the overlay window: {}", error);
    }
}

fn place(window: &WebviewWindow, size: (f64, f64)) {
    let _ = window.set_size(LogicalSize::new(size.0, size.1));
    if let Ok(Some(monitor)) = window.primary_monitor() {
        let scale = monitor.scale_factor();
        let screen = monitor.size();
        let origin = monitor.position();
        let x = origin.x as f64 + (screen.width as f64 - size.0 * scale) / 2.0;
        let y = origin.y as f64 + screen.height as f64 - (size.1 + 96.0) * scale;
        let _ = window.set_position(PhysicalPosition::new(x as i32, y as i32));
    }
}

fn js_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into())
}

/// Show the dictation indicator. `kind` is "listening", "working", "done" or "error".
pub fn show_pill(app: &AppHandle, kind: &str, text: &str) -> u64 {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.set_ignore_cursor_events(true);
        let _ = window.eval(&format!(
            "window.spokenOverlay && window.spokenOverlay.pill({}, {})",
            js_string(kind),
            js_string(text)
        ));
        place(&window, PILL_SIZE);
        let _ = window.show();
    }
    generation
}

/// Show the indicator, then hide it after `millis` unless something newer replaced it.
pub fn flash_pill(app: &AppHandle, kind: &str, text: &str, millis: u64) {
    let generation = show_pill(app, kind, text);
    hide_later(app, generation, millis);
}

/// Ask whether to record the call that was just detected.
pub fn show_prompt(app: &AppHandle, source: &str, can_ignore: bool) -> u64 {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.set_ignore_cursor_events(false);
        let _ = window.eval(&format!(
            "window.spokenOverlay && window.spokenOverlay.prompt({}, {})",
            js_string(source),
            can_ignore
        ));
        place(&window, PROMPT_SIZE);
        let _ = window.show();
    }
    generation
}

pub fn hide(app: &AppHandle) {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

pub fn hide_later(app: &AppHandle, generation: u64, millis: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(millis));
        if GENERATION.load(Ordering::SeqCst) == generation {
            if let Some(window) = app.get_webview_window(LABEL) {
                let _ = window.hide();
            }
        }
    });
}
