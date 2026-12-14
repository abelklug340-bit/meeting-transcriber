"""Read-only access to the Meetily meeting database.

Never writes to Meetily's database: it is opened read-only, so this code
cannot corrupt recordings even while Meetily is running.
"""
from __future__ import annotations

import json
import os
import re
import sqlite3
import sys
from contextlib import contextmanager
from dataclasses import asdict, dataclass
from pathlib import Path

# The team's recorder (this project's fork) first, under its own ID and then
# its earlier one, then stock Meetily.
APP_IDS = ("com.spoken.desktop", "com.meetingdesk.recorder", "com.meetily.ai")
DB_NAME = "meeting_minutes.sqlite"
SPEAKER_NAMES = {"mic": "You", "system": "Them"}


def default_db_path() -> Path:
    """Where the recorder keeps its database on this operating system.

    Uses the team recorder's database when it exists, otherwise stock Meetily's.
    """
    home = Path.home()
    if sys.platform == "darwin":
        base = home / "Library" / "Application Support"
    elif sys.platform.startswith("win"):
        base = Path(os.environ.get("APPDATA", home / "AppData" / "Roaming"))
    else:
        base = Path(os.environ.get("XDG_DATA_HOME", home / ".local" / "share"))
    candidates = [base / app_id / DB_NAME for app_id in APP_IDS]
    return next((path for path in candidates if path.is_file()), candidates[0])


def _words(text: str) -> list[str]:
    return re.findall(r"[\w']+", text.lower())


def is_echo(mic: "Segment", others: list["Segment"], slack: float = 2.0, threshold: float = 0.7) -> bool:
    """True when a microphone segment is just the other side's voice picked up
    from the laptop speakers: it overlaps system audio in time and most of its
    words appear there. Genuine crosstalk has different words and is kept."""
    if mic.start is None or mic.end is None:
        return False
    words = _words(mic.text)
    if len(words) < 3:
        return False
    nearby: dict[str, int] = {}
    for seg in others:
        if seg.start is None or seg.end is None:
            continue
        if seg.end < mic.start - slack or seg.start > mic.end + slack:
            continue
        for word in _words(seg.text):
            nearby[word] = nearby.get(word, 0) + 1
    if not nearby:
        return False
    matched = 0
    for word in words:
        if nearby.get(word, 0) > 0:
            nearby[word] -= 1
            matched += 1
    return matched / len(words) >= threshold


def format_time(seconds: float | None) -> str:
    if seconds is None:
        return "--:--"
    total = int(seconds)
    hours, rest = divmod(total, 3600)
    minutes, secs = divmod(rest, 60)
    return f"{hours}:{minutes:02d}:{secs:02d}" if hours else f"{minutes:02d}:{secs:02d}"


class Corrections:
    """Fixes for words the transcriber reliably gets wrong, e.g. 'Etna => Aetna'.

    Applied when reading, never written back, so a bad rule can be removed safely.
    """

    def __init__(self, rules: dict[str, str] | None = None):
        self.rules = {k.lower(): v for k, v in (rules or {}).items() if k.strip()}
        if self.rules:
            longest_first = sorted(self.rules, key=len, reverse=True)
            self._pattern = re.compile(
                r"(?<!\w)(" + "|".join(re.escape(k) for k in longest_first) + r")(?!\w)", re.I)
        else:
            self._pattern = None

    @classmethod
    def load(cls, path: Path | None) -> "Corrections":
        if path is None or not Path(path).is_file():
            return cls()
        rules = {}
        for line in Path(path).read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line or line.startswith("#") or "=>" not in line:
                continue
            wrong, right = (part.strip() for part in line.split("=>", 1))
            if wrong and right:
                rules[wrong] = right
        return cls(rules)

    def apply(self, text: str) -> str:
        if not self._pattern or not text:
            return text
        return self._pattern.sub(lambda m: self.rules[m.group(1).lower()], text)


@dataclass
class Segment:
    start: float | None
    end: float | None
    speaker: str | None
    text: str
    spoken_at: str | None = None


@dataclass
class Meeting:
    id: str
    title: str
    created_at: str
    updated_at: str
    folder_path: str | None
    segment_count: int
    duration_seconds: float | None
    has_summary: bool

    def as_dict(self) -> dict:
        data = asdict(self)
        data["duration"] = format_time(self.duration_seconds)
        return data


class MeetingNotFound(LookupError):
    pass


class Store:
    def __init__(self, db_path: Path | str | None = None, corrections: Corrections | None = None,
                 my_name: str | None = None):
        self.db_path = Path(db_path) if db_path else default_db_path()
        self.corrections = corrections or Corrections()
        self.speaker_names = dict(SPEAKER_NAMES)
        if my_name:
            self.speaker_names["mic"] = my_name

    @contextmanager
    def _connect(self):
        """Open read-only and always close, so Meetily's file is never left locked."""
        if not self.db_path.is_file():
            raise FileNotFoundError(
                f"No meeting database at {self.db_path}. Record one meeting in Meetily first, "
                "or set MEETINGDESK_DB to the database file.")
        conn = sqlite3.connect(self.db_path.resolve().as_uri() + "?mode=ro", uri=True)
        conn.row_factory = sqlite3.Row
        try:
            yield conn
        finally:
            conn.close()

    @staticmethod
    def _columns(conn: sqlite3.Connection, table: str) -> set[str]:
        return {row["name"] for row in conn.execute(f"PRAGMA table_info({table})")}

    @staticmethod
    def _has_table(conn: sqlite3.Connection, table: str) -> bool:
        return conn.execute(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (table,)).fetchone() is not None

    # -- meetings -----------------------------------------------------------

    def list_meetings(self, since: str | None = None, until: str | None = None,
                      title_contains: str | None = None, limit: int = 20) -> list[Meeting]:
        """Newest first. `since`/`until` are ISO dates such as 2026-12-01."""
        with self._connect() as conn:
            meeting_cols = self._columns(conn, "meetings")
            transcript_cols = self._columns(conn, "transcripts")
            folder = "m.folder_path" if "folder_path" in meeting_cols else "NULL"
            end = "MAX(t.audio_end_time)" if "audio_end_time" in transcript_cols else "NULL"
            summary = ("EXISTS(SELECT 1 FROM summary_processes s WHERE s.meeting_id = m.id "
                       "AND s.result IS NOT NULL AND s.result != '')"
                       if self._has_table(conn, "summary_processes") else "0")
            where, params = [], []
            if since:
                where.append("m.created_at >= ?")
                params.append(since)
            if until:
                where.append("m.created_at < ?")
                params.append(until + "￿")
            if title_contains:
                where.append("m.title LIKE ? ESCAPE '\\'")
                params.append("%" + re.sub(r"([%_\\])", r"\\\1", title_contains) + "%")
            sql = (f"SELECT m.id, m.title, m.created_at, m.updated_at, {folder} AS folder_path, "
                   f"COUNT(t.id) AS segment_count, {end} AS duration_seconds, {summary} AS has_summary "
                   "FROM meetings m LEFT JOIN transcripts t ON t.meeting_id = m.id "
                   + ("WHERE " + " AND ".join(where) + " " if where else "")
                   + "GROUP BY m.id ORDER BY m.created_at DESC LIMIT ?")
            rows = conn.execute(sql, (*params, max(1, int(limit)))).fetchall()
        return [Meeting(r["id"], self.corrections.apply(r["title"]), r["created_at"], r["updated_at"],
                        r["folder_path"], r["segment_count"], r["duration_seconds"], bool(r["has_summary"]))
                for r in rows]

    def resolve_id(self, meeting_id: str) -> str:
        """Accept a full id or any unique leading part of one."""
        with self._connect() as conn:
            rows = conn.execute("SELECT id FROM meetings WHERE id = ?", (meeting_id,)).fetchall()
            if not rows and meeting_id:
                rows = conn.execute("SELECT id FROM meetings WHERE substr(id, 1, ?) = ?",
                                    (len(meeting_id), meeting_id)).fetchall()
        if not rows:
            raise MeetingNotFound(f"No meeting with id {meeting_id!r}")
        if len(rows) > 1:
            raise MeetingNotFound(f"Id {meeting_id!r} matches {len(rows)} meetings; give more of it")
        return rows[0]["id"]

    def get_meeting(self, meeting_id: str) -> Meeting:
        full_id = self.resolve_id(meeting_id)
        for meeting in self.list_meetings(limit=1_000_000):
            if meeting.id == full_id:
                return meeting
        raise MeetingNotFound(f"No meeting with id {meeting_id!r}")

    # -- transcript ---------------------------------------------------------

    def segments(self, meeting_id: str, start: float | None = None,
                 end: float | None = None) -> list[Segment]:
        """Transcript segments in spoken order, optionally limited to a time window in seconds.

        Speakers come back as names ("You"/"Them"); echoed microphone segments are dropped."""
        full_id = self.resolve_id(meeting_id)
        with self._connect() as conn:
            cols = self._columns(conn, "transcripts")
            s = "audio_start_time" if "audio_start_time" in cols else "NULL"
            e = "audio_end_time" if "audio_end_time" in cols else "NULL"
            speaker = "speaker" if "speaker" in cols else "NULL"
            rows = conn.execute(
                f"SELECT transcript, timestamp, {s} AS s, {e} AS e, {speaker} AS speaker "
                "FROM transcripts WHERE meeting_id = ? ORDER BY (s IS NULL), s, timestamp, rowid",
                (full_id,)).fetchall()
        everything = [Segment(r["s"], r["e"], r["speaker"],
                              self.corrections.apply(r["transcript"].strip()), r["timestamp"])
                      for r in rows]
        system = [seg for seg in everything if seg.speaker == "system"]
        result = []
        for seg in everything:
            if seg.speaker == "mic" and is_echo(seg, system):
                continue  # the other side's voice re-recorded through the speakers
            if start is not None and seg.end is not None and seg.end < start:
                continue
            if end is not None and seg.start is not None and seg.start > end:
                continue
            seg.speaker = self.speaker_names.get(seg.speaker, seg.speaker)
            result.append(seg)
        return result

    def transcript_text(self, meeting_id: str, start: float | None = None,
                        end: float | None = None) -> str:
        """One line per segment: '[mm:ss] speaker: text'."""
        lines = []
        for seg in self.segments(meeting_id, start, end):
            who = f" {seg.speaker}:" if seg.speaker else ""
            lines.append(f"[{format_time(seg.start)}]{who} {seg.text}")
        return "\n".join(lines)

    # -- summaries and notes ------------------------------------------------

    def summary(self, meeting_id: str) -> str | None:
        """The summary Meetily generated, as markdown, if there is one."""
        full_id = self.resolve_id(meeting_id)
        with self._connect() as conn:
            if not self._has_table(conn, "summary_processes"):
                return None
            row = conn.execute("SELECT result FROM summary_processes WHERE meeting_id = ?",
                               (full_id,)).fetchone()
        if not row or not row["result"]:
            return None
        raw = row["result"]
        try:
            data = json.loads(raw)
        except (TypeError, ValueError):
            return self.corrections.apply(raw)
        if isinstance(data, dict):
            for key in ("markdown", "text", "content"):
                if isinstance(data.get(key), str) and data[key].strip():
                    return self.corrections.apply(data[key])
            return None
        return self.corrections.apply(data) if isinstance(data, str) else None

    def notes(self, meeting_id: str) -> str | None:
        """Notes the user typed in Meetily during the meeting, if any."""
        full_id = self.resolve_id(meeting_id)
        with self._connect() as conn:
            if not self._has_table(conn, "meeting_notes"):
                return None
            row = conn.execute("SELECT notes_markdown FROM meeting_notes WHERE meeting_id = ?",
                               (full_id,)).fetchone()
        return row["notes_markdown"] if row and row["notes_markdown"] else None

    # -- search -------------------------------------------------------------

    def search(self, query: str, since: str | None = None, until: str | None = None,
               limit: int = 20) -> list[dict]:
        """Segments containing every word of `query` (after corrections), newest meetings first."""
        terms = [t.lower() for t in query.split() if t.strip()]
        if not terms:
            return []
        hits = []
        for meeting in self.list_meetings(since=since, until=until, limit=1_000_000):
            for seg in self.segments(meeting.id):
                text = seg.text.lower()
                if all(term in text for term in terms):
                    hits.append({"meeting_id": meeting.id, "title": meeting.title,
                                 "date": meeting.created_at[:10], "at": format_time(seg.start),
                                 "start_seconds": seg.start, "speaker": seg.speaker, "text": seg.text})
                    if len(hits) >= limit:
                        return hits
        return hits
