//! Writes every chime as a WAV file: `cargo run -p spoken-input --example render_chimes -- <folder>`.
use spoken_input::sound::{chime, wav_bytes, CHIME_RATE, CHIME_STYLES};

fn main() {
    let folder = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    for (style, name) in CHIME_STYLES {
        for (start, label) in [(true, "start"), (false, "done")] {
            let path = format!("{folder}/{style}-{}-{label}.wav", name.to_lowercase().replace(' ', "-"));
            std::fs::write(&path, wav_bytes(&chime(style, start), CHIME_RATE)).expect("write wav");
            println!("{path}");
        }
    }
}
