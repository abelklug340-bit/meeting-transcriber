//! Notices when another application starts using the microphone, which is
//! what a call starting looks like, and offers to record it. It only ever
//! asks: recording starts when the user says so and confirms consent.

use crate::{dictation, hotkeys, overlay};
use once_cell::sync::Lazy;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

const POLL: Duration = Duration::from_secs(2);
/// After we use the microphone ourselves, ignore changes for this long.
const QUIET_AFTER_OWN_USE: Duration = Duration::from_secs(5);
const PROMPT_SECONDS: u64 = 25;

/// The application the open prompt is about, if a prompt is open.
static PROMPT: Lazy<Mutex<Option<String>>> = Lazy::new(|| Mutex::new(None));

fn open_prompt() -> Option<String> {
    PROMPT.lock().ok().and_then(|p| p.clone())
}

fn set_prompt(value: Option<String>) {
    if let Ok(mut prompt) = PROMPT.lock() {
        *prompt = value;
    }
}

pub fn start(app: AppHandle) {
    let spawned = std::thread::Builder::new().name("spoken-call-detect".into()).spawn(move || {
        let mut previous: BTreeSet<String> = BTreeSet::new();
        let mut quiet_until = Instant::now();
        let mut prompt_generation = 0u64;
        let mut prompt_shown_at = Instant::now();
        // Apps already on the microphone when SpOken starts are not a new call.
        let mut first_look = true;
        loop {
            std::thread::sleep(POLL);
            let settings = hotkeys::settings();
            if !settings.call_detect {
                previous.clear();
                continue;
            }
            let Some(users) = spoken_input::mic_users() else { continue };
            let users: BTreeSet<String> =
                users.into_iter().filter(|name| !settings.ignored_apps.iter().any(|a| a == name)).collect();

            // While SpOken itself is recording or dictating, just keep track.
            let busy = dictation::is_active() || tauri::async_runtime::block_on(crate::is_recording());
            if busy {
                quiet_until = Instant::now() + QUIET_AFTER_OWN_USE;
            }
            if busy || first_look || Instant::now() < quiet_until {
                first_look = false;
                previous = users;
                continue;
            }

            if let Some(source) = open_prompt() {
                let expired = prompt_shown_at.elapsed().as_secs() >= PROMPT_SECONDS;
                if expired || !users.contains(&source) {
                    set_prompt(None);
                    overlay::hide_later(&app, prompt_generation, 0);
                }
            } else if let Some(newcomer) = users.iter().find(|name| !previous.contains(*name)) {
                set_prompt(Some(newcomer.clone()));
                prompt_shown_at = Instant::now();
                prompt_generation = overlay::show_prompt(&app, newcomer, cfg!(windows));
            }
            previous = users;
        }
    });
    if let Err(error) = spawned {
        log::error!("Could not start call detection: {}", error);
    }
}

/// The user's answer to the prompt: "start", "dismiss" or "never".
#[tauri::command]
pub fn call_prompt_answer(app: AppHandle, answer: String) {
    let source = open_prompt();
    set_prompt(None);
    overlay::hide(&app);
    match answer.as_str() {
        "start" => hotkeys::toggle_recording(&app),
        "never" => {
            if let Some(source) = source {
                hotkeys::ignore_app(&app, &source);
            }
        }
        _ => {}
    }
}
