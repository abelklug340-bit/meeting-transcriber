//! "This came out wrong" reports, and the folders of kept audio they draw on.
//!
//! Everything here writes to folders on this computer only. A report is a
//! plain text file, plus the dictation's audio when the troubleshooting
//! switch kept it, so a real failure can be passed on and turned into a test.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The files kept for one dictation when the troubleshooting switch is on.
pub const AUDIO_FILES: [&str; 4] = ["microphone.wav", "mixed.wav", "model.wav", "info.txt"];

pub struct Report<'a> {
    /// The app's version and build, for example "0.5.0 (build a1b2c3d)".
    pub app: &'a str,
    pub system: &'a str,
    pub model: &'a str,
    /// Seconds of speech and seconds waited for the text, when measured.
    pub timing: Option<(f32, f32)>,
    /// What the microphone delivered, one fact per line.
    pub capture: &'a [String],
    /// What was recognised before any clean-up changed it, when known.
    pub as_recognised: Option<&'a str>,
    pub pasted: &'a str,
    pub should_be: &'a str,
}

/// The text of a report file. Plain text, so it can be read and sent as is.
pub fn render(report: &Report, has_audio: bool) -> String {
    let mut text = String::new();
    let mut line = |label: &str, value: &str| text.push_str(&format!("{label}: {value}\n"));
    line("SpOken", report.app);
    line("system", report.system);
    line("model", report.model);
    if let Some((speech, wait)) = report.timing {
        line("timing", &format!("{speech:.1} s of speech, {wait:.1} s wait"));
    }
    line("audio included", if has_audio { "yes" } else { "no" });
    for fact in report.capture {
        text.push_str(fact);
        text.push('\n');
    }
    let mut block = |label: &str, value: &str| text.push_str(&format!("\n{label}:\n{}\n", value.trim()));
    if let Some(recognised) = report.as_recognised {
        block("as recognised", recognised);
    }
    block("pasted", report.pasted);
    block("should be", report.should_be);
    text
}

pub struct Saved {
    pub has_audio: bool,
    /// Where the copy for the team went, or why it could not be made.
    /// `None` when no copy was asked for.
    pub shared: Option<Result<PathBuf, String>>,
}

/// Write a report into `dir`. The kept audio in `audio` is copied in when
/// that folder exists. With `share`, the finished report folder is then
/// copied there too; if that fails the report on this computer still stands.
pub fn save(dir: &Path, report: &Report, audio: Option<&Path>, share: Option<&Path>) -> io::Result<Saved> {
    // Never enumerate a previous report as an attachment source. The caller
    // supplies the current rolling capture only when the user asks for audio.
    let has_audio = write_report(dir, report, audio)?;
    let shared = share.map(|to| {
        write_report(to, report, if has_audio { Some(dir) } else { None })
            .map(|_| to.to_path_buf()).map_err(|e| e.to_string())
    });
    Ok(Saved { has_audio, shared })
}

fn write_report(dir: &Path, report: &Report, source: Option<&Path>) -> io::Result<bool> {
    std::fs::create_dir_all(dir)?;
    let mut has_audio = false;
    for name in AUDIO_FILES {
        let target = dir.join(name);
        // Remove our previous attachment, including a dangling symlink, before
        // writing the current selection. A failure must reach the user.
        match std::fs::remove_file(&target) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        if let Some(path) = source.map(|folder| folder.join(name)) {
            match std::fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_file() => {
                    std::fs::copy(path, target)?;
                    has_audio |= name.ends_with(".wav");
                }
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => (),
            }
        }
    }
    std::fs::write(dir.join("report.txt"), render(report, has_audio))?;
    Ok(has_audio)
}

/// The folders inside `dir` whose names are numbers, largest (newest) first.
pub fn numbered(dir: &Path) -> Vec<u64> {
    let mut ids: Vec<u64> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().map_or(false, |kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().to_str().and_then(|name| name.parse().ok()))
        .collect();
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids
}

fn folder_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

/// Keep the newest `keep` numbered folders in `dir`, and no more than
/// `max_bytes` between them; the newest always stays. Files lying loose in
/// `dir` (left by an older version) are removed. Returns what is left,
/// newest first.
pub fn prune_numbered(dir: &Path, keep: usize, max_bytes: u64) -> Vec<u64> {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().map_or(false, |kind| kind.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let mut left = Vec::new();
    let mut total = 0u64;
    for id in numbered(dir) {
        let folder = dir.join(id.to_string());
        let size = folder_bytes(&folder);
        if left.is_empty() || (left.len() < keep && total + size <= max_bytes) {
            total += size;
            left.push(id);
        } else {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
    left
}

/// A 32-bit float WAV file: lossless for what the app holds in memory.
pub fn write_wav(path: &Path, samples: &[f32], channels: u16, rate: u32) -> io::Result<()> {
    let channels = channels.max(1);
    let data_bytes = (samples.len() * 4) as u32;
    let mut out = io::BufWriter::new(std::fs::File::create(path)?);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh folder for one test, removed when the guard is dropped.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let unique = format!("spoken-{}-{}-{}", std::process::id(), name, NEXT.fetch_add(1, Ordering::SeqCst));
            let path = std::env::temp_dir().join(unique);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sample<'a>(capture: &'a [String]) -> Report<'a> {
        Report {
            app: "0.5.0 (build a1b2c3d)",
            system: "windows",
            model: "parakeet parakeet-tdt-0.6b-v3-fp32",
            timing: Some((12.04, 0.93)),
            capture,
            as_recognised: None,
            pasted: "We sat down and pick a date.",
            should_be: "We sat down and picked a date.",
        }
    }

    fn kept_audio(root: &Path) -> PathBuf {
        let audio = root.join("kept");
        std::fs::create_dir_all(&audio).unwrap();
        for name in AUDIO_FILES {
            std::fs::write(audio.join(name), name.as_bytes()).unwrap();
        }
        audio
    }

    #[test]
    fn a_report_reads_as_plain_text() {
        let capture = vec!["captured: 12.0 s, 1 channel(s) at 48000 Hz".to_string(), "missing audio: none".to_string()];
        let text = render(&sample(&capture), false);
        assert!(text.starts_with("SpOken: 0.5.0 (build a1b2c3d)\nsystem: windows\n"));
        assert!(text.contains("timing: 12.0 s of speech, 0.9 s wait\n"));
        assert!(text.contains("audio included: no\ncaptured: 12.0 s, 1 channel(s) at 48000 Hz\nmissing audio: none\n"));
        assert!(text.ends_with("\npasted:\nWe sat down and pick a date.\n\nshould be:\nWe sat down and picked a date.\n"));
        assert!(!text.contains("as recognised"));
    }

    #[test]
    fn text_on_several_lines_stays_whole() {
        let mut report = sample(&[]);
        report.pasted = "First item\nSecond item";
        report.as_recognised = Some("first item new line second item");
        let text = render(&report, true);
        assert!(text.contains("audio included: yes\n"));
        assert!(text.contains("\nas recognised:\nfirst item new line second item\n\npasted:\nFirst item\nSecond item\n\nshould be:"));
    }

    #[test]
    fn saves_without_audio_when_none_was_kept() {
        let scratch = Scratch::new("plain");
        let dir = scratch.0.join("reports").join("1700000000001");
        let missing = scratch.0.join("no-such-folder");
        let saved = save(&dir, &sample(&[]), Some(&missing), None).unwrap();
        assert!(!saved.has_audio && saved.shared.is_none());
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["report.txt"]);
        assert!(std::fs::read_to_string(dir.join("report.txt")).unwrap().contains("audio included: no"));
    }

    #[test]
    fn copies_the_kept_audio_in() {
        let scratch = Scratch::new("audio");
        let audio = kept_audio(&scratch.0);
        let dir = scratch.0.join("reports").join("1700000000002");
        let saved = save(&dir, &sample(&[]), Some(&audio), None).unwrap();
        assert!(saved.has_audio);
        for name in AUDIO_FILES.iter().chain(["report.txt"].iter()) {
            assert!(dir.join(name).is_file(), "{name}");
        }
        assert!(std::fs::read_to_string(dir.join("report.txt")).unwrap().contains("audio included: yes"));
    }

    #[test]
    fn resharing_text_only_removes_prior_audio_and_never_copies_unrelated_files() {
        let scratch = Scratch::new("reshare");
        let local = scratch.0.join("report");
        let team = scratch.0.join("shared");
        save(&local, &sample(&[]), Some(&kept_audio(&scratch.0)), Some(&team)).unwrap();
        std::fs::write(local.join("private.wav"), b"private").unwrap();
        let saved = save(&local, &sample(&[]), None, Some(&team)).unwrap();
        assert!(saved.shared.unwrap().is_ok() && !saved.has_audio);
        assert!(!team.join("private.wav").exists());
        for dir in [&team, &local] {
            for name in AUDIO_FILES { assert!(!dir.join(name).exists()); }
        }
    }

    #[test]
    fn copies_the_whole_report_for_the_team() {
        let scratch = Scratch::new("share");
        let audio = kept_audio(&scratch.0);
        let dir = scratch.0.join("reports").join("1700000000003");
        let team = scratch.0.join("team").join("Dana Agent").join("dictation-reports").join("1700000000003");
        let saved = save(&dir, &sample(&[]), Some(&audio), Some(&team)).unwrap();
        assert_eq!(saved.shared, Some(Ok(team.clone())));
        for name in AUDIO_FILES.iter().chain(["report.txt"].iter()) {
            assert!(team.join(name).is_file(), "{name}");
        }
    }

    #[test]
    fn a_team_folder_that_cannot_be_written_does_not_lose_the_report() {
        let scratch = Scratch::new("share-fails");
        let dir = scratch.0.join("reports").join("1700000000004");
        // A file stands where the team folder should be.
        let blocked = scratch.0.join("team");
        std::fs::write(&blocked, b"not a folder").unwrap();
        let saved = save(&dir, &sample(&[]), None, Some(&blocked.join("reports"))).unwrap();
        assert!(matches!(saved.shared, Some(Err(_))));
        assert!(dir.join("report.txt").is_file());
    }

    fn numbered_folder(root: &Path, id: u64, bytes: usize) {
        let folder = root.join(id.to_string());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("mixed.wav"), vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn keeps_the_newest_five() {
        let scratch = Scratch::new("prune");
        for id in 1..=7u64 {
            numbered_folder(&scratch.0, id, 10);
        }
        std::fs::create_dir_all(scratch.0.join("notes")).unwrap();
        assert_eq!(prune_numbered(&scratch.0, 5, 1_000_000), [7, 6, 5, 4, 3]);
        assert_eq!(numbered(&scratch.0), [7, 6, 5, 4, 3]);
        assert!(scratch.0.join("notes").is_dir());
    }

    #[test]
    fn keeps_within_the_size_limit_but_always_the_newest() {
        let scratch = Scratch::new("prune-size");
        numbered_folder(&scratch.0, 1, 400);
        numbered_folder(&scratch.0, 2, 400);
        numbered_folder(&scratch.0, 3, 400);
        assert_eq!(prune_numbered(&scratch.0, 5, 900), [3, 2]);
        numbered_folder(&scratch.0, 4, 5_000);
        assert_eq!(prune_numbered(&scratch.0, 5, 900), [4]);
    }

    #[test]
    fn loose_files_from_an_older_version_are_cleared() {
        let scratch = Scratch::new("prune-loose");
        std::fs::write(scratch.0.join("microphone.wav"), b"old").unwrap();
        numbered_folder(&scratch.0, 9, 10);
        assert_eq!(prune_numbered(&scratch.0, 5, 1_000), [9]);
        assert!(!scratch.0.join("microphone.wav").exists());
    }

    #[test]
    fn a_missing_folder_is_simply_empty() {
        let scratch = Scratch::new("none");
        assert!(numbered(&scratch.0.join("absent")).is_empty());
        assert!(prune_numbered(&scratch.0.join("absent"), 5, 10).is_empty());
    }

    #[test]
    fn writes_a_float_wav() {
        let scratch = Scratch::new("wav");
        let path = scratch.0.join("tone.wav");
        write_wav(&path, &[0.0, 0.5, -0.5, 1.0], 2, 48_000).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 44 + 16);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 3); // float
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2); // channels
        assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), 48_000);
        assert_eq!(u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]), 16);
        assert_eq!(f32::from_le_bytes([bytes[48], bytes[49], bytes[50], bytes[51]]), 0.5);
    }
}
