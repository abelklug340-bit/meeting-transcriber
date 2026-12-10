"""Write meetings to a folder (for example a shared drive) as markdown and JSON."""
from __future__ import annotations

import json
import re
from pathlib import Path

from .store import Meeting, Store, format_time

_UNSAFE = re.compile(r'[<>:"/\\|?*\x00-\x1f]')


def folder_name(meeting: Meeting) -> str:
    title = _UNSAFE.sub(" ", meeting.title)
    title = re.sub(r"\s+", " ", title).strip(" .")[:60] or "Untitled"
    return f"{meeting.created_at[:10]} {title} [{meeting.id[-8:]}]"


def safe_name(name: str) -> str:
    cleaned = re.sub(r"[^\w-]+", "-", name.strip().lower()).strip("-")
    if not cleaned:
        raise ValueError("Name must contain at least one letter or number")
    return cleaned[:60]


def _write_if_changed(path: Path, content: str) -> bool:
    if path.is_file() and path.read_text(encoding="utf-8") == content:
        return False
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(content, encoding="utf-8")
    tmp.replace(path)
    return True


def export_meeting(store: Store, meeting_id: str, out_dir: Path) -> list[Path]:
    """Export one meeting. Returns the files that were created or changed."""
    meeting = store.get_meeting(meeting_id)
    segments = store.segments(meeting.id)
    summary = store.summary(meeting.id)
    notes = store.notes(meeting.id)
    folder = Path(out_dir) / folder_name(meeting)

    header = (f"# {meeting.title}\n\n"
              f"- Date: {meeting.created_at}\n"
              f"- Length: {format_time(meeting.duration_seconds)}\n"
              f"- Meeting id: {meeting.id}\n\n")
    body = "\n\n".join(
        f"**[{format_time(s.start)}]{' ' + s.speaker if s.speaker else ''}** {s.text}" for s in segments)
    files = {
        "transcript.md": header + "## Transcript\n\n" + body + "\n",
        "meeting.json": json.dumps({
            "meeting": meeting.as_dict(),
            "summary": summary,
            "notes": notes,
            "segments": [{"start": s.start, "end": s.end, "speaker": s.speaker, "text": s.text}
                         for s in segments],
        }, indent=2, ensure_ascii=False) + "\n",
    }
    if summary:
        files["summary.md"] = f"# Summary: {meeting.title}\n\n{summary.strip()}\n"
    if notes:
        files["my-notes.md"] = f"# Notes taken during: {meeting.title}\n\n{notes.strip()}\n"
    return [folder / name for name, content in files.items()
            if _write_if_changed(folder / name, content)]


def export_all(store: Store, out_dir: Path, since: str | None = None) -> list[Path]:
    """Export every meeting (optionally only those on or after `since`). Safe to re-run."""
    written = []
    for meeting in store.list_meetings(since=since, limit=1_000_000):
        if meeting.segment_count:
            written.extend(export_meeting(store, meeting.id, out_dir))
    return written


def save_notes(store: Store, meeting_id: str, name: str, markdown: str, out_dir: Path) -> Path:
    """Save generated notes next to the meeting's export, e.g. notes-sales-call.md."""
    if not markdown.strip():
        raise ValueError("Notes are empty")
    meeting = store.get_meeting(meeting_id)
    path = Path(out_dir) / folder_name(meeting) / f"notes-{safe_name(name)}.md"
    _write_if_changed(path, markdown.rstrip() + "\n")
    return path
