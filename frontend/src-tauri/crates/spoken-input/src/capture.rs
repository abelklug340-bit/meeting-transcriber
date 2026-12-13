//! One dictation's microphone audio, as it arrives.
//!
//! [`Tap`] lives inside the audio thread. It mixes each packet down to one
//! channel and hands the result over without ever waiting: if another part
//! of the app is reading the recording at that moment, the audio simply
//! waits in the tap until the next packet. An audio thread that waits loses
//! audio, and lost slivers of audio are what clip a word's ending.
//!
//! It also measures what arrived ([`Facts`]), so that when a dictation comes
//! out wrong there is something to look at besides the words: was audio
//! missing, was the microphone too quiet or too loud, did mixing its
//! channels cancel sound.

use std::sync::Mutex;

/// A packet that starts later than this after the one before it ended means
/// audio is missing between them. Smaller differences are timing jitter.
const GAP_TOLERANCE_NS: i128 = 6_000_000;
/// A "gap" longer than this means the packet times cannot be trusted.
const ABSURD_GAP_NS: i128 = 5_000_000_000;
/// Only the first few gaps are listed one by one.
const GAPS_LISTED: usize = 12;
/// At or above this a sample counts as clipped.
const FULL_SCALE: f32 = 0.999;
/// Loudness is counted in slices this many to the second, in whole decibels
/// from this floor up to full scale.
const SLICES_PER_SECOND: u32 = 50;
const LOUDNESS_FLOOR_DB: f32 = -120.0;
const LOUDNESS_STEPS: usize = 121;

/// What the microphone delivered during one dictation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub channels: usize,
    pub rate: u32,
    /// Frames delivered while listening.
    pub frames: u64,
    pub peak: f32,
    /// Frames in which some channel was at full scale.
    pub clipped: u64,
    /// Sum of squares for each channel, and for the single channel the app works with.
    pub energy: Vec<f64>,
    pub mixed_energy: f64,
    /// The same for the change from one sample to the next, which weighs the
    /// high frequencies that carry consonants.
    pub sharp: Vec<f64>,
    pub mixed_sharp: f64,
    /// How many 20 ms slices were at each loudness, one count per decibel
    /// from -120 up to 0.
    pub loudness: Vec<u32>,
    /// Whether the system said when each packet was captured.
    pub timed: bool,
    pub gap_count: u32,
    pub missing_ms: f32,
    /// The first few gaps: seconds into the recording, milliseconds missing.
    pub gaps: Vec<(f32, f32)>,
    /// How far the audio received lags the device's own clock at the last
    /// packet, in milliseconds. Roughly the audio missing in all.
    pub behind_ms: f32,
}

fn decibels(mean_square: f64) -> f32 {
    if mean_square <= 1e-12 {
        -120.0
    } else {
        (10.0 * mean_square.log10()) as f32
    }
}

impl Facts {
    fn new(channels: usize, rate: u32) -> Self {
        Self {
            channels,
            rate,
            energy: vec![0.0; channels],
            sharp: vec![0.0; channels],
            loudness: vec![0; LOUDNESS_STEPS],
            ..Default::default()
        }
    }

    pub fn seconds(&self) -> f32 {
        self.frames as f32 / self.rate.max(1) as f32
    }

    /// Typical loudness of the single channel the app works with, in dB
    /// below full scale. Includes the pauses, so speech itself is louder.
    pub fn level_db(&self) -> f32 {
        decibels(self.mixed_energy / self.frames.max(1) as f64)
    }

    pub fn channel_db(&self) -> Vec<f32> {
        self.energy.iter().map(|e| decibels(e / self.frames.max(1) as f64)).collect()
    }

    /// How much quieter the single channel is than the loudest channel on
    /// its own: overall, and in the high frequencies. Near zero when the
    /// channels agree. A large second number means mixing cancels consonants.
    pub fn mixing_loss_db(&self) -> (f32, f32) {
        let loss = |each: &[f64], mixed: f64| {
            let loudest = each.iter().cloned().fold(0.0f64, f64::max);
            if loudest <= 1e-12 {
                0.0
            } else {
                (decibels(loudest) - decibels(mixed)).max(0.0)
            }
        };
        (loss(&self.energy, self.mixed_energy), loss(&self.sharp, self.mixed_sharp))
    }

    pub fn clipped_share(&self) -> f32 {
        self.clipped as f32 / self.frames.max(1) as f32
    }

    /// Roughly the room and the voice: the loudness of the quietest tenth and
    /// of the loudest tenth of the audio, in dB below full scale. `None` for
    /// less than a second of audio. A voice close to the background is hard
    /// to hear, and word endings are the first thing to go.
    pub fn background_and_voice_db(&self) -> Option<(f32, f32)> {
        let total: u64 = self.loudness.iter().map(|count| *count as u64).sum();
        if total < SLICES_PER_SECOND as u64 {
            return None;
        }
        let at = |share: f64| {
            let wanted = (total as f64 * share).ceil().max(1.0) as u64;
            let mut seen = 0u64;
            for (step, count) in self.loudness.iter().enumerate() {
                seen += *count as u64;
                if seen >= wanted {
                    return LOUDNESS_FLOOR_DB + step as f32;
                }
            }
            0.0
        };
        Some((at(0.10), at(0.90)))
    }

    /// Plain lines for a report or the kept-audio notes.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("captured: {:.1} s, {} channel(s) at {} Hz", self.seconds(), self.channels, self.rate),
            format!("level: {:.0} dB typical, peak {:.2}", self.level_db(), self.peak),
        ];
        lines.push(if self.clipped == 0 {
            "clipping: none".to_string()
        } else {
            format!("clipping: {:.2}% of the audio is at full scale", self.clipped_share() * 100.0)
        });
        if let Some((background, voice)) = self.background_and_voice_db() {
            lines.push(format!(
                "voice: about {:.0} dB, background about {:.0} dB ({:.0} dB apart)",
                voice,
                background,
                voice - background
            ));
        }
        if self.channels > 1 {
            let each: Vec<String> =
                self.channel_db().iter().enumerate().map(|(i, db)| format!("{} at {:.0} dB", i + 1, db)).collect();
            let (overall, high) = self.mixing_loss_db();
            lines.push(format!(
                "channels: {}; mixed to one it is {:.1} dB quieter overall, {:.1} dB quieter in the high sounds",
                each.join(", "),
                overall,
                high
            ));
        }
        lines.push(if !self.timed {
            "missing audio: not checked (this system gave no usable packet times)".to_string()
        } else if self.gap_count == 0 {
            format!("missing audio: none ({:.0} ms behind the device clock at the end)", self.behind_ms)
        } else {
            let listed: Vec<String> = self.gaps.iter().map(|(at, ms)| format!("{:.1} s ({:.0} ms)", at, ms)).collect();
            let more = if self.gap_count as usize > self.gaps.len() { ", ..." } else { "" };
            format!(
                "missing audio: {} gap(s), {:.0} ms in all, at {}{} ({:.0} ms behind the device clock at the end)",
                self.gap_count,
                self.missing_ms,
                listed.join(", "),
                more,
                self.behind_ms
            )
        });
        lines
    }

    /// One plain sentence when something about the audio looks wrong, most
    /// serious first. `None` when nothing does.
    pub fn warning(&self) -> Option<String> {
        if self.timed && self.gap_count > 0 && self.missing_ms >= 8.0 {
            let times = if self.gap_count == 1 { "once".to_string() } else { format!("{} times", self.gap_count) };
            return Some(format!("Audio went missing {} while you spoke ({:.0} ms in all)", times, self.missing_ms));
        }
        if self.clipped_share() > 0.002 {
            return Some(format!(
                "The microphone is too loud: {:.1}% of the audio is clipped",
                self.clipped_share() * 100.0
            ));
        }
        // Before "quiet": when the channels cancel each other, that is why it is quiet.
        let (_, high) = self.mixing_loss_db();
        if self.channels > 1 && high >= 3.0 {
            return Some(format!(
                "Mixing this microphone's {} channels loses {:.0} dB of the high sounds",
                self.channels, high
            ));
        }
        if self.frames >= self.rate as u64 && self.level_db() < -50.0 {
            return Some(format!("The microphone is very quiet ({:.0} dB)", self.level_db()));
        }
        if let Some((background, voice)) = self.background_and_voice_db() {
            if voice - background < 15.0 {
                return Some(format!(
                    "Your voice is only {:.0} dB above the background noise",
                    (voice - background).max(0.0)
                ));
            }
        }
        None
    }
}

/// Lives in the audio thread for one dictation.
pub struct Tap {
    channels: usize,
    /// Most frames kept; anything past it is dropped.
    limit: usize,
    kept: usize,
    /// Single-channel audio not yet handed over.
    mono: Vec<f32>,
    /// Audio exactly as delivered, not yet handed over. `None` unless asked for.
    raw: Option<Vec<f32>>,
    facts: Facts,
    last: Vec<f32>,
    last_mixed: f32,
    /// The 20 ms slice being measured: its energy so far and its frames.
    slice_energy: f64,
    slice_frames: u32,
    slice_length: u32,
    /// Packet times are checked until one turns out to be unusable.
    trusted: bool,
    first_at: Option<u64>,
    /// When the packet before this one was captured, and how many frames it held.
    previous: Option<(u64, u64)>,
}

impl Tap {
    pub fn new(channels: usize, rate: u32, limit_frames: usize, keep_raw: bool) -> Self {
        let channels = channels.max(1);
        let second = rate.max(1) as usize;
        Self {
            channels,
            limit: limit_frames,
            kept: 0,
            mono: Vec::with_capacity(second),
            raw: keep_raw.then(|| Vec::with_capacity(second * channels)),
            facts: Facts::new(channels, rate),
            last: vec![0.0; channels],
            last_mixed: 0.0,
            slice_energy: 0.0,
            slice_frames: 0,
            slice_length: (rate / SLICES_PER_SECOND).max(1),
            trusted: true,
            first_at: None,
            previous: None,
        }
    }

    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// One packet from the microphone, channels interleaved. `at_ns` is when
    /// its first frame was captured, counted from any fixed moment, when the
    /// system says.
    pub fn packet(&mut self, samples: impl Iterator<Item = f32>, at_ns: Option<u64>) {
        let before = self.facts.frames;
        let rate = self.facts.rate.max(1) as i128;
        if self.trusted {
            match at_ns {
                Some(at) => {
                    let mut usable = true;
                    if let Some((previous_at, previous_frames)) = self.previous {
                        let expected = previous_at as i128 + previous_frames as i128 * 1_000_000_000 / rate;
                        let late = at as i128 - expected;
                        if late > ABSURD_GAP_NS || late < -ABSURD_GAP_NS {
                            usable = false;
                        } else if late > GAP_TOLERANCE_NS {
                            let ms = late as f32 / 1e6;
                            self.facts.gap_count += 1;
                            self.facts.missing_ms += ms;
                            if self.facts.gaps.len() < GAPS_LISTED {
                                self.facts.gaps.push((before as f32 / rate as f32, ms));
                            }
                        }
                    }
                    if usable {
                        let first = *self.first_at.get_or_insert(at);
                        let behind = at as i128 - first as i128 - before as i128 * 1_000_000_000 / rate;
                        self.facts.behind_ms = behind as f32 / 1e6;
                        self.facts.timed = true;
                    } else {
                        self.distrust();
                    }
                }
                None => self.distrust(),
            }
        }

        let mut channel = 0;
        let mut sum = 0.0f32;
        let mut hot = false;
        for sample in samples {
            let sample = if sample.is_finite() { sample } else { 0.0 };
            self.facts.energy[channel] += sample as f64 * sample as f64;
            let change = sample - self.last[channel];
            self.facts.sharp[channel] += change as f64 * change as f64;
            self.last[channel] = sample;
            let size = sample.abs();
            if size > self.facts.peak {
                self.facts.peak = size;
            }
            hot |= size >= FULL_SCALE;
            sum += sample;
            if self.kept < self.limit {
                if let Some(raw) = self.raw.as_mut() {
                    raw.push(sample);
                }
            }
            channel += 1;
            if channel == self.channels {
                let mixed = sum / self.channels as f32;
                self.facts.mixed_energy += mixed as f64 * mixed as f64;
                let change = mixed - self.last_mixed;
                self.facts.mixed_sharp += change as f64 * change as f64;
                self.last_mixed = mixed;
                self.slice_energy += mixed as f64 * mixed as f64;
                self.slice_frames += 1;
                if self.slice_frames == self.slice_length {
                    let level = decibels(self.slice_energy / self.slice_length as f64);
                    let step = (level - LOUDNESS_FLOOR_DB).round().clamp(0.0, (LOUDNESS_STEPS - 1) as f32) as usize;
                    if let Some(count) = self.facts.loudness.get_mut(step) {
                        *count += 1;
                    }
                    self.slice_energy = 0.0;
                    self.slice_frames = 0;
                }
                if self.kept < self.limit {
                    self.mono.push(mixed);
                    self.kept += 1;
                }
                self.facts.frames += 1;
                self.facts.clipped += hot as u64;
                channel = 0;
                sum = 0.0;
                hot = false;
            }
        }
        if self.trusted {
            if let Some(at) = at_ns {
                self.previous = Some((at, self.facts.frames - before));
            }
        }
    }

    /// Stop claiming anything about missing audio: the packet times are not usable.
    fn distrust(&mut self) {
        self.trusted = false;
        self.previous = None;
        self.facts.timed = false;
        self.facts.gap_count = 0;
        self.facts.missing_ms = 0.0;
        self.facts.gaps.clear();
        self.facts.behind_ms = 0.0;
    }

    /// Move what has arrived into the shared recording, if nobody else is
    /// using it right now. Never waits; what cannot be moved stays for the
    /// next call, so nothing is lost.
    pub fn hand_over(&mut self, mono: &Mutex<Vec<f32>>, raw: Option<&Mutex<Vec<f32>>>, facts: &Mutex<Facts>) {
        if !self.mono.is_empty() {
            if let Ok(mut shared) = mono.try_lock() {
                shared.extend_from_slice(&self.mono);
                self.mono.clear();
            }
        }
        if let (Some(waiting), Some(raw)) = (self.raw.as_mut(), raw) {
            if !waiting.is_empty() {
                if let Ok(mut shared) = raw.try_lock() {
                    shared.extend_from_slice(waiting);
                    waiting.clear();
                }
            }
        }
        if let Ok(mut shared) = facts.try_lock() {
            shared.clone_from(&self.facts);
        }
    }

    /// Move everything that is left, waiting if it has to. For the moment the
    /// microphone closes, when nothing more will arrive and waiting costs nothing.
    pub fn finish(&mut self, mono: &Mutex<Vec<f32>>, raw: Option<&Mutex<Vec<f32>>>, facts: &Mutex<Facts>) {
        if let Ok(mut shared) = mono.lock() {
            shared.extend_from_slice(&self.mono);
            self.mono.clear();
        }
        if let (Some(waiting), Some(raw)) = (self.raw.as_mut(), raw) {
            if let Ok(mut shared) = raw.lock() {
                shared.extend_from_slice(waiting);
                waiting.clear();
            }
        }
        if let Ok(mut shared) = facts.lock() {
            shared.clone_from(&self.facts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    /// Ten milliseconds, the usual packet.
    const PACKET: usize = 480;

    fn tone(frames: usize, hertz: f32, from_frame: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| (2.0 * std::f32::consts::PI * hertz * (from_frame + i) as f32 / RATE as f32).sin() * 0.25)
            .collect()
    }

    fn shared() -> (Mutex<Vec<f32>>, Mutex<Vec<f32>>, Mutex<Facts>) {
        (Mutex::new(Vec::new()), Mutex::new(Vec::new()), Mutex::new(Facts::default()))
    }

    #[test]
    fn one_channel_passes_through_unchanged() {
        let mut tap = Tap::new(1, RATE, 10_000, false);
        let (mono, _, facts) = shared();
        let packet = tone(PACKET, 440.0, 0);
        tap.packet(packet.iter().copied(), None);
        tap.hand_over(&mono, None, &facts);
        assert_eq!(*mono.lock().unwrap(), packet);
        assert_eq!(facts.lock().unwrap().frames, PACKET as u64);
    }

    #[test]
    fn two_channels_are_averaged_and_the_raw_audio_is_kept_when_asked() {
        let mut tap = Tap::new(2, RATE, 10_000, true);
        let (mono, raw, facts) = shared();
        tap.packet([0.2, 0.4, -0.6, 0.2].into_iter(), None);
        tap.hand_over(&mono, Some(&raw), &facts);
        let mixed = mono.lock().unwrap().clone();
        assert!((mixed[0] - 0.3).abs() < 1e-6 && (mixed[1] + 0.2).abs() < 1e-6);
        assert_eq!(*raw.lock().unwrap(), vec![0.2, 0.4, -0.6, 0.2]);
    }

    #[test]
    fn nothing_is_lost_while_the_recording_is_in_use_elsewhere() {
        let mut tap = Tap::new(1, RATE, 100_000, true);
        let (mono, raw, facts) = shared();
        {
            // Another thread is reading the recording: the tap must not wait.
            let _reader = mono.lock().unwrap();
            let _raw_reader = raw.lock().unwrap();
            tap.packet(tone(PACKET, 300.0, 0).into_iter(), None);
            tap.hand_over(&mono, Some(&raw), &facts);
        }
        assert!(mono.lock().unwrap().is_empty());
        tap.packet(tone(PACKET, 300.0, PACKET).into_iter(), None);
        tap.hand_over(&mono, Some(&raw), &facts);
        assert_eq!(*mono.lock().unwrap(), tone(2 * PACKET, 300.0, 0));
        assert_eq!(raw.lock().unwrap().len(), 2 * PACKET);
        assert_eq!(facts.lock().unwrap().frames, 2 * PACKET as u64);
    }

    #[test]
    fn closing_the_microphone_hands_over_what_was_still_waiting() {
        let mut tap = Tap::new(1, RATE, 100_000, true);
        let (mono, raw, facts) = shared();
        {
            let _reader = mono.lock().unwrap();
            let _raw_reader = raw.lock().unwrap();
            let _facts_reader = facts.lock().unwrap();
            tap.packet(tone(PACKET, 300.0, 0).into_iter(), None);
            tap.hand_over(&mono, Some(&raw), &facts);
        }
        assert!(mono.lock().unwrap().is_empty() && facts.lock().unwrap().frames == 0);
        tap.finish(&mono, Some(&raw), &facts);
        assert_eq!(*mono.lock().unwrap(), tone(PACKET, 300.0, 0));
        assert_eq!(raw.lock().unwrap().len(), PACKET);
        assert_eq!(facts.lock().unwrap().frames, PACKET as u64);
        // A second call adds nothing twice.
        tap.finish(&mono, Some(&raw), &facts);
        assert_eq!(mono.lock().unwrap().len(), PACKET);
    }

    /// Two seconds of a voice-like tone at `voice` loudness (peak), with
    /// pauses of `room` loudness between its bursts.
    fn speech(voice: f32, room: f32) -> Facts {
        let mut tap = Tap::new(1, RATE, usize::MAX, false);
        for n in 0..200usize {
            // 300 ms of voice, then 200 ms of room, over and over.
            let level = if (n * 10) % 500 < 300 { voice } else { room };
            tap.packet(tone(PACKET, 500.0, n * PACKET).into_iter().map(|s| s * 4.0 * level), None);
        }
        tap.facts().clone()
    }

    #[test]
    fn a_clear_voice_stands_well_above_the_room() {
        let facts = speech(0.1, 0.0005);
        let (background, voice) = facts.background_and_voice_db().unwrap();
        // A sine of peak 0.1 is about -23 dB; one of peak 0.0005 about -69 dB.
        assert!((voice + 23.0).abs() <= 1.0, "{voice}");
        assert!((background + 69.0).abs() <= 1.0, "{background}");
        assert!(facts.warning().is_none(), "{:?}", facts.warning());
        assert!(facts.lines().iter().any(|l| l.starts_with("voice: about -23 dB, background about -69 dB (46 dB apart)")), "{:?}", facts.lines());
    }

    #[test]
    fn a_voice_close_to_the_background_is_flagged() {
        let facts = speech(0.02, 0.008);
        let (background, voice) = facts.background_and_voice_db().unwrap();
        assert!(voice - background < 15.0);
        assert_eq!(facts.warning().as_deref(), Some("Your voice is only 8 dB above the background noise"));
    }

    #[test]
    fn under_a_second_says_nothing_about_the_room() {
        let mut tap = Tap::new(1, RATE, usize::MAX, false);
        tap.packet(tone(RATE as usize / 2, 500.0, 0).into_iter(), None);
        assert!(tap.facts().background_and_voice_db().is_none());
        assert!(!tap.facts().lines().iter().any(|l| l.starts_with("voice:")));
        assert!(Facts::default().background_and_voice_db().is_none());
    }

    #[test]
    fn stops_keeping_audio_at_the_limit_but_keeps_counting() {
        let mut tap = Tap::new(2, RATE, 5, true);
        let (mono, raw, facts) = shared();
        tap.packet((0..16).map(|i| i as f32 / 100.0), None);
        tap.hand_over(&mono, Some(&raw), &facts);
        assert_eq!(mono.lock().unwrap().len(), 5);
        assert_eq!(raw.lock().unwrap().len(), 10);
        assert_eq!(facts.lock().unwrap().frames, 8);
    }

    /// Feeds packets of a steady tone; `lost` lists packet numbers that never arrive.
    fn run(packets: usize, lost: &[usize], jitter_ns: i64) -> Facts {
        let mut tap = Tap::new(1, RATE, usize::MAX, false);
        for n in 0..packets {
            if lost.contains(&n) {
                continue;
            }
            let wobble = if n % 2 == 0 { jitter_ns } else { -jitter_ns };
            let at = 1_000_000_000i64 + n as i64 * 10_000_000 + wobble;
            tap.packet(tone(PACKET, 440.0, n * PACKET).into_iter(), Some(at as u64));
        }
        tap.facts().clone()
    }

    #[test]
    fn steady_packets_have_no_gaps_even_with_jitter() {
        let facts = run(300, &[], 0);
        assert!(facts.timed && facts.gap_count == 0 && facts.behind_ms.abs() < 0.01);
        let jittery = run(300, &[], 2_000_000);
        assert_eq!(jittery.gap_count, 0);
        // A steady tone has no pauses, so the only remark is about that.
        assert!(!jittery.warning().is_some_and(|w| w.contains("missing")));
    }

    #[test]
    fn a_lost_packet_is_found_and_placed() {
        let facts = run(300, &[150], 0);
        assert_eq!(facts.gap_count, 1);
        assert!((facts.missing_ms - 10.0).abs() < 0.01);
        let (at, ms) = facts.gaps[0];
        assert!((at - 1.5).abs() < 0.01 && (ms - 10.0).abs() < 0.01);
        assert!((facts.behind_ms - 10.0).abs() < 0.01);
        assert_eq!(facts.warning().as_deref(), Some("Audio went missing once while you spoke (10 ms in all)"));
        assert!(facts.lines().iter().any(|l| l.starts_with("missing audio: 1 gap(s), 10 ms in all, at 1.5 s (10 ms)")));
    }

    #[test]
    fn several_lost_stretches_add_up() {
        let facts = run(400, &[100, 101, 102, 250], 1_000_000);
        assert_eq!(facts.gap_count, 2);
        assert!((facts.missing_ms - 40.0).abs() < 4.5);
        assert!(facts.warning().unwrap().starts_with("Audio went missing 2 times"));
    }

    #[test]
    fn packets_without_times_make_no_claim() {
        let mut tap = Tap::new(1, RATE, usize::MAX, false);
        tap.packet(tone(PACKET, 440.0, 0).into_iter(), Some(5));
        tap.packet(tone(PACKET, 440.0, PACKET).into_iter(), None);
        tap.packet(tone(PACKET, 440.0, 2 * PACKET).into_iter(), Some(900_000_000));
        let facts = tap.facts();
        assert!(!facts.timed && facts.gap_count == 0);
        assert!(facts.lines().iter().any(|l| l.starts_with("missing audio: not checked")));
    }

    #[test]
    fn absurd_times_are_not_believed() {
        let mut tap = Tap::new(1, RATE, usize::MAX, false);
        tap.packet(tone(PACKET, 440.0, 0).into_iter(), Some(1_000_000_000));
        tap.packet(tone(PACKET, 440.0, PACKET).into_iter(), Some(90_000_000_000));
        assert!(!tap.facts().timed && tap.facts().gap_count == 0 && tap.facts().warning().is_none());
    }

    fn two_channel(left: &[f32], right: &[f32]) -> Facts {
        let mut tap = Tap::new(2, RATE, usize::MAX, false);
        tap.packet(left.iter().zip(right).flat_map(|(l, r)| [*l, *r]), None);
        tap.facts().clone()
    }

    #[test]
    fn channels_that_agree_lose_nothing_when_mixed() {
        let voice = tone(RATE as usize, 500.0, 0);
        let facts = two_channel(&voice, &voice);
        let (overall, high) = facts.mixing_loss_db();
        assert!(overall < 0.01 && high < 0.01);
        assert!(!facts.warning().is_some_and(|w| w.contains("Mixing")));
    }

    #[test]
    fn a_silent_channel_halves_the_level() {
        let voice = tone(RATE as usize, 500.0, 0);
        let facts = two_channel(&voice, &vec![0.0; voice.len()]);
        let (overall, _) = facts.mixing_loss_db();
        assert!((overall - 6.02).abs() < 0.1, "{overall}");
        assert!(facts.lines().iter().any(|l| l.starts_with("channels: 1 at -15 dB, 2 at -120 dB")), "{:?}", facts.lines());
    }

    #[test]
    fn a_late_second_microphone_cancels_high_sounds_not_low_ones() {
        // The second microphone hears everything 7 samples (146 microseconds) later.
        let frames = RATE as usize;
        let mix = |hertz: f32| {
            let left = tone(frames, hertz, 7);
            let right = tone(frames, hertz, 0);
            two_channel(&left, &right).mixing_loss_db()
        };
        let (low_overall, _) = mix(300.0);
        let (_, high) = mix(3_400.0);
        assert!(low_overall < 0.3, "{low_overall}");
        assert!(high > 10.0, "{high}");
        let left = tone(frames, 3_400.0, 7);
        let right = tone(frames, 3_400.0, 0);
        assert!(two_channel(&left, &right).warning().unwrap().starts_with("Mixing this microphone's 2 channels loses"));
    }

    #[test]
    fn clipping_and_quiet_are_reported() {
        let mut tap = Tap::new(1, RATE, usize::MAX, false);
        tap.packet((0..RATE).map(|i| if i % 10 == 0 { 1.0 } else { 0.1 }), None);
        assert!((tap.facts().clipped_share() - 0.1).abs() < 0.001);
        assert!(tap.facts().warning().unwrap().starts_with("The microphone is too loud"));

        let mut quiet = Tap::new(1, RATE, usize::MAX, false);
        quiet.packet(tone(2 * RATE as usize, 300.0, 0).into_iter().map(|s| s * 0.004), None);
        assert!(quiet.facts().warning().unwrap().starts_with("The microphone is very quiet"));
        assert!(quiet.facts().lines()[2] == "clipping: none");
    }

    #[test]
    fn odd_samples_do_not_poison_the_numbers() {
        let mut tap = Tap::new(1, RATE, usize::MAX, false);
        tap.packet([0.1, f32::NAN, f32::INFINITY, -0.1].into_iter(), None);
        assert!(tap.facts().level_db().is_finite() && tap.facts().peak <= 0.1 + 1e-6);
    }
}
