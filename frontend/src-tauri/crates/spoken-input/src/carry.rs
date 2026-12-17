//! Moving the app's data folder when the app's identifier changes.
//!
//! The app keeps everything (calls, settings, speech models, dictation
//! history) in a folder named after its bundle identifier. When the
//! identifier changes, the app would start empty and download gigabytes of
//! speech models again. `carry_over` moves the old folder's contents into the
//! new one at start-up, before anything opens them.
//!
//! It moves and never copies, so the models cost nothing to bring over. It
//! never overwrites and never deletes anything that holds data: what cannot
//! be moved stays where it was, is reported, and is tried again at the next
//! start. Only folders it has emptied are removed.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What one carry-over did.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    /// The whole folder was moved in one step.
    pub whole: bool,
    /// Entries moved one by one, relative to the folder.
    pub moved: Vec<PathBuf>,
    /// Entries left where they were, relative to the folder, with the reason.
    /// An empty path means the folder itself.
    pub kept: Vec<(PathBuf, String)>,
}

impl Report {
    /// One line for the log.
    pub fn describe(&self, old: &Path, new: &Path) -> String {
        if self.whole {
            return format!("Moved the app's data from {} to {}", old.display(), new.display());
        }
        let mut text = format!(
            "Moved {} item(s) of the app's data from {} to {}",
            self.moved.len(),
            old.display(),
            new.display()
        );
        if !self.kept.is_empty() {
            let shown: Vec<String> = self
                .kept
                .iter()
                .take(10)
                .map(|(path, why)| {
                    let what = if path.as_os_str().is_empty() { "the folder".to_string() } else { path.display().to_string() };
                    format!("{what} ({why})")
                })
                .collect();
            text.push_str(&format!("; left {} where it was: {}", self.kept.len(), shown.join(", ")));
            if self.kept.len() > 10 {
                text.push_str(", and more");
            }
        }
        text
    }
}

/// Moves `old` into `new`. Returns `None` when there is no `old` folder: a
/// fresh install, or one carried over already.
///
/// When `new` does not exist yet, `old` is renamed to it in one step. When
/// that is refused (on Windows, a file in use blocks it), or `new` exists
/// already, the entries inside are moved one by one: an entry whose name is
/// free in `new` is moved, folders on both sides are merged the same way, and
/// anything else stays in `old`. Folders left empty in `old` are removed,
/// `old` included.
pub fn carry_over(old: &Path, new: &Path) -> Option<Report> {
    carry_over_with(old, new, &rename_patiently, &rename_once)
}

/// `rename_whole` moves the whole folder, `rename_entry` one entry inside it.
fn carry_over_with(
    old: &Path,
    new: &Path,
    rename_whole: &dyn Fn(&Path, &Path) -> io::Result<()>,
    rename_entry: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Option<Report> {
    if !is_real_dir(old) {
        return None;
    }
    let mut report = Report::default();
    match fs::symlink_metadata(new) {
        Err(_) => match rename_whole(old, new) {
            Ok(()) => report.whole = true,
            Err(refused) => match fs::create_dir(new) {
                Ok(()) => merge(old, new, Path::new(""), rename_entry, &mut report),
                Err(_) => report.kept.push((PathBuf::new(), refused.to_string())),
            },
        },
        Ok(meta) if meta.is_dir() => merge(old, new, Path::new(""), rename_entry, &mut report),
        Ok(_) => report.kept.push((PathBuf::new(), "a file has the new folder's name".into())),
    }
    Some(report)
}

/// Moves each entry of the folder `old` into the folder `new`.
fn merge(
    old: &Path,
    new: &Path,
    rel: &Path,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
    report: &mut Report,
) {
    let mut names: Vec<_> = match fs::read_dir(old) {
        Ok(entries) => entries.filter_map(|entry| entry.ok().map(|entry| entry.file_name())).collect(),
        Err(error) => {
            report.kept.push((rel.to_path_buf(), error.to_string()));
            return;
        }
    };
    names.sort();
    for name in names {
        // SQLite's journal belongs to its original database. Native startup
        // snapshots live databases through SQLite before reaching this merge.
        if rel.as_os_str().is_empty() && name.to_str().is_some_and(|n|
            ["meeting_minutes.sqlite", "meeting_minutes.db"].iter().any(|base|
                ["-wal", "-shm", "-journal"].iter().any(|suffix| n == format!("{base}{suffix}")))) {
            report.kept.push((rel.join(&name), "journal retained with its database".into()));
            continue;
        }
        move_entry(&old.join(&name), &new.join(&name), &rel.join(&name), rename, report);
    }
    // Succeeds only when nothing is left in it.
    let _ = fs::remove_dir(old);
}

fn move_entry(
    from: &Path,
    to: &Path,
    rel: &Path,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
    report: &mut Report,
) {
    let from_is_dir = is_real_dir(from);
    match fs::symlink_metadata(to) {
        Err(_) => match rename(from, to) {
            Ok(()) => report.moved.push(rel.to_path_buf()),
            // A folder that cannot move as a whole may still move piece by piece.
            Err(refused) if from_is_dir => match fs::create_dir(to) {
                Ok(()) => merge(from, to, rel, rename, report),
                Err(_) => report.kept.push((rel.to_path_buf(), refused.to_string())),
            },
            Err(refused) => report.kept.push((rel.to_path_buf(), refused.to_string())),
        },
        Ok(meta) if meta.is_dir() && from_is_dir => merge(from, to, rel, rename, report),
        Ok(_) => report.kept.push((rel.to_path_buf(), "already in the new folder".into())),
    }
}

/// A folder, not a link to one.
fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).map(|meta| meta.is_dir()).unwrap_or(false)
}

fn rename_once(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

/// Windows refuses a rename while any file inside is open, and a virus
/// scanner can hold one for a moment, so the whole-folder move is tried a few
/// times before falling back to moving entry by entry.
fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempt = 0;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if attempt >= 4 => return Err(error),
            Err(_) => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A new, empty folder for one test, removed again by `Scratch::drop`.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "spoken-carry-{}-{}-{}",
                name,
                std::process::id(),
                NEXT.fetch_add(1, Ordering::SeqCst)
            ));
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
        fn old(&self) -> PathBuf {
            self.0.join("com.meetingdesk.recorder")
        }
        fn new_dir(&self) -> PathBuf {
            self.0.join("com.spoken.desktop")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    fn refuse(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "in use"))
    }

    #[test]
    fn nothing_to_do_on_a_fresh_install() {
        let scratch = Scratch::new("fresh");
        assert_eq!(carry_over(&scratch.old(), &scratch.new_dir()), None);
        assert!(!scratch.new_dir().exists());
    }

    #[test]
    fn a_file_where_the_old_folder_would_be_is_left_alone() {
        let scratch = Scratch::new("file");
        write(&scratch.old(), "not a folder");
        assert_eq!(carry_over(&scratch.old(), &scratch.new_dir()), None);
        assert_eq!(read(&scratch.old()), "not a folder");
        assert!(!scratch.new_dir().exists());
    }

    #[test]
    fn moves_the_whole_folder_in_one_step() {
        let scratch = Scratch::new("whole");
        let (old, new) = (scratch.old(), scratch.new_dir());
        write(&old.join("meeting_minutes.sqlite"), "calls");
        write(&old.join("models/parakeet/encoder.onnx"), "weights");
        write(&old.join("dictation-history.json"), "history");

        let report = carry_over(&old, &new).unwrap();
        assert!(report.whole);
        assert!(report.moved.is_empty() && report.kept.is_empty());
        assert!(!old.exists());
        assert_eq!(read(&new.join("meeting_minutes.sqlite")), "calls");
        assert_eq!(read(&new.join("models/parakeet/encoder.onnx")), "weights");
        assert_eq!(read(&new.join("dictation-history.json")), "history");
        // The next start has nothing left to do.
        assert_eq!(carry_over(&old, &new), None);
    }

    #[test]
    fn merges_into_an_existing_folder_without_overwriting_anything() {
        let scratch = Scratch::new("merge");
        let (old, new) = (scratch.old(), scratch.new_dir());
        write(&old.join("meeting_minutes.sqlite"), "old calls");
        write(&old.join("settings.json"), "old settings");
        write(&old.join("models/parakeet/encoder.onnx"), "speech weights");
        write(&old.join("models/summary/notes.gguf"), "notes weights");
        write(&new.join("meeting_minutes.sqlite"), "fresh");
        fs::create_dir_all(new.join("models/summary")).unwrap();
        write(&new.join("logs/today.log"), "log");

        let report = carry_over(&old, &new).unwrap();
        assert!(!report.whole);
        // Nothing in the new folder was replaced, nothing in the old one lost.
        assert_eq!(read(&new.join("meeting_minutes.sqlite")), "fresh");
        assert_eq!(read(&old.join("meeting_minutes.sqlite")), "old calls");
        assert_eq!(read(&new.join("logs/today.log")), "log");
        // Everything else came across.
        assert_eq!(read(&new.join("settings.json")), "old settings");
        assert_eq!(read(&new.join("models/parakeet/encoder.onnx")), "speech weights");
        assert_eq!(read(&new.join("models/summary/notes.gguf")), "notes weights");
        assert_eq!(
            report.moved,
            vec![PathBuf::from("models/parakeet"), PathBuf::from("models/summary/notes.gguf"), PathBuf::from("settings.json")]
        );
        assert_eq!(report.kept, vec![(PathBuf::from("meeting_minutes.sqlite"), "already in the new folder".to_string())]);
        // Emptied folders are gone; the one still holding data stays.
        assert!(!old.join("models").exists());
        assert!(old.is_dir());
    }

    #[test]
    fn a_folder_that_cannot_move_whole_moves_piece_by_piece() {
        let scratch = Scratch::new("pieces");
        let (old, new) = (scratch.old(), scratch.new_dir());
        write(&old.join("a.txt"), "a");
        write(&old.join("sub/b.txt"), "b");

        let report = carry_over_with(&old, &new, &refuse, &rename_once).unwrap();
        assert!(!report.whole);
        assert_eq!(report.moved, vec![PathBuf::from("a.txt"), PathBuf::from("sub")]);
        assert!(report.kept.is_empty());
        assert_eq!(read(&new.join("a.txt")), "a");
        assert_eq!(read(&new.join("sub/b.txt")), "b");
        assert!(!old.exists());
    }

    #[test]
    fn what_cannot_be_moved_stays_and_is_reported() {
        let scratch = Scratch::new("stuck");
        let (old, new) = (scratch.old(), scratch.new_dir());
        write(&old.join("a.txt"), "a");
        write(&old.join("sub/b.txt"), "b");

        let report = carry_over_with(&old, &new, &refuse, &refuse).unwrap();
        assert!(report.moved.is_empty());
        assert_eq!(
            report.kept,
            vec![(PathBuf::from("a.txt"), "in use".to_string()), (PathBuf::from("sub/b.txt"), "in use".to_string())]
        );
        assert_eq!(read(&old.join("a.txt")), "a");
        assert_eq!(read(&old.join("sub/b.txt")), "b");
        // Tried again at the next start, now that nothing is in use.
        let report = carry_over(&old, &new).unwrap();
        assert_eq!(report.moved, vec![PathBuf::from("a.txt"), PathBuf::from("sub/b.txt")]);
        assert!(report.kept.is_empty());
        assert!(!old.exists());
        assert_eq!(read(&new.join("sub/b.txt")), "b");
    }

    #[test]
    fn a_file_and_a_folder_with_the_same_name_are_both_left_alone() {
        let scratch = Scratch::new("clash");
        let (old, new) = (scratch.old(), scratch.new_dir());
        write(&old.join("x/inner.txt"), "inner");
        write(&new.join("x"), "file");

        let report = carry_over(&old, &new).unwrap();
        assert_eq!(report.kept, vec![(PathBuf::from("x"), "already in the new folder".to_string())]);
        assert_eq!(read(&old.join("x/inner.txt")), "inner");
        assert_eq!(read(&new.join("x")), "file");
    }

    #[test]
    fn a_file_with_the_new_folders_name_stops_everything() {
        let scratch = Scratch::new("taken");
        let (old, new) = (scratch.old(), scratch.new_dir());
        write(&old.join("a.txt"), "a");
        write(&new, "file");

        let report = carry_over(&old, &new).unwrap();
        assert_eq!(report.kept, vec![(PathBuf::new(), "a file has the new folder's name".to_string())]);
        assert_eq!(read(&old.join("a.txt")), "a");
        assert_eq!(read(&new), "file");
    }

    #[cfg(unix)]
    #[test]
    fn links_are_moved_as_links_and_never_followed() {
        let scratch = Scratch::new("links");
        let (old, new) = (scratch.old(), scratch.new_dir());
        let outside = scratch.0.join("outside");
        write(&outside.join("keep.txt"), "outside");
        fs::create_dir_all(&old).unwrap();
        std::os::unix::fs::symlink(&outside, old.join("shortcut")).unwrap();

        let report = carry_over_with(&old, &new, &refuse, &rename_once).unwrap();
        assert_eq!(report.moved, vec![PathBuf::from("shortcut")]);
        assert!(fs::symlink_metadata(new.join("shortcut")).unwrap().file_type().is_symlink());
        // What the link pointed to is untouched.
        assert_eq!(read(&outside.join("keep.txt")), "outside");
    }

    #[test]
    fn describes_what_happened_in_one_line() {
        let (old, new) = (Path::new("/data/com.meetingdesk.recorder"), Path::new("/data/com.spoken.desktop"));
        let whole = Report { whole: true, ..Report::default() };
        assert_eq!(
            whole.describe(old, new),
            "Moved the app's data from /data/com.meetingdesk.recorder to /data/com.spoken.desktop"
        );
        let partial = Report {
            whole: false,
            moved: vec![PathBuf::from("settings.json")],
            kept: vec![(PathBuf::from("meeting_minutes.sqlite"), "already in the new folder".into())],
        };
        assert_eq!(
            partial.describe(old, new),
            "Moved 1 item(s) of the app's data from /data/com.meetingdesk.recorder to /data/com.spoken.desktop; \
             left 1 where it was: meeting_minutes.sqlite (already in the new folder)"
        );
    }
}
