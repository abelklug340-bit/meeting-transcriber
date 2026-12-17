//! Troubleshooting aid, off unless switched on in Settings: keeps the audio
//! of the last few dictations on this computer, at each stage between the
//! microphone and the speech model, so a wrong transcription can be traced
//! to the step that caused it. Each dictation has its own folder, named by
//! the dictation's id; the oldest are removed. Nothing is uploaded, and
//! turning the switch off deletes them all.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use spoken_input::report;
use tauri::{AppHandle, Emitter, Manager};

const FOLDER: &str = "last-dictation";
/// How many dictations are kept, and the most disk they may take together.
const KEEP: usize = 5;
const MAX_BYTES: u64 = 300 * 1024 * 1024;

pub(super) static FILES: Mutex<()> = Mutex::new(());
static ON: AtomicBool = AtomicBool::new(false);
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

struct Session {
    /// The 16 kHz audio of every piece handed to the speech model, in order.
    model: Vec<f32>,
    notes: Vec<String>,
}

/// A dictation is starting. Reads the switch once, so the audio thread never
/// has to. Returns whether this dictation's audio is being kept.
pub fn start() -> bool {
    let keep = crate::hotkeys::settings().dictation_keep_audio;
    ON.store(keep, Ordering::SeqCst);
    if let Ok(mut session) = SESSION.lock() {
        *session = keep.then(|| Session { model: Vec::new(), notes: Vec::new() });
    }
    keep
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// One piece as the speech model received it, and what it wrote.
pub fn model_piece(samples_16k: &[f32], heard: &str) {
    if !is_on() {
        return;
    }
    let Ok(mut session) = SESSION.lock() else { return };
    if let Some(session) = session.as_mut() {
        let start = session.model.len() as f32 / 16_000.0;
        session.notes.push(format!(
            "piece at {:.1} s of model.wav, {:.1} s long: {}",
            start,
            samples_16k.len() as f32 / 16_000.0,
            heard
        ));
        session.model.extend_from_slice(samples_16k);
        // Half a second of silence between pieces, so the joins are audible.
        session.model.extend(std::iter::repeat(0.0).take(8_000));
    }
}

pub fn note(line: String) {
    if !is_on() {
        return;
    }
    if let Ok(mut session) = SESSION.lock() {
        if let Some(session) = session.as_mut() {
            session.notes.push(line);
        }
    }
}

/// One dictation's audio and what is known about it.
pub struct Kept<'a> {
    /// Everything the microphone delivered, channels interleaved.
    pub raw: &'a [f32],
    pub channels: usize,
    pub rate: u32,
    /// The single-channel audio the app worked with.
    pub mixed: &'a [f32],
    /// The microphone and what it delivered, one fact per line.
    pub facts: &'a [String],
    pub pasted: &'a str,
}

/// Write this dictation's files into its own folder and drop the oldest.
pub fn save(app: &AppHandle, id: u64, kept: Kept) {
    let Ok(_io) = FILES.lock() else { return };
    if !is_on() || !crate::hotkeys::settings().dictation_keep_audio { return; }
    let Some(session) = SESSION.lock().ok().and_then(|mut s| s.take()) else { return };
    let Some(root) = folder(app) else { return };
    let dir = root.join(id.to_string());
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&dir)?;
        report::write_wav(&dir.join("microphone.wav"), kept.raw, kept.channels as u16, kept.rate)?;
        report::write_wav(&dir.join("mixed.wav"), kept.mixed, 1, kept.rate)?;
        report::write_wav(&dir.join("model.wav"), &session.model, 1, 16_000)?;
        let mut info = std::fs::File::create(dir.join("info.txt"))?;
        writeln!(info, "dictation: {id}")?;
        writeln!(info, "SpOken: {}", crate::build_label(app))?;
        for fact in kept.facts {
            writeln!(info, "{fact}")?;
        }
        for note in &session.notes {
            writeln!(info, "{note}")?;
        }
        writeln!(info, "pasted: {}", kept.pasted)?;
        Ok(())
    })();
    if let Err(error) = result {
        log::warn!("Could not keep the dictation audio: {}", error);
    }
    report::prune_numbered(&root, KEEP, MAX_BYTES);
    // Recent dictations marks the entries whose audio is kept.
    let _ = app.emit("dictation-history-changed", ());
}

pub(super) fn folder(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|dir| dir.join(FOLDER))
}

/// Where one dictation's audio is kept, if it still is.
pub(super) fn folder_for(app: &AppHandle, id: u64) -> Option<PathBuf> {
    folder(app).map(|root| root.join(id.to_string())).filter(|dir| dir.is_dir())
}

/// Open the folder that holds the kept dictations.
#[tauri::command]
pub fn dictation_audio_show(app: AppHandle) -> Result<(), String> {
    let dir = folder(&app).ok_or("No data folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open::that(&dir).map_err(|e| e.to_string())
}

/// The dictations whose audio is still kept, newest first.
#[tauri::command]
pub fn dictation_audio_kept(app: AppHandle) -> Vec<u64> {
    if !crate::hotkeys::settings().dictation_keep_audio { return Vec::new(); }
    folder(&app).map(|root| report::numbered(&root)).unwrap_or_default()
}

/// Delete the kept audio, for when the switch is turned off.
#[tauri::command]
pub fn dictation_audio_delete(app: AppHandle) -> Result<(), String> {
    let _io = FILES.lock().map_err(|_| "Could not access the audio folder")?;
    ON.store(false, Ordering::SeqCst);
    if let Ok(mut session) = SESSION.lock() {
        *session = None;
    }
    let dir = folder(&app).ok_or("Could not locate the troubleshooting audio folder")?;
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
