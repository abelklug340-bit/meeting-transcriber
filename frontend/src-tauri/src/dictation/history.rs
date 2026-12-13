//! The last few dictations, kept on this computer only, so a failed paste or
//! text sent to the wrong window can be copied again. Off in Settings removes them.

use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tauri_plugin_store::StoreExt;

const STORE_FILE: &str = "dictation-history.json";
const STORE_KEY: &str = "entries";
const LIMIT: usize = 20;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// When it was dictated, in milliseconds since 1970. Also its identity.
    pub id: u64,
    pub text: String,
    /// False when the paste failed and the text was only left on the clipboard.
    pub pasted: bool,
    /// How long it took, when it was measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<Timing>,
    /// What was recognised, when the AI clean-up changed it before pasting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    /// What the AI clean-up did: "used", or "skipped: " and the reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rewrite: Option<String>,
    /// The microphone and what it delivered, one fact per line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<String>,
    /// One plain sentence when something about the audio looked wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_note: Option<String>,
}

/// What a finished dictation adds to the list.
pub struct Finished<'a> {
    pub text: &'a str,
    pub pasted: bool,
    pub timing: Timing,
    pub original: Option<String>,
    pub rewrite: Option<String>,
    pub capture: Option<String>,
    pub capture_note: Option<String>,
}

/// Where the time went for one dictation, in milliseconds.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timing {
    /// How long the speaker talked.
    pub speech_ms: u32,
    /// From letting go of the key to the text being pasted.
    pub wait_ms: u32,
    /// Of that wait, the part spent recognising speech.
    pub transcribe_ms: u32,
    /// Of that wait, the part spent on the AI rewrite, when it is on.
    pub rewrite_ms: u32,
}

/// Newest first.
static ENTRIES: Lazy<Mutex<Vec<Entry>>> = Lazy::new(|| Mutex::new(Vec::new()));

fn persist(app: &AppHandle, entries: &[Entry]) {
    let saved = app.store(STORE_FILE).map_err(|e| e.to_string()).and_then(|store| {
        store.set(STORE_KEY, serde_json::to_value(entries).map_err(|e| e.to_string())?);
        store.save().map_err(|e| e.to_string())
    });
    if let Err(error) = saved {
        log::warn!("Could not save the dictation history: {}", error);
    }
    let _ = app.emit("dictation-history-changed", ());
}

pub fn init(app: &AppHandle) {
    let stored: Vec<Entry> = app
        .store(STORE_FILE)
        .ok()
        .and_then(|store| store.get(STORE_KEY))
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    if let Ok(mut entries) = ENTRIES.lock() {
        *entries = stored;
    }
    if !crate::hotkeys::settings().dictation_history {
        clear(app);
    }
}

/// An id for a dictation that is not going into the list.
pub fn new_id() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Add a finished dictation. Returns its id, which also names its kept audio.
/// With the list switched off nothing is stored, but an id is still given.
pub fn add(app: &AppHandle, finished: Finished) -> u64 {
    let now = new_id();
    if !crate::hotkeys::settings().dictation_history {
        return now;
    }
    let Ok(mut entries) = ENTRIES.lock() else { return now };
    let id = entries.first().map_or(now, |newest| now.max(newest.id + 1));
    entries.insert(
        0,
        Entry {
            id,
            text: finished.text.to_string(),
            pasted: finished.pasted,
            timing: Some(finished.timing),
            original: finished.original,
            rewrite: finished.rewrite,
            capture: finished.capture,
            capture_note: finished.capture_note,
        },
    );
    entries.truncate(LIMIT);
    persist(app, &entries);
    id
}

pub fn find(id: u64) -> Option<Entry> {
    ENTRIES.lock().ok()?.iter().find(|entry| entry.id == id).cloned()
}

pub fn clear(app: &AppHandle) {
    let Ok(mut entries) = ENTRIES.lock() else { return };
    if entries.is_empty() {
        return;
    }
    entries.clear();
    persist(app, &entries);
}

#[tauri::command]
pub fn dictation_history() -> Vec<Entry> {
    ENTRIES.lock().map(|entries| entries.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn dictation_history_clear(app: AppHandle) {
    clear(&app);
}

#[tauri::command]
pub fn dictation_history_remove(app: AppHandle, id: u64) {
    let Ok(mut entries) = ENTRIES.lock() else { return };
    entries.retain(|entry| entry.id != id);
    persist(&app, &entries);
}

/// Replace an entry's text with the user's corrected version.
#[tauri::command]
pub fn dictation_history_update(app: AppHandle, id: u64, text: String) {
    let Ok(mut entries) = ENTRIES.lock() else { return };
    if let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) {
        entry.text = text.trim().to_string();
    }
    persist(&app, &entries);
}
