//! Dictation: hold (or press) a key, speak, and the text is pasted wherever
//! the cursor is. Runs on its own thread, which owns the microphone stream.
//!
//! The audio is dropped after transcription, unless the troubleshooting
//! switch is on (see `debug_audio`). The text passes through the
//! clipboard and, unless turned off, the last few dictations are kept on this
//! computer (see `history`).

pub mod debug_audio;
pub mod history;
pub mod reports;

use crate::overlay;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use once_cell::sync::OnceCell;
use spoken_input::capture::{Facts, Tap};
use spoken_input::sound;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri::Manager;

/// Longest single dictation. Reaching it ends the dictation as if the key was released.
const MAX_SECONDS: u64 = 300;
/// Anything shorter than this is treated as an accidental press.
const MIN_SECONDS: f32 = 0.25;
const MODEL_RATE: u32 = 16_000;

pub enum Command {
    Begin,
    End,
    Toggle,
    /// Play a chime; the sender is told when it has finished.
    Chime { style: u8, start: bool, done: Option<Sender<()>> },
}

static COMMANDS: OnceCell<Mutex<Sender<Command>>> = OnceCell::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// True while the microphone is open for dictation or text is being produced.
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

pub fn send(command: Command) {
    if let Some(tx) = COMMANDS.get() {
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(command);
        }
    }
}

/// Play a chime and wait until it has finished (at most one second).
pub fn play_chime_blocking(style: u8, start: bool) {
    let (done_tx, done_rx) = mpsc::channel();
    send(Command::Chime { style, start, done: Some(done_tx) });
    let _ = done_rx.recv_timeout(Duration::from_secs(1));
}

/// Load the speech model in the background so the first dictation is fast.
pub fn preload_model() {
    tauri::async_runtime::spawn(async {
        // Right after the app starts the settings may not be readable yet.
        // Waiting for them means the model chosen there is the one loaded.
        if let Some(app) = APP.get() {
            for _ in 0..100 {
                if app.try_state::<crate::state::AppState>().is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
        if let Err(error) = ensure_model().await {
            log::info!("Dictation model not ready yet: {}", error);
        }
    });
}

static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// A chosen model that would not load, so it is not tried again at every dictation.
static REFUSED_MODEL: Mutex<Option<String>> = Mutex::new(None);

/// The Parakeet model chosen in Settings, once the settings can be read.
async fn selected_model(app: &AppHandle) -> Option<String> {
    let state = app.try_state::<crate::state::AppState>()?;
    match crate::api::api::api_get_transcript_config(app.clone(), state, None).await {
        Ok(Some(config)) if config.provider == "parakeet" && !config.model.is_empty() => Some(config.model),
        _ => None,
    }
}

/// The Parakeet model in memory right now.
async fn loaded_model() -> Option<String> {
    crate::parakeet_engine::commands::parakeet_get_current_model().await.ok().flatten()
}

/// What Settings calls a speech model.
fn model_label(name: &str) -> String {
    match name {
        "parakeet-tdt-0.6b-v3-int8" => "Fast".to_string(),
        "parakeet-tdt-0.6b-v3-fp32" => "Accurate".to_string(),
        other => other.to_string(),
    }
}

/// Make sure the speech model chosen in Settings is the one loaded. Whichever
/// model happens to be in memory is not good enough: importing or
/// re-transcribing a call, or a start before the settings could be read,
/// can leave a different one there. Only when the chosen one cannot be
/// loaded does dictation fall back to any model that works.
async fn ensure_model() -> Result<(), String> {
    use crate::parakeet_engine::commands as parakeet;
    parakeet::parakeet_init().await?;
    let Some(app) = APP.get() else {
        return parakeet::parakeet_validate_model_ready().await.map(|_| ());
    };
    if app.try_state::<crate::state::AppState>().is_none() {
        return parakeet::parakeet_validate_model_ready().await.map(|_| ());
    }
    if let Some(wanted) = selected_model(app).await {
        let loaded = loaded_model().await;
        if loaded.as_deref() == Some(wanted.as_str()) {
            if let Ok(mut refused) = REFUSED_MODEL.lock() {
                *refused = None;
            }
            return Ok(());
        }
        // A call being recorded, imported or re-transcribed is using the
        // model in memory. Swapping it now would change that job's result,
        // so dictation uses what is there and says which model it was.
        let in_use = crate::audio::retranscription::is_retranscription_in_progress()
            || crate::audio::import::is_import_in_progress()
            || crate::is_recording().await;
        if in_use && loaded.is_some() {
            return Ok(());
        }
        let refused = REFUSED_MODEL.lock().map(|r| r.as_deref() == Some(wanted.as_str())).unwrap_or(false);
        if refused {
            return parakeet::parakeet_validate_model_ready().await.map(|_| ());
        }
        // The engine only knows the models it has looked for.
        let _ = parakeet::parakeet_get_available_models().await;
        return match parakeet::parakeet_load_model(app.clone(), wanted.clone()).await {
            Ok(()) => Ok(()),
            Err(error) => {
                log::warn!("Dictation could not load the chosen speech model {}: {}", wanted, error);
                if let Ok(mut refused) = REFUSED_MODEL.lock() {
                    *refused = Some(wanted);
                }
                parakeet::parakeet_validate_model_ready().await.map(|_| ())
            }
        };
    }
    parakeet::parakeet_validate_model_ready_with_config(app).await.map(|_| ())
}

struct Listening {
    _stream: cpal::Stream,
    buffer: Arc<Mutex<Vec<f32>>>,
    /// The microphone, and what the audio thread hands over as it arrives.
    mic: Microphone,
    recording: Recording,
    rate: u32,
    since: Instant,
    /// Cleared to stop the thread that feeds the overlay's voice bars.
    meter: Arc<AtomicBool>,
    early: Early,
}

/// Speech transcribed while the key is still held, so releasing it only has
/// to wait for the last few seconds.
struct Early {
    parts: Arc<Mutex<Vec<String>>>,
    /// How many samples of the recording `parts` already covers.
    covered: Arc<AtomicUsize>,
    /// Where the newest piece in `parts` starts, so a short tail can be heard with it.
    last_start: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Cut for early transcription only after this much speech, at a pause.
/// Measured on public clips with the full-size model: pieces from 2 s made
/// 17% more word errors than transcribing whole, because the speech model
/// hears each piece without the words around it. Longer pieces recover most
/// of that, and a dictation shorter than this is transcribed whole.
const EARLY_MIN_SECONDS: f32 = 10.0;
/// A tail shorter than this is transcribed again together with the piece
/// before it: a second or two of speech on its own is easy to mishear.
const SHORT_TAIL_SECONDS: f32 = 3.0;
/// With no pause for this long, cut at the quietest moment anyway.
const EARLY_MAX_SECONDS: f32 = 20.0;

fn start_early(buffer: std::sync::Weak<Mutex<Vec<f32>>>, rate: u32) -> Early {
    let parts = Arc::new(Mutex::new(Vec::new()));
    let covered = Arc::new(AtomicUsize::new(0));
    let last_start = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (thread_parts, thread_covered, thread_stop) = (parts.clone(), covered.clone(), stop.clone());
    let thread_last_start = last_start.clone();
    let thread = std::thread::Builder::new()
        .name("spoken-dictation-early".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_millis(300));
            if thread_stop.load(Ordering::SeqCst) {
                break;
            }
            let Some(buffer) = buffer.upgrade() else { break };
            let from = thread_covered.load(Ordering::SeqCst);
            let piece = match buffer.lock() {
                Ok(samples) if samples.len() > from => {
                    sound::pause_cut(&samples[from..], rate, EARLY_MIN_SECONDS, EARLY_MAX_SECONDS)
                        .map(|cut| samples[from..from + cut].to_vec())
                }
                Ok(_) => None,
                Err(_) => break,
            };
            drop(buffer);
            let Some(piece) = piece else { continue };
            if thread_stop.load(Ordering::SeqCst) {
                break;
            }
            let length = piece.len();
            // On any failure stop here: the rest is transcribed on release, as before.
            match tauri::async_runtime::block_on(transcribe(piece, rate)) {
                Ok(text) => {
                    let Ok(mut parts) = thread_parts.lock() else { break };
                    parts.push(text);
                    thread_last_start.store(from, Ordering::SeqCst);
                    thread_covered.store(from + length, Ordering::SeqCst);
                }
                Err(error) => {
                    log::info!("Early dictation transcription stopped: {}", error);
                    break;
                }
            }
        })
        .map_err(|error| log::warn!("Could not start early transcription: {}", error))
        .ok();
    Early { parts, covered, last_start, stop, thread }
}

pub fn start_worker(app: AppHandle) {
    let (tx, rx) = mpsc::channel::<Command>();
    if COMMANDS.set(Mutex::new(tx)).is_err() {
        return;
    }
    let _ = APP.set(app.clone());
    history::init(&app);
    let spawned = std::thread::Builder::new().name("spoken-dictation".into()).spawn(move || {
        let mut listening: Option<Listening> = None;
        loop {
            let command = match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let timed_out = listening.as_ref().map_or(false, |l| l.since.elapsed().as_secs() >= MAX_SECONDS);
            match command {
                Some(Command::Begin) | Some(Command::Toggle) if listening.is_none() => {
                    listening = begin(&app);
                    ACTIVE.store(listening.is_some(), Ordering::SeqCst);
                }
                Some(Command::End) | Some(Command::Toggle) if listening.is_some() => {
                    if let Some(session) = listening.take() {
                        finish(&app, session);
                    }
                    ACTIVE.store(false, Ordering::SeqCst);
                    // Presses made while the text was being produced are dropped,
                    // not replayed late.
                    while rx.try_recv().is_ok() {}
                }
                Some(Command::Chime { style, start, done }) => {
                    if listening.is_none() {
                        play(&sound::chime(style, start));
                    }
                    if let Some(done) = done {
                        let _ = done.send(());
                    }
                }
                _ if timed_out => {
                    if let Some(session) = listening.take() {
                        finish(&app, session);
                    }
                    ACTIVE.store(false, Ordering::SeqCst);
                }
                _ => {}
            }
        }
    });
    if let Err(error) = spawned {
        log::error!("Could not start the dictation thread: {}", error);
    }
}

fn begin(app: &AppHandle) -> Option<Listening> {
    if tauri::async_runtime::block_on(crate::is_recording()) {
        overlay::flash_pill(app, "error", "Dictation is off while a call is being recorded", 2200);
        return None;
    }
    preload_model();

    let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));
    let armed = Arc::new(AtomicBool::new(false));
    let recording = Recording {
        buffer: buffer.clone(),
        raw: debug_audio::start().then(|| Arc::new(Mutex::new(Vec::new()))),
        facts: Arc::new(Mutex::new(Facts::default())),
        armed: armed.clone(),
        priority: Arc::new(AtomicU8::new(PRIORITY_UNKNOWN)),
    };
    let (stream, mic) = match open_microphone(&recording) {
        Ok(opened) => opened,
        Err(error) => {
            log::error!("Dictation could not open the microphone: {}", error);
            overlay::flash_pill(app, "error", "Could not open the microphone", 2500);
            return None;
        }
    };
    overlay::show_pill(app, "listening", "Listening");
    let settings = crate::hotkeys::settings();
    if settings.chimes {
        // The sound plays alongside: nothing waits for it. Audio is kept from
        // the moment the sound has ended, so the sound itself is never transcribed.
        let chime = sound::chime(settings.chime_style, true);
        let chime_ms = chime.len() as u64 * 1000 / sound::CHIME_RATE as u64;
        let (started_tx, started_rx) = mpsc::channel::<()>();
        play_alongside(chime, Some(started_tx));
        let arm_later = armed.clone();
        let spawned = std::thread::Builder::new().name("spoken-arm".into()).spawn(move || {
            // If the speaker never starts, still begin listening.
            let _ = started_rx.recv_timeout(Duration::from_millis(250));
            std::thread::sleep(Duration::from_millis(chime_ms + CHIME_TAIL_MS));
            arm_later.store(true, Ordering::SeqCst);
        });
        if spawned.is_err() {
            armed.store(true, Ordering::SeqCst);
        }
    } else {
        armed.store(true, Ordering::SeqCst);
    }
    let rate = mic.rate;
    let meter = Arc::new(AtomicBool::new(true));
    start_meter(app.clone(), Arc::downgrade(&buffer), rate, meter.clone());
    let early = start_early(Arc::downgrade(&buffer), rate);
    Some(Listening { _stream: stream, buffer, mic, recording, rate, since: Instant::now(), meter, early })
}

/// Tells the overlay how loud the voice is, about 15 times a second, until
/// `on` is cleared or the recording buffer is gone.
fn start_meter(app: AppHandle, buffer: std::sync::Weak<Mutex<Vec<f32>>>, rate: u32, on: Arc<AtomicBool>) {
    let window = (rate / 15).max(1) as usize;
    let spawned = std::thread::Builder::new().name("spoken-meter".into()).spawn(move || {
        while on.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(66));
            let Some(buffer) = buffer.upgrade() else { break };
            let level = match buffer.lock() {
                Ok(samples) => sound::voice_level(&samples[samples.len().saturating_sub(window)..]),
                Err(_) => break,
            };
            if !on.load(Ordering::Relaxed) {
                break;
            }
            overlay::level(&app, level);
        }
    });
    if let Err(error) = spawned {
        log::warn!("Could not start the voice meter: {}", error);
    }
}

fn finish(app: &AppHandle, session: Listening) {
    let Listening { _stream, buffer, mic, recording, rate, meter, mut early, since } = session;
    let released = Instant::now();
    let mut timing = history::Timing { speech_ms: since.elapsed().as_millis() as u32, ..Default::default() };
    meter.store(false, Ordering::SeqCst);
    early.stop.store(true, Ordering::SeqCst);
    drop(_stream);
    // The microphone is closed, so these are final.
    let facts = recording.facts.lock().map(|facts| facts.clone()).unwrap_or_default();
    let audio_note = facts.warning();
    let mut audio_facts = mic.lines(&recording);
    audio_facts.extend(facts.lines());
    log::info!("Dictation audio: {}", audio_facts.join("; "));
    if let Some(note) = &audio_note {
        log::warn!("Dictation audio: {}", note);
    }
    let raw = recording.raw.as_ref().and_then(|raw| raw.lock().ok().map(|mut raw| std::mem::take(&mut *raw)));
    let raw: &[f32] = raw.as_deref().unwrap_or(&[]);
    let channels = mic.channels;
    let short = buffer.lock().map_or(true, |b| (b.len() as f32) < MIN_SECONDS * rate as f32);
    if short {
        overlay::hide(app);
        return;
    }
    overlay::show_pill(app, "working", "Transcribing");

    // Let a piece that is already being transcribed finish, then do the rest.
    if let Some(thread) = early.thread.take() {
        let _ = thread.join();
    }
    let samples = buffer.lock().map(|mut b| std::mem::take(&mut *b)).unwrap_or_default();
    let mut parts = early.parts.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
    let covered = early.covered.load(Ordering::SeqCst).min(samples.len());
    // Silence after the last word is not worth the model's time.
    let rest = &samples[covered..];
    let rest = rest[..sound::trim_trailing_quiet(rest, rate)].to_vec();
    let rest_seconds = rest.len() as f32 / rate as f32;
    // A sliver after the last pause holds no words.
    let text = if !parts.is_empty() && rest_seconds < 0.3 {
        Ok(String::new())
    } else if !parts.is_empty() && rest_seconds < SHORT_TAIL_SECONDS {
        // Hear a short tail together with the piece before it, in place of that piece.
        let from = early.last_start.load(Ordering::SeqCst).min(covered);
        let together = samples[from..covered + rest.len()].to_vec();
        match tauri::async_runtime::block_on(transcribe(together, rate)) {
            Ok(text) => {
                parts.pop();
                Ok(text)
            }
            // The piece already transcribed still stands; add the tail alone.
            Err(_) => tauri::async_runtime::block_on(transcribe(rest, rate)),
        }
    } else {
        tauri::async_runtime::block_on(transcribe(rest, rate))
    };
    let text = text.map(|last| {
        parts.push(last);
        spoken_input::text::join_pieces(&parts, &crate::hotkeys::settings().vocabulary)
    });
    debug_audio::note(format!("joined: {}", text.as_deref().unwrap_or("(failed)")));
    // Which model heard this, and whether it is the one chosen in Settings.
    let (used, chosen) = tauri::async_runtime::block_on(async { (loaded_model().await, selected_model(app).await) });
    let mut audio_note = audio_note;
    match (&used, &chosen) {
        (Some(used), Some(chosen)) if used != chosen => {
            audio_facts.insert(0, format!("speech model: {} ({}), not the chosen {} ({})", used, model_label(used), chosen, model_label(chosen)));
            audio_note = Some(format!(
                "This was heard by the {} model, not the {} one chosen in Settings",
                model_label(used),
                model_label(chosen)
            ));
        }
        (Some(used), _) => audio_facts.insert(0, format!("speech model: {} ({})", used, model_label(used))),
        (None, _) => audio_facts.insert(0, "speech model: none loaded".to_string()),
    }
    let text = match text {
        Ok(text) => text.trim().to_string(),
        Err(error) => {
            let kept = debug_audio::Kept { raw, channels, rate, mixed: &samples, facts: &audio_facts, pasted: "(failed)" };
            debug_audio::save(app, history::new_id(), kept);
            log::error!("Dictation failed: {}", error);
            let message = if error.contains("No Parakeet models") || error.contains("not initialized") {
                "Dictation needs the Parakeet model. Download it in Settings, Transcription."
            } else {
                "Could not transcribe that"
            };
            overlay::flash_pill(app, "error", message, 3500);
            return;
        }
    };
    if text.is_empty() {
        overlay::flash_pill(app, "error", "Didn't catch that", 1500);
        return;
    }

    timing.transcribe_ms = released.elapsed().as_millis() as u32;
    let settings = crate::hotkeys::settings();
    let mut text = crate::hotkeys::apply_vocabulary(&text);
    if settings.dictation_tidy {
        text = spoken_input::text::tidy(&text);
    }
    // What was recognised, kept when the clean-up changes it, and what the clean-up did.
    let mut as_spoken = None;
    let mut rewrite_note = None;
    if AI_REWRITE && settings.dictation_polish {
        let rewrite_started = Instant::now();
        match tauri::async_runtime::block_on(polish(app, &text)) {
            Ok(polished) => {
                let polished = crate::hotkeys::apply_vocabulary(&polished);
                if polished != text {
                    as_spoken = Some(std::mem::replace(&mut text, polished));
                }
                rewrite_note = Some("used".to_string());
            }
            Err(reason) => {
                log::warn!("Dictation clean-up skipped: {}", reason);
                rewrite_note = Some(format!("skipped: {}", reason));
            }
        }
        timing.rewrite_ms = rewrite_started.elapsed().as_millis() as u32;
    }
    if settings.dictation_spoken_punctuation {
        text = spoken_input::text::spoken_punctuation(&text);
    }
    if settings.dictation_punctuation {
        text = spoken_input::text::add_punctuation(&text);
    }
    if settings.dictation_style != "standard" {
        // Fixed rules, then the user's words again so their capitals survive.
        text = crate::hotkeys::apply_vocabulary(&spoken_input::text::apply_style(&text, &settings.dictation_style));
    }
    if text.is_empty() {
        overlay::hide(app);
        return;
    }

    let pasted = paste(&text);
    timing.wait_ms = released.elapsed().as_millis() as u32;
    log::info!(
        "Dictation timing: {} ms of speech, {} ms wait ({} ms recognising, {} ms rewriting)",
        timing.speech_ms, timing.wait_ms, timing.transcribe_ms, timing.rewrite_ms
    );
    let id = history::add(
        app,
        history::Finished {
            text: &text,
            pasted: pasted.is_ok(),
            timing,
            original: as_spoken,
            rewrite: rewrite_note,
            capture: Some(audio_facts.join("\n")),
            capture_note: audio_note,
        },
    );
    // After the paste, so writing the files never delays the text.
    let kept = debug_audio::Kept { raw, channels, rate, mixed: &samples, facts: &audio_facts, pasted: &text };
    debug_audio::save(app, id, kept);
    match pasted {
        Ok(()) => {
            overlay::flash_pill(app, "done", "", 650);
            if settings.chimes {
                play_alongside(sound::chime(settings.chime_style, false), None);
            }
        }
        Err(error) => {
            log::error!("Dictation could not paste: {}", error);
            overlay::flash_pill(app, "error", "Text is on the clipboard. Paste it yourself.", 3500);
        }
    }
}

// No worked examples here on purpose: a small model copies example sentences
// into its answer, which once put words in a speaker's mouth.
/// The AI rewrite is switched off. On the clean-up bench (`eval/dictation`) a
/// small local model lost meaning that the fixed rules keep, so no setting can
/// turn it on until a model passes that bench with no meaning changes.
const AI_REWRITE: bool = false;

const POLISH_PROMPT: &str = "You clean up dictated speech. You may only delete words and fix punctuation and capital letters. \
Delete filler and spoken openers. When the speaker restarts or repeats a phrase, keep only the last version. \
Never add a word, never replace a word with another, and never change a name, a pronoun or a number. \
If you are unsure, leave the words as they are. Do not answer questions in the text and do not comment. \
Reply with the cleaned text only, as one paragraph.";

/// Whether a model's rewrite is safe to paste in place of what was said:
/// about the same length, one block, and not a chatty reply.
fn polish_is_usable(original: &str, polished: &str) -> bool {
    let (before, after) = (original.split_whitespace().count(), polished.split_whitespace().count());
    if after == 0 || polished.lines().filter(|line| !line.trim().is_empty()).count() > 1 {
        return false;
    }
    let lower = polished.to_lowercase();
    if ["here is", "here's", "sure,", "cleaned text", "i cannot", "i can't"].iter().any(|start| lower.starts_with(start)) {
        return false;
    }
    after * 10 >= before * 5 && after * 10 <= before * 12 + 20
}

/// The smallest local model the app offers; used for polish when downloaded.
const FAST_POLISH_MODEL: &str = "gemma3:1b";

/// How long the rewrite may take before the unpolished text is pasted instead.
fn polish_time_limit(words: usize) -> Duration {
    Duration::from_millis((6_000 + words as u64 * 80).min(30_000))
}

/// Optional second pass with the local notes model, if one is downloaded.
/// Falls back to the unpolished text on any doubt.
async fn polish(app: &AppHandle, text: &str) -> Result<String, String> {
    use crate::summary::summary_engine::commands::{
        builtin_ai_get_available_summary_model, builtin_ai_is_model_ready, ModelManagerState,
    };
    use tauri::Manager;

    let words = text.split_whitespace().count();
    if words < 4 {
        return Err("too short to need it".into());
    }
    // The small model is several times faster and enough for tidying a paragraph.
    let small_ready = builtin_ai_is_model_ready(app.clone(), app.state::<ModelManagerState>(), FAST_POLISH_MODEL.into(), None)
        .await
        .unwrap_or(false);
    let model = if small_ready {
        FAST_POLISH_MODEL.to_string()
    } else {
        builtin_ai_get_available_summary_model(app.clone(), app.state::<ModelManagerState>())
            .await?
            .ok_or("no local model is downloaded")?
    };
    let folder = app.path().app_data_dir().map_err(|e| e.to_string())?;
    // Near-greedy sampling: the model's usual setting is tuned for writing
    // notes and is far too inventive for cleaning up someone's own words.
    let steady = crate::summary::summary_engine::get_model_by_name(&model).map(|definition| {
        crate::summary::summary_engine::models::SamplingParams::tight_structured(definition.sampling.stop_tokens.clone())
    });
    let request = crate::summary::summary_engine::client::generate_with_builtin_sampling(&folder, &model, POLISH_PROMPT, text, None, steady);
    let reply = tokio::time::timeout(polish_time_limit(words), request)
        .await
        .map_err(|_| "the model took too long".to_string())?
        .map_err(|e| e.to_string())?;
    let reply = reply.trim().trim_matches('"').trim().to_string();
    if !polish_is_usable(text, &reply) {
        return Err("it changed too much".into());
    }
    // The rewrite may tidy and delete, but the words must be the speaker's.
    spoken_input::text::rewrite_keeps_words(text, &reply)?;
    Ok(reply)
}

async fn transcribe(samples: Vec<f32>, rate: u32) -> Result<String, String> {
    ensure_model().await?;
    let mut samples = if rate == MODEL_RATE {
        samples
    } else {
        crate::audio::audio_processing::resample_audio(&samples, rate, MODEL_RATE)
    };
    // Very short clips are padded with silence; the model is unreliable below a second.
    if samples.len() < MODEL_RATE as usize {
        samples.resize(MODEL_RATE as usize, 0.0);
    }
    let mut parts = Vec::new();
    for piece in sound::split_at_quiet(&samples, MODEL_RATE, 25.0, 4.0) {
        let kept = debug_audio::is_on().then(|| piece.clone());
        let text = crate::parakeet_engine::commands::parakeet_transcribe_audio(piece).await?;
        if let Some(kept) = kept {
            debug_audio::model_piece(&kept, &text);
        }
        let text = text.trim();
        if !text.is_empty() {
            parts.push(text.to_string());
        }
    }
    Ok(parts.join(" "))
}

/// Put the text on the clipboard, send the paste keystroke, then put back
/// whatever text was on the clipboard before.
fn paste(text: &str) -> Result<(), String> {
    // Wait for the dictation key to be released, so a held modifier does not
    // turn the paste into a different shortcut.
    let waited = Instant::now();
    while spoken_input::keys_down() > 0 && waited.elapsed() < Duration::from_millis(800) {
        std::thread::sleep(Duration::from_millis(10));
    }

    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    // What the user had copied. If an earlier paste has not put it back yet,
    // that earlier copy is the real one, not our own dictated text.
    let turn = PASTE_TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let previous = match CLIPBOARD_TO_RESTORE.lock() {
        Ok(mut waiting) => waiting.take().or_else(|| clipboard.get_text().ok()),
        Err(_) => clipboard.get_text().ok(),
    };
    // A trailing space keeps one dictation from running into the next.
    clipboard.set_text(format!("{text} ")).map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(PASTE_SETTLE_MS));
    spoken_input::send_paste()?;
    if let Some(previous) = previous {
        if let Ok(mut waiting) = CLIPBOARD_TO_RESTORE.lock() {
            *waiting = Some(previous);
        }
        // Put the clipboard back in the background, after the other
        // application has had time to read it. Nothing waits for this.
        let _ = std::thread::Builder::new().name("spoken-clipboard".into()).spawn(move || {
            std::thread::sleep(Duration::from_millis(CLIPBOARD_RESTORE_MS));
            if PASTE_TURN.load(Ordering::SeqCst) != turn {
                return; // a newer paste now owns the clipboard
            }
            let previous = CLIPBOARD_TO_RESTORE.lock().ok().and_then(|mut waiting| waiting.take());
            if let (Some(previous), Ok(mut clipboard)) = (previous, arboard::Clipboard::new()) {
                let _ = clipboard.set_text(previous);
            }
        });
    }
    Ok(())
}

/// How long the clipboard holds the dictated text before Ctrl+V is sent.
const PASTE_SETTLE_MS: u64 = 30;
/// How long the other application gets to read the clipboard before it is put back.
const CLIPBOARD_RESTORE_MS: u64 = 400;
/// Extra time after the start sound before audio is kept, for speaker delay.
const CHIME_TAIL_MS: u64 = 40;
static PASTE_TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CLIPBOARD_TO_RESTORE: Mutex<Option<String>> = Mutex::new(None);

const PRIORITY_UNKNOWN: u8 = 0;
const PRIORITY_RAISED: u8 = 1;
const PRIORITY_AS_GIVEN: u8 = 2;

/// Where the audio thread puts what the microphone delivers.
struct Recording {
    /// One channel, at the microphone's rate: what gets transcribed.
    buffer: Arc<Mutex<Vec<f32>>>,
    /// Exactly as delivered, only while the troubleshooting switch is on.
    raw: Option<Arc<Mutex<Vec<f32>>>>,
    facts: Arc<Mutex<Facts>>,
    /// Audio is kept from the moment this is set (after the start sound).
    armed: Arc<AtomicBool>,
    /// Whether the audio thread's priority could be raised.
    priority: Arc<AtomicU8>,
}

/// The microphone a dictation is using.
struct Microphone {
    name: String,
    format: String,
    channels: usize,
    rate: u32,
    /// The capture buffer that was asked for.
    buffer: &'static str,
}

impl Microphone {
    fn lines(&self, recording: &Recording) -> Vec<String> {
        let priority = match recording.priority.load(Ordering::Relaxed) {
            PRIORITY_RAISED => "raised",
            PRIORITY_AS_GIVEN => "as the system set it",
            _ => "unknown (no audio arrived)",
        };
        vec![
            format!("microphone: {}", self.name),
            format!("format: {}, capture buffer {}, audio thread priority {}", self.format, self.buffer, priority),
        ]
    }
}

/// Runs inside the audio thread for one dictation. It must never wait: an
/// audio thread that is held up loses audio, and the app is busy with the
/// speech model while the person is still talking.
struct Feed {
    tap: Tap,
    buffer: Arc<Mutex<Vec<f32>>>,
    raw: Option<Arc<Mutex<Vec<f32>>>>,
    facts: Arc<Mutex<Facts>>,
    armed: Arc<AtomicBool>,
    priority: Arc<AtomicU8>,
    started: bool,
    first: Option<cpal::StreamInstant>,
}

impl Feed {
    fn new(recording: &Recording, channels: usize, rate: u32, limit: usize) -> Self {
        Self {
            tap: Tap::new(channels, rate, limit, recording.raw.is_some()),
            buffer: recording.buffer.clone(),
            raw: recording.raw.clone(),
            facts: recording.facts.clone(),
            armed: recording.armed.clone(),
            priority: recording.priority.clone(),
            started: false,
            first: None,
        }
    }

    fn packet(&mut self, samples: impl Iterator<Item = f32>, info: &cpal::InputCallbackInfo) {
        if !self.started {
            self.started = true;
            let raised = spoken_input::raise_audio_thread();
            self.priority.store(if raised { PRIORITY_RAISED } else { PRIORITY_AS_GIVEN }, Ordering::Relaxed);
        }
        if !self.armed.load(Ordering::Relaxed) {
            return;
        }
        // When the system says each packet was captured, a missing stretch shows.
        let captured = info.timestamp().capture;
        let first = *self.first.get_or_insert(captured);
        let at_ns = captured.duration_since(&first).map(|since| since.as_nanos() as u64);
        self.tap.packet(samples, at_ns);
        self.tap.hand_over(&self.buffer, self.raw.as_deref(), &self.facts);
    }
}

impl Drop for Feed {
    /// The microphone is closing: nothing more will arrive, so waiting for
    /// the recording is fine here, and the last few milliseconds are kept.
    fn drop(&mut self) {
        self.tap.finish(&self.buffer, self.raw.as_deref(), &self.facts);
    }
}

fn build_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    format: cpal::SampleFormat,
    mut feed: Feed,
) -> Result<cpal::Stream, String> {
    let on_error = |error| log::error!("Dictation microphone error: {}", error);
    match format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], info: &cpal::InputCallbackInfo| feed.packet(data.iter().copied(), info),
            on_error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config,
            move |data: &[i16], info: &cpal::InputCallbackInfo| {
                feed.packet(data.iter().map(|s| *s as f32 / 32768.0), info)
            },
            on_error,
            None,
        ),
        cpal::SampleFormat::I32 => device.build_input_stream(
            config,
            move |data: &[i32], info: &cpal::InputCallbackInfo| {
                feed.packet(data.iter().map(|s| *s as f32 / 2_147_483_648.0), info)
            },
            on_error,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            config,
            move |data: &[u16], info: &cpal::InputCallbackInfo| {
                feed.packet(data.iter().map(|s| (*s as f32 - 32768.0) / 32768.0), info)
            },
            on_error,
            None,
        ),
        other => return Err(format!("Unsupported microphone format: {other:?}")),
    }
    .map_err(|e| e.to_string())
}

fn open_microphone(recording: &Recording) -> Result<(cpal::Stream, Microphone), String> {
    let device = cpal::default_host().default_input_device().ok_or("No microphone found")?;
    let supported = device.default_input_config().map_err(|e| e.to_string())?;
    let channels = supported.channels().max(1) as usize;
    let rate = supported.sample_rate().0;
    let format = supported.sample_format();
    let mut config: cpal::StreamConfig = supported.into();
    let limit = rate as usize * (MAX_SECONDS as usize + 5);
    // Room for a minute up front, so the recording rarely has to grow while
    // the audio thread is adding to it.
    if let Ok(mut buffer) = recording.buffer.lock() {
        buffer.reserve(rate as usize * 60);
    }
    if let Some(raw) = &recording.raw {
        if let Ok(mut raw) = raw.lock() {
            raw.reserve(rate as usize * channels * 60);
        }
    }

    // Windows hands out its smallest capture buffer unless asked, and audio
    // that does not fit is lost. A fifth of a second rides out a busy moment;
    // packets still arrive just as often. If that is refused, use the default.
    let mut asked = "system default";
    if cfg!(windows) {
        config.buffer_size = cpal::BufferSize::Fixed(rate / 5);
        asked = "200 ms";
    }
    let stream = match build_stream(&device, &config, format, Feed::new(recording, channels, rate, limit)) {
        Ok(stream) => stream,
        Err(error) if matches!(config.buffer_size, cpal::BufferSize::Fixed(_)) => {
            log::warn!("The microphone refused a larger capture buffer ({}); using the default", error);
            config.buffer_size = cpal::BufferSize::Default;
            asked = "system default (a larger one was refused)";
            build_stream(&device, &config, format, Feed::new(recording, channels, rate, limit))?
        }
        Err(error) => return Err(error),
    };
    stream.play().map_err(|e| e.to_string())?;
    let name = device.name().unwrap_or_else(|_| "unknown".into());
    Ok((stream, Microphone { name, format: format!("{format:?}"), channels, rate, buffer: asked }))
}

/// Play a short sound on the default output and wait for it to finish.
fn play(sound_48k: &[f32]) {
    if let Err(error) = try_play(sound_48k, None) {
        log::warn!("Could not play the chime: {}", error);
    }
}

/// Play a sound without making the caller wait. `started` hears when the
/// speaker has begun playing it.
fn play_alongside(sound_48k: Vec<f32>, started: Option<mpsc::Sender<()>>) {
    let spawned = std::thread::Builder::new().name("spoken-chime".into()).spawn(move || {
        if let Err(error) = try_play(&sound_48k, started) {
            log::warn!("Could not play the chime: {}", error);
        }
    });
    if let Err(error) = spawned {
        log::warn!("Could not start the chime thread: {}", error);
    }
}

fn try_play(sound_48k: &[f32], started: Option<mpsc::Sender<()>>) -> Result<(), String> {
    let device = cpal::default_host().default_output_device().ok_or("No speaker found")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let channels = config.channels().max(1) as usize;
    let rate = config.sample_rate().0;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();

    let samples = Arc::new(sound::resample_linear(sound_48k, sound::CHIME_RATE, rate));
    let millis = samples.len() as u64 * 1000 / rate.max(1) as u64;
    let position = Arc::new(AtomicUsize::new(0));
    let on_error = |error| log::warn!("Chime output error: {}", error);

    // Each output frame takes the next chime sample, repeated on every channel.
    fn fill<T: Copy>(out: &mut [T], channels: usize, samples: &[f32], position: &AtomicUsize, convert: impl Fn(f32) -> T) {
        for frame in out.chunks_mut(channels) {
            let index = position.fetch_add(1, Ordering::Relaxed);
            let value = convert(samples.get(index).copied().unwrap_or(0.0));
            frame.iter_mut().for_each(|slot| *slot = value);
        }
    }

    let (s, p) = (samples.clone(), position.clone());
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| fill(out, channels, &s, &p, |v| v),
            on_error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |out: &mut [i16], _: &cpal::OutputCallbackInfo| fill(out, channels, &s, &p, |v| (v * 32767.0) as i16),
            on_error,
            None,
        ),
        cpal::SampleFormat::I32 => device.build_output_stream(
            &config,
            move |out: &mut [i32], _: &cpal::OutputCallbackInfo| {
                fill(out, channels, &s, &p, |v| (v * 2_147_483_647.0) as i32)
            },
            on_error,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            &config,
            move |out: &mut [u16], _: &cpal::OutputCallbackInfo| {
                fill(out, channels, &s, &p, |v| ((v * 32767.0) + 32768.0) as u16)
            },
            on_error,
            None,
        ),
        other => return Err(format!("Unsupported speaker format: {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    if let Some(started) = started {
        let _ = started.send(());
    }
    std::thread::sleep(Duration::from_millis(millis + 90));
    Ok(())
}
