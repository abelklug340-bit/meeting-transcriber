//! Writes every chime as a WAV file: `cargo run -p spoken-input --example render_chimes -- <folder>`.
//! With `candidates` as a second argument it writes the creamy thock variations instead,
//! each as one file: the start sound, a pause, then the done sound.
use spoken_input::sound::{chime, creamy_thock_candidates, wav_bytes, CHIME_RATE, CHIME_STYLES};

fn main() {
    let folder = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    if std::env::args().nth(2).as_deref() == Some("candidates") {
        for (name, start, done) in creamy_thock_candidates() {
            // Twice over, so the pair is easy to judge on one play.
            let mut both = Vec::new();
            for _ in 0..2 {
                both.extend_from_slice(&start);
                both.extend(std::iter::repeat(0.0).take(CHIME_RATE as usize * 6 / 10));
                both.extend_from_slice(&done);
                both.extend(std::iter::repeat(0.0).take(CHIME_RATE as usize * 9 / 10));
            }
            let path = format!("{folder}/thock-{name}.wav");
            std::fs::write(&path, wav_bytes(&both, CHIME_RATE)).expect("write wav");
            println!("{path}");
        }
        return;
    }
    for (style, name) in CHIME_STYLES {
        for (start, label) in [(true, "start"), (false, "done")] {
            let path = format!("{folder}/{style}-{}-{label}.wav", name.to_lowercase().replace(' ', "-"));
            std::fs::write(&path, wav_bytes(&chime(style, start), CHIME_RATE)).expect("write wav");
            println!("{path}");
        }
    }
}
