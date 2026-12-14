# Meeting transcriber

A free-to-run, local meeting transcriber for the team, built as a fork of
[Meetily](https://github.com/Zackriya-Solutions/meetily) (MIT, see `LICENSE.md`;
upstream's own README is kept as `UPSTREAM_README.md`). The full plan is in `PLAN.md`.

The app's typeface is Source Sans 3 (SIL Open Font License). Its files and
licence are bundled in `frontend/public/fonts/source-sans-3`, so a build needs
no font download.

Status:

| Part | State |
|---|---|
| `eval/` accuracy scoring tool | Built and tested |
| `companion/` search, exports, note templates, Claude connector | Built and tested against Meetily's database schema; not yet run against a live Meetily install |
| Recorder (`frontend/`, `llama-helper/`): Meetily fork with You/Them labels and a consent step | Code compiles and type-checks; **not yet run on a Mac or Windows machine** |

## The recorder (SpOken)

The desktop app in `frontend/` is Meetily 0.5.0 (upstream commit `2166bc6`) with these changes:

- **You / Them labels.** Your microphone and the call's audio are transcribed
  separately, so every line is tagged with who said it. Labels appear in the
  app, in copied transcripts, in the text sent for AI summaries, and in the companion.
- **Consent step.** Every recording start shows a dialog with a notice to paste
  into the meeting chat and a native button to confirm everyone agrees. Without the
  confirmation nothing is recorded. Each confirmation is logged on the laptop.
- **No updates from upstream.** The auto-updater is off; otherwise it would
  replace this app with stock Meetily.
- **Analytics locked off.** Upstream's usage analytics are opt-in; here they
  cannot be switched on at all.
- **Own name and data folder.** The app is called SpOken, with its own internal
  ID, `com.spoken.desktop`, so macOS lists its permissions as SpOken. It used to
  share the ID of the earlier MeetingDesk build, which made System Settings show
  MeetingDesk's name and icon. On first start, everything kept under that
  earlier ID (`com.meetingdesk.recorder`) is checked for calls, settings, speech models
  and dictation history. The active database is copied with its committed changes.
  A conflicting earlier database stays available in its original folder. New installs
  save recordings in a `SpOken` folder (Movies on macOS, Music on Windows); a
  `meetily-recordings` folder from an earlier version keeps being used. It
  installs alongside stock Meetily.
- **Own look.** SpOken icon, a frosted-glass style and its own accent colour.
- **Our note templates.** Sales call (the default), Internal meeting and Client
  review are built in (`frontend/src-tauri/templates/`). To add your own without
  a rebuild, drop a `.json` file in the same format into the `SpOken/templates`
  folder in your user data directory (macOS `~/Library/Application Support/`,
  Windows `%APPDATA%`). In-app notes are written by the summary model chosen in
  Settings.

- **Notes write themselves.** After a recording stops, notes are generated with
  the default template, as long as a notes model is set in Settings.
- **Team folder.** Choose a folder and agent name in Settings. New calls made
  with that destination selected share notes and a call-log row. Full transcripts
  require the separate sharing switch. Use Export to share an older call.
- **Library.** A screen listing every call with date, length, notes status and a
  preview, with search across everything said, filters, export and delete.
  Hovering a call in the sidebar shows the same preview.
- **Copy buttons.** "Copy transcript", "Copy notes" and, when the notes have a
  follow-up message, "Copy follow-up".

- **Dictation.** Turn it on in Settings, Dictation. Hold your dictation key,
  speak, then release it. The text is
  inserted wherever the cursor is. Recognition uses local Parakeet. Recent dictations
  can keep the last 20 entries, and troubleshooting audio is optional. A small capsule at
  the side of the screen moves with your voice while it is on, and shrinks to
  a see-through dot when idle; its position and the dot are settings. On a Mac it needs Accessibility permission.
- **Tidy dictation.** Default cleanup handles fillers and stutters. Spoken edits
  such as “scratch that” require the separate correction switch. AI rewriting is off.
- **Your words.** A list in Settings, Dictation (`Etna => Aetna`, or just
  `UnitedHealthcare`) is applied to dictation and to new call transcripts.
- **First run.** After setup, SpOken asks what you use it for (insurance
  sales, other sales, meetings), then has you dictate one sentence. The choice
  sets the default notes template; insurance adds an **Insurance sales call**
  template and a starter list of carrier names.
- **Bind any key.** The dictation key and a start/stop key for call recording
  can be any key, combination, lone modifier or mouse side button. A lone
  modifier only triggers when held by itself for a moment, so Ctrl+C still
  works. Windows + L and Ctrl + Alt + Delete are refused because Windows owns
  them.
- **Call detected.** When another app starts using the microphone, SpOken asks
  whether to record. It never starts by itself, and starting still goes through
  a native confirmation after everyone agrees. Use **Copy notice** to put the wording on your clipboard.
- **Chimes.** A short sound when dictation starts and finishes and when a call
  recording starts. Six styles (a short "soft pop" by default) and a mute
  switch in Settings.
- **Quick picks for keys.** One-click choices such as Ctrl + Windows beside the
  key picker, which also can no longer wait forever for a key release. New
  Windows installs default to Ctrl + Windows.
- **Recent dictations.** The last 20 dictations are kept on the laptop (text
  only, switch in Settings) so one that pasted into the wrong place can be
  copied again. Fixing a word there offers to add it to Your words.
- **Faster long dictations.** Speech is transcribed at each pause while the key
  is still held, so releasing it only waits for the last few seconds.
- **Live meeting window.** A small always-on-top window that opens when a
  recording starts. It shows the words as they are transcribed (You/Them, with
  speaker echo removed), has a Stop button and Copy transcript, and answers
  questions about the call so far: three one-click ones (Catch me up, Action
  items, Open questions) or anything you type. It shrinks to a small pill
  with the timer and can be dragged anywhere. Presentation privacy hides the
  live window on Mac. Windows can request capture protection. Close the window
  before sharing when a viewer must not see it. Answers come from the notes model chosen in
  Settings, Notes: a local model is free and private but slower and less
  sharp, and only reads the most recent part of a long call; an online model
  sends the transcript so far to that provider. Switches are in Settings,
  Shortcuts.
- **Move the dictation dot.** Drag the idle dot: the screen dims, three pads
  appear (left, right, bottom) and the dot snaps to the one it is dropped
  nearest. The same choice is in Settings, Dictation.
- **Dictation speed.** Speech is transcribed at each pause once ten seconds
  have been spoken (shorter pieces measured less accurate), silence after
  the last word is dropped, and Recent dictations shows how long each one
  took.
- **Writing style and punctuation.** Settings, Dictation, Text: Standard,
  Professional (sentence capitals and closing punctuation), Casual or
  Very casual; and Fuller punctuation, which adds commas after openers and
  greetings and question marks on questions. Both are fixed rules, so they
  cannot add words.
- **Quality.** One choice in Settings, Dictation: Fast (compressed speech
  model) or Accurate (full-size model, 2.4 GB). It downloads what it needs
  and switches when ready. Accurate is the one for a noisy room: on 150
  public read-speech clips (18 minutes) the two were close as recorded (1.60%
  and 1.48% of words wrong), but with hiss added so the voice stood only
  10 dB above it, Fast got 4.14% wrong and Accurate 2.47%.
- **Clean-up by rules, never by rewriting.** Optional spoken edits remove repeated phrases, corrections ("four chairs no five chairs") and
  afterthoughts ("a ladder. A six foot ladder"), adds capitals, full stops
  and times, and can take spoken punctuation ("new line", "comma"). The
  rules can only remove words and fix punctuation. An AI rewrite tier was
  tested and switched off: on `eval/dictation` a small local model lost
  meaning the rules keep. `python3 eval/dictation/bench.py` scores the rules
  on invented cases; `--cases eval/dictation/holdout.tsv` is a second set
  the rules were not written against.
- **Report a wrong dictation.** In Recent dictations, Report saves what was
  pasted and what it should have been to a folder on this computer ("Show
  reports" opens it), together with the installed build and capture details.
  Check **Include audio in this report** to attach audio retained for that dictation.
  Nothing is uploaded; the reports are sent on by hand and become test
  cases. A switch in Settings, Calls (off unless turned on) also copies each
  saved report to `<Team folder>/<Your name>/dictation-reports/`.
- **What the microphone delivered.** Every dictation records which speech
  model heard it, the microphone and its format, the level, how far the
  voice stands above the background, clipping, whether mixing the
  microphone's channels loses sound, and any audio that went missing and
  when. It is written into reports, and shown in Recent dictations while
  "Keep the audio of my last 5 dictations" (Settings, Dictation, More
  options) is on. That switch keeps the audio of the five most recent
  dictations on this computer, at most about 300 MB, and deletes it when
  turned off.
- **The chosen speech model is the one used.** Dictation loads the model
  chosen under Quality even if another one is in memory (importing or
  re-transcribing a call can leave one there), and says so when the chosen
  one cannot be loaded.
- **A microphone path that does not lose audio.** The audio thread never
  waits for another part of the app, its priority is raised, and on Windows
  it asks for a larger capture buffer, so a busy computer does not drop
  slivers of speech. `eval/capture/faults.py` is the experiment behind this:
  it damages clean recordings the way a faulty path could and counts which
  words survive. On the recordings tried, lost audio garbled whole words,
  while background noise is what turned "walked" into "walk"; the compressed
  (Fast) model was the more easily fooled.
- **Checks.** Every push runs the text tests and the clean-up bench
  (`.github/workflows/checks.yml`), and both installer builds refuse to
  build if any known case adds or loses a word.
- **Troubleshooting audio.** Settings, Dictation, More options: "Keep the
  audio of my last dictation". Off by default. When on, the most recent
  dictation's audio is saved on this computer at each stage (as the
  microphone delivered it, mixed to one channel, and as handed to the speech
  model) with a note of the microphone and what was heard. Each dictation
  replaces the one before, and turning it off deletes the files.
- **Settings.** Six tabs: General, Dictation, Calls, Transcription, Notes and
  Advanced. Rarely used options sit under "More options" in each group.
- **Dark mode.** Settings, General, Appearance: match the computer (the
  default), light or dark. It covers the main window, its title bar, the notes
  editor and the live meeting window. Colours come from
  `frontend/src/app/palette.css`, which `node scripts/make-palette.js`
  regenerates; the dictation capsule is dark in both themes.

Known limits:

- "Them" is everyone on the other side as one speaker. Telling remote people
  apart is not built yet.
- Headphones give the cleanest transcript. On laptop speakers the microphone
  also hears the other side, which would show their lines twice. SpOken removes
  the echo it can recognise, live and when the call is saved, and a call saved
  earlier can be cleaned with **Remove doubled lines** on its page. The match
  is on wording, so a pair that was transcribed very differently can remain,
  and something you said over the other person can be lost with the echo.
- Imported recordings have no You/Them labels, because an imported file is a
  single mixed track.

### Installers

Installers are built on GitHub Actions whenever the `release` branch is
updated (a version tag such as `v0.5.1` also works). To build what is on `main`:

```bash
git push origin main:release
```

To build a Windows-only test installer (cheaper, no Mac minutes):

```bash
git push origin main:test-windows
```

The Mac (`.dmg`, Apple Silicon) and Windows (`.msi`, `.exe`) installers appear
under the run's Artifacts on the repository's Actions tab, kept for 30 days.
Downloading an artifact needs a GitHub account.

**The download page.** Once a build has been installed and tried, it is
published to the repository's Releases page under fixed names, so these two
links always give the newest published build and need no account:

- `https://github.com/abelklug340-bit/meeting-transcriber/releases/latest/download/SpOken-Windows-Setup.exe`
- `https://github.com/abelklug340-bit/meeting-transcriber/releases/latest/download/SpOken-Mac-Apple-Silicon.dmg`

Publishing takes the installers a finished build already made; it does not
build again, and it refuses if the app has changed since that build:

```bash
git push origin main:test-publish
```

```bash
git push origin main:publish
```

The first is a rehearsal (a private draft that is checked and deleted), the
second publishes. [docs/INSTALL.md](docs/INSTALL.md) is the one-page guide to
send to someone installing it. About, and every dictation report, show which
build is installed (for example "0.5.0, build a1b2c3d"), because every
installer carries the same version number.

The installers are **unsigned**, because signing certificates cost money
(Apple about $99 a year; Windows certificates more):

- Mac: after dragging the app to Applications, run
  `xattr -cr /Applications/SpOken.app` once in Terminal, then open it.
- Windows: on the SmartScreen warning choose "More info", then "Run anyway".

Builds: this is a public repository, so GitHub Actions builds are free.

## Use it today: stock Meetily plus the companion

Meetily records and transcribes for free on each laptop. The companion reads
Meetily's database (read-only, it cannot damage recordings) and adds:

- search across every meeting, with the time each thing was said
- a corrections list for names and terms the transcriber gets wrong
- exports of every meeting to a shared folder as markdown and JSON
- note templates (`sales-call`, `internal`, `client-review`) you can edit or add to
- removal of duplicate lines caused by the other side echoing through laptop speakers
- a connector so Claude can find a meeting, write notes from a template with
  timestamps, save them to the shared folder, and update your CRM through the
  connectors Claude already has

When Claude reads a transcript, that text leaves the laptop. Recording,
transcription, search and exports stay local.

### Set up on each laptop

1. Install the SpOken recorder from this repository's builds (or stock
   [Meetily](https://github.com/Zackriya-Solutions/meetily/releases)) and record one meeting.
   The companion uses the recorder's database if there is one, otherwise Meetily's.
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
Optional settings: `MEETINGDESK_ME` (your name, shown instead of "You"),
`MEETINGDESK_DB` (database location, if it is not in the standard place) and
`MEETINGDESK_TEMPLATES` (a folder of your own `*.md`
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
- Upstream captures mic and system audio separately but mixes them into one
  stream before transcription. The fork runs voice detection on each channel
  instead (`frontend/src-tauri/src/audio/pipeline.rs`); the saved audio file is still the mix.
- The database already has a `speaker` column meant to hold `mic` or `system`.
- Speaker identification, MCP, custom summary workflows and team features are
  in the paid Meetily PRO, not in this code. Those are what we build.
- Usage analytics (PostHog, `src/analytics`) are opt-in and off by default.
  The fork locks them off.
- The compressed Parakeet build may be less accurate than the full model
  behind the published benchmark numbers. Phase 0 measures what it actually does.

## iPhone

`ios/` holds a separate small iPhone app: record an in-person meeting,
transcribe it on the phone, search, copy and share. It is written but has
never been compiled or run. An iPhone cannot record calls or dictate into
other apps with a held key, so it is not a copy of the desktop app. See
`ios/README.md`.
