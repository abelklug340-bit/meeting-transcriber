"""Start the packaged desktop app against a synthetic call on an ephemeral CI runner."""
import os
import sqlite3
import subprocess
import sys
import time
from contextlib import closing
from pathlib import Path


def check_upgrade(executable):
    if os.environ.get("GITHUB_ACTIONS") != "true":
        raise RuntimeError("This check uses the disposable Actions runner's app-data folders")
    if sys.platform == "darwin":
        parent = Path.home() / "Library" / "Application Support"
    elif sys.platform == "win32":
        parent = Path(os.environ["APPDATA"])
    else:
        raise RuntimeError("Run this check on a Windows or macOS installer build")

    old = parent / "com.meetingdesk.recorder"
    current = parent / "com.spoken.desktop"
    name = "meeting_minutes.sqlite"
    if old.exists() or (current.exists() and any(current.iterdir())):
        raise RuntimeError("The installer check needs a fresh, disposable app profile")
    old.mkdir()
    current.mkdir(exist_ok=True)
    migration_dir = Path(__file__).resolve().parents[1] / "frontend/src-tauri/migrations"
    last_version = max(int(f.name.split("_", 1)[0]) for f in migration_dir.glob("*.sql"))
    with closing(sqlite3.connect(old / name)) as writer:
        writer.execute("PRAGMA journal_mode=WAL")
        writer.execute("PRAGMA wal_autocheckpoint=0")
        writer.execute("CREATE TABLE meetings (id TEXT PRIMARY KEY, title TEXT NOT NULL, "
                       "created_at TEXT NOT NULL, updated_at TEXT NOT NULL)")
        writer.commit()
        writer.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        writer.execute("INSERT INTO meetings VALUES (?, ?, ?, ?)",
                       ("packaged-upgrade", "Synthetic pilot call", "2026-01-01", "2026-01-01"))
        writer.commit()
        assert (old / (name + "-wal")).stat().st_size > 0
        executable = executable.resolve(strict=True)
        with subprocess.Popen([str(executable)], cwd=executable.parent) as app:
            try:
                for _ in range(60):
                    if app.poll() is not None:
                        raise RuntimeError(f"Packaged app exited during startup ({app.returncode})")
                    database = current / name
                    if database.is_file():
                        try:
                            with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
                                call = db.execute("SELECT title FROM meetings WHERE id = 'packaged-upgrade'").fetchone()
                                migrated = db.execute("SELECT MAX(version) FROM _sqlx_migrations WHERE success").fetchone()
                                if call == ("Synthetic pilot call",) and migrated == (last_version,):
                                    print("Packaged app started, migrated its schema and preserved the committed call")
                                    return
                        except sqlite3.OperationalError:
                            pass  # The app may still be installing tables.
                    time.sleep(1)
                raise RuntimeError("The packaged app did not finish the expected upgrade")
            finally:
                if app.poll() is None:
                    app.terminate()
                    try:
                        app.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        app.kill()


if __name__ == "__main__":
    check_upgrade(Path(sys.argv[1]))
