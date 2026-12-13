//! Troubleshooting aid, off unless switched on in Settings: keeps the audio
//! of the most recent dictation on this computer, at each stage between the
//! microphone and the speech model, so a wrong transcription can be traced
//! to the step that caused it. Each dictation overwrites the one before.
//! Nothing is uploaded, and turning the switch off deletes the files.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

const FOLDER: &str = "last-dictation";

static ON: AtomicBool = AtomicBool::new(false);
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

struct Session {
    device: String,
    format: String,
    channels: usize,
    rate: u32,
    limit: usize,
    /// Everything the microphone delivered, channels interleaved.
    microphone: Vec<f32>,
    /// The 16 kHz audio of every piece handed to the speech model, in order.
    model: Vec<f32>,
    notes: Vec<String>,
}

/// A dictation is starting on this microphone. Reads the switch once, so the
/// audio thread only checks a flag.
pub fn start(device: String, format: String, channels: usize, rate: u32, limit_frames: usize) {
    let keep = crate::hotkeys::settings().dictation_keep_audio;
    ON.store(keep, Ordering::SeqCst);
    let Ok(mut session) = SESSION.lock() else { return };
    *session = keep.then(|| Session {
        device,
        format,
        channels,
        rate,
        limit: limit_frames * channels,
        microphone: Vec::new(),
        model: Vec::new(),
        notes: Vec::new(),
    });
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Called from the audio thread with samples exactly as delivered.
pub fn microphone(samples: &[f32]) {
    let Ok(mut session) = SESSION.try_lock() else { return };
    if let Some(session) = session.as_mut() {
        let room = session.limit.saturating_sub(session.microphone.len());
        session.microphone.extend_from_slice(&samples[..samples.len().min(room)]);
    }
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

/// Write the files. `mixed` is the single-channel audio the app worked with.
pub fn save(app: &AppHandle, mixed: &[f32], pasted: &str) {
    if !is_on() {
        return;
    }
    let Some(session) = SESSION.lock().ok().and_then(|mut s| s.take()) else { return };
    let Some(dir) = folder(app) else { return };
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&dir)?;
        write_wav(&dir.join("microphone.wav"), &session.microphone, session.channels as u16, session.rate)?;
        write_wav(&dir.join("mixed.wav"), mixed, 1, session.rate)?;
        write_wav(&dir.join("model.wav"), &session.model, 1, 16_000)?;
        let mut info = std::fs::File::create(dir.join("info.txt"))?;
        writeln!(info, "microphone: {}", session.device)?;
        writeln!(info, "format: {}, {} channel(s), {} Hz", session.format, session.channels, session.rate)?;
        writeln!(info, "captured: {:.1} s", mixed.len() as f32 / session.rate.max(1) as f32)?;
        for note in &session.notes {
            writeln!(info, "{note}")?;
        }
        writeln!(info, "pasted: {pasted}")?;
        Ok(())
    })();
    if let Err(error) = result {
        log::warn!("Could not keep the dictation audio: {}", error);
    }
}

pub(super) fn folder(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|dir| dir.join(FOLDER))
}

/// A 32-bit float WAV file: lossless for what the app holds in memory.
pub fn write_wav(path: &std::path::Path, samples: &[f32], channels: u16, rate: u32) -> std::io::Result<()> {
    let channels = channels.max(1);
    let data_bytes = (samples.len() * 4) as u32;
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + data_bytes).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&3u16.to_le_bytes())?; // IEEE float
    out.write_all(&channels.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * channels as u32 * 4).to_le_bytes())?;
    out.write_all(&(channels * 4).to_le_bytes())?;
    out.write_all(&32u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data_bytes.to_le_bytes())?;
    for sample in samples {
        out.write_all(&sample.to_le_bytes())?;
    }
    out.flush()
}

/// Open the folder that holds the last dictation's files.
#[tauri::command]
pub fn dictation_audio_show(app: AppHandle) -> Result<(), String> {
    let dir = folder(&app).ok_or("No data folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open::that(&dir).map_err(|e| e.to_string())
}

/// Delete the kept audio, for when the switch is turned off.
#[tauri::command]
pub fn dictation_audio_delete(app: AppHandle) -> Result<(), String> {
    ON.store(false, Ordering::SeqCst);
    if let Ok(mut session) = SESSION.lock() {
        *session = None;
    }
    match folder(&app) {
        Some(dir) if dir.exists() => std::fs::remove_dir_all(dir).map_err(|e| e.to_string()),
        _ => Ok(()),
    }
}
