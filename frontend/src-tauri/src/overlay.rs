//! A small always-on-top window that never takes the keyboard. It shows the
//! dictation indicator (a capsule on the side of the screen) and the
//! "call detected" prompt.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const LABEL: &str = "overlay";
/// The capsule is 30 x 68; the window is larger so its shadow and slide fit.
const CAPSULE_SIZE: (f64, f64) = (60.0, 104.0);
/// Idle, the window is barely larger than the dot, so it blocks almost nothing
/// underneath while still being something to grab.
const IDLE_SIZE: (f64, f64) = (38.0, 38.0);
/// Longest a drag may last before the screen-wide drop layer is taken down regardless.
const DRAG_LIMIT: Duration = Duration::from_secs(20);
/// The same capsule lying down, for the bottom of the screen.
const CAPSULE_FLAT_SIZE: (f64, f64) = (104.0, 60.0);
/// Wide enough for a sentence, used when something went wrong.
const MESSAGE_SIZE: (f64, f64) = (340.0, 84.0);
/// The capsule with room beside it for the words recognised so far. The
/// window is see-through and ignores the mouse, so the spare room costs nothing.
const WORDS_SIZE: (f64, f64) = (340.0, 104.0);
const WORDS_FLAT_SIZE: (f64, f64) = (340.0, 104.0);
const PROMPT_SIZE: (f64, f64) = (400.0, 150.0);
/// How long the slide-out animation in overlay.css takes, plus a little.
const SLIDE_OUT_MS: u64 = 180;

pub const POSITIONS: [&str; 3] = ["right", "left", "bottom"];
pub const DEFAULT_POSITION: &str = "right";

/// Bumped on every change so a delayed hide never hides something newer.
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn create(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
        .title("SpOken")
        .inner_size(CAPSULE_SIZE.0, CAPSULE_SIZE.1)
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

/// Where the top-left corner of a window of `size` goes, in physical pixels.
/// `area` is the usable part of the screen as (x, y, width, height).
fn corner(area: (f64, f64, f64, f64), size: (f64, f64), scale: f64, side: &str) -> (f64, f64) {
    let (width, height) = (size.0 * scale, size.1 * scale);
    let centred_x = area.0 + (area.2 - width) / 2.0;
    let centred_y = area.1 + (area.3 - height) / 2.0;
    match side {
        "left" => (area.0 + 4.0 * scale, centred_y),
        "bottom" => (centred_x, area.1 + area.3 - height - 36.0 * scale),
        _ => (area.0 + area.2 - width - 4.0 * scale, centred_y),
    }
}

fn place(window: &WebviewWindow, size: (f64, f64), side: &str) {
    let _ = window.set_size(LogicalSize::new(size.0, size.1));
    // The screen the pointer is on, so the capsule shows where the user is working.
    let monitor = window
        .cursor_position()
        .ok()
        .and_then(|point| window.monitor_from_point(point.x, point.y).ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    if let Some(monitor) = monitor {
        let work = monitor.work_area();
        let area = (
            work.position.x as f64,
            work.position.y as f64,
            work.size.width as f64,
            work.size.height as f64,
        );
        let (x, y) = corner(area, size, monitor.scale_factor(), side);
        let _ = window.set_position(PhysicalPosition::new(x as i32, y as i32));
    }
}

fn js_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into())
}

fn position() -> String {
    crate::hotkeys::settings().overlay_position
}

/// Show the dictation indicator. `kind` is "idle", "listening", "working",
/// "done", "preview" or "error"; only "error" shows `text`.
pub fn show_pill(app: &AppHandle, kind: &str, text: &str) -> u64 {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(window) = app.get_webview_window(LABEL) {
        let side = position();
        let size = match (kind, side.as_str()) {
            ("idle", _) => IDLE_SIZE,
            ("error", _) => MESSAGE_SIZE,
            ("listening" | "working", "bottom") => WORDS_FLAT_SIZE,
            ("listening" | "working", _) => WORDS_SIZE,
            (_, "bottom") => CAPSULE_FLAT_SIZE,
            _ => CAPSULE_SIZE,
        };
        // Only the idle dot takes the mouse, so it can be dragged to another edge.
        let _ = window.set_ignore_cursor_events(kind != "idle");
        place(&window, size, &side);
        let _ = window.eval(&format!(
            "window.spokenOverlay && window.spokenOverlay.pill({}, {}, {})",
            js_string(kind),
            js_string(text),
            js_string(&side)
        ));
        let _ = window.show();
    }
    generation
}

/// The words recognised so far, shown beside the capsule while dictating.
pub fn words(app: &AppHandle, text: &str) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.eval(&format!(
            "window.spokenOverlay && window.spokenOverlay.words && window.spokenOverlay.words({})",
            js_string(text)
        ));
    }
}

/// How loud the voice is right now, from 0 to 1. Moves the capsule's bars.
pub fn level(app: &AppHandle, level: f32) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.eval(&format!(
            "window.spokenOverlay && window.spokenOverlay.level({:.3})",
            level.clamp(0.0, 1.0)
        ));
    }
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
        place(&window, PROMPT_SIZE, "bottom");
        let _ = window.eval(&format!(
            "window.spokenOverlay && window.spokenOverlay.prompt({}, {})",
            js_string(source),
            can_ignore
        ));
        let _ = window.show();
    }
    generation
}

/// Put the overlay away. With dictation on and the idle dot wanted, the
/// capsule shrinks to a small see-through circle at the side; otherwise it
/// slides away and the window is hidden.
pub fn hide(app: &AppHandle) {
    let settings = crate::hotkeys::settings();
    if settings.dictation_enabled && settings.overlay_idle {
        show_pill(app, "idle", "");
        return;
    }
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let _ = window.eval("window.spokenOverlay && window.spokenOverlay.out()");
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(SLIDE_OUT_MS));
        if GENERATION.load(Ordering::SeqCst) == generation {
            let _ = window.hide();
        }
    });
}

/// The idle dot was grabbed: cover the screen the pointer is on, so the page
/// can dim it, show where the dot can be dropped and follow the pointer.
#[tauri::command]
pub fn overlay_drag_begin(app: AppHandle) -> Result<(), String> {
    if crate::dictation::is_active() {
        return Err("Dictation is running.".into());
    }
    let window = app.get_webview_window(LABEL).ok_or("No overlay window.")?;
    let monitor = window
        .cursor_position()
        .ok()
        .and_then(|point| window.monitor_from_point(point.x, point.y).ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten())
        .ok_or("No screen found.")?;
    let work = monitor.work_area();
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = window.set_ignore_cursor_events(false);
    let _ = window.set_position(work.position);
    let _ = window.set_size(work.size);
    // If the release is never reported, do not leave the screen covered.
    std::thread::spawn(move || {
        std::thread::sleep(DRAG_LIMIT);
        if GENERATION.load(Ordering::SeqCst) == generation {
            hide(&app);
        }
    });
    Ok(())
}

/// The dot was dropped. `side` is the edge it was dropped nearest to, or
/// nothing when the drag was abandoned.
#[tauri::command]
pub fn overlay_drag_end(app: AppHandle, side: Option<String>) {
    if let Some(side) = side {
        if let Err(error) = crate::hotkeys::set_overlay_position(&app, &side) {
            log::warn!("Could not move the dictation indicator: {}", error);
        }
    }
    if !crate::dictation::is_active() {
        hide(&app);
    }
}

pub fn hide_later(app: &AppHandle, generation: u64, millis: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(millis));
        if GENERATION.load(Ordering::SeqCst) == generation {
            hide(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (f64, f64, f64, f64) = (0.0, 0.0, 1920.0, 1040.0);

    #[test]
    fn capsule_hugs_the_chosen_edge_and_stays_on_screen() {
        for scale in [1.0, 1.5, 2.0] {
            for (side, size) in [("right", CAPSULE_SIZE), ("left", CAPSULE_SIZE), ("bottom", CAPSULE_FLAT_SIZE)] {
                let (x, y) = corner(SCREEN, size, scale, side);
                assert!(x >= 0.0 && x + size.0 * scale <= SCREEN.2, "{side} at {scale}: x {x}");
                assert!(y >= 0.0 && y + size.1 * scale <= SCREEN.3, "{side} at {scale}: y {y}");
            }
            let (right, _) = corner(SCREEN, CAPSULE_SIZE, scale, "right");
            let (left, _) = corner(SCREEN, CAPSULE_SIZE, scale, "left");
            assert!(left < 10.0 * scale && right > SCREEN.2 - (CAPSULE_SIZE.0 + 10.0) * scale);
        }
    }

    #[test]
    fn a_second_screen_keeps_its_own_offset() {
        let second = (1920.0, 200.0, 1280.0, 720.0);
        let (x, y) = corner(second, CAPSULE_SIZE, 1.0, "right");
        assert!(x > 1920.0 && x < 3200.0 && y > 200.0 && y < 920.0);
    }

    #[test]
    fn an_unknown_position_falls_back_to_the_right_edge() {
        assert_eq!(corner(SCREEN, CAPSULE_SIZE, 1.0, "nonsense"), corner(SCREEN, CAPSULE_SIZE, 1.0, "right"));
    }
}
