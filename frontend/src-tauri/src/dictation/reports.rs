//! "This came out wrong" reports. One click in Recent dictations saves what
//! was pasted and what it should have been to a folder on this computer, so
//! a real failure can be sent on and turned into a test. Nothing is uploaded.
//! The dictation's audio is copied in when the troubleshooting switch kept
//! it, and the whole report is copied to the team folder when the person has
//! chosen that in Settings. The writing itself is in `spoken_input::report`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use tauri_plugin_store::StoreExt;

const FOLDER: &str = "dictation-reports";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// The dictation's id in Recent dictations (when it was dictated).
    id: u64,
    #[serde(default)]
    include_audio: bool,
    pasted: String,
    should_be: String,
    /// What was recognised before any clean-up changed it, when known.
    as_spoken: Option<String>,
    /// The speech model in use, as the settings name it.
    model: Option<String>,
    speech_ms: Option<u32>,
    wait_ms: Option<u32>,
}

/// Set when the person has switched on copying reports to the team folder.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareWith {
    team_folder: String,
    agent_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    folder: String,
    has_audio: bool,
    /// Where the team's copy went.
    shared_to: Option<String>,
    /// Why the team's copy could not be made, when it was asked for.
    share_problem: Option<String>,
}

fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|dir| dir.join(FOLDER)).map_err(|e| e.to_string())
}

/// Save a report on this computer and, when asked, a copy for the team.
#[tauri::command]
pub fn dictation_report_save(window: tauri::WebviewWindow, app: AppHandle, report: Report, share: Option<ShareWith>) -> Result<Saved, String> {
    if window.label() != "main" { return Err("Open Recent dictations to save a report".into()); }
    if report.should_be.trim().is_empty() {
        return Err("Type what the text should have been".into());
    }
    let name = report.id.to_string();
    let dir = folder(&app)?.join(&name);
    let capture: Vec<String> = super::history::find(report.id)
        .and_then(|entry| entry.capture)
        .map(|facts| facts.lines().map(str::to_string).collect())
        .unwrap_or_default();
    let app_label = crate::build_label(&app);
    let text = spoken_input::report::Report {
        app: &app_label,
        system: std::env::consts::OS,
        model: report.model.as_deref().unwrap_or("unknown"),
        timing: report.speech_ms.zip(report.wait_ms).map(|(speech, wait)| (speech as f32 / 1000.0, wait as f32 / 1000.0)),
        capture: &capture,
        as_recognised: report.as_spoken.as_deref(),
        pasted: &report.pasted,
        should_be: &report.should_be,
    };
    // A team folder that cannot be reached must not stop the report being saved here.
    let team = share.map(|with| {
        let settings = app.store("team-folder.json").map_err(|e| e.to_string())?;
        let stored = |key| settings.get(key).and_then(|v| v.as_str().map(|s| s.trim().to_string())).unwrap_or_default();
        if settings.get("shareReports").and_then(|v| v.as_bool()) != Some(true)
            || stored("teamFolder") != with.team_folder || stored("agentName") != with.agent_name {
            return Err("The report-sharing destination changed. Reopen the report to confirm it.".to_string());
        }
        crate::export::agent_dir(&with.team_folder, &with.agent_name).map(|dir| dir.join(FOLDER).join(&name))
    });
    let (share_dir, mut share_problem) = match team {
        Some(Ok(dir)) => (Some(dir), None),
        Some(Err(problem)) => (None, Some(problem)),
        None => (None, None),
    };
    let _io = super::debug_audio::FILES.lock().map_err(|_| "Audio storage is busy")?;
    let audio = (report.include_audio && crate::hotkeys::settings().dictation_keep_audio)
        .then(|| super::debug_audio::folder_for(&app, report.id)).flatten();
    let saved = spoken_input::report::save(&dir, &text, audio.as_deref(), share_dir.as_deref())
        .map_err(|e| format!("Could not save the report: {e}"))?;
    let shared_to = match saved.shared {
        Some(Ok(to)) => Some(to.to_string_lossy().to_string()),
        Some(Err(problem)) => {
            share_problem = Some(format!("Could not copy it to the team folder: {problem}"));
            None
        }
        None => None,
    };
    Ok(Saved { folder: name, has_audio: saved.has_audio, shared_to, share_problem })
}

/// Open the folder that holds the reports.
#[tauri::command]
pub fn dictation_reports_show(app: AppHandle) -> Result<(), String> {
    let dir = folder(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open::that(&dir).map_err(|e| e.to_string())
}
