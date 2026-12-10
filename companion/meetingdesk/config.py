"""Settings, read from environment variables so Claude's config file can supply them.

MEETINGDESK_DB           path to Meetily's database (default: Meetily's standard location)
MEETINGDESK_EXPORT_DIR   folder for exports and saved notes, e.g. a shared drive folder
MEETINGDESK_CORRECTIONS  text file of 'wrong => right' fixes
MEETINGDESK_TEMPLATES    folder of extra or replacement note templates (*.md)
MEETINGDESK_ME           your name, shown instead of "You" on what your microphone picked up
"""
from __future__ import annotations

import os
from dataclasses import dataclass
from importlib import resources
from pathlib import Path

from .store import Corrections, Store, default_db_path


def _path(name: str) -> Path | None:
    value = os.environ.get(name, "").strip()
    return Path(value).expanduser() if value else None


@dataclass
class Config:
    db_path: Path
    export_dir: Path | None
    corrections_path: Path | None
    templates_dir: Path | None

    @classmethod
    def from_env(cls) -> "Config":
        return cls(_path("MEETINGDESK_DB") or default_db_path(), _path("MEETINGDESK_EXPORT_DIR"),
                   _path("MEETINGDESK_CORRECTIONS"), _path("MEETINGDESK_TEMPLATES"))

    def store(self) -> Store:
        return Store(self.db_path, Corrections.load(self.corrections_path),
                     os.environ.get("MEETINGDESK_ME", "").strip() or None)

    def require_export_dir(self) -> Path:
        if not self.export_dir:
            raise RuntimeError("No export folder set. Set MEETINGDESK_EXPORT_DIR to a folder path.")
        return self.export_dir

    def templates(self) -> dict[str, str]:
        """Built-in templates, overridden or extended by any in the user's templates folder."""
        found = {}
        for entry in resources.files("meetingdesk").joinpath("templates").iterdir():
            if entry.name.endswith(".md"):
                found[entry.name[:-3]] = entry.read_text(encoding="utf-8")
        if self.templates_dir and self.templates_dir.is_dir():
            for path in sorted(self.templates_dir.glob("*.md")):
                found[path.stem] = path.read_text(encoding="utf-8")
        return found
