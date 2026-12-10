"""MCP server: lets Claude search, read and write up meetings recorded with Meetily."""
from __future__ import annotations

from mcp.server.mcpserver import MCPServer

from . import export as exporter
from .config import Config
from .store import format_time

MAX_TRANSCRIPT_CHARS = 60_000

mcp = MCPServer(
    "meetings",
    instructions=(
        "Meetings recorded on this computer. Find a meeting with list_meetings or search_meetings, "
        "then read it with get_transcript. To write notes, call get_template, follow it exactly, "
        "cite [mm:ss] timestamps from the transcript, then save with save_notes. "
        "Answer only from what the tools return."),
)


def _config() -> Config:
    return Config.from_env()


@mcp.tool()
def list_meetings(since: str = "", until: str = "", title_contains: str = "", limit: int = 20) -> list[dict]:
    """List recorded meetings, newest first. Dates are ISO, e.g. 2026-12-01."""
    store = _config().store()
    return [m.as_dict() for m in store.list_meetings(since or None, until or None,
                                                     title_contains or None, limit)]


@mcp.tool()
def search_meetings(query: str, since: str = "", until: str = "", limit: int = 20) -> list[dict]:
    """Find moments where every word of the query was said. Returns meeting, time and text."""
    return _config().store().search(query, since or None, until or None, limit)


@mcp.tool()
def get_transcript(meeting_id: str, start_seconds: float = -1, end_seconds: float = -1) -> str:
    """Read a meeting's transcript with [mm:ss] timestamps. Long meetings come back in parts:
    when the result ends with a 'continues' line, call again with the start_seconds it gives."""
    store = _config().store()
    meeting = store.get_meeting(meeting_id)
    segments = store.segments(meeting.id, None if start_seconds < 0 else start_seconds,
                              None if end_seconds < 0 else end_seconds)
    lines, used, next_start = [], 0, None
    for seg in segments:
        who = f" {seg.speaker}:" if seg.speaker else ""
        line = f"[{format_time(seg.start)}]{who} {seg.text}"
        if lines and used + len(line) > MAX_TRANSCRIPT_CHARS:
            next_start = seg.start
            break
        lines.append(line)
        used += len(line) + 1
    head = f"{meeting.title} | {meeting.created_at} | length {format_time(meeting.duration_seconds)}"
    if not lines:
        return head + "\n(no transcript in this range)"
    tail = (f"\n(continues: call again with start_seconds={next_start})"
            if next_start is not None else "")
    return head + "\n\n" + "\n".join(lines) + tail


@mcp.tool()
def get_summary(meeting_id: str) -> str:
    """The summary and typed notes Meetily already holds for a meeting, if any."""
    store = _config().store()
    summary, notes = store.summary(meeting_id), store.notes(meeting_id)
    parts = []
    if summary:
        parts.append("## Summary\n" + summary.strip())
    if notes:
        parts.append("## Notes typed during the meeting\n" + notes.strip())
    return "\n\n".join(parts) or "No summary or notes stored for this meeting."


@mcp.tool()
def list_templates() -> list[str]:
    """Names of the note templates available, e.g. sales-call, internal, client-review."""
    return sorted(_config().templates())


@mcp.tool()
def get_template(name: str) -> str:
    """The instructions and section layout for one kind of meeting notes."""
    templates = _config().templates()
    if name not in templates:
        raise ValueError(f"No template {name!r}. Available: {', '.join(sorted(templates))}")
    return templates[name]


@mcp.tool()
def save_notes(meeting_id: str, name: str, markdown: str) -> str:
    """Save finished notes for a meeting into the team's export folder. `name` is usually the
    template name. Saving again under the same name replaces the earlier notes."""
    config = _config()
    path = exporter.save_notes(config.store(), meeting_id, name, markdown, config.require_export_dir())
    return f"Saved {path}"


@mcp.tool()
def export_meetings(since: str = "") -> str:
    """Write transcripts, summaries and JSON for all meetings (or those since an ISO date) to the
    team's export folder. Safe to repeat: only new or changed files are written."""
    config = _config()
    written = exporter.export_all(config.store(), config.require_export_dir(), since or None)
    return f"{len(written)} file(s) written to {config.export_dir}"


def run() -> None:
    mcp.run()


if __name__ == "__main__":
    run()
