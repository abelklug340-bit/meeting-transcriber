# SpOken audit brief

This brief is for an outside reviewer (a person or an AI) auditing SpOken from
scratch. Read it before the code. It covers what the product promises, where
everything is, what has been tested and how, and what has never run on a real
computer. At the end are the checklist, the commands, and the format for
reporting findings.

Written 14 Dec 2026 against commit `f1b8006`. The test counts, command examples and known problems below describe that historical revision. On the audit-fix branch, use `pnpm test` from `frontend/` with Bun installed.

## 1. What SpOken is

SpOken is a free desktop app for Windows and Mac (Apple Silicon). It does two
jobs:

- **Dictation:** hold a key, speak, let go, and the text is pasted wherever
  the cursor is.
- **Call notes:** record a Zoom, Meet, Teams or softphone call without a bot
  joining, transcribe it with "You" and "Them" labels, and write notes from
  a template.

It is a fork of [Meetily](https://github.com/Zackriya-Solutions/meetily) 0.5.0
(upstream commit `2166bc6`, MIT licence). The intended users are a small team
of insurance sales agents, first internally, possibly sold later.

### The rules the product makes, which the code must keep

1. **Free and local.** Speech recognition (Parakeet, or Whisper for calls)
   runs on the laptop. No account or server is needed, and no audio leaves
   the computer. Two exceptions, both opt-in:
   - an **online notes model** (OpenAI, Anthropic, Groq, OpenRouter) the user
     picks in Settings, which receives the transcript text;
   - the **team folder**, a folder the user chooses, often synced by Google
     Drive.
2. **Dictation never adds or swaps a word.** Clean-up rules may only remove
   words (filler, stutters, restarts, corrections) and fix capitals and
   punctuation. An AI rewrite was tested, found to invent and drop meaning,
   and switched off.
3. **Consent before recording.** Every call recording starts with a consent
   dialog. Nothing is recorded until the user confirms, and each confirmation
   is logged on the laptop. Call detection only asks; it never starts a
   recording itself.
4. **No usage analytics and no auto-update.** Meetily's PostHog analytics are
   still in the code but locked off by a fixed setting. The updater has no
   endpoints, so it can't replace SpOken with stock Meetily.
5. **Unsigned.** Installers are not code-signed. Windows shows SmartScreen,
   and Mac users run `xattr -cr` once. macOS asks for permissions again after
   every update.

## 2. Architecture

The app is Tauri 2: a Rust back end (`frontend/src-tauri/`) and a Next.js
front end (`frontend/src/`) shown in a webview. Rust is a Cargo workspace
with three members: the app (package `meetily`), the input crate
`spoken-input`, and `llama-helper`.

In this brief, paths starting `src/` or `crates/` are under
`frontend/src-tauri/`. Front-end and other paths are written from the
repository root.

### Dictation path

1. Key held. `src/hotkeys/mod.rs` holds the bindings, matched by
   `crates/spoken-input/src/combo.rs`. The OS hooks are in
   `crates/spoken-input/src/windows.rs` and `macos.rs`.
2. Microphone. `src/dictation/mod.rs` runs a thread that owns the stream;
   `crates/spoken-input/src/capture.rs` mixes to mono and hands audio over
   without blocking the audio thread.
3. Speech model. Parakeet runs in `src/parakeet_engine/`. Speech is
   transcribed in pieces at pauses once 10 seconds have been spoken; the
   tail is transcribed on release.
4. Text rules. `crates/spoken-input/src/text.rs`: "Your words", filler,
   restarts, corrections, afterthoughts, numbers and times, titles, writing
   style, spoken punctuation.
5. Paste. A synthetic Ctrl/Cmd+V, implemented in the same platform files.
6. Indicator. `src/overlay.rs` plus `frontend/public/overlay.*`, an
   always-on-top window that never takes the keyboard. Sounds come from
   `crates/spoken-input/src/sound.rs`.
7. Afterwards:
   - `src/dictation/history.rs`: the last 20 dictations, text only.
     Switchable.
   - `src/dictation/debug_audio.rs`: keeps the last 5 dictations' audio.
     Off by default.
   - `src/dictation/reports.rs`: the "This came out wrong" report.

### Call path (mostly Meetily, changed)

1. **Capture.** `src/audio/` records the microphone and system audio
   (Meetily). On macOS this uses a private aggregate device,
   `meetily-audio-tap`.
2. **Transcription.** Each source is transcribed separately, which is
   where the You/Them labels come from. `frontend/src/lib/echoFilter.ts`
   and `crates/spoken-input/src/meeting.rs` drop speaker echo.
3. **Storage.** SQLite database (`src/database/`).
4. **Notes.** `src/summary/` generates notes with a local model
   (`llama-helper`, built-in) or an online one. The templates are in
   `frontend/src-tauri/templates/`.
5. **Live window.** `src/live/mod.rs` plus `frontend/public/live.*` show
   words as they arrive and answer questions about the call so far. The
   window is excluded from screen shares by default.
6. **Export.** `src/export/` writes Markdown plus a `call-log.csv` row to
   `<team folder>/<agent name>/`.
7. **Call detection.** `src/call_detect/mod.rs`: when another app opens
   the microphone, SpOken offers to record.
8. **Consent.** `frontend/src/components/RecordingConsentDialog.tsx` and
   `frontend/src/lib/recordingConsent.ts`, which logs to
   `recording-consent-log.json`.

### Outside the app

- **`companion/`:** a Python command-line tool and MCP server (`meetingdesk`)
  that lets Claude search and read call transcripts from the app's database
  and export them.
- **`eval/`:** scorers and benches:
  - `eval/score.py`: word error rate;
  - `eval/dictation/bench.py`: the clean-up rules, with invented cases in
    `cases.tsv` and `holdout.tsv`;
  - `eval/recognition/bench.py`: speech models on public data;
  - `eval/capture/faults.py`: simulated microphone faults.
- **`ios/`:** a parked iPhone recorder in SwiftUI using Apple's on-device
  speech. It compiles for the simulator and has never been run.
- **`.github/workflows/`:** see section 5.

## 3. Meetily vs SpOken

Of the `frontend/` files, SpOken kept 312 identical to Meetily, changed 123
(including the icons) and added 71. The changes to Meetily's own files come
to about 1,750 lines added or removed. Meetily's `backend/` (Python server)
was not copied. The audit pack has the full lists and diffs in
`CHANGES_FROM_MEETILY.txt`.

**Added by SpOken:**
- **Rust:** the whole `crates/spoken-input/` crate, `src/dictation/`,
  `src/hotkeys/`, `src/live/`, `src/export/`, `src/call_detect/` and
  `src/overlay.rs`.
- **Front end:**
  - `frontend/src/app/library/`;
  - `frontend/src/components/`: Settings cards, consent dialog, dictation
    history and quality, first run, team folder, meeting preview;
  - `frontend/src/lib/`: consent, team folder, echo filter, corrections,
    speaker labels, theme, input settings;
  - `frontend/public/overlay.*`, `frontend/public/live.*`, and fonts.
- **Top level:** `companion/`, `eval/`, `ios/`, `docs/`, `PLAN.md`, and
  three of the five workflows.

**Biggest changes to Meetily files:**
- **Back end:**
  - `src/audio/pipeline.rs` and `src/audio/transcription/worker.rs`:
    You/Them labels;
  - `src/lib.rs`: start-up, commands, data move;
  - `frontend/src-tauri/tauri.conf.json`: name, ID, updater off;
  - `src/audio/recording_preferences.rs`: recording folder;
  - `src/summary/templates/`: our templates;
  - `src/analytics/analytics.rs`: locked off.
- **Front end:** `frontend/src/app/globals.css` (the look), `About.tsx`,
  `PreferenceSettings.tsx`, the sidebar, and the settings and meeting
  screens.

**Leftovers on purpose or not yet removed:**
- `src/lib_old_complex.rs` and `src/audio_v2/`: Meetily's dead code.
- The AI rewrite in `src/dictation/mod.rs`: behind `const AI_REWRITE: bool
  = false`.
- The analytics client in `src/analytics/analytics.rs`: behind `const
  ANALYTICS_ALLOWED: bool = false`.
- The program file is still named `meetily` (`meetily.exe`). Only the
  product name and bundle ID were changed.

## 4. Where data lives and what each OS asks for

- **App data:** a folder named after the bundle ID `com.spoken.desktop`:
  `~/Library/Application Support/com.spoken.desktop` on Mac,
  `%APPDATA%\com.spoken.desktop` on Windows. It holds:
  - the database `meeting_minutes.sqlite`;
  - settings stores (JSON);
  - speech and notes models (several GB with Accurate);
  - dictation history, kept audio, reports and logs.
- **Data move:** until build `f1b8006` the ID was `com.meetingdesk.recorder`.
  On first start, `crates/spoken-input/src/carry.rs`, called from
  `carry_over_previous_data` in `src/lib.rs`, moves the old folder across:
  - as one rename if it can;
  - otherwise item by item, never overwriting, and retrying leftovers at
    the next start.
- **Not moved:** webview storage (`~/Library/WebKit/<id>`,
  `%LOCALAPPDATA%\<id>\EBWebView`) holds display settings in localStorage,
  which reset once.
- **Recordings:**
  - `~/Movies/SpOken` on Mac and `Music\SpOken` on Windows;
  - an existing `meetily-recordings` folder keeps being used.
- **Team folder:** user-chosen, opt-in.
- **Mac permissions:**
  - Microphone;
  - Accessibility (paste);
  - Input Monitoring (key bindings);
  - Screen & System Audio Recording (call audio).

  The prompt wording is in `frontend/src-tauri/Info.plist`.
- **Windows:** microphone privacy setting; SmartScreen on install.

## 5. Build and release

- **`checks.yml`** runs on every push: text tests, clean-up bench in strict
  mode (both case sets), and scorer tests.
- **`build-macos.yml`** and **`build-windows.yml`** run on the `release`
  branch or `v*` tags. `test-windows` builds Windows only. They produce:
  - an unsigned `.dmg` for Apple Silicon, ad-hoc signed `-`;
  - an NSIS `.exe` for Windows.
- **`build-ios.yml`:** a simulator compile, on `test-ios`.
- **`publish.yml`**, on `publish`:
  - finds the newest commit with finished Mac and Windows builds;
  - refuses if app files changed since;
  - uploads those exact installers to a draft release, checks them, then
    makes it public at permanent links.

  `test-publish` rehearses this and deletes the draft. Nothing has been
  published yet.
- **Install guide for agents:** `docs/INSTALL.md`.

## 6. Test evidence

### Automated, and what they cover

| Check | Result on `f1b8006` |
|---|---|
| `cargo test -p spoken-input` (text rules, key combos, capture hand-off, data move, reports, sounds) | 98 passed |
| `eval/dictation/bench.py --strict`, 99 invented cases | meaning kept 99/99 (0 words added, 0 lost), exact 97/99 |
| Same, `holdout.tsv`, 50 cases the rules were not written against | 50/50 exact |
| `pytest eval/tests` (scorer) | 12 passed |
| `pytest companion/tests` (needs the `mcp` package) | 27 passed, 1 skipped |
| `bun test tests/lib/corrections.test.ts tests/lib/echo-filter.test.ts tests/hooks/summary-preflight.test.tsx`, from `frontend/` (SpOken's front-end tests) | 20 passed |
| `bun test tests` (all front-end tests, mostly Meetily's) | 71 passed, **14 failed** (see section 7) |
| `tsc --noEmit`, `next build` | pass |
| `cargo check -p meetily` on Linux; `spoken-input` for Windows and Mac targets | pass |

### Measured on public speech data (numbers in `README.md`)

- **Fast vs Accurate:** on 150 public read-speech clips, 1.60% vs 1.48%
  of words wrong as recorded. With hiss added so the voice is only 10 dB
  above it: 4.14% vs 2.47%.
- **Piece length:** transcribing dictation in pieces that started after
  2 seconds cost accuracy against transcribing whole, so pieces now start
  after 10 seconds.

### Never run on a real computer (highest-value areas for review)

- Build `f1b8006` as a whole, including the data move.
- The rewritten microphone capture (`capture.rs` and its use in
  `src/dictation/mod.rs`).
- Since they last changed:
  - meeting recording, You/Them labels, note templates and auto-notes;
  - the live window and its questions;
  - call detection, team-folder export and the Library.
- The overlay on Windows (transparent window edges).
- The iPhone app.

Earlier Mac and Windows builds have been used for dictation by the owner.

## 7. Known problems and open questions

1. **Lost word endings in live dictation.** In live testing, the app
   sometimes drops endings such as "-ed" that the same speech model hears
   correctly from a separate clean recording of the same speaker. The cause
   is not found. Simulated capture faults (`eval/capture/faults.py`) didn't
   reproduce it; background noise did. The troubleshooting switch (keep
   audio) exists to collect evidence.
2. **Noise sensitivity,** especially on Fast (section 6).
3. **14 front-end test failures.**
   - 12 also fail when original Meetily's front end is tested the same
     way (with SpOken's installed packages), so they predate SpOken.
   - The 2 in `frontend/tests/components/logo-doodle.test.tsx` fail because SpOken
     replaced the logo. Nobody has decided whether the test or the logo
     should change.
4. **Stale README bullets.** The README grew as a list of changes, and two
   early bullets are now wrong:
   - "saves nothing, and does no clean-up beyond punctuation": dictation
     history and clean-up rules now exist;
   - "an optional, experimental second pass uses the local notes model":
     it is compiled off.
5. **Unsigned installers:** warnings on both systems, and permissions reset
   on every Mac update.
6. **Licences to confirm:**
   - Parakeet model terms (believed CC-BY-4.0, attribution needed);
   - Whisper (MIT);
   - Source Sans 3 (OFL, licence file included);
   - Meetily (MIT, credited in About).
7. **Recording-consent law:** the dialog asks the user to confirm that
   everyone knows. Whether that is enough in all-party-consent US states
   has not been reviewed by a lawyer.

## 8. Audit checklist

Work through these in order. Each names where to look.

1. **Privacy and outside connections.**
   - List every place the app can contact the internet: grep for
     `https://` in `frontend/src` and `frontend/src-tauri/src`, plus
     `reqwest`, `fetch(` and the plugins.
   - Confirm that audio never leaves the laptop.
   - Confirm transcripts leave only through a user-chosen online notes
     model or the team folder.
   - Confirm analytics (`src/analytics/`) and the updater
     (`tauri.conf.json`) cannot send anything.
   - Check the webview's permissions and content security policy, both in
     `app.security` in `frontend/src-tauri/tauri.conf.json`, for anything
     broader than needed.
2. **Consent.** Can any path start a recording without the consent dialog?
   Check:
   - keyboard shortcuts (`src/hotkeys/`);
   - call detection;
   - the tray (`src/tray.rs`);
   - the live window;
   - commands callable from the webview.
3. **Dictation never adds or swaps a word.** Read `text.rs` and try to
   construct input where a rule inserts or changes a word. The bench and
   tests are evidence, not proof. Also confirm `AI_REWRITE` stays false
   and nothing else rewrites text, including "Your words", which replaces
   by design.
4. **Capture and threading.** `capture.rs`, `src/dictation/mod.rs` and
   `src/live/mod.rs`. Look for:
   - blocking on the audio thread;
   - lost or reordered audio;
   - races between key release and the last piece;
   - unbounded memory on long holds;
   - behaviour when the microphone disappears mid-dictation.
5. **Data move safety.** `carry.rs` and `carry_over_previous_data`. Can any
   path delete or overwrite user data? Consider:
   - a half-finished move;
   - the old app still running;
   - Windows file locks;
   - links;
   - a full disk.
6. **Platform code.** In `windows.rs`, `macos.rs` and `src/overlay.rs`,
   check:
   - unsafe FFI;
   - hook lifetimes;
   - stuck keys after a synthetic paste;
   - the clipboard restored after paste;
   - the behaviour when permissions are missing.
7. **Local files.** Check the reports, kept audio, history, consent log and
   team-folder export:
   - where each is written;
   - who can read it;
   - whether "off" really deletes;
   - path handling for agent names with odd characters
     (`src/export/format.rs`).
8. **Build and supply chain.** In `.github/workflows/`:
   - pinned action versions;
   - permissions;
   - use of secrets;
   - what `publish.yml` uploads and how it verifies.

   Also review the dependencies in `Cargo.lock` and
   `frontend/pnpm-lock.yaml`.
9. **User experience.** First run, the Settings layout, error messages,
   what happens when a model is missing or still downloading, and the
   wording in `docs/INSTALL.md` for a non-technical agent.
10. **Licences and attribution** (section 7, item 6).
11. **Dead and risky leftovers** (section 3). Confirm they are unreachable
   or recommend deletion.

## 9. How to run the checks

From the repository root, with Rust (stable), Python 3.11+, Node 22, pnpm and
Bun installed:

```bash
cargo test -p spoken-input
```

```bash
python3 eval/dictation/bench.py --strict
```

```bash
python3 eval/dictation/bench.py --strict --cases eval/dictation/holdout.tsv
```

```bash
python3 -m pip install pytest -r eval/requirements.txt && python3 -m pytest -q eval/tests
```

```bash
python3 -m pip install -e ./companion pytest && (cd companion && python3 -m pytest -q tests)
```

```bash
cd frontend && pnpm install && pnpm exec tsc --noEmit && pnpm test
```

Compiling the whole app (`cargo check -p meetily`) needs ONNX Runtime. On
Linux, point `ORT_LIB_LOCATION` at a folder with the library and set
`ORT_PREFER_DYNAMIC_LINK=1`. Running the app needs Windows or a Mac.

## 10. How to report findings

One entry per finding:

- **ID and title** (F1, F2, ...).
- **Severity:**
  - **critical:** data loss, recording without consent, or audio or text
    leaving the laptop unexpectedly;
  - **high:** wrong words pasted, a crash, or a security hole;
  - **medium**;
  - **low**.
- **Where:** file and line.
- **What is wrong,** in two or three sentences.
- **Evidence:** the code path, a test you ran, or input that triggers it.
- **Confidence:**
  - **confirmed:** you ran it or traced every step;
  - **suspected:** it looks wrong, but you couldn't verify it.
- **Suggested fix.**

End with:
- the checks you ran, and their results;
- the checks you could not run, and why;
- the areas you did not get to.

Do not report Meetily code SpOken never touched unless SpOken depends on it
in a way that matters.

## 11. Prompt for an AI reviewer

> You are auditing SpOken, a free local dictation and call-notes desktop app
> (a fork of Meetily, Tauri 2: Rust and Next.js). The attached zip is the
> whole repository without git history. Start by unzipping it and reading
> `AUDIT.md` in full: it states the product's rules, the architecture, what
> was changed from Meetily (`CHANGES_FROM_MEETILY.txt`), what has been
> tested, and what has never run on a real computer. Then work through the
> checklist in section 8, in order, reading the code it points to. Run
> whatever checks your environment allows (you probably cannot compile Rust
> or run the app; Python scripts may work) and say which ones you could not
> run. Report findings in the format in section 10, most severe first,
> marking each "confirmed" or "suspected". Be specific: file, line, and the
> input or sequence that triggers the problem. Do not pad the report: if an
> area looks sound, say so in one line and move on.

For a reviewer with GitHub access (for example Codex), replace the first two
sentences of the prompt with: "The repository is
https://github.com/abelklug340-bit/meeting-transcriber. Read `docs/AUDIT.md`
first."
