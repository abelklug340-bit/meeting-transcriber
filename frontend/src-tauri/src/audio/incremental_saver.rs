use std::path::PathBuf;
use anyhow::{Result, anyhow};
use log::{info, warn, error};
use super::encode::encode_single_audio;
use super::recording_state::AudioChunk;
use serde::{Serialize, Deserialize};

use super::ffmpeg::find_ffmpeg_path;

/// Audio data without device type (we only store mixed audio)
#[derive(Clone)]
struct AudioData {
    data: Vec<f32>,
    // sample_rate: u32,
}

/// Incremental audio saver that writes checkpoints every 30 seconds
/// to minimize memory usage and enable crash recovery
pub struct IncrementalAudioSaver {
    checkpoint_buffer: Vec<AudioData>,
    checkpoint_interval_samples: usize,  // 30s at 48kHz = 1,440,000 samples
    checkpoint_count: u32,
    checkpoints_dir: PathBuf,
    meeting_folder: PathBuf,
    sample_rate: u32,
}

impl IncrementalAudioSaver {
    /// Create a new incremental saver
    ///
    /// # Arguments
    /// * `meeting_folder` - Path to the meeting folder (contains .checkpoints/)
    /// * `sample_rate` - Sample rate of audio (typically 48000)
    pub fn new(meeting_folder: PathBuf, sample_rate: u32) -> Result<Self> {
        let checkpoints_dir = meeting_folder.join(".checkpoints");

        // Verify checkpoints directory exists
        if !checkpoints_dir.exists() {
            return Err(anyhow!("Checkpoints directory does not exist: {}", checkpoints_dir.display()));
        }

        Ok(Self {
            checkpoint_buffer: Vec::new(),
            checkpoint_interval_samples: sample_rate as usize * 30, // 30 seconds
            checkpoint_count: 0,
            checkpoints_dir,
            meeting_folder,
            sample_rate,
        })
    }

    /// Add an audio chunk to the buffer
    /// Automatically saves a checkpoint when buffer reaches 30 seconds
    pub fn add_chunk(&mut self, chunk: AudioChunk) -> Result<()> {
        let audio_data = AudioData {
            data: chunk.data,
            // sample_rate: chunk.sample_rate,
        };

        self.checkpoint_buffer.push(audio_data);

        // Calculate total samples in buffer
        let total_samples: usize = self.checkpoint_buffer
            .iter()
            .map(|c| c.data.len())
            .sum();

        // Save checkpoint when buffer reaches threshold (30 seconds)
        if total_samples >= self.checkpoint_interval_samples {
            self.save_checkpoint()?;
            self.checkpoint_buffer.clear();
        }

        Ok(())
    }

    /// Save current buffer as a checkpoint file
    fn save_checkpoint(&mut self) -> Result<()> {
        // Concatenate all chunks in buffer
        let audio_data: Vec<f32> = self.checkpoint_buffer
            .iter()
            .flat_map(|c| &c.data)
            .cloned()
            .collect();

        if audio_data.is_empty() {
            warn!("Attempted to save empty checkpoint, skipping");
            return Ok(());
        }

        // Generate checkpoint filename
        let checkpoint_path = self.checkpoints_dir
            .join(format!("audio_chunk_{:03}.mp4", self.checkpoint_count));

        // Encode and save checkpoint
        encode_single_audio(
            bytemuck::cast_slice(&audio_data),
            self.sample_rate,
            1,  // mono
            &checkpoint_path
        )?;

        let duration_seconds = audio_data.len() as f32 / self.sample_rate as f32;
        self.checkpoint_count += 1;

        info!("Saved checkpoint {}: {:.2}s of audio ({} samples)",
              self.checkpoint_count,
              duration_seconds,
              audio_data.len());

        Ok(())
    }

    /// Finalize the recording: save final checkpoint, merge all checkpoints, cleanup
    ///
    /// Returns the path to the final merged audio.mp4 file
    pub async fn finalize(&mut self) -> Result<PathBuf> {
        info!("Finalizing incremental recording...");

        // Save final buffer if not empty
        if !self.checkpoint_buffer.is_empty() {
            info!("Saving final checkpoint with remaining {} chunks", self.checkpoint_buffer.len());
            self.save_checkpoint()?;
            self.checkpoint_buffer.clear();
        }

        if self.checkpoint_count == 0 {
            return Err(anyhow!("No audio checkpoints to merge - recording may have failed"));
        }

        // Merge all checkpoints using FFmpeg concat
        let final_audio_path = self.meeting_folder.join("audio.mp4");
        self.merge_checkpoints(&final_audio_path).await?;

        // Clean up checkpoints directory
        info!("Cleaning up {} checkpoint files", self.checkpoint_count);
        if let Err(_) = std::fs::remove_dir_all(&self.checkpoints_dir) {
            warn!("Failed to clean up checkpoints");
            // Non-fatal - user can manually delete
        }

        info!("Finalized recording");

        Ok(final_audio_path)
    }

    /// Merge all checkpoint files into final audio.mp4 using FFmpeg concat
    /// Uses concat demuxer for fast merging without re-encoding
    async fn merge_checkpoints(&self, output: &PathBuf) -> Result<()> {
        info!("Merging {} checkpoints into final audio file...", self.checkpoint_count);

        // Create concat list file for FFmpeg
        let list_file = self.checkpoints_dir.join("concat_list.txt");
        let mut list_content = String::new();

        for i in 0..self.checkpoint_count {
            let name = format!("audio_chunk_{i:03}.mp4");
            if !self.checkpoints_dir.join(&name).is_file() {
                return Err(anyhow!("Checkpoint file missing: {name}"));
            }
            // FFmpeg resolves these portable basenames against the list file.
            list_content.push_str(&format!("file '{name}'\n"));
        }

        std::fs::write(&list_file, list_content)?;

        let ffmpeg_path = find_ffmpeg_path()
            .ok_or_else(|| anyhow!("FFmpeg not found. Please install FFmpeg to finalize recordings."))?;
        info!("FFmpeg selected");

        // Run FFmpeg concat command
        // Using concat demuxer with copy codec for fast merging (no re-encoding)
        
        let mut command = std::process::Command::new(ffmpeg_path);
        
        command.args(["-f", "concat", "-safe", "1", "-i"]).arg(&list_file)
            .args(["-c", "copy", "-y"]).arg(output);

        // Hide console window on Windows to prevent CMD popup during finalization
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let ffmpeg_output = command.output()?;

        if !ffmpeg_output.status.success() {
            let stderr = String::from_utf8_lossy(&ffmpeg_output.stderr);
            error!("FFmpeg merge failed");
            return Err(anyhow!("FFmpeg concat failed: {}", stderr));
        }

        // Verify output file was created
        if !output.exists() {
            return Err(anyhow!("Merged audio file was not created: {}", output.display()));
        }

        info!("Successfully merged {} checkpoints", self.checkpoint_count);

        Ok(())
    }

    /// Get the meeting folder path
    pub fn get_meeting_folder(&self) -> &PathBuf {
        &self.meeting_folder
    }

    /// Get current checkpoint count
    pub fn get_checkpoint_count(&self) -> u32 {
        self.checkpoint_count
    }
}

/// Audio recovery status for transcript recovery feature
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioRecoveryStatus {
    pub status: String, // "success" | "partial" | "failed" | "none"
    pub chunk_count: u32,
    pub estimated_duration_seconds: f64,
    pub audio_file_path: Option<String>,
    pub message: String,
}

/// Recover audio from checkpoint files
/// This is called by the transcript recovery system to merge audio chunks after a crash
#[tauri::command]
pub async fn recover_audio_from_checkpoints(
    meeting_folder: String,
    _sample_rate: u32
) -> Result<AudioRecoveryStatus, String> {
    info!("Starting audio recovery");

    let folder_path = PathBuf::from(&meeting_folder);
    let checkpoints_dir = folder_path.join(".checkpoints");

    // Check if checkpoints directory exists
    if !checkpoints_dir.exists() {
        info!("No checkpoints directory found");
        return Ok(AudioRecoveryStatus {
            status: "none".to_string(),
            chunk_count: 0,
            estimated_duration_seconds: 0.0,
            audio_file_path: None,
            message: "No audio checkpoints found".to_string(),
        });
    }

    // Scan for checkpoint files
    let mut checkpoint_files: Vec<_> = std::fs::read_dir(&checkpoints_dir)
        .map_err(|e| format!("Failed to read checkpoints directory: {}", e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry.path().extension().and_then(|s| s.to_str()) == Some("mp4")
        })
        .collect();

    if checkpoint_files.is_empty() {
        info!("No checkpoint files found");
        return Ok(AudioRecoveryStatus {
            status: "none".to_string(),
            chunk_count: 0,
            estimated_duration_seconds: 0.0,
            audio_file_path: None,
            message: "No audio checkpoint files found".to_string(),
        });
    }

    // Sort by filename (audio_chunk_000.mp4, audio_chunk_001.mp4, etc.)
    checkpoint_files.sort_by_key(|entry| entry.path());

    let chunk_count = checkpoint_files.len() as u32;
    let estimated_duration = (chunk_count as f64) * 30.0; // 30 seconds per chunk

    info!("Found {} checkpoint files, estimated duration: {:.2}s", chunk_count, estimated_duration);

    // Preserve an existing recording, including one recovered on an earlier attempt.
    let output_path = folder_path.join("audio.mp4");
    let output_path_str = output_path.to_str().ok_or("Invalid output path")?.to_owned();
    let mut concat = tempfile::Builder::new().suffix(".txt").tempfile_in(&checkpoints_dir).map_err(|e| e.to_string())?;
    use std::io::Write;
    for entry in &checkpoint_files {
        let filename = entry.file_name();
        let name = filename.to_str().ok_or("Invalid checkpoint filename")?;
        if !name.starts_with("audio_chunk_") || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.')) {
            return Err("Unrecognized checkpoint filename".into());
        }
        writeln!(concat, "file '{name}'").map_err(|e| e.to_string())?;
    }
    concat.flush().map_err(|e| e.to_string())?;
    let temp = tempfile::Builder::new().suffix(".mp4").tempfile_in(&folder_path).map_err(|e| e.to_string())?.into_temp_path();
    let ffmpeg_path = find_ffmpeg_path()
        .ok_or_else(|| "FFmpeg not found. Please install FFmpeg to recover audio.".to_string())?;
    info!("FFmpeg selected for recovery");

    let mut command = std::process::Command::new(ffmpeg_path);
    command.args(["-f", "concat", "-safe", "1", "-i"]).arg(concat.path())
        .args(["-c", "copy", "-y"]).arg(&temp);
    // Hide console window on Windows
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let ffmpeg_result = command.output();

    match ffmpeg_result {
        Ok(output) if output.status.success() => {
            // Some crashes leave a truncated audio.mp4. Keep those bytes as well
            // as the complete reconstruction. Never delete checkpoints on a failed write.
            if output_path.try_exists().map_err(|e| e.to_string())? {
                let mut backup = tempfile::Builder::new().prefix("audio-before-recovery-").suffix(".mp4")
                    .tempfile_in(&folder_path).map_err(|e| e.to_string())?;
                std::io::copy(&mut std::fs::File::open(&output_path).map_err(|e| e.to_string())?, &mut backup)
                    .map_err(|e| e.to_string())?;
                backup.as_file().sync_all().map_err(|e| e.to_string())?;
                backup.keep().map_err(|e| e.to_string())?;
            }
            temp.persist(&output_path).map_err(|e| e.to_string())?;

            info!("Successfully recovered audio from {} checkpoints", chunk_count);

            Ok(AudioRecoveryStatus {
                status: "success".to_string(),
                chunk_count,
                estimated_duration_seconds: estimated_duration,
                audio_file_path: Some(output_path_str),
                message: format!("Successfully recovered {} audio chunks", chunk_count),
            })
        }
        Ok(output) => {
            let error = String::from_utf8_lossy(&output.stderr);
            error!("FFmpeg recovery failed");
            Ok(AudioRecoveryStatus {
                status: "failed".to_string(),
                chunk_count,
                estimated_duration_seconds: estimated_duration,
                audio_file_path: None,
                message: format!("FFmpeg failed: {}", error),
            })
        }
        Err(e) => {
            error!("Failed to run FFmpeg");
            Ok(AudioRecoveryStatus {
                status: "failed".to_string(),
                chunk_count,
                estimated_duration_seconds: estimated_duration,
                audio_file_path: None,
                message: format!("Failed to run FFmpeg: {}", e),
            })
        }
    }
}

/// Clean up checkpoint files after successful recording or recovery
/// This command is called by the frontend after successful save to clean up checkpoint files
#[tauri::command]
pub async fn cleanup_checkpoints(meeting_folder: String) -> Result<(), String> {
    info!("Cleaning up checkpoints");

    let folder_path = PathBuf::from(&meeting_folder);
    let checkpoints_dir = folder_path.join(".checkpoints");

    if checkpoints_dir.exists() {
        std::fs::remove_dir_all(&checkpoints_dir)
            .map_err(|e| format!("Failed to remove checkpoints directory: {}", e))?;
        info!("Successfully cleaned up checkpoints directory");
    } else {
        info!("No checkpoints directory to clean up");
    }

    Ok(())
}

/// Check if a meeting folder has audio checkpoint files
/// Returns true if .checkpoints/ directory exists and contains .mp4 files
#[tauri::command]
pub async fn has_audio_checkpoints(meeting_folder: String) -> Result<bool, String> {
    let folder_path = PathBuf::from(&meeting_folder);
    let checkpoints_dir = folder_path.join(".checkpoints");

    // Check if checkpoints directory exists
    if !checkpoints_dir.exists() {
        return Ok(false);
    }

    // Scan for .mp4 checkpoint files
    let has_mp4_files = std::fs::read_dir(&checkpoints_dir)
        .map_err(|e| format!("Failed to read checkpoints directory: {}", e))?
        .filter_map(|entry| entry.ok())
        .any(|entry| {
            entry.path().extension().and_then(|s| s.to_str()) == Some("mp4")
        });

    Ok(has_mp4_files)
}

/// An unfinished capture can outlive the webview profile that indexed it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointMeeting {
    folder_path: String,
    title: String,
    start_time: i64,
    has_audio: bool,
    transcript_count: usize,
}

#[tauri::command]
pub async fn list_checkpoint_meetings(state: tauri::State<'_, crate::state::AppState>) -> Result<Vec<CheckpointMeeting>, String> {
    if crate::is_recording().await { return Ok(Vec::new()); }
    let root = super::recording_preferences::get_default_recordings_folder();
    let saved: Vec<String> = sqlx::query_scalar("SELECT folder_path FROM meetings WHERE folder_path IS NOT NULL")
        .fetch_all(state.db_manager.pool()).await.map_err(|e| e.to_string())?;
    discover_checkpoints(&root, &saved).await
}

async fn discover_checkpoints(root: &std::path::Path, saved: &[String]) -> Result<Vec<CheckpointMeeting>, String> {
    use super::recording_saver::MeetingMetadata;
    let dirs = match std::fs::read_dir(root) {
        Ok(dirs) => dirs,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut found = Vec::new();
    for entry in dirs.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) { continue; }
        let dir = entry.path();
        let path = dir.to_string_lossy().into_owned();
        if saved.contains(&path) { continue; }
        let Some(meta) = std::fs::read(dir.join("metadata.json")).ok()
            .and_then(|b| serde_json::from_slice::<MeetingMetadata>(&b).ok()) else { continue };
        let Ok(at) = chrono::DateTime::parse_from_rfc3339(&meta.created_at) else { continue };
        let has_audio = has_audio_checkpoints(path.clone()).await?;
        if !has_audio && meta.status != "recording" { continue; }
        let transcript_count = read_native_segments(&dir).map(|v| v.len()).unwrap_or(0);
        if !has_audio && transcript_count == 0 { continue; }
        found.push(CheckpointMeeting { folder_path: path, has_audio, transcript_count, title: meta.meeting_name.unwrap_or_else(|| "Recovered recording".into()), start_time: at.timestamp_millis() });
    }
    Ok(found)
}

#[tauri::command]
pub fn checkpoint_transcripts(meeting_folder: String) -> Result<Vec<serde_json::Value>, String> {
    let folder = std::fs::canonicalize(meeting_folder).map_err(|e| e.to_string())?;
    let root = std::fs::canonicalize(super::recording_preferences::get_default_recordings_folder()).map_err(|e| e.to_string())?;
    if folder.parent() != Some(root.as_path()) { return Err("Unknown recovery folder".into()); }
    read_native_segments(&folder)
}

fn read_native_segments(folder: &std::path::Path) -> Result<Vec<serde_json::Value>, String> {
    let path = folder.join("transcripts.json");
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(meta) if meta.is_file() => (),
        _ => return Err("Could not open the saved transcript".into()),
    }
    let data: serde_json::Value = serde_json::from_reader(std::fs::File::open(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    data["segments"].as_array().cloned().ok_or_else(|| "Unrecognized saved transcript format".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use super::super::recording_state::DeviceType;

    #[test]
    fn repeated_titles_get_independent_local_recording_directories() {
        use super::super::audio_processing::create_meeting_folder;
        let root = tempdir().unwrap();
        let base = root.path().to_path_buf();
        let first = create_meeting_folder(&base, "Follow-up", true).unwrap();
        std::fs::write(first.join("transcripts.json"), b"first call").unwrap();
        let second = create_meeting_folder(&base, "Follow-up", false).unwrap();
        assert_ne!(first, second);
        assert!(!second.join("transcripts.json").exists());
        assert_eq!(std::fs::read(first.join("transcripts.json")).unwrap(), b"first call");
        let long = "通話".repeat(80);
        let original = create_meeting_folder(&base, &long, false).unwrap();
        let repeated = create_meeting_folder(&base, &long, false).unwrap();
        assert_ne!(original, repeated);
    }

    #[tokio::test]
    async fn finds_transcript_only_crash_without_a_webview_index() {
        let root = tempdir().unwrap();
        let folder = root.path().join("session");
        std::fs::create_dir(&folder).unwrap();
        let mut metadata = serde_json::json!({
            "version":"1.0", "meeting_name":"Test call", "created_at":"2026-12-01T12:00:00Z",
            "devices":{}, "audio_file":"", "transcript_file":"transcripts.json",
            "sample_rate":48000, "status":"recording"
        });
        let write = |data: &serde_json::Value| std::fs::write(folder.join("metadata.json"), data.to_string()).unwrap();
        write(&metadata);
        std::fs::write(folder.join("transcripts.json"), r#"{"segments":[{"text":"I do not consent"}]}"#).unwrap();
        let results = discover_checkpoints(root.path(), &[]).await.unwrap();
        assert_eq!(results.len(), 1);
        assert!(!results[0].has_audio);
        assert_eq!(results[0].transcript_count, 1);
        assert_eq!(read_native_segments(&folder).unwrap()[0]["text"], "I do not consent");
        assert!(discover_checkpoints(root.path(), &[folder.to_string_lossy().into_owned()]).await.unwrap().is_empty());
        metadata["status"] = "completed".into();
        write(&metadata);
        assert!(discover_checkpoints(root.path(), &[]).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_checkpoint_creation() {
        // Create temp meeting folder
        let temp_dir = tempdir().unwrap();
        let meeting_folder = temp_dir.path().join("O'Brien's recording");
        std::fs::create_dir_all(&meeting_folder).unwrap();
        std::fs::create_dir_all(meeting_folder.join(".checkpoints")).unwrap();

        let mut saver = IncrementalAudioSaver::new(
            meeting_folder.clone(),
            48000
        ).unwrap();

        // Add 60 seconds worth of audio (should create 2 checkpoints)
        for i in 0..120 {  // 120 chunks of 0.5s each
            let chunk = AudioChunk {
                data: vec![0.5f32; 24000],  // 0.5s at 48kHz
                sample_rate: 48000,
                timestamp: i as f64 * 0.5,  // timestamp in seconds
                chunk_id: i as u64,
                device_type: DeviceType::Microphone,
            };
            saver.add_chunk(chunk).unwrap();
        }

        // Verify 2 checkpoints created
        assert_eq!(saver.checkpoint_count, 2);

        // Finalize and verify merge
        let final_path = saver.finalize().await.unwrap();
        assert!(final_path.exists());

        // Verify checkpoints directory deleted
        assert!(!meeting_folder.join(".checkpoints").exists());
    }

    #[tokio::test]
    async fn test_empty_recording() {
        let temp_dir = tempdir().unwrap();
        let meeting_folder = temp_dir.path().join("Empty_Test");
        std::fs::create_dir_all(&meeting_folder).unwrap();
        std::fs::create_dir_all(meeting_folder.join(".checkpoints")).unwrap();

        let mut saver = IncrementalAudioSaver::new(
            meeting_folder.clone(),
            48000
        ).unwrap();

        // Try to finalize without adding any chunks
        let result = saver.finalize().await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("No audio checkpoints"));
    }
}
