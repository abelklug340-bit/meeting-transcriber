import asyncio
import json
import os
import sqlite3
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from meetingdesk import export as exporter
from meetingdesk.cli import main as cli_main
from meetingdesk.config import Config
from meetingdesk.store import Corrections, MeetingNotFound, Store, format_time

# The parts of Meetily's schema this code reads, as of its 2025-12-29 migration.
SCHEMA = """
CREATE TABLE meetings (id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL, folder_path TEXT);
CREATE TABLE transcripts (id TEXT PRIMARY KEY, meeting_id TEXT NOT NULL, transcript TEXT NOT NULL,
    timestamp TEXT NOT NULL, summary TEXT, action_items TEXT, key_points TEXT,
    audio_start_time REAL, audio_end_time REAL, duration REAL, speaker TEXT);
CREATE TABLE summary_processes (meeting_id TEXT PRIMARY KEY, status TEXT NOT NULL,
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL, error TEXT, result TEXT);
CREATE TABLE meeting_notes (meeting_id TEXT PRIMARY KEY NOT NULL, notes_markdown TEXT,
    notes_json TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
"""
LEGACY_SCHEMA = """
CREATE TABLE meetings (id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL);
CREATE TABLE transcripts (id TEXT PRIMARY KEY, meeting_id TEXT NOT NULL, transcript TEXT NOT NULL,
    timestamp TEXT NOT NULL, summary TEXT, action_items TEXT, key_points TEXT);
"""


def build_db(path: Path, schema: str = SCHEMA) -> None:
    conn = sqlite3.connect(path)
    conn.executescript(schema)
    legacy = "folder_path" not in schema
    meetings = [("meeting-aaaa1111", "Acme: renewal / pricing?", "2026-12-01T15:00:00Z"),
                ("meeting-bbbb2222", "Team standup", "2026-12-03T09:30:00Z"),
                ("meeting-cccc3333", "Empty recording", "2026-12-04T10:00:00Z")]
    for mid, title, created in meetings:
        if legacy:
            conn.execute("INSERT INTO meetings VALUES (?,?,?,?)", (mid, title, created, created))
        else:
            conn.execute("INSERT INTO meetings VALUES (?,?,?,?,?)", (mid, title, created, created, None))
    segments = [("meeting-aaaa1111", "Thanks for joining, the Etna plan is 25 dollars.", 2.0, 6.5, "mic"),
                ("meeting-aaaa1111", "Great. And what about mutual of omaha?", 7.0, 10.0, "system"),
                ("meeting-aaaa1111", "We will send the quote on Friday.", 3725.0, 3729.0, "mic"),
                ("meeting-bbbb2222", "The quote tool shipped yesterday.", 1.0, 4.0, None)]
    for index, (mid, text, start, end, speaker) in enumerate(segments):
        if legacy:
            conn.execute("INSERT INTO transcripts (id, meeting_id, transcript, timestamp) VALUES (?,?,?,?)",
                         (f"t{index}", mid, text, f"10:00:{index:02d}"))
        else:
            conn.execute(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, "
                "audio_end_time, duration, speaker) VALUES (?,?,?,?,?,?,?,?)",
                (f"t{index}", mid, text, f"10:00:{index:02d}", start, end, end - start, speaker))
    if not legacy:
        conn.execute("INSERT INTO summary_processes VALUES (?,?,?,?,?,?)",
                     ("meeting-aaaa1111", "completed", "x", "x", None,
                      json.dumps({"markdown": "Etna renewal agreed.", "summary_json": []})))
        conn.execute("INSERT INTO meeting_notes VALUES (?,?,?,?,?)",
                     ("meeting-aaaa1111", "ask about budget", None, "x", "x"))
    conn.commit()
    conn.close()


class Base(unittest.TestCase):
    schema = SCHEMA

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)
        self.db = self.root / "meeting_minutes.sqlite"
        build_db(self.db, self.schema)
        self.out = self.root / "shared drive"
        self.store = Store(self.db, Corrections({"Etna": "Aetna", "mutual of omaha": "Mutual of Omaha"}))


class StoreTests(Base):
    def test_lists_newest_first_with_length_and_summary_flag(self):
        meetings = self.store.list_meetings()
        self.assertEqual([m.title for m in meetings],
                         ["Empty recording", "Team standup", "Acme: renewal / pricing?"])
        acme = meetings[-1]
        self.assertEqual((acme.segment_count, acme.has_summary), (3, True))
        self.assertEqual(acme.as_dict()["duration"], "1:02:09")

    def test_date_and_title_filters(self):
        self.assertEqual(len(self.store.list_meetings(since="2026-12-03")), 2)
        self.assertEqual(len(self.store.list_meetings(until="2026-12-03")), 2)
        self.assertEqual([m.id for m in self.store.list_meetings(title_contains="stand")],
                         ["meeting-bbbb2222"])
        self.assertEqual(self.store.list_meetings(title_contains="%"), [])

    def test_id_prefix_resolution(self):
        self.assertEqual(self.store.resolve_id("meeting-a"), "meeting-aaaa1111")
        with self.assertRaises(MeetingNotFound):
            self.store.resolve_id("meeting-")  # ambiguous
        with self.assertRaises(MeetingNotFound):
            self.store.resolve_id("nope")

    def test_transcript_applies_corrections_and_labels(self):
        text = self.store.transcript_text("meeting-aaaa1111")
        self.assertIn("[00:02] You: Thanks for joining, the Aetna plan is 25 dollars.", text)
        self.assertIn("[00:07] Them: Great. And what about Mutual of Omaha?", text)
        self.assertIn("[1:02:05] You:", text)

    def test_time_window(self):
        self.assertEqual(len(self.store.segments("meeting-aaaa1111", start=3000)), 1)
        self.assertEqual(len(self.store.segments("meeting-aaaa1111", end=60)), 2)

    def test_search_uses_corrected_text_and_all_words(self):
        hits = self.store.search("aetna plan")
        self.assertEqual([(h["meeting_id"], h["at"]) for h in hits], [("meeting-aaaa1111", "00:02")])
        self.assertEqual(len(self.store.search("quote")), 2)
        self.assertEqual(self.store.search("quote", since="2026-12-02")[0]["title"], "Team standup")
        self.assertEqual(self.store.search("   "), [])

    def test_summary_and_notes(self):
        self.assertEqual(self.store.summary("meeting-aaaa1111"), "Aetna renewal agreed.")
        self.assertEqual(self.store.notes("meeting-aaaa1111"), "ask about budget")
        self.assertIsNone(self.store.summary("meeting-bbbb2222"))

    def test_database_is_opened_read_only(self):
        with self.store._connect() as conn, self.assertRaises(sqlite3.OperationalError):
            conn.execute("DELETE FROM meetings")

    def test_missing_database_gives_clear_error(self):
        with self.assertRaises(FileNotFoundError):
            Store(self.root / "nope.sqlite").list_meetings()


class SpeakerTests(Base):
    def add(self, text, start, end, speaker, mid="meeting-bbbb2222"):
        conn = sqlite3.connect(self.db)
        conn.execute(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, "
            "audio_end_time, duration, speaker) VALUES (?,?,?,?,?,?,?,?)",
            (f"x{start}{speaker}", mid, text, "10:00:00", start, end, end - start, speaker))
        conn.commit()
        conn.close()

    def test_echo_of_the_other_side_is_dropped_but_crosstalk_kept(self):
        self.add("So the premium would be two hundred a month for the family plan", 20.0, 25.0, "system")
        self.add("So the premium would be two hundred a month for the family plan", 20.4, 25.2, "mic")  # exact echo
        self.add("Sorry, can you repeat the deductible first", 22.0, 24.0, "mic")  # real interruption
        self.add("the premium would be two hundred a month for the family plan", 300.0, 305.0, "mic")  # later
        texts = [(s.speaker, s.text) for s in self.store.segments("meeting-b") if s.start and s.start >= 20]
        self.assertEqual(texts, [
            ("Them", "So the premium would be two hundred a month for the family plan"),
            ("You", "Sorry, can you repeat the deductible first"),
            ("You", "the premium would be two hundred a month for the family plan"),
        ])

    def test_short_replies_are_never_treated_as_echo(self):
        self.add("Does that work for you? Yes or no", 20.0, 23.0, "system")
        self.add("Yes", 22.5, 23.0, "mic")
        self.assertIn("Yes", [s.text for s in self.store.segments("meeting-b")])

    def test_own_name_replaces_you(self):
        store = Store(self.db, my_name="Dana")
        self.assertIn("[00:02] Dana:", store.transcript_text("meeting-a"))


class LegacySchemaTests(Base):
    schema = LEGACY_SCHEMA

    def test_old_databases_without_newer_columns_still_read(self):
        meeting = self.store.get_meeting("meeting-aaaa1111")
        self.assertEqual((meeting.segment_count, meeting.duration_seconds, meeting.has_summary),
                         (3, None, False))
        self.assertIn("[--:--] Thanks for joining, the Aetna plan", self.store.transcript_text(meeting.id))
        self.assertIsNone(self.store.summary(meeting.id))
        self.assertIsNone(self.store.notes(meeting.id))


class CorrectionsTests(unittest.TestCase):
    def test_whole_words_case_insensitive_longest_first(self):
        fix = Corrections({"etna": "Aetna", "etna life": "Aetna Life Co"})
        self.assertEqual(fix.apply("ETNA life and Etna, not Gretna"), "Aetna Life Co and Aetna, not Gretna")

    def test_load_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "c.txt"
            path.write_text("# fixes\nEtna => Aetna\nbroken line\n => nothing\n")
            self.assertEqual(Corrections.load(path).rules, {"etna": "Aetna"})
        self.assertEqual(Corrections.load(None).apply("same"), "same")

    def test_format_time(self):
        self.assertEqual([format_time(x) for x in (None, 5, 65.9, 3725)],
                         ["--:--", "00:05", "01:05", "1:02:05"])


class ExportTests(Base):
    def test_export_writes_files_and_is_idempotent(self):
        written = exporter.export_all(self.store, self.out)
        folder = self.out / "2026-12-01 Acme renewal pricing [aaaa1111]"
        self.assertEqual(sorted(p.name for p in folder.iterdir()),
                         ["meeting.json", "my-notes.md", "summary.md", "transcript.md"])
        self.assertEqual(len(written), 6)  # 4 for Acme, 2 for standup, none for the empty one
        data = json.loads((folder / "meeting.json").read_text())
        self.assertEqual(data["segments"][0]["speaker"], "You")
        self.assertIn("Aetna", (folder / "transcript.md").read_text())
        self.assertEqual(exporter.export_all(self.store, self.out), [])

    def test_save_notes_and_name_safety(self):
        path = exporter.save_notes(self.store, "meeting-a", "../Sales Call!", "# Notes\nok", self.out)
        self.assertEqual(path.name, "notes-sales-call.md")
        self.assertEqual(path.parent.parent, self.out)
        with self.assertRaises(ValueError):
            exporter.save_notes(self.store, "meeting-a", "sales", "   ", self.out)
        with self.assertRaises(ValueError):
            exporter.save_notes(self.store, "meeting-a", "../..", "x", self.out)


class ConfigAndCliTests(Base):
    def env(self, **extra):
        values = {"MEETINGDESK_DB": str(self.db), "MEETINGDESK_EXPORT_DIR": str(self.out), **extra}
        return mock.patch.dict(os.environ, values, clear=False)

    def test_builtin_templates_and_overrides(self):
        custom = self.root / "templates"
        custom.mkdir()
        (custom / "sales-call.md").write_text("mine")
        (custom / "onboarding.md").write_text("new")
        with self.env(MEETINGDESK_TEMPLATES=str(custom)):
            templates = Config.from_env().templates()
        self.assertEqual(sorted(templates), ["client-review", "internal", "onboarding", "sales-call"])
        self.assertEqual(templates["sales-call"], "mine")

    def test_cli_commands(self):
        with self.env():
            for command in (["check"], ["list"], ["search", "quote"], ["show", "meeting-a"], ["export"]):
                self.assertEqual(cli_main(command), 0, command)
            self.assertEqual(cli_main(["show", "missing"]), 1)
        self.assertTrue((self.out / "2026-12-03 Team standup [bbbb2222]" / "transcript.md").is_file())


class McpServerTests(Base):
    """Drive the real MCP server in-process, the way Claude does."""

    def call(self, tool: str, **arguments):
        import sys
        from mcp import Client, StdioServerParameters
        from meetingdesk.server import mcp as server

        corrections = self.root / "corrections.txt"
        corrections.write_text("Etna => Aetna\n")
        env = {"MEETINGDESK_DB": str(self.db), "MEETINGDESK_EXPORT_DIR": str(self.out),
               "MEETINGDESK_CORRECTIONS": str(corrections)}
        target = server
        if self.over_stdio:  # launch the real program, exactly as Claude does
            target = StdioServerParameters(command=sys.executable, args=["-m", "meetingdesk.cli", "serve"],
                                           env={**os.environ, **env})

        async def run():
            async with Client(target) as client:
                names = {t.name for t in (await client.list_tools()).tools}
                result = await client.call_tool(tool, arguments)
                return names, result

        with mock.patch.dict(os.environ, env, clear=False):
            return asyncio.run(run())

    over_stdio = False

    @staticmethod
    def text(result) -> str:
        return "\n".join(block.text for block in result.content if hasattr(block, "text"))

    def test_tools_are_exposed(self):
        names, _ = self.call("list_templates")
        self.assertEqual(names, {"list_meetings", "search_meetings", "get_transcript", "get_summary",
                                 "list_templates", "get_template", "save_notes", "export_meetings"})

    def test_search_then_read_then_save(self):
        _, found = self.call("search_meetings", query="Aetna")
        self.assertFalse(found.is_error)
        self.assertIn("meeting-aaaa1111", self.text(found))
        _, transcript = self.call("get_transcript", meeting_id="meeting-a")
        self.assertIn("[00:02] You: Thanks for joining, the Aetna plan", self.text(transcript))
        _, template = self.call("get_template", name="sales-call")
        self.assertIn("## Next step", self.text(template))
        _, saved = self.call("save_notes", meeting_id="meeting-a", name="sales-call",
                             markdown="## Outcome\nRenewal agreed [00:02]")
        self.assertFalse(saved.is_error)
        notes = self.out / "2026-12-01 Acme renewal pricing [aaaa1111]" / "notes-sales-call.md"
        self.assertIn("Renewal agreed", notes.read_text())

    def test_long_transcript_is_paged(self):
        with mock.patch("meetingdesk.server.MAX_TRANSCRIPT_CHARS", 80):
            _, first = self.call("get_transcript", meeting_id="meeting-a")
            self.assertIn("continues: call again with start_seconds=7.0", self.text(first))
            _, rest = self.call("get_transcript", meeting_id="meeting-a", start_seconds=7.0)
        self.assertIn("Mutual", self.text(rest).title())
        self.assertNotIn("Thanks for joining", self.text(rest))

    def test_errors_come_back_as_tool_errors(self):
        _, missing = self.call("get_transcript", meeting_id="nope")
        self.assertTrue(missing.is_error)
        _, bad = self.call("get_template", name="nope")
        self.assertTrue(bad.is_error)


class McpOverStdioTests(McpServerTests):
    """The same checks against the real program launched as a separate process."""
    over_stdio = True

    def test_long_transcript_is_paged(self):
        self.skipTest("patches a constant in this process; covered in-process")


if __name__ == "__main__":
    unittest.main()
