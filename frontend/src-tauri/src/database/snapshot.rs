use rusqlite::{backup::Backup, Connection, OpenFlags};
use std::{ffi::OsString, fs, io, path::Path, time::Duration};
use tempfile::NamedTempFile;

pub const DATABASES: [&str; 2] = ["meeting_minutes.sqlite", "meeting_minutes.db"];

/// Check the main file and refuse to create a database on top of an unpaired journal.
pub fn database_exists(target: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(target) {
        Ok(meta) if meta.is_file() => return Ok(true),
        Ok(_) => return Err(io::Error::other("Invalid destination database file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sidecar = OsString::from(target);
        sidecar.push(suffix);
        if Path::new(&sidecar).try_exists()? {
            return Err(io::Error::other(format!(
                "Preserve the existing journal before opening {}",
                target.display()
            )));
        }
    }
    Ok(false)
}

/// Install a consistent SQLite snapshot, including committed WAL pages. Retain the
/// original database and never overlay a destination database or orphan journal.
pub fn copy_if_missing(source: &Path, target: &Path) -> io::Result<()> {
    if database_exists(target)? {
        return Ok(());
    }
    if !database_exists(source)? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Previous database is missing",
        ));
    }
    let source = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(io::Error::other)?;
    let tmp = NamedTempFile::new_in(
        target
            .parent()
            .ok_or_else(|| io::Error::other("Missing database folder"))?,
    )?;
    {
        let mut dest = Connection::open(tmp.path()).map_err(io::Error::other)?;
        let backup = Backup::new(&source, &mut dest).map_err(io::Error::other)?;
        // A locked legacy database must fail visibly rather than hang startup.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            use rusqlite::backup::StepResult;
            match backup.step(256).map_err(io::Error::other)? {
                StepResult::Done => break,
                StepResult::More => continue,
                _ if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(30))
                }
                _ => {
                    return Err(io::Error::other(
                        "Close the previous app and retry the database upgrade",
                    ))
                }
            }
        }
        drop(backup);
        let integrity: String = dest
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(io::Error::other)?;
        if integrity != "ok" {
            return Err(io::Error::other(
                "The previous database failed its integrity check",
            ));
        }
    }
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(target).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_main_never_adopts_an_orphan_journal() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("meeting_minutes.sqlite");
        let wal = dir.path().join("meeting_minutes.sqlite-wal");
        fs::write(&wal, b"preserve").unwrap();
        assert!(database_exists(&db).is_err());
        assert!(!db.exists());
        assert_eq!(fs::read(&wal).unwrap(), b"preserve");
    }

    #[test]
    fn copies_committed_wal_and_preserves_a_conflicting_destination() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.db");
        let new = dir.path().join("new.db");
        let writer = Connection::open(&old).unwrap();
        writer
            .execute_batch(
                "PRAGMA journal_mode=WAL; CREATE TABLE calls(id); INSERT INTO calls VALUES(1)",
            )
            .unwrap();
        copy_if_missing(&old, &new).unwrap();
        let dest = Connection::open(&new).unwrap();
        assert_eq!(
            dest.query_row("SELECT id FROM calls", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            1
        );
        dest.execute("UPDATE calls SET id=2", []).unwrap();
        copy_if_missing(&old, &new).unwrap();
        assert_eq!(
            dest.query_row("SELECT id FROM calls", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            2
        );
    }
}
