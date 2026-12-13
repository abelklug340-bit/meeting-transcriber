//! "This came out wrong" reports. One click in Recent dictations saves what
//! was pasted and what it should have been to a folder on this computer, so
//! a real failure can be sent on and turned into a test. Nothing is uploaded.
//! When the troubleshooting switch has kept this dictation's audio, the audio
//! is copied in with it.

use serde::Deserialize;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

const FOLDER: &str = "dictation-reports";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// The dictation's id in Recent dictations (when it was dictated).
    id: u64,
    pasted: String,
    should_be: String,
    /// What was recognised before any clean-up changed it, when known.
    as_spoken: Option<String>,
    /// The speech model in use, as the settings name it.
    model: Option<String>,
    speech_ms: Option<u32>,
    wait_ms: Option<u32>,
}

fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|dir| dir.join(FOLDER)).map_err(|e| e.to_string())
}

/// The text of a report file. Plain text, so it can be read and sent as is.
pub fn render(report: &Report, version: &str, system: &str, has_audio: bool) -> String {
    let mut text = String::new();
    let mut line = |label: &str, value: &str| text.push_str(&format!("{label}: {value}\n"));
    line("SpOken", version);
    line("system", system);
    line("model", report.model.as_deref().unwrap_or("unknown"));
    if let (Some(speech), Some(wait)) = (report.speech_ms, report.wait_ms) {
        line("timing", &format!("{:.1} s of speech, {:.1} s wait", speech as f32 / 1000.0, wait as f32 / 1000.0));
    }
    line("audio included", if has_audio { "yes" } else { "no" });
    if let Some(spoken) = &report.as_spoken {
        line("as recognised", spoken);
    }
    line("pasted", &report.pasted);
    line("should be", &report.should_be);
    text
}

/// Save a report. Returns the name of its folder.
#[tauri::command]
pub fn dictation_report_save(app: AppHandle, report: Report) -> Result<String, String> {
    if report.should_be.trim().is_empty() {
        return Err("Type what the text should have been".into());
    }
    let dir = folder(&app)?.join(report.id.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    // The kept audio belongs to this dictation only if it pasted the same text.
    let mut has_audio = false;
    if let Some(kept) = super::debug_audio::folder(&app) {
        let same = std::fs::read_to_string(kept.join("info.txt"))
            .map(|info| info.lines().any(|l| l.strip_prefix("pasted: ") == Some(report.pasted.as_str())))
            .unwrap_or(false);
        if same {
            for name in ["microphone.wav", "mixed.wav", "model.wav", "info.txt"] {
                has_audio |= std::fs::copy(kept.join(name), dir.join(name)).is_ok() && name.ends_with(".wav");
            }
        }
    }
    let version = app.package_info().version.to_string();
    let text = render(&report, &version, std::env::consts::OS, has_audio);
    std::fs::write(dir.join("report.txt"), text).map_err(|e| e.to_string())?;
    Ok(report.id.to_string())
}

/// Open the folder that holds the reports.
#[tauri::command]
pub fn dictation_reports_show(app: AppHandle) -> Result<(), String> {
    let dir = folder(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open::that(&dir).map_err(|e| e.to_string())
}
