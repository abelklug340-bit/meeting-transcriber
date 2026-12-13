//! Team-folder export and the Library listing.
//!
//! Each call is written as a Markdown file (notes, then transcript) into the
//! agent's own subfolder of the team folder, with one row per call in that
//! agent's `call-log.csv`. Every agent has their own log so that several
//! laptops syncing the same folder never write to the same file.

pub mod format;

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Serialize;

use crate::state::AppState;
use format::Line;

#[derive(Debug, Serialize)]
pub struct ExportResult {
    pub notes_file: String,
    pub log_file: String,
    pub had_notes: bool,
}

#[derive(Debug, Serialize)]
pub struct LibraryEntry {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub duration_seconds: Option<f64>,
    pub has_notes: bool,
    pub snippet: String,
}

/// Pull the Markdown out of a stored summary result.
fn notes_markdown(result: Option<&str>) -> Option<String> {
    let raw = result?.trim();
    if raw.is_empty() {
        return None;
    }
    let text = match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(serde_json::Value::Object(map)) => ["markdown", "text", "content"]
            .iter()
            .find_map(|key| map.get(*key).and_then(|v| v.as_str()).map(str::to_string)),
        Ok(serde_json::Value::String(s)) => Some(s),
        Ok(_) => None,
        Err(_) => Some(raw.to_string()),
    }?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The date part (`YYYY-MM-DD`) of a stored timestamp.
fn date_part(created_at: &str) -> String {
    let date: String = created_at.chars().take(10).collect();
    if date.len() == 10 && date.chars().filter(|c| *c == '-').count() == 2 {
        date
    } else {
        "undated".to_string()
    }
}

/// An agent's own folder inside the team folder. The folder is not created
/// here. Fails with a readable message when no team folder is set or it
/// cannot be found on this computer.
pub fn agent_dir(team_folder: &str, agent_name: &str) -> Result<PathBuf, String> {
    let team_folder = team_folder.trim();
    if team_folder.is_empty() {
        return Err("No team folder is set. Choose one in Settings.".to_string());
    }
    let root = PathBuf::from(team_folder);
    if !root.is_dir() {
        return Err(format!(
            "The team folder could not be found: {}. Check that it is synced on this computer.",
            team_folder
        ));
    }
    let agent = format::collapse_whitespace(agent_name);
    let name = if agent.is_empty() { "Unnamed agent".to_string() } else { format::sanitize_file_name(&agent) };
    Ok(root.join(name))
}

#[tauri::command]
pub async fn export_meeting(
    state: tauri::State<'_, AppState>,
    meeting_id: String,
    team_folder: String,
    agent_name: String,
) -> Result<ExportResult, String> {
    let agent_dir = agent_dir(&team_folder, &agent_name)?;
    let pool = state.db_manager.pool();

    let meeting: Option<(String, String)> =
        sqlx::query_as("SELECT title, CAST(created_at AS TEXT) FROM meetings WHERE id = ?")
            .bind(&meeting_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("Could not read the call: {}", e))?;
    let (title, created_at) = meeting.ok_or_else(|| "That call no longer exists.".to_string())?;

    let rows: Vec<(String, Option<f64>, Option<f64>, Option<String>)> = sqlx::query_as(
        "SELECT transcript, audio_start_time, audio_end_time, speaker FROM transcripts \
         WHERE meeting_id = ? ORDER BY audio_start_time IS NULL, audio_start_time, timestamp",
    )
    .bind(&meeting_id)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("Could not read the transcript: {}", e))?;

    let summary: Option<(Option<String>,)> =
        sqlx::query_as("SELECT result FROM summary_processes WHERE meeting_id = ?")
            .bind(&meeting_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("Could not read the notes: {}", e))?;
    let notes = notes_markdown(summary.and_then(|s| s.0).as_deref());

    let duration = rows
        .iter()
        .filter_map(|r| r.2.or(r.1))
        .fold(None, |acc: Option<f64>, v| Some(acc.map_or(v, |a| a.max(v))));
    let length = format::format_duration(duration);
    let date = date_part(&created_at);
    let agent = format::collapse_whitespace(&agent_name);

    let lines: Vec<Line> = rows
        .iter()
        .map(|r| Line { start_seconds: r.1, speaker: r.3.as_deref(), text: r.0.as_str() })
        .collect();
    let markdown = format::build_markdown(&title, &date, &agent, &length, notes.as_deref(), &lines);

    std::fs::create_dir_all(&agent_dir)
        .map_err(|e| format!("Could not create a folder in the team folder: {}", e))?;

    // The short call ID keeps two calls with the same title on the same day apart,
    // and makes a re-export overwrite the same file.
    let short_id: String = meeting_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(6).collect();
    let file_name = format!("{} {} ({}).md", date, format::sanitize_file_name(&title), short_id);
    let notes_path = agent_dir.join(&file_name);
    std::fs::write(&notes_path, markdown)
        .map_err(|e| format!("Could not write the notes file: {}", e))?;

    let (outcome, next_step) = match notes.as_deref() {
        Some(n) => (format::section_as_cell(n, "Outcome"), format::section_as_cell(n, "Next step")),
        None => (String::new(), String::new()),
    };
    let row = format::csv_row(&[
        &date, &agent, &title, &length, &outcome, &next_step, &file_name, &meeting_id,
    ]);
    let log_path = agent_dir.join("call-log.csv");
    let existing = std::fs::read_to_string(&log_path).unwrap_or_default();
    std::fs::write(&log_path, format::upsert_csv_row(&existing, &meeting_id, &row))
        .map_err(|e| format!("Could not update the call log: {}", e))?;

    Ok(ExportResult {
        notes_file: notes_path.to_string_lossy().to_string(),
        log_file: log_path.to_string_lossy().to_string(),
        had_notes: notes.is_some(),
    })
}

#[tauri::command]
pub async fn api_get_meeting_library(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<LibraryEntry>, String> {
    let pool = state.db_manager.pool();

    let meetings: Vec<(String, String, String, Option<f64>)> = sqlx::query_as(
        "SELECT m.id, m.title, CAST(m.created_at AS TEXT), \
                (SELECT MAX(COALESCE(t.audio_end_time, t.audio_start_time)) \
                   FROM transcripts t WHERE t.meeting_id = m.id) \
         FROM meetings m ORDER BY m.created_at DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("Could not list calls: {}", e))?;

    let first_lines: Vec<(String, String)> = sqlx::query_as(
        "SELECT meeting_id, transcript FROM ( \
             SELECT meeting_id, transcript, ROW_NUMBER() OVER ( \
                 PARTITION BY meeting_id \
                 ORDER BY audio_start_time IS NULL, audio_start_time, timestamp) AS rn \
             FROM transcripts) \
         WHERE rn <= 4 ORDER BY meeting_id, rn",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("Could not read call previews: {}", e))?;
    let mut lines_by_meeting: HashMap<String, Vec<String>> = HashMap::new();
    for (meeting_id, text) in first_lines {
        lines_by_meeting.entry(meeting_id).or_default().push(text);
    }

    let summaries: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT meeting_id, result FROM summary_processes WHERE result IS NOT NULL")
            .fetch_all(pool)
            .await
            .map_err(|e| format!("Could not read notes: {}", e))?;
    let notes_by_meeting: HashMap<String, String> = summaries
        .into_iter()
        .filter_map(|(id, result)| notes_markdown(result.as_deref()).map(|n| (id, n)))
        .collect();

    Ok(meetings
        .into_iter()
        .map(|(id, title, created_at, duration_seconds)| {
            let notes = notes_by_meeting.get(&id);
            let lines = lines_by_meeting.get(&id);
            let line_refs: Vec<&str> =
                lines.map(|l| l.iter().map(String::as_str).collect()).unwrap_or_default();
            LibraryEntry {
                snippet: format::snippet(notes.map(String::as_str), &line_refs),
                has_notes: notes.is_some(),
                id,
                title,
                created_at,
                duration_seconds,
            }
        })
        .collect())
}

/// Let the user choose the team folder. Returns `None` if they cancel.
#[tauri::command]
pub async fn select_team_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    Ok(app.dialog().file().blocking_pick_folder().map(|path| path.to_string()))
}

/// Deletes the given transcript lines from one call. Used by "Remove doubled
/// lines": the app works out which microphone lines are speaker echo and
/// sends their ids. Returns how many rows were deleted.
#[tauri::command]
pub async fn api_delete_transcript_lines(
    state: tauri::State<'_, AppState>,
    meeting_id: String,
    transcript_ids: Vec<String>,
) -> Result<u64, String> {
    let pool = state.db_manager.pool();
    let mut transaction = pool.begin().await.map_err(|e| e.to_string())?;
    let mut removed = 0;
    for id in &transcript_ids {
        // Only microphone lines of this call can be removed this way.
        removed += sqlx::query("DELETE FROM transcripts WHERE id = ? AND meeting_id = ? AND speaker = 'mic'")
            .bind(id)
            .bind(&meeting_id)
            .execute(&mut *transaction)
            .await
            .map_err(|e| e.to_string())?
            .rows_affected();
    }
    transaction.commit().await.map_err(|e| e.to_string())?;
    Ok(removed)
}
