//! Runs dictated text through the same rule-based clean-up the app uses.
//! One dictation per line on standard input, one cleaned line on output.
//!
//!     cargo run -q -p spoken-input --example clean < dictations.txt
//!
//! `eval/dictation/bench.py` uses this to score the rules.
use std::io::{self, BufRead, Write};

fn main() {
    let stdin = io::stdin();
    let mut out = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.unwrap_or_default();
        // " | " marks where a dictation was transcribed in separate pieces.
        let pieces: Vec<String> = line.split(" | ").map(str::to_string).collect();
        let line = spoken_input::text::join_pieces(&pieces, &[]);
        let cleaned = spoken_input::text::add_punctuation(&spoken_input::text::tidy(&line));
        let _ = writeln!(out, "{}", cleaned.replace('\n', "\\n"));
    }
}
