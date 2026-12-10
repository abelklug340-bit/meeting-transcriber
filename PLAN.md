# Plan: free, accurate meeting transcriber (internal first, sellable later)

## Context

You want one transcriber for all team meetings (Zoom, Meet/Teams, phone) that is free to run, very accurate, produces custom outputs for your CRM, and could become a product later. There is no existing code; this is a new build.

Research covered 17 products and the current building blocks. Vendor sites were blocked in this session, so prices come from third-party pages dated Aug–Dec 2026 and are indicative.

## The straight answer on "free and very accurate"

- **Free to run is achievable**: botless desktop capture, local transcription, local speaker labelling and local summaries all cost $0 on laptops you already own.
- **It is not the most accurate option.** On independent benchmarks the best open models sit around 5–8% word error rate; the best paid APIs are around 2%. That gap is real, and it shows up most on names, numbers and crosstalk.
- **The gap can be narrowed for free** with three things the products do badly: separate mic/system audio channels, a custom glossary (names, products, carriers), and keeping the audio so anything can be checked.
- **The smallest paid step, if the free result isn't good enough**: hosted transcription at roughly $0.15–0.26 per audio hour (about $6–10 per user per month at 40 hours). Built as a per-meeting toggle, off by default.
- **Not free under any design**: mobile/carrier phone calls, and a bot that joins meetings nobody attends (needs a server).
- **Free to run is not free to build.** This is weeks of engineering plus ongoing maintenance, against Fathom's free plan (unlimited recording, 5 advanced summaries/month). The build only pays off through the custom CRM outputs and the one-place-for-everything goal.

## Decisions

| Decision | Choice | Why |
|---|---|---|
| Starting point | Fork Meetily (MIT, local Parakeet/Whisper + Ollama, Mac/Windows) rather than build from zero | Already delivers the free local pipeline; we add what it lacks |
| Capture | Botless desktop app, mic and system audio as two separate channels | "No bot" is the most-loved feature in the category; two channels give "me vs. them" for free |
| Transcription | NVIDIA Parakeet TDT v3 locally; Whisper large-v3-turbo for unsupported languages | Best free accuracy/speed found; reported ~73–95x real-time on Apple Silicon |
| Speaker names | Channel split + free diarization on the remote channel (pyannote Community-1) + names from the calendar invite, confirmed by the user | Fixes the "Me/Them only" complaint; no stored voiceprints (the Fireflies lawsuits are about voiceprints) |
| Notes | Local LLM through Ollama with your own templates; every point links to its timestamp and audio | Verifiable notes are a gap no product fills well |
| Ask across meetings + CRM | An MCP server over the local database, so the Claude you already use can query meetings and push updates through your existing connectors | No new running cost; note the transcript leaves the device when used this way |
| Phone | Desktop softphone calls captured by the same app | The only $0 route |
| Unattended meetings | No bot in v1. Import the platform's own recording (e.g. Zoom cloud recording) instead | Avoids server cost and the worst complaint category (uninvited bots) |
| Consent | Built in: a recording notice the user posts to the call, a logged consent step, never auto-record silently | Otter, Fireflies and Granola are all being sued; being botless did not protect Granola |

Explicitly avoided: Google Meet Media API (endpoints shut off 2027-01-15), forking screenpipe (commercial use is paid), a Recall.ai bot stack (~$30/user/month, the same as buying a product).

## Phases

**Phase 0 — Prove accuracy before building (a few days)**
1. Install stock Meetily on one Mac and one Windows machine the team actually uses.
2. Record 5 real meetings (with consent), including one softphone call and one with heavy crosstalk.
3. Hand-correct those transcripts to create a reference set.
4. Score Parakeet v3, Whisper turbo, and one paid API on that set, plus your current Fathom/Fireflies transcripts of the same calls.
5. Go/no-go: if local is close enough, continue. If not, decide between the paid toggle and staying on Fathom's free plan.

**Phase 1 — Core recorder (fork)**
- Two-channel capture: Core Audio process taps on macOS 14.2+, WASAPI loopback on Windows.
- Local transcription with a glossary correction pass.
- Keep compressed audio alongside the transcript; local SQLite storage with org and user IDs on every record (keeps the sell-later door open at no cost).
- Consent step and recording indicator.

**Phase 2 — Speaker names and notes**
- Diarization on the remote channel; map speakers to calendar attendees (Google Calendar); one-click correction.
- Summary templates per meeting type (sales call, internal, client review), action items, follow-up email draft.
- Timestamp links from every note back to the audio.

**Phase 3 — One place for everything**
- Import: Zoom cloud recordings and any existing call recordings.
- Team sharing: export each meeting as markdown + JSON to a shared drive folder.
- MCP server over the meeting database for search, ask-across-meetings and CRM updates.

**Phase 4 — Only if Phase 0–3 justify it**
- Per-meeting paid accuracy toggle (hosted transcription with zero retention).
- Self-hosted open-source bot (Vexa, Apache-2.0) for unattended meetings.
- Product work: accounts, billing, admin, compliance.

## On selling it later

"Free and accurate" is not a wedge: Fathom is already free and Granola raised $125M. The only defensible angle is a notetaker shaped around one industry's sales process and CRM. Decide after 60 days of internal use, based on whether the team actually prefers it over Fathom. Until then, the only product-readiness work is the org/user IDs and the consent log.

## Assumptions to confirm at the start of Phase 0

- Team laptops are Apple Silicon Macs or Windows machines with 16 GB+ RAM (local models need this; older machines change the plan).
- Which CRM receives the outputs, and which softphone/dialer the team uses.
- Meetily's licence, capture quality and diarization status as of today (reported MIT; diarization reported as paid-only).
- Model licences for Parakeet v3 and pyannote Community-1 permit commercial use.

## Verification

- **Accuracy**: word error rate on the Phase 0 reference set, re-run after every change to transcription or the glossary. Speaker-name accuracy counted per meeting.
- **End to end**: record a live Zoom call, a Meet call and a softphone call; confirm two-channel audio, transcript, named speakers, notes with working timestamp links, and the shared-folder export.
- **Free claim**: run a full meeting with the network disabled; everything except the MCP/CRM step must still work.
- **CRM**: from Claude, query a recorded meeting through the MCP server and write one test update to the CRM.
- **Consent**: confirm no recording can start without the notice step, and that each recording has a consent log entry.
