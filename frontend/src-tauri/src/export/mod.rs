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
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else { return Some(raw.to_owned()) };
    fn inline(v: &serde_json::Value) -> String {
        match v {
            serde_json::Value::String(text) => text.clone(),
            serde_json::Value::Array(items) => items.iter().map(inline).collect(),
            _ => v.get("text").or_else(|| v.get("content")).map(inline).unwrap_or_default(),
        }
    }
    fn blocks(value: &serde_json::Value, out: &mut Vec<String>) {
        if let Some(items) = value.as_array() {
            for item in items {
                let text = inline(item);
                if !text.trim().is_empty() { out.push(text); }
                if let Some(children) = item.get("children") { blocks(children, out); }
            }
        }
    }
    if let Some(text) = value.as_str().or_else(|| ["markdown", "text", "content"].iter()
        .filter_map(|key| value.get(key)?.as_str()).find(|s| !s.trim().is_empty())) {
        return (!text.trim().is_empty()).then(|| text.trim().to_owned());
    }
    let mut lines = Vec::new();
    if let Some(stored) = value.get("summary_json").or_else(|| value.as_array().map(|_| &value)) {
        blocks(stored, &mut lines);
    } else if let Some(map) = value.as_object() {
        for section in map.values().filter(|v| v.get("blocks").is_some()) {
            if let Some(title) = section["title"].as_str() { lines.push(format!("## {title}")); }
            blocks(&section["blocks"], &mut lines);
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n\n"))
}

fn digest(value: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

fn call_filename(date: &str, title: &str, id: &str) -> String {
    let key = uuid::Uuid::parse_str(id.strip_prefix("meeting-").unwrap_or(id))
        .map(|uuid| uuid.to_string()).unwrap_or_else(|_| digest(id));
    format!("{date} {} ({key}).md", format::sanitize_file_name(title))
}

/// The date part (`YYYY-MM-DD`) of a stored timestamp.
fn date_part(created_at: &str) -> String {
    let date: String = created_at.chars().take(10).collect();
    if chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_ok() {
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
    let base = name.split('.').next().unwrap_or("").to_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|prefix| base.strip_prefix(prefix)
            .is_some_and(|n| matches!(n, "1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")));
    // Ordinary existing agent folders keep their paths. Invalid or lossy names
    // receive a stable prefix so sanitizing two different names cannot merge them.
    let component = if reserved || (!agent.is_empty() && name != agent_name.trim()) {
        format!("{}-{name}", &digest(agent_name)[..16])
    } else { name };
    Ok(root.join(component))
}

#[tauri::command]
pub fn preview_team_directory(team_folder: String, agent_name: String) -> Result<String, String> {
    agent_dir(&team_folder, &agent_name).map(|path| path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn export_meeting(
    state: tauri::State<'_, AppState>,
    meeting_id: String,
    team_folder: String,
    agent_name: String,
    include_transcript: bool,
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
    let markdown = format::build_markdown(&title, &date, &agent, &length, notes.as_deref(), &lines, include_transcript);

    std::fs::create_dir_all(&agent_dir)
        .map_err(|e| format!("Could not create a folder in the team folder: {}", e))?;

    let file_name = call_filename(&date, &title, &meeting_id);
    let notes_path = agent_dir.join(&file_name);
    let (outcome, next_step) = match notes.as_deref() {
        Some(n) => (format::section_as_cell(n, "Outcome"), format::section_as_cell(n, "Next step")),
        None => (String::new(), String::new()),
    };
    let row = format::csv_row(&[
        &date, &agent, &title, &length, &outcome, &next_step, &file_name, &meeting_id,
    ]);
    let log_path = agent_dir.join("call-log.csv");
    write_export(&notes_path, &markdown, &log_path, &meeting_id, &row)
        .map_err(|e| format!("Could not save this call. Check the team folder and call-log.csv: {e}"))?;

    Ok(ExportResult {
        notes_file: notes_path.to_string_lossy().to_string(),
        log_file: log_path.to_string_lossy().to_string(),
        had_notes: notes.is_some(),
    })
}

fn write_export(notes: &std::path::Path, markdown: &str, log: &std::path::Path, id: &str, row: &str) -> std::io::Result<()> {
    use std::{fs, io::{self, Write}};
    let dir = log.parent().ok_or_else(|| io::Error::other("Missing team folder"))?;
    let lock = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(dir.join(".spoken-export.lock"))?;
    lock.lock()?;
    let existing = match fs::read_to_string(log) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let atomic_write = |path: &std::path::Path, body: &str| -> io::Result<()> {
        let mut pending = tempfile::NamedTempFile::new_in(dir)?;
        pending.write_all(body.as_bytes())?;
        pending.as_file().sync_all()?;
        pending.persist(path).map_err(|e| e.error)?;
        Ok(())
    };
    atomic_write(notes, markdown)?;
    atomic_write(log, &format::upsert_csv_row(&existing, id, row))
}

#[cfg(test)]
mod export_tests {
    use super::*;
    #[test]
    fn windows_agent_paths_preserve_normal_names_and_distinguish_lossy_ones() {
        let team = tempfile::tempdir().unwrap();
        let root = team.path().to_str().unwrap();
        let directory = |name| agent_dir(root, name).unwrap();
        assert_eq!(directory("Ada"), team.path().join("Ada"));
        assert_ne!(directory("A/B"), directory("A:B"));
        assert_ne!(directory("CON.txt"), team.path().join("CON.txt"));
        assert_ne!(directory("COM¹"), team.path().join("COM¹"));
        assert_eq!(directory("NUL"), directory("NUL"));
    }

    #[test]
    fn concurrent_exports_keep_both_rows_and_separate_notes() {
        let team = tempfile::tempdir().unwrap();
        let log = team.path().join("call-log.csv");
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for id in ["meeting-A", "meeting-B"] {
                let log = &log;
                let barrier = &barrier;
                scope.spawn(move || {
                    let filename = call_filename("2026-12-13", "Follow-up", id);
                    let notes = log.parent().unwrap().join(&filename);
                    let row = format::csv_row(&["2026-12-13", "Ada", "Follow-up", "", "", "", &filename, id]);
                    barrier.wait();
                    write_export(&notes, id, log, id, &row).unwrap();
                    assert_eq!(std::fs::read_to_string(notes).unwrap(), id);
                });
            }
        });
        let csv = std::fs::read_to_string(log).unwrap();
        assert_eq!(csv.lines().count(), 3);
        assert!(csv.contains("meeting-A") && csv.contains("meeting-B"));
    }

    #[test]
    fn keeps_repeated_titles_and_an_unreadable_team_log() {
        let dir = tempfile::tempdir().unwrap();
        let a = call_filename("2026-12-13", "Follow-up", "meeting-A");
        let b = call_filename("2026-12-13", "Follow-up", "meeting-B");
        assert_ne!(a, b);
        let log = dir.path().join("call-log.csv");
        std::fs::write(&log, [255, 254, 65, 0]).unwrap();
        assert!(write_export(&dir.path().join(a), "new", &log, "A", "row").is_err());
        assert_eq!(std::fs::read(log).unwrap(), [255, 254, 65, 0]);
        assert_eq!(notes_markdown(Some(r#"{"summary_json":[{"content":[{"type":"text","text":"Call Friday"}]}]}"#)).unwrap(), "Call Friday");
    }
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
