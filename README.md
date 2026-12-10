# Meeting transcriber

A free-to-run, local meeting transcriber for the team, built as a fork of
[Meetily](https://github.com/Zackriya-Solutions/meetily) (MIT). The full plan
is in `PLAN.md`.

Status:

| Part | State |
|---|---|
| `eval/` accuracy scoring tool | Built and tested |
| `companion/` search, exports, note templates, Claude connector | Built and tested against Meetily's database schema; not yet run against a live Meetily install |
| Recorder fork (two-channel audio, speaker names, consent step) | Not started; needs Mac and Windows builds |

## Use it today: stock Meetily plus the companion

Meetily records and transcribes for free on each laptop. The companion reads
Meetily's database (read-only, it cannot damage recordings) and adds:

- search across every meeting, with the time each thing was said
- a corrections list for names and terms the transcriber gets wrong
- exports of every meeting to a shared folder as markdown and JSON
- note templates (`sales-call`, `internal`, `client-review`) you can edit or add to
- a connector so Claude can find a meeting, write notes from a template with
  timestamps, save them to the shared folder, and update your CRM through the
  connectors Claude already has

When Claude reads a transcript, that text leaves the laptop. Recording,
transcription, search and exports stay local.

### Set up on each laptop

1. Install [Meetily](https://github.com/Zackriya-Solutions/meetily/releases) and record one meeting.
2. Install [uv](https://docs.astral.sh/uv/getting-started/installation/).
3. Copy `companion/corrections.example.txt` to `corrections.txt` and add your fixes.
4. Check it finds everything (use this project's real path):

   ```bash
   MEETINGDESK_EXPORT_DIR="/path/to/shared/Meetings" uvx --from /path/to/meeting-transcriber/companion meetingdesk check
   ```

5. Add it to Claude Desktop (Settings, Developer, Edit Config), then restart Claude:

   ```json
   {
     "mcpServers": {
       "meetings": {
         "command": "uvx",
         "args": ["--from", "/path/to/meeting-transcriber/companion", "meetingdesk", "serve"],
         "env": {
           "MEETINGDESK_EXPORT_DIR": "/path/to/shared/Meetings",
           "MEETINGDESK_CORRECTIONS": "/path/to/corrections.txt"
         }
       }
     }
   }
   ```

Then ask Claude things like "write up my last call with the sales-call
template and save it" or "what did Acme say about pricing this month?".

Other commands: `meetingdesk list`, `search "words"`, `show <id>`, `export`.
Optional settings: `MEETINGDESK_DB` (database location, if Meetily's is not in
the standard place) and `MEETINGDESK_TEMPLATES` (a folder of your own `*.md`
templates; a file with a built-in name replaces that template).

Tests: `cd companion && uv venv && uv pip install -e . && .venv/bin/python -m unittest discover -s tests`

## Phase 0: is free local transcription accurate enough?

Do this on the laptops the team actually uses, not on a server.

1. Install the stock Meetily release on one Mac and one Windows machine.
2. Record 5 real meetings, telling everyone on the call first. Include one
   softphone call and one meeting where people talk over each other.
3. For each meeting, save a hand-corrected transcript as
   `eval/reference/<meeting>.txt`. Start from the best machine transcript and
   fix it while listening to the audio. This is the slow step and the one that
   makes the numbers trustworthy.
4. Save each system's transcript of the same meeting under the same file name:

   ```
   eval/hypotheses/meetily-parakeet/<meeting>.txt
   eval/hypotheses/meetily-whisper/<meeting>.txt
   eval/hypotheses/fathom/<meeting>.txt
   eval/hypotheses/paid-api/<meeting>.txt
   ```

   Meetily can re-transcribe a saved recording with a different model, so one
   recording covers both local rows. Plain text, `.srt` and `.vtt` all work;
   timestamps and `Name:` labels are stripped automatically.
5. Fill in `eval/glossary.txt` with the names and terms that must be right.
6. Score:

   ```bash
   cd eval
   pip install -r requirements.txt
   python3 score.py --glossary glossary.txt --csv results.csv
   ```

### Reading the result

- **WER %** is the share of words wrong; lower is better. Systems are listed best first.
- **Glossary** is how many of your key terms came through, e.g. `41/45`.
  For sales calls this matters more than WER: a wrong carrier or client name
  is worse than a dropped "the".
- Suggested rule of thumb (a starting point, not a standard): continue with
  the free local stack if it is within about 3 WER points of the paid API
  and the glossary gap is something a correction list could close. Otherwise
  choose between the paid per-meeting toggle and staying on Fathom's free plan.

### Tests

```bash
cd eval
python3 -m unittest discover -s tests
```

## What the Meetily code shows (checked 2026-12-10, commit dated 2026-11-14)

- Licence is MIT. Desktop app in Tauri (Rust) with a Next.js front end; macOS and Windows.
- Local transcription with Parakeet TDT 0.6B v3 (an 8-bit compressed build) and Whisper.
- Mic and system audio are captured separately but **mixed into one stream
  before transcription and saving**. Phase 1's two-channel work means changing
  `frontend/src-tauri/src/audio/pipeline.rs`, not adding capture from scratch.
- The database already has a `speaker` column meant to hold `mic` or `system`.
- Speaker identification, MCP, custom summary workflows and team features are
  in the paid Meetily PRO, not in this code. Those are what we build.
- The app sends usage analytics to PostHog (`src/analytics`). Remove or
  disable this in the fork.
- The compressed Parakeet build may be less accurate than the full model
  behind the published benchmark numbers. Phase 0 measures what it actually does.
