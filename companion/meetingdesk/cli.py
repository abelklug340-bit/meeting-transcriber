"""Command line: meetingdesk check | list | search | show | export | serve"""
from __future__ import annotations

import argparse
import sys

from . import export as exporter
from .config import Config
from .store import MeetingNotFound


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="meetingdesk", description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("check", help="confirm the database and folders are found")
    p = sub.add_parser("list", help="list recent meetings")
    p.add_argument("--since")
    p.add_argument("--limit", type=int, default=20)
    p = sub.add_parser("search", help="find where something was said")
    p.add_argument("query")
    p = sub.add_parser("show", help="print one meeting's transcript")
    p.add_argument("meeting_id")
    p = sub.add_parser("export", help="write meetings to the export folder")
    p.add_argument("--since")
    sub.add_parser("serve", help="run the Claude connector (MCP server)")
    args = parser.parse_args(argv)
    config = Config.from_env()

    try:
        if args.command == "serve":
            from .server import run
            run()
        elif args.command == "check":
            print(f"Database:     {config.db_path}  ({'found' if config.db_path.is_file() else 'NOT FOUND'})")
            print(f"Export folder: {config.export_dir or 'not set'}")
            print(f"Corrections:  {config.corrections_path or 'not set'}"
                  f"  ({len(config.store().corrections.rules)} rule(s))")
            print(f"Templates:    {', '.join(sorted(config.templates()))}")
            meetings = config.store().list_meetings(limit=1_000_000)
            print(f"Meetings:     {len(meetings)}")
        elif args.command == "list":
            for m in config.store().list_meetings(since=args.since, limit=args.limit):
                print(f"{m.created_at[:16]}  {m.as_dict()['duration']:>8}  {m.id[-8:]}  {m.title}")
        elif args.command == "search":
            for hit in config.store().search(args.query):
                print(f"{hit['date']}  {hit['title']}  [{hit['at']}]  {hit['text']}")
        elif args.command == "show":
            print(config.store().transcript_text(args.meeting_id))
        elif args.command == "export":
            written = exporter.export_all(config.store(), config.require_export_dir(), args.since)
            print(f"{len(written)} file(s) written to {config.export_dir}")
    except (FileNotFoundError, MeetingNotFound, RuntimeError, ValueError) as error:
        print(f"Error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
