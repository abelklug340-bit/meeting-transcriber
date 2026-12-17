//! Key bindings for dictation and for starting or stopping a call recording,
//! plus the settings shared by dictation, chimes and call detection.

use crate::{call_detect, dictation, overlay};
use once_cell::sync::{Lazy, OnceCell};
use serde::{Deserialize, Serialize};
use spoken_input::combo::{Action, Binding};
use spoken_input::ListenerStatus;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tauri_plugin_store::StoreExt;

const STORE_FILE: &str = "input-settings.json";
const STORE_KEY: &str = "settings";
const ID_DICTATE: u32 = 1;
const ID_RECORD: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct InputSettings {
    pub dictation_enabled: bool,
    /// Keys that must be held together. Platform key codes; mouse buttons are 0x1000 + n.
    pub dictation_keys: Vec<u32>,
    /// "hold" (talk while held) or "toggle" (press to start, press to stop).
    pub dictation_mode: String,
    /// Drop "um", stutters and "scratch that" sentences from dictated text.
    pub dictation_tidy: bool,
    #[serde(default)]
    pub dictation_edit_commands: bool,
    /// Also let the local notes model fix grammar and self-corrections. Slower.
    pub dictation_polish: bool,
    /// Add commas after openers and greetings, and question marks on questions.
    pub dictation_punctuation: bool,
    /// Turn the spoken words "new line", "comma" or "question mark" into the marks themselves.
    pub dictation_spoken_punctuation: bool,
    /// How dictated text is written: one of `spoken_input::text::STYLES`.
    pub dictation_style: String,
    /// Keep the last few dictations on this computer so they can be copied again.
    pub dictation_history: bool,
    /// Troubleshooting: keep the audio of the most recent dictation on this computer.
    pub dictation_keep_audio: bool,
    /// The user's words: `heard => correct`, or a term to always spell this way.
    /// Applied to dictation and to call transcripts.
    pub vocabulary: Vec<String>,
    pub record_keys: Vec<u32>,
    pub chimes: bool,
    pub chime_style: u8,
    /// Which default sound these settings have seen. Older settings are moved
    /// to the current default once, then the user's own choice is kept.
    #[serde(default)]
    pub chime_revision: u8,
    pub call_detect: bool,
    /// Where the dictation capsule appears: "right", "left" or "bottom".
    pub overlay_position: String,
    /// Keep a small see-through dot on screen while dictation is on but idle.
    pub overlay_idle: bool,
    /// Show the live meeting window when a recording starts.
    pub live_overlay: bool,
    /// Keep the live meeting window out of screen shares and screenshots.
    pub live_private: bool,
    /// Applications the "call detected" prompt should stay quiet for.
    pub ignored_apps: Vec<String>,
}

impl Default for InputSettings {
    fn default() -> Self {
        // Windows: Ctrl + Windows, which every keyboard has and no app uses on
        // its own. Mac: Right Control.
        let dictation_keys = if cfg!(windows) {
            vec![0x5B, 0xA2]
        } else if cfg!(target_os = "macos") {
            vec![62]
        } else {
            Vec::new()
        };
        Self {
            dictation_enabled: false,
            dictation_keys,
            dictation_mode: "hold".into(),
            dictation_tidy: true,
            dictation_edit_commands: false,
            dictation_polish: false,
            dictation_punctuation: true,
            dictation_spoken_punctuation: false,
            dictation_style: "standard".into(),
            dictation_history: true,
            dictation_keep_audio: false,
            vocabulary: Vec::new(),
            record_keys: Vec::new(),
            chimes: true,
            chime_style: spoken_input::sound::DEFAULT_CHIME_STYLE,
            chime_revision: CHIME_REVISION,
            call_detect: true,
            overlay_position: overlay::DEFAULT_POSITION.into(),
            overlay_idle: true,
            live_overlay: true,
            live_private: true,
            ignored_apps: Vec::new(),
        }
    }
}

static SETTINGS: Lazy<RwLock<InputSettings>> = Lazy::new(|| RwLock::new(InputSettings::default()));
static APP: OnceCell<AppHandle> = OnceCell::new();
static LISTENER_STARTED: AtomicBool = AtomicBool::new(false);
static LAST_RECORD_TOGGLE_MS: AtomicU64 = AtomicU64::new(0);

/// The parsed vocabulary, rebuilt only when the list changes.
static VOCABULARY: Lazy<RwLock<Vec<spoken_input::text::VocabEntry>>> = Lazy::new(|| RwLock::new(Vec::new()));

fn refresh_vocabulary() {
    let parsed = spoken_input::text::parse_vocabulary(&settings().vocabulary);
    if let Ok(mut current) = VOCABULARY.write() {
        *current = parsed;
    }
}

/// Fix the user's own names and terms in recognised text.
pub fn apply_vocabulary(text: &str) -> String {
    match VOCABULARY.read() {
        Ok(entries) if !entries.is_empty() => spoken_input::text::apply_vocabulary(text, &entries),
        _ => text.to_string(),
    }
}

pub fn settings() -> InputSettings {
    SETTINGS.read().map(|s| s.clone()).unwrap_or_default()
}

/// Raised whenever the default dictation sound changes.
const CHIME_REVISION: u8 = 1;

fn load(app: &AppHandle) -> InputSettings {
    let mut settings: InputSettings = app
        .store(STORE_FILE)
        .ok()
        .and_then(|store| store.get(STORE_KEY))
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    if settings.chime_revision < CHIME_REVISION {
        settings.chime_style = spoken_input::sound::DEFAULT_CHIME_STYLE;
        settings.chime_revision = CHIME_REVISION;
    }
    settings
}

fn save(app: &AppHandle, settings: &InputSettings) -> Result<(), String> {
    let store = app.store(STORE_FILE).map_err(|e| e.to_string())?;
    store.set(STORE_KEY, serde_json::to_value(settings).map_err(|e| e.to_string())?);
    store.save().map_err(|e| e.to_string())
}

/// Called once at startup.
pub fn init(app: &AppHandle) {
    if APP.set(app.clone()).is_err() {
        return;
    }
    let loaded = load(app);
    if let Ok(mut current) = SETTINGS.write() {
        *current = loaded.clone();
    }
    // Retry a previous cleanup that Windows file locking may have delayed.
    if !loaded.dictation_keep_audio {
        if let Err(e) = dictation::debug_audio::dictation_audio_delete(app.clone()) {
            log::warn!("Previous troubleshooting audio still needs cleanup: {e}");
        }
    }
    refresh_vocabulary();
    overlay::create(app);
    dictation::start_worker(app.clone());
    call_detect::start(app.clone());
    apply_bindings();
    if loaded.dictation_enabled {
        dictation::preload_model();
    }
}

/// The key listener is only started once something needs it, so a computer
/// that never uses these features gets no keyboard hook and no permission prompt.
fn ensure_listener() {
    if LISTENER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    spoken_input::start(|action| {
        if let Some(app) = APP.get() {
            handle_action(app, action);
        }
    });
}

fn apply_bindings() {
    let settings = settings();
    let mut bindings = Vec::new();
    if settings.dictation_enabled && !settings.dictation_keys.is_empty() {
        bindings.push(Binding::new(ID_DICTATE, &settings.dictation_keys));
    }
    if !settings.record_keys.is_empty() {
        bindings.push(Binding::new(ID_RECORD, &settings.record_keys));
    }
    if bindings.is_empty() && !LISTENER_STARTED.load(Ordering::SeqCst) {
        return;
    }
    ensure_listener();
    spoken_input::set_bindings(bindings);
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CapturedKey {
    keys: Vec<u32>,
    name: String,
    refused: Option<String>,
    warning: Option<String>,
}

fn handle_action(app: &AppHandle, action: Action) {
    let hold = settings().dictation_mode != "toggle";
    match action {
        Action::Capturing(keys) => {
            let _ = app.emit("input-key-capturing", spoken_input::combo_name(&keys));
        }
        Action::Captured(keys) => {
            let check = spoken_input::check_combo(&keys);
            let payload = CapturedKey {
                name: spoken_input::combo_name(&keys),
                keys,
                refused: check.refused,
                warning: check.warning,
            };
            let _ = app.emit("input-key-captured", payload);
        }
        Action::Start(ID_DICTATE) => dictation::send(if hold { dictation::Command::Begin } else { dictation::Command::Toggle }),
        Action::Stop(ID_DICTATE) if hold => dictation::send(dictation::Command::End),
        Action::Tap(ID_DICTATE) if !hold => dictation::send(dictation::Command::Toggle),
        Action::Start(ID_RECORD) | Action::Tap(ID_RECORD) => toggle_recording(app),
        _ => {}
    }
}

/// Start or stop a call recording. Starting goes through the main window, so
/// the consent step always runs.
pub fn toggle_recording(app: &AppHandle) {
    let now = now_ms();
    if now.saturating_sub(LAST_RECORD_TOGGLE_MS.swap(now, Ordering::SeqCst)) < 1000 {
        return;
    }
    crate::tray::toggle_recording(app);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputState {
    settings: InputSettings,
    dictation_key_name: String,
    record_key_name: String,
    /// "running", "needs_permission", "idle", "unsupported" or "failed".
    listener: String,
    listener_error: Option<String>,
    permission_granted: bool,
    /// "windows", "macos" or "other".
    platform: &'static str,
    /// Whether the "call detected" prompt can name the application.
    call_detect_names_apps: bool,
    chime_styles: Vec<(u8, &'static str)>,
    /// One-click key choices for this system.
    key_presets: Vec<KeyPreset>,
}

#[derive(Clone, Serialize)]
pub struct KeyPreset {
    name: String,
    keys: Vec<u32>,
}

fn state() -> InputState {
    let settings = settings();
    let (listener, listener_error) = match spoken_input::status() {
        ListenerStatus::Running => ("running", None),
        ListenerStatus::NeedsPermission => ("needs_permission", None),
        ListenerStatus::NotStarted => ("idle", None),
        ListenerStatus::Unsupported => ("unsupported", None),
        ListenerStatus::Failed(reason) => ("failed", Some(reason)),
    };
    InputState {
        dictation_key_name: spoken_input::combo_name(&settings.dictation_keys),
        record_key_name: spoken_input::combo_name(&settings.record_keys),
        settings,
        listener: listener.into(),
        listener_error,
        permission_granted: spoken_input::input_permission_granted(),
        platform: if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "other"
        },
        call_detect_names_apps: cfg!(windows),
        chime_styles: spoken_input::sound::CHIME_STYLES.to_vec(),
        key_presets: spoken_input::key_presets()
            .into_iter()
            .map(|mut keys| {
                keys.sort_unstable();
                KeyPreset { name: spoken_input::combo_name(&keys), keys }
            })
            .collect(),
    }
}

#[tauri::command]
pub fn input_get_state() -> InputState {
    state()
}

/// Move the dictation indicator to another edge and remember it.
pub fn set_overlay_position(app: &AppHandle, side: &str) -> Result<(), String> {
    if !overlay::POSITIONS.contains(&side) {
        return Err("Unknown position.".into());
    }
    let mut next = settings();
    next.overlay_position = side.to_string();
    save(app, &next)?;
    if let Ok(mut current) = SETTINGS.write() {
        *current = next;
    }
    Ok(())
}

#[tauri::command]
pub fn input_set_settings(app: AppHandle, settings: InputSettings) -> Result<InputState, String> {
    let mut next = settings;
    for keys in [&mut next.dictation_keys, &mut next.record_keys] {
        keys.sort_unstable();
        keys.dedup();
        if !keys.is_empty() {
            if let Some(reason) = spoken_input::check_combo(keys).refused {
                return Err(reason);
            }
        }
    }
    if !next.dictation_keys.is_empty() && next.dictation_keys == next.record_keys {
        return Err("Dictation and call recording need different keys.".into());
    }
    if next.dictation_mode != "toggle" {
        next.dictation_mode = "hold".into();
    }
    if !spoken_input::sound::CHIME_STYLES.iter().any(|(id, _)| *id == next.chime_style) {
        next.chime_style = spoken_input::sound::DEFAULT_CHIME_STYLE;
    }
    if !spoken_input::text::STYLES.contains(&next.dictation_style.as_str()) {
        next.dictation_style = "standard".into();
    }
    if !overlay::POSITIONS.contains(&next.overlay_position.as_str()) {
        next.overlay_position = overlay::DEFAULT_POSITION.into();
    }
    next.vocabulary = next
        .vocabulary
        .iter()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .take(500)
        .collect();
    next.ignored_apps.sort();
    next.ignored_apps.dedup();

    let was_enabled = self::settings().dictation_enabled;
    save(&app, &next)?;
    let now_enabled = next.dictation_enabled;
    if let Ok(mut current) = SETTINGS.write() {
        *current = next;
    }
    apply_bindings();
    refresh_vocabulary();
    // Show, move or remove the idle dot to match the new settings.
    if !dictation::is_active() {
        overlay::hide(&app);
    }
    crate::live::apply_settings(&app);
    if !self::settings().dictation_history {
        dictation::history::clear(&app);
    }
    if now_enabled && !was_enabled {
        dictation::preload_model();
    }
    Ok(state())
}

/// The next keys pressed are reported in an "input-key-captured" event.
#[tauri::command]
pub fn input_begin_capture() -> InputState {
    ensure_listener();
    spoken_input::begin_capture();
    state()
}

#[tauri::command]
pub fn input_cancel_capture() {
    spoken_input::cancel_capture();
}

/// Play a chime and return when it has finished. Used for previews and just
/// before a call recording starts.
#[tauri::command]
pub async fn input_play_chime(style: Option<u8>, start: bool, only_if_enabled: Option<bool>) -> Result<(), String> {
    let settings = settings();
    if only_if_enabled.unwrap_or(false) && !settings.chimes {
        return Ok(());
    }
    let style = style.unwrap_or(settings.chime_style);
    tauri::async_runtime::spawn_blocking(move || dictation::play_chime_blocking(style, start))
        .await
        .map_err(|e| e.to_string())
}

/// Called by the overlay page once it has loaded, so the idle dot can be
/// drawn at start-up.
#[tauri::command]
pub fn overlay_ready(app: AppHandle) {
    if !dictation::is_active() {
        overlay::hide(&app);
    }
}

/// Show the dictation capsule for a moment, so a position can be chosen
/// without dictating.
#[tauri::command]
pub fn input_preview_overlay(app: AppHandle) {
    if !dictation::is_active() {
        overlay::flash_pill(&app, "preview", "", 2200);
    }
}

/// Open the system page where the permission for listening to keys is granted.
#[tauri::command]
pub fn input_open_permission_settings() -> Result<(), String> {
    if cfg!(target_os = "macos") {
        open::that("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

/// Add an application to the list the "call detected" prompt ignores.
pub fn ignore_app(app: &AppHandle, name: &str) {
    let mut next = settings();
    if name.is_empty() || next.ignored_apps.iter().any(|a| a == name) {
        return;
    }
    next.ignored_apps.push(name.to_string());
    next.ignored_apps.sort();
    if let Err(error) = save(app, &next) {
        log::error!("Could not save the ignored app: {}", error);
    }
    if let Ok(mut current) = SETTINGS.write() {
        *current = next;
    }
}
