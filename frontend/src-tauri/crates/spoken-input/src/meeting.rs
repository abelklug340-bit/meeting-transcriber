//! Pure helpers for the live meeting window: dropping speaker echo as lines
//! arrive, and turning the lines so far into text a notes model can read.
//!
//! The echo rule is the same one as `frontend/src/lib/echoFilter.ts` and the
//! companion's `is_echo`; keep the three in step.

use std::collections::HashMap;

/// Seconds of leeway when deciding whether two lines happened together.
const SLACK_SECONDS: f64 = 2.0;
/// Share of a microphone line's words that must also be in the call audio.
const MATCH_THRESHOLD: f64 = 0.65;
/// Lines this short are only dropped on an exact match.
const SHORT_LINE_WORDS: usize = 2;

/// One transcribed line. `speaker` is "mic" (you) or "system" (the call).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub id: u64,
    pub speaker: String,
    pub text: String,
    /// Seconds from the start of the recording.
    pub start: f64,
    pub end: f64,
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

fn together(a: &Line, b: &Line) -> bool {
    b.end >= a.start - SLACK_SECONDS && b.start <= a.end + SLACK_SECONDS
}

/// Whether a microphone line is only the call audio heard through the speakers.
pub fn is_echo(mic: &Line, call_lines: &[&Line]) -> bool {
    let mic_words = words(&mic.text);
    if mic_words.is_empty() {
        return false;
    }
    let nearby: Vec<&&Line> = call_lines.iter().filter(|line| together(mic, line)).collect();
    if nearby.is_empty() {
        return false;
    }
    if mic_words.len() <= SHORT_LINE_WORDS {
        // "Yeah." from you while they talk is real; only an identical line is an echo.
        return nearby.iter().any(|line| words(&line.text) == mic_words);
    }
    let mut available: HashMap<String, usize> = HashMap::new();
    for line in &nearby {
        for word in words(&line.text) {
            *available.entry(word).or_insert(0) += 1;
        }
    }
    let mut matched = 0usize;
    for word in &mic_words {
        if let Some(left) = available.get_mut(word) {
            if *left > 0 {
                *left -= 1;
                matched += 1;
            }
        }
    }
    matched as f64 / mic_words.len() as f64 >= MATCH_THRESHOLD
}

/// What adding a line did to the list.
#[derive(Debug, Default, PartialEq)]
pub struct Added {
    /// The new line was kept (it was not an echo).
    pub kept: bool,
    /// Earlier microphone lines that the new call line showed to be echoes.
    pub removed: Vec<u64>,
}

/// Add a line as it arrives. The two channels are transcribed separately, so
/// an echo can arrive before or after the call line it repeats.
pub fn add_line(lines: &mut Vec<Line>, line: Line) -> Added {
    if line.text.trim().is_empty() {
        return Added::default();
    }
    if line.speaker == "mic" {
        let call: Vec<&Line> = lines.iter().filter(|l| l.speaker == "system").collect();
        if is_echo(&line, &call) {
            return Added::default();
        }
        lines.push(line);
        return Added { kept: true, removed: Vec::new() };
    }
    lines.push(line);
    let call: Vec<&Line> = lines.iter().filter(|l| l.speaker == "system").collect();
    let newest = lines.last().expect("just pushed");
    let removed: Vec<u64> = lines
        .iter()
        .filter(|l| l.speaker == "mic" && together(l, newest) && is_echo(l, &call))
        .map(|l| l.id)
        .collect();
    lines.retain(|l| !removed.contains(&l.id));
    Added { kept: true, removed }
}

/// "You" for the microphone, "Them" for the call audio.
pub fn who(speaker: &str) -> &'static str {
    if speaker == "mic" {
        "You"
    } else {
        "Them"
    }
}

/// 75.4 -> "1:15", 3725.0 -> "1:02:05".
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let (hours, minutes, secs) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

/// The most recent lines that fit in `max_chars`, oldest first, one per row
/// as `[1:15] Them: text`. The second value is true when older lines were
/// left out, so the caller can say the answer only covers the recent part.
pub fn transcript_tail(lines: &[Line], max_chars: usize) -> (String, bool) {
    let mut rows: Vec<String> = Vec::new();
    let mut used = 0usize;
    let mut cut = false;
    for line in lines.iter().rev() {
        let row = format!("[{}] {}: {}", clock(line.start), who(&line.speaker), line.text.trim());
        let cost = row.chars().count() + 1;
        if used + cost > max_chars && !rows.is_empty() {
            cut = true;
            break;
        }
        used += cost;
        rows.push(row);
    }
    rows.reverse();
    (rows.join("\n"), cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: u64, speaker: &str, start: f64, text: &str) -> Line {
        let end = start + (text.split_whitespace().count() as f64 * 0.4).max(1.0);
        Line { id, speaker: speaker.into(), text: text.into(), start, end }
    }

    #[test]
    fn an_echo_that_arrives_after_the_call_line_is_never_added() {
        let mut lines = Vec::new();
        assert!(add_line(&mut lines, line(1, "system", 10.0, "We can start the plan on the first of the month")).kept);
        let added = add_line(&mut lines, line(2, "mic", 10.3, "we can start the plan on the first of the month"));
        assert_eq!(added, Added::default());
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn an_echo_that_arrived_first_is_removed_when_the_call_line_lands() {
        let mut lines = Vec::new();
        assert!(add_line(&mut lines, line(1, "mic", 20.2, "the premium is two hundred a month for both of you")).kept);
        let added = add_line(&mut lines, line(2, "system", 20.0, "The premium is two hundred a month for both of you."));
        assert_eq!(added.removed, vec![1]);
        assert_eq!(lines.iter().map(|l| l.id).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn real_cross_talk_and_short_replies_are_kept() {
        let mut lines = Vec::new();
        add_line(&mut lines, line(1, "system", 30.0, "So the deductible resets every January for the family plan"));
        assert!(add_line(&mut lines, line(2, "mic", 31.0, "Yeah.")).kept);
        assert!(add_line(&mut lines, line(3, "mic", 31.5, "Hold on, can you send me that in an email today")).kept);
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn the_same_words_minutes_apart_are_not_an_echo() {
        let mut lines = Vec::new();
        add_line(&mut lines, line(1, "system", 5.0, "Let me check with my wife about the coverage"));
        assert!(add_line(&mut lines, line(2, "mic", 300.0, "let me check with my wife about the coverage")).kept);
    }

    #[test]
    fn a_short_line_is_only_an_echo_when_identical() {
        let mut lines = Vec::new();
        add_line(&mut lines, line(1, "system", 40.0, "Sounds good."));
        assert!(!add_line(&mut lines, line(2, "mic", 40.2, "sounds good")).kept);
        assert!(add_line(&mut lines, line(3, "mic", 40.4, "Sounds great")).kept);
    }

    #[test]
    fn blank_lines_are_ignored() {
        let mut lines = Vec::new();
        assert!(!add_line(&mut lines, line(1, "system", 1.0, "   ")).kept);
        assert!(lines.is_empty());
    }

    #[test]
    fn clock_formats_minutes_and_hours() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(75.4), "1:15");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(clock(-3.0), "0:00");
    }

    #[test]
    fn the_tail_keeps_the_newest_lines_in_order_and_says_when_it_cut() {
        let lines = vec![
            line(1, "system", 0.0, "First thing that was said on the call"),
            line(2, "mic", 65.0, "Second thing"),
            line(3, "system", 130.0, "Third thing"),
        ];
        let (all, cut) = transcript_tail(&lines, 10_000);
        assert!(!cut);
        assert_eq!(all.lines().count(), 3);
        assert!(all.starts_with("[0:00] Them: First thing"));
        assert!(all.ends_with("[2:10] Them: Third thing"));

        let (recent, cut) = transcript_tail(&lines, 50);
        assert!(cut);
        assert_eq!(recent, "[1:05] You: Second thing\n[2:10] Them: Third thing");
    }

    #[test]
    fn one_very_long_line_is_still_returned() {
        let lines = vec![line(1, "system", 0.0, &"word ".repeat(200))];
        let (text, cut) = transcript_tail(&lines, 40);
        assert!(!cut && text.starts_with("[0:00] Them: word"));
    }
}
