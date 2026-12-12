//! Chime synthesis and small audio helpers. Pure functions, no audio device.

use std::f32::consts::TAU;

/// Sample rate the chimes are generated at.
pub const CHIME_RATE: u32 = 48_000;
pub const CHIME_STYLES: [(u8, &str); 6] = [
    (6, "Soft pop"),
    (5, "Creamy thock"),
    (4, "Thock"),
    (1, "Glass"),
    (2, "Bubble"),
    (3, "Soft tap"),
];
/// The style used until the user picks another.
pub const DEFAULT_CHIME_STYLE: u8 = 6;

struct Note {
    start_hz: f32,
    end_hz: f32,
    offset_s: f32,
    length_s: f32,
    level: f32,
    /// Seconds for the note to fade to about a third; 0 means a smooth bell shape.
    decay_s: f32,
}

fn render(notes: &[Note]) -> Vec<f32> {
    let rate = CHIME_RATE as f32;
    let total_s = notes.iter().map(|n| n.offset_s + n.length_s).fold(0.0, f32::max);
    let mut out = vec![0.0f32; (total_s * rate) as usize];
    for note in notes {
        let first = (note.offset_s * rate) as usize;
        let count = (note.length_s * rate) as usize;
        let mut phase = 0.0f32;
        for i in 0..count {
            let t = i as f32 / rate;
            let progress = i as f32 / count as f32;
            let hz = note.start_hz + (note.end_hz - note.start_hz) * progress;
            phase += TAU * hz / rate;
            let envelope = if note.decay_s > 0.0 {
                (t / 0.006).min(1.0) * (-t / note.decay_s).exp()
            } else {
                (std::f32::consts::PI * progress).sin().powi(2)
            };
            // A little second harmonic keeps it from sounding like a test tone.
            let wave = phase.sin() + 0.18 * (2.0 * phase).sin();
            if let Some(sample) = out.get_mut(first + i) {
                *sample += wave * envelope * note.level;
            }
        }
    }
    // Fade the last few milliseconds so it never ends on a click.
    let fade = (0.008 * rate) as usize;
    let len = out.len();
    for i in 0..fade.min(len) {
        out[len - 1 - i] *= i as f32 / fade as f32;
    }
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        let gain = 0.28 / peak;
        out.iter_mut().for_each(|s| *s *= gain);
    }
    out
}

/// The shape of a "thock": a deep knock like a heavy keyboard switch. A low
/// body whose pitch drops quickly, a short woody overtone so it carries on
/// small speakers, and a few milliseconds of noise for the strike.
#[derive(Clone, Copy)]
struct Thock {
    body_hz: f32,
    knock_hz: f32,
    length_s: f32,
    /// Seconds to reach full level; longer is softer.
    attack_s: f32,
    body_decay: f32,
    /// How fast the pitch settles.
    drop_s: f32,
    knock_level: f32,
    knock_decay: f32,
    strike_level: f32,
    strike_smoothing: f32,
    overtone: f32,
}

/// The plain thock: crisp strike, clear overtone.
const PLAIN: Thock = Thock {
    body_hz: 230.0, knock_hz: 640.0, length_s: 0.13, attack_s: 0.0015, body_decay: 0.032, drop_s: 0.03,
    knock_level: 0.45, knock_decay: 0.011, strike_level: 0.5, strike_smoothing: 0.35, overtone: 0.3,
};
/// The creamy thock: a softer attack, far less strike and overtone, and a
/// slightly longer, mellower tail.
const CREAMY: Thock = Thock {
    body_hz: 205.0, knock_hz: 430.0, length_s: 0.17, attack_s: 0.004, body_decay: 0.046, drop_s: 0.045,
    knock_level: 0.16, knock_decay: 0.02, strike_level: 0.1, strike_smoothing: 0.1, overtone: 0.14,
};

impl Thock {
    /// The same sound at another pitch: the "done" sound is lower than the "start" one.
    fn at(self, body_hz: f32, knock_hz: f32) -> Self {
        Self { body_hz, knock_hz, ..self }
    }
}

/// Variations on the creamy thock to choose between by ear, as
/// (name, start sound, done sound). Written out by `examples/render_chimes.rs`.
pub fn creamy_thock_candidates() -> Vec<(&'static str, Vec<f32>, Vec<f32>)> {
    let deeper = Thock { body_decay: 0.055, length_s: 0.19, ..CREAMY };
    let rounder = Thock { attack_s: 0.007, strike_level: 0.03, knock_level: 0.08, overtone: 0.08, ..CREAMY };
    let fuller = Thock { body_decay: 0.065, length_s: 0.22, overtone: 0.2, knock_level: 0.18, ..CREAMY };
    let tighter = Thock {
        length_s: 0.12, attack_s: 0.003, body_decay: 0.03, drop_s: 0.03, knock_level: 0.2, knock_decay: 0.012,
        strike_level: 0.12, strike_smoothing: 0.15, ..CREAMY
    };
    let deep_round = Thock { body_decay: 0.055, length_s: 0.19, ..rounder };
    let pair = |shape: Thock, start: (f32, f32), done: (f32, f32)| {
        (thock(shape.at(start.0, start.1)), thock(shape.at(done.0, done.1)))
    };
    let normal = ((205.0, 430.0), (150.0, 330.0));
    let low = ((150.0, 320.0), (112.0, 250.0));
    [
        ("0-current", CREAMY, normal),
        ("1-deeper", deeper, low),
        ("2-rounder", rounder, normal),
        ("3-fuller", fuller, normal),
        ("4-tighter", tighter, normal),
        ("5-deep-and-round", deep_round, low),
    ]
    .into_iter()
    .map(|(name, shape, (start, done))| {
        let (a, b) = pair(shape, start, done);
        (name, a, b)
    })
    .collect()
}

fn thock(shape: Thock) -> Vec<f32> {
    let Thock {
        body_hz, knock_hz, length_s, attack_s, body_decay, drop_s, knock_level, knock_decay, strike_level,
        strike_smoothing, overtone,
    } = shape;
    let rate = CHIME_RATE as f32;
    let count = (length_s * rate) as usize;
    let mut out = Vec::with_capacity(count);
    let (mut body_phase, mut knock_phase) = (0.0f32, 0.0f32);
    let mut seed: u32 = 0x2545_F491;
    let mut smoothed = 0.0f32;
    for i in 0..count {
        let t = i as f32 / rate;
        let attack = (t / attack_s).min(1.0);
        // The pitch settles to about two thirds of where it started.
        let hz = body_hz * (0.65 + 0.35 * (-t / drop_s).exp());
        body_phase += TAU * hz / rate;
        knock_phase += TAU * knock_hz / rate;
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 8) as f32 / 8_388_608.0 - 1.0;
        smoothed += strike_smoothing * (noise - smoothed);
        let body = (body_phase.sin() + overtone * (2.0 * body_phase).sin()) * (-t / body_decay).exp();
        let knock = knock_phase.sin() * (-t / knock_decay).exp() * knock_level;
        let strike = smoothed * (-t / 0.004).exp() * strike_level;
        out.push((body + knock + strike) * attack);
    }
    let fade = (0.012 * rate) as usize;
    for i in 0..fade {
        out[count - 1 - i] *= i as f32 / fade as f32;
    }
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    out.iter_mut().for_each(|s| *s *= 0.28 / peak);
    out
}

/// A short, bubble-like pop: one pure tone that starts high and settles onto
/// its pitch within a few milliseconds, then dies away quickly.
fn pop(hz: f32) -> Vec<f32> {
    let rate = CHIME_RATE as f32;
    let count = (0.11 * rate) as usize;
    let mut out = Vec::with_capacity(count);
    let mut phase = 0.0f32;
    for i in 0..count {
        let t = i as f32 / rate;
        let glide = 1.0 + 0.7 * (-t / 0.012).exp();
        phase += TAU * hz * glide / rate;
        out.push(phase.sin() * (-t / 0.03).exp() * (t / 0.002).min(1.0));
    }
    let fade = (0.012 * rate) as usize;
    for i in 0..fade {
        out[count - 1 - i] *= i as f32 / fade as f32;
    }
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    out.iter_mut().for_each(|s| *s *= 0.28 / peak);
    out
}

fn pluck(hz: f32, offset_s: f32, length_s: f32, level: f32) -> Note {
    Note { start_hz: hz, end_hz: hz, offset_s, length_s, level, decay_s: length_s / 3.0 }
}

/// A short chime. `start` is the "listening" sound; otherwise the "done" sound.
pub fn chime(style: u8, start: bool) -> Vec<f32> {
    match (style, start) {
        // Soft pop: lower when the text lands.
        (6, true) => pop(520.0),
        (6, false) => pop(390.0),
        // Thock: a deep knock, a little higher to start and lower to finish.
        (4, true) => thock(PLAIN),
        (4, false) => thock(PLAIN.at(165.0, 480.0)),
        // Creamy thock: the same knock, rounder and softer.
        (5, true) => thock(CREAMY),
        (5, false) => thock(CREAMY.at(150.0, 330.0)),
        // Glass: two bell notes a fifth apart, rising to start and falling to finish.
        (1, true) => render(&[pluck(659.25, 0.0, 0.16, 1.0), pluck(987.77, 0.07, 0.22, 0.9)]),
        (1, false) => render(&[pluck(987.77, 0.0, 0.14, 0.8), pluck(659.25, 0.07, 0.22, 0.8)]),
        // Bubble: one note that slides up to start and down to finish.
        (2, true) => render(&[Note { start_hz: 440.0, end_hz: 880.0, offset_s: 0.0, length_s: 0.15, level: 1.0, decay_s: 0.0 }]),
        (2, false) => render(&[Note { start_hz: 784.0, end_hz: 392.0, offset_s: 0.0, length_s: 0.16, level: 0.9, decay_s: 0.0 }]),
        // Soft tap: two notes struck together, high to start and low to finish.
        (_, true) => render(&[pluck(1046.5, 0.0, 0.2, 1.0), pluck(1567.98, 0.0, 0.2, 0.6)]),
        (_, false) => render(&[pluck(783.99, 0.0, 0.2, 1.0), pluck(523.25, 0.0, 0.2, 0.7)]),
    }
}

/// Straight-line resampling. Good enough for a chime.
pub fn resample_linear(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if from_rate == to_rate || input.is_empty() || from_rate == 0 || to_rate == 0 {
        return input.to_vec();
    }
    let ratio = from_rate as f64 / to_rate as f64;
    let out_len = (input.len() as f64 / ratio) as usize;
    (0..out_len)
        .map(|i| {
            let position = i as f64 * ratio;
            let index = position as usize;
            let fraction = (position - index as f64) as f32;
            let a = input[index.min(input.len() - 1)];
            let b = input[(index + 1).min(input.len() - 1)];
            a + (b - a) * fraction
        })
        .collect()
}

/// Split long speech into pieces of at most `max_s` seconds, cutting at the
/// quietest moment in the last `search_s` seconds of each piece so words are
/// not cut in half.
pub fn split_at_quiet(samples: &[f32], rate: u32, max_s: f32, search_s: f32) -> Vec<Vec<f32>> {
    let max = (max_s * rate as f32) as usize;
    let search = ((search_s * rate as f32) as usize).min(max / 2);
    let frame = (rate as usize / 50).max(1); // 20 ms
    let mut pieces = Vec::new();
    let mut start = 0usize;
    while max > 0 && samples.len() - start > max {
        let window_start = start + max - search;
        let window_end = start + max;
        let mut best_at = window_end;
        let mut best_energy = f32::MAX;
        let mut at = window_start;
        while at + frame <= window_end {
            let energy: f32 = samples[at..at + frame].iter().map(|s| s * s).sum();
            if energy < best_energy {
                best_energy = energy;
                best_at = at + frame / 2;
            }
            at += frame;
        }
        pieces.push(samples[start..best_at].to_vec());
        start = best_at;
    }
    if samples.len() > start {
        pieces.push(samples[start..].to_vec());
    }
    pieces
}

/// How many samples to keep so that silence after the last word is dropped.
/// Keeps 0.25 s after the last loud moment. Audio with no clear speech is
/// kept whole, so quiet talkers are never cut.
pub fn trim_trailing_quiet(samples: &[f32], rate: u32) -> usize {
    let frame = (rate as usize / 50).max(1); // 20 ms
    let levels: Vec<f32> = samples
        .chunks_exact(frame)
        .map(|chunk| (chunk.iter().map(|s| s * s).sum::<f32>() / frame as f32).sqrt())
        .collect();
    if levels.is_empty() {
        return samples.len();
    }
    let mut sorted = levels.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let loud = sorted[sorted.len() * 9 / 10];
    let quiet = (loud * 0.15).max(0.002);
    match levels.iter().rposition(|level| *level >= quiet) {
        Some(last) => (((last + 1) * frame) + rate as usize / 4).min(samples.len()),
        None => samples.len(),
    }
}

/// Where speech that is still being recorded can be cut so the first part is
/// transcribed while the speaker carries on. Returns a sample index in the
/// middle of the latest real pause (at least 0.3 s of quiet) that comes after
/// `min_s` seconds. With no pause in `max_s` seconds, cuts at the quietest
/// moment of the last four seconds instead. `None` means wait for more audio.
pub fn pause_cut(samples: &[f32], rate: u32, min_s: f32, max_s: f32) -> Option<usize> {
    let frame = (rate as usize / 50).max(1); // 20 ms
    let first = ((min_s * rate as f32) as usize) / frame;
    let levels: Vec<f32> = samples
        .chunks_exact(frame)
        .map(|chunk| (chunk.iter().map(|s| s * s).sum::<f32>() / frame as f32).sqrt())
        .collect();
    if levels.len() <= first {
        return None;
    }
    let mut sorted = levels.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let loud = sorted[sorted.len() * 9 / 10];
    let quiet = (loud * 0.15).max(0.002);
    const PAUSE_FRAMES: usize = 15;

    let mut run_end = levels.len();
    while run_end > first {
        if levels[run_end - 1] >= quiet {
            run_end -= 1;
            continue;
        }
        let mut run_start = run_end - 1;
        while run_start > first && levels[run_start - 1] < quiet {
            run_start -= 1;
        }
        if run_end - run_start >= PAUSE_FRAMES {
            return Some((run_start + run_end) / 2 * frame);
        }
        run_end = run_start;
    }

    if (samples.len() as f32) < max_s * rate as f32 {
        return None;
    }
    let search_from = levels.len().saturating_sub(200).max(first);
    let quietest = (search_from..levels.len()).min_by(|a, b| levels[*a].total_cmp(&levels[*b]))?;
    Some(quietest * frame + frame / 2)
}

/// How loud a stretch of microphone audio is, from 0 (silence) to 1 (a raised
/// voice). Follows loudness the way the ear does, so quiet speech still shows.
pub fn voice_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mean_square = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    if !mean_square.is_finite() || mean_square <= 0.0 {
        return 0.0;
    }
    let decibels = 10.0 * mean_square.log10();
    // Room noise sits near -55 dB; a clear voice near the microphone around -15 dB.
    ((decibels + 52.0) / 38.0).clamp(0.0, 1.0)
}

/// A 16-bit mono WAV file, for previews.
pub fn wav_bytes(samples: &[f32], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_level_tracks_loudness() {
        let tone = |amplitude: f32| -> Vec<f32> {
            (0..3200).map(|i| amplitude * (i as f32 * 0.2).sin()).collect()
        };
        assert_eq!(voice_level(&[]), 0.0);
        assert_eq!(voice_level(&vec![0.0; 3200]), 0.0);
        assert_eq!(voice_level(&tone(0.001)), 0.0, "room noise shows nothing");
        let (quiet, normal, loud) = (voice_level(&tone(0.02)), voice_level(&tone(0.1)), voice_level(&tone(0.5)));
        assert!(quiet > 0.1 && quiet < normal && normal < loud, "{quiet} {normal} {loud}");
        assert!(normal > 0.5 && loud <= 1.0);
        assert_eq!(voice_level(&tone(4.0)), 1.0);
        assert_eq!(voice_level(&[f32::NAN, 0.5]), 0.0);
    }

    #[test]
    fn chimes_are_short_quiet_and_click_free() {
        for (style, _) in CHIME_STYLES {
            for start in [true, false] {
                let sound = chime(style, start);
                let seconds = sound.len() as f32 / CHIME_RATE as f32;
                assert!(seconds > 0.1 && seconds < 0.35, "style {style} lasts {seconds}s");
                let peak = sound.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(peak > 0.2 && peak <= 0.2801, "style {style} peak {peak}");
                assert!(sound[0].abs() < 0.02 && sound[sound.len() - 1].abs() < 0.02);
                assert!(sound.iter().all(|s| s.is_finite()));
            }
            assert_ne!(chime(style, true), chime(style, false));
        }
    }

    #[test]
    fn every_thock_candidate_is_short_quiet_and_click_free() {
        let candidates = creamy_thock_candidates();
        assert_eq!(candidates.len(), 6);
        assert_eq!(candidates[0].1, chime(5, true), "candidate 0 is the sound in use");
        for (name, start, done) in &candidates {
            for sound in [start, done] {
                let seconds = sound.len() as f32 / CHIME_RATE as f32;
                assert!(seconds > 0.1 && seconds < 0.35, "{name} lasts {seconds}s");
                let peak = sound.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(peak > 0.2 && peak <= 0.2801, "{name} peak {peak}");
                assert!(sound[0].abs() < 0.02 && sound[sound.len() - 1].abs() < 0.02 && sound.iter().all(|s| s.is_finite()));
            }
        }
    }

    #[test]
    fn resample_changes_length_in_proportion() {
        let input: Vec<f32> = (0..4800).map(|i| (i as f32 / 10.0).sin()).collect();
        assert_eq!(resample_linear(&input, 48_000, 16_000).len(), 1600);
        assert_eq!(resample_linear(&input, 48_000, 96_000).len(), 9600);
        assert_eq!(resample_linear(&input, 48_000, 48_000), input);
        assert!(resample_linear(&[], 48_000, 16_000).is_empty());
    }

    #[test]
    fn short_speech_is_not_split() {
        let samples = vec![0.1f32; 16_000 * 5];
        let pieces = split_at_quiet(&samples, 16_000, 25.0, 4.0);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].len(), samples.len());
    }

    #[test]
    fn long_speech_is_cut_in_the_pause() {
        let rate = 16_000usize;
        let mut samples = vec![0.5f32; rate * 60];
        // a pause from 23.0 s to 23.5 s
        for sample in &mut samples[rate * 23..rate * 23 + rate / 2] {
            *sample = 0.0;
        }
        let pieces = split_at_quiet(&samples, rate as u32, 25.0, 4.0);
        assert_eq!(pieces.iter().map(|p| p.len()).sum::<usize>(), samples.len());
        assert!(pieces.iter().all(|p| p.len() <= rate * 25));
        let first_cut = pieces[0].len();
        assert!(first_cut >= rate * 23 && first_cut <= rate * 23 + rate / 2, "cut at {first_cut}");
    }

    /// `spans` are (seconds, speaking?) in order.
    fn talk(spans: &[(f32, bool)]) -> Vec<f32> {
        let mut out = Vec::new();
        for (seconds, speaking) in spans {
            let count = (seconds * 16_000.0) as usize;
            let from = out.len();
            out.extend((0..count).map(|i| {
                let t = (from + i) as f32 / 16_000.0;
                if *speaking { 0.2 * (TAU * 180.0 * t).sin() } else { 0.0005 * (TAU * 50.0 * t).sin() }
            }));
        }
        out
    }

    #[test]
    fn trailing_quiet_is_dropped_but_speech_is_kept() {
        let audio = talk(&[(2.0, true), (3.0, false)]);
        let kept = trim_trailing_quiet(&audio, 16_000) as f32 / 16_000.0;
        assert!((2.2..=2.3).contains(&kept), "kept {kept}");
        // Nothing to trim when the speaker talks to the end.
        let audio = talk(&[(0.5, false), (2.0, true)]);
        assert_eq!(trim_trailing_quiet(&audio, 16_000), audio.len());
        // Silence only: kept whole.
        let audio = talk(&[(1.0, false)]);
        assert_eq!(trim_trailing_quiet(&audio, 16_000), audio.len());
    }

    #[test]
    fn pause_cut_waits_for_enough_speech_and_a_real_pause() {
        // Too little audio, and a pause that comes too early.
        assert_eq!(pause_cut(&talk(&[(2.0, true), (0.5, false), (1.0, true)]), 16_000, 5.0, 20.0), None);
        // Enough audio but no pause yet.
        assert_eq!(pause_cut(&talk(&[(9.0, true)]), 16_000, 5.0, 20.0), None);
        // A breath of 0.1 s is not a pause.
        assert_eq!(pause_cut(&talk(&[(6.0, true), (0.1, false), (2.0, true)]), 16_000, 5.0, 20.0), None);
    }

    #[test]
    fn pause_cut_lands_inside_the_latest_pause() {
        let audio = talk(&[(6.0, true), (0.5, false), (3.0, true), (0.6, false), (1.0, true)]);
        let cut = pause_cut(&audio, 16_000, 5.0, 20.0).unwrap() as f32 / 16_000.0;
        assert!(cut > 9.5 && cut < 10.1, "cut at {cut}s");
        // Still speaking after the pause: the cut stays in the pause.
        let cut = pause_cut(&talk(&[(6.0, true), (0.5, false), (3.0, true)]), 16_000, 5.0, 20.0).unwrap();
        let cut = cut as f32 / 16_000.0;
        assert!(cut > 6.0 && cut < 6.5, "cut at {cut}s");
    }

    #[test]
    fn pause_cut_is_forced_after_a_long_unbroken_stretch() {
        let cut = pause_cut(&talk(&[(21.0, true)]), 16_000, 5.0, 20.0).unwrap() as f32 / 16_000.0;
        assert!(cut > 17.0 && cut <= 21.0, "cut at {cut}s");
    }

    #[test]
    fn wav_header_is_well_formed() {
        let bytes = wav_bytes(&[0.0, 0.5, -0.5], 48_000);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(bytes.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 6);
    }
}
