//! Text fixes applied after speech recognition: the user's own vocabulary
//! ("Etna" should be "Aetna") and tidying of dictated speech (fillers,
//! stutters, "scratch that"). Pure functions, no models.

/// One vocabulary rule: the words as heard, lower-cased, and what to write.
#[derive(Clone, Debug, PartialEq)]
pub struct VocabEntry {
    heard: Vec<String>,
    correct: String,
}

/// Byte ranges of the words (runs of letters and digits) in `text`.
fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, ch) in text.char_indices() {
        if ch.is_alphanumeric() {
            start.get_or_insert(index);
        } else if let Some(begin) = start.take() {
            spans.push((begin, index));
        }
    }
    if let Some(begin) = start {
        spans.push((begin, text.len()));
    }
    spans
}

fn lower_words(text: &str) -> Vec<String> {
    word_spans(text).iter().map(|&(s, e)| text[s..e].to_lowercase()).collect()
}

/// Reads vocabulary lines. A line is either `heard => correct` (or `->`), or
/// a single term whose spelling and capitals should always be used.
/// Longer phrases come first so they win over shorter ones.
pub fn parse_vocabulary<S: AsRef<str>>(lines: &[S]) -> Vec<VocabEntry> {
    let mut entries: Vec<VocabEntry> = lines
        .iter()
        .filter_map(|line| {
            let line = line.as_ref().trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (heard, correct) = match line.split_once("=>").or_else(|| line.split_once("->")) {
                Some((heard, correct)) => (heard.trim(), correct.trim()),
                None => (line, line),
            };
            let heard = lower_words(heard);
            if heard.is_empty() || correct.is_empty() {
                return None;
            }
            Some(VocabEntry { heard, correct: correct.to_string() })
        })
        .collect();
    entries.sort_by(|a, b| b.heard.len().cmp(&a.heard.len()));
    entries
}

/// Replaces every whole-word, case-insensitive match of a vocabulary entry.
pub fn apply_vocabulary(text: &str, entries: &[VocabEntry]) -> String {
    if entries.is_empty() {
        return text.to_string();
    }
    let spans = word_spans(text);
    let lower: Vec<String> = spans.iter().map(|&(s, e)| text[s..e].to_lowercase()).collect();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut index = 0;
    while index < spans.len() {
        let hit = entries.iter().find(|entry| {
            let count = entry.heard.len();
            index + count <= spans.len() && lower[index..index + count] == entry.heard[..]
        });
        match hit {
            Some(entry) => {
                let last = index + entry.heard.len() - 1;
                out.push_str(&text[copied..spans[index].0]);
                out.push_str(&entry.correct);
                copied = spans[last].1;
                index = last + 1;
            }
            None => index += 1,
        }
    }
    out.push_str(&text[copied..]);
    out
}

const FILLERS: [&str; 7] = ["um", "uh", "uhm", "umm", "uhh", "erm", "er"];
/// Words people double on purpose.
const KEEP_DOUBLED: [&str; 16] = [
    "had", "that", "very", "really", "no", "so", "bye", "ha", "yeah", "yes", "okay", "ok", "far", "many", "more",
    "much",
];

fn is_sentence_end(ch: char) -> bool {
    matches!(ch, '.' | '!' | '?')
}

/// "…, scratch that" throws away the sentence it ends.
fn drop_scratched(text: &str) -> String {
    let mut text = text.to_string();
    for _ in 0..16 {
        let spans = word_spans(&text);
        let found = (0..spans.len().saturating_sub(1)).find(|&k| {
            text[spans[k].0..spans[k].1].eq_ignore_ascii_case("scratch")
                && text[spans[k + 1].0..spans[k + 1].1].eq_ignore_ascii_case("that")
                && text[spans[k].1..spans[k + 1].0].chars().all(char::is_whitespace)
        });
        let Some(k) = found else { break };
        let start = text[..spans[k].0]
            .char_indices()
            .rev()
            // A sentence end right before "scratch that" belongs to the sentence being dropped.
            .skip_while(|(_, ch)| ch.is_whitespace() || is_sentence_end(*ch) || *ch == ',')
            .find(|(_, ch)| is_sentence_end(*ch))
            .map(|(index, ch)| index + ch.len_utf8())
            .unwrap_or(0);
        let mut end = spans[k + 1].1;
        for ch in text[end..].chars() {
            if ch.is_whitespace() || is_sentence_end(ch) || ch == ',' {
                end += ch.len_utf8();
            } else {
                break;
            }
        }
        text = format!("{} {}", &text[..start], &text[end..]);
    }
    text
}

/// One space between words, no space before punctuation, no stray commas.
fn normalise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else if is_sentence_end(ch) || ch == ';' || ch == ':' {
            while out.ends_with(' ') || out.ends_with(',') {
                out.pop();
            }
            if !out.is_empty() {
                out.push(ch);
            }
        } else if ch == ',' {
            while out.ends_with(' ') {
                out.pop();
            }
            let last = out.chars().last();
            if last.map_or(false, |l| l != ',' && !is_sentence_end(l)) {
                out.push(',');
            }
        } else {
            out.push(ch);
        }
    }
    out.trim_end().to_string()
}

/// "we need to we need to move it" is a restart: keep one copy. Looks for a
/// run of one to four words said twice in a row with nothing but spaces or
/// commas between them, longest runs first.
fn drop_repeats(text: &str) -> String {
    let mut text = text.to_string();
    for _ in 0..32 {
        let spans = word_spans(&text);
        let lower = lower_words(&text);
        let soft = |i: usize| text[spans[i].1..spans[i + 1].0].chars().all(|c| c.is_whitespace() || c == ',');
        let mut found = None;
        'search: for n in (1..=4).rev() {
            if spans.len() < 2 * n {
                continue;
            }
            for k in 0..=spans.len() - 2 * n {
                let same = lower[k..k + n] == lower[k + n..k + 2 * n];
                let kept_double = n == 1
                    && (KEEP_DOUBLED.contains(&lower[k].as_str()) || lower[k].chars().all(|c| c.is_numeric()));
                if same && !kept_double && (k..k + 2 * n - 1).all(soft) {
                    found = Some((k, n));
                    break 'search;
                }
            }
        }
        let Some((k, n)) = found else { break };
        let (first, second) = (spans[k].0, spans[k + n].0);
        let capital = text[first..].chars().next().is_some_and(char::is_uppercase);
        let mut joined = String::with_capacity(text.len());
        joined.push_str(&text[..first]);
        if capital {
            push_capitalised(&mut joined, &text[second..]);
        } else {
            joined.push_str(&text[second..]);
        }
        text = joined;
    }
    text
}

fn push_capitalised(out: &mut String, text: &str) {
    let mut chars = text.chars();
    if let Some(first) = chars.next() {
        out.extend(first.to_uppercase());
        out.push_str(chars.as_str());
    }
}

/// "So" and "Well" opening a sentence, and "Now" before a pronoun or "the",
/// are how people start talking, not something they mean to write. Short
/// sentences ("So do I.", "Now is fine.") are left alone.
fn is_spoken_opener(text: &str, spans: &[(usize, usize)], lower: &[String], k: usize) -> bool {
    let word = lower[k].as_str();
    if !matches!(word, "so" | "well" | "now") {
        return false;
    }
    // Words left in this sentence after the opener.
    let mut rest = 0;
    for j in k..spans.len() {
        let gap_end = spans.get(j + 1).map_or(text.len(), |span| span.0);
        if j > k {
            rest += 1;
        }
        if text[spans[j].1..gap_end].chars().any(is_sentence_end) {
            break;
        }
    }
    if rest < 4 {
        return false;
    }
    let next = lower[k + 1].as_str();
    match word {
        "now" => matches!(next, "the" | "i" | "we" | "they" | "he" | "she" | "it" | "so"),
        // "So that", "so far", "so much", "well done" carry meaning.
        "so" => !matches!(next, "that" | "far" | "much" | "many" | "long" | "what" | "be" | "do" | "did" | "is" | "are" | "was"),
        _ => !matches!(next, "done" | "said" | "known" | "being" | "over" | "below" | "above" | "under" | "worth" | "before" | "after"),
    }
}

/// Tidies dictated speech: drops "um" and "uh", collapses stuttered words
/// ("the the"), and applies "scratch that". Never rewords anything else.
pub fn tidy(text: &str) -> String {
    let text = drop_scratched(text);
    let spans = word_spans(&text);
    let lower: Vec<String> = spans.iter().map(|&(s, e)| text[s..e].to_lowercase()).collect();

    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut capitalise_next = false;
    let mut previous_removed_at_start = false;
    for k in 0..spans.len() {
        let (start, end) = spans[k];
        let next_start = spans.get(k + 1).map_or(text.len(), |span| span.0);
        let gap_is_soft = text[end..next_start].chars().all(|c| c.is_whitespace() || c == ',');
        let before_word = text[..start].trim_end_matches(|c: char| c.is_whitespace() || c == ',');
        let starts_sentence = before_word.is_empty()
            || before_word.chars().last().map_or(false, is_sentence_end)
            || previous_removed_at_start;
        let is_filler = FILLERS.contains(&lower[k].as_str())
            || (starts_sentence && is_spoken_opener(&text, &spans, &lower, k));
        let is_stutter = k + 1 < spans.len()
            && lower[k] == lower[k + 1]
            && gap_is_soft
            && !KEEP_DOUBLED.contains(&lower[k].as_str())
            && !lower[k].chars().all(|c| c.is_numeric());

        let before = text[..start].trim_end_matches(|c: char| c.is_whitespace() || c == ',');
        let at_sentence_start =
            before.is_empty() || before.chars().last().map_or(false, is_sentence_end) || previous_removed_at_start;

        if start >= copied {
            if capitalise_next && !(is_filler || is_stutter) {
                out.push_str(&text[copied..start]);
                push_capitalised(&mut out, &text[start..end]);
                copied = end;
                capitalise_next = false;
            }
        }
        if is_filler || is_stutter {
            out.push_str(&text[copied.min(start)..start]);
            copied = if gap_is_soft { next_start } else { end };
            previous_removed_at_start = at_sentence_start;
            capitalise_next = capitalise_next || at_sentence_start;
        } else {
            previous_removed_at_start = false;
        }
    }
    out.push_str(&text[copied.min(text.len())..]);

    let tidy = drop_repeats(&normalise(&out));
    let mut result = String::with_capacity(tidy.len());
    match tidy.char_indices().find(|(_, ch)| ch.is_alphabetic()) {
        Some((index, _)) => {
            result.push_str(&tidy[..index]);
            push_capitalised(&mut result, &tidy[index..]);
        }
        None => result = tidy,
    }
    result
}

/// The writing styles dictation can use. "standard" leaves the text alone.
pub const STYLES: [&str; 4] = ["standard", "professional", "casual", "very-casual"];

/// Spoken shortenings and what they are written as in professional text.
const SPOKEN_SHORT: [(&str, &str); 13] = [
    ("gonna", "going to"),
    ("wanna", "want to"),
    ("gotta", "got to"),
    ("kinda", "kind of"),
    ("sorta", "sort of"),
    ("lemme", "let me"),
    ("gimme", "give me"),
    ("dunno", "do not know"),
    ("yeah", "yes"),
    ("yep", "yes"),
    ("yup", "yes"),
    ("nope", "no"),
    ("cuz", "because"),
];

/// Where each sentence starts: the first letter of the text and of whatever
/// follows a full stop, question mark or exclamation mark.
fn sentence_starts(text: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut at_start = true;
    for (index, ch) in text.char_indices() {
        if ch.is_alphanumeric() {
            if at_start {
                starts.push(index);
            }
            at_start = false;
        } else if is_sentence_end(ch) {
            at_start = true;
        }
    }
    starts
}

/// Shapes dictated text to a writing style with fixed rules, so it can never
/// invent anything:
/// - "professional" writes out spoken shortenings ("gonna" becomes "going
///   to"), starts every sentence with a capital and ends with punctuation;
/// - "casual" drops the full stop at the very end, as in a chat message;
/// - "very-casual" also starts sentences in lower case (never "I").
/// Any other style returns the text unchanged.
pub fn apply_style(text: &str, style: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match style {
        "professional" => {
            let mut out = String::with_capacity(trimmed.len() + 8);
            let mut last = 0;
            for (start, end) in word_spans(trimmed) {
                let word = &trimmed[start..end];
                let lower = word.to_lowercase();
                if let Some((_, written)) = SPOKEN_SHORT.iter().find(|(spoken, _)| *spoken == lower) {
                    out.push_str(&trimmed[last..start]);
                    if word.chars().next().is_some_and(char::is_uppercase) {
                        push_capitalised(&mut out, written);
                    } else {
                        out.push_str(written);
                    }
                    last = end;
                }
            }
            out.push_str(&trimmed[last..]);
            let starts = sentence_starts(&out);
            let mut styled = String::with_capacity(out.len() + 1);
            let mut last = 0;
            for start in starts {
                styled.push_str(&out[last..start]);
                let first = out[start..].chars().next().unwrap_or(' ');
                styled.extend(first.to_uppercase());
                last = start + first.len_utf8();
            }
            styled.push_str(&out[last..]);
            if styled.chars().last().is_some_and(char::is_alphanumeric) {
                styled.push('.');
            }
            styled
        }
        "casual" | "very-casual" => {
            let mut out = trimmed.to_string();
            if style == "very-casual" {
                let spans = word_spans(trimmed);
                let mut lowered = String::with_capacity(trimmed.len());
                let mut last = 0;
                for start in sentence_starts(trimmed) {
                    let word = spans.iter().find(|(s, _)| *s == start).map_or("", |&(s, e)| &trimmed[s..e]);
                    // "I", and words written all in capitals, keep theirs.
                    let keeps_capital = word == "I" || (word.chars().count() > 1 && word.chars().all(|ch| !ch.is_lowercase()));
                    lowered.push_str(&trimmed[last..start]);
                    let first = trimmed[start..].chars().next().unwrap_or(' ');
                    if keeps_capital {
                        lowered.push(first);
                    } else {
                        lowered.extend(first.to_lowercase());
                    }
                    last = start + first.len_utf8();
                }
                lowered.push_str(&trimmed[last..]);
                out = lowered;
            }
            if out.ends_with('.') && !out.ends_with("..") {
                out.pop();
            }
            out
        }
        _ => trimmed.to_string(),
    }
}

/// Words that open a sentence and are followed by a comma when written.
const COMMA_OPENERS: [&str; 16] = [
    "yes", "yeah", "okay", "ok", "however", "also", "anyway", "actually", "honestly", "basically",
    "unfortunately", "fortunately", "finally", "meanwhile", "otherwise", "therefore",
];
const GREETINGS: [&str; 3] = ["hi", "hello", "hey"];
const ASK_VERBS: [&str; 15] = [
    "do", "does", "did", "can", "could", "would", "will", "should", "is", "are", "am", "was", "were", "have", "has",
];
const ASK_SUBJECTS: [&str; 10] = ["you", "we", "they", "i", "he", "she", "it", "there", "this", "that"];
const ASK_WORDS: [&str; 6] = ["who", "what", "when", "where", "why", "how"];

/// Adds the punctuation speech recognition tends to leave out, with fixed
/// rules: a comma after a sentence opener ("Yes, we can") or a greeting and
/// name ("Hi Dana, thanks"), and a question mark on a sentence that starts
/// like a question ("Can you send it?"). It only ever adds or swaps
/// punctuation; the words are untouched.
pub fn add_punctuation(text: &str) -> String {
    let spans = word_spans(text);
    let lower = lower_words(text);
    let starts = sentence_starts(text);
    // (where, what to put there, how many bytes it replaces)
    let mut edits: Vec<(usize, &str, usize)> = Vec::new();
    for (n, &start) in starts.iter().enumerate() {
        let Some(k) = spans.iter().position(|&(s, _)| s == start) else { continue };
        let end = starts.get(n + 1).copied().unwrap_or(text.len());
        let sentence = &text[start..end];
        let count = spans[k..].iter().take_while(|&&(s, _)| s < end).count();
        // True when word `i` is followed by nothing but a space before the next word.
        let plain_gap = |i: usize| i + 1 < k + count && text[spans[i].1..spans[i + 1].0].chars().all(char::is_whitespace);

        if count >= 3 && plain_gap(k) {
            if COMMA_OPENERS.contains(&lower[k].as_str()) {
                edits.push((spans[k].1, ",", 0));
            } else if GREETINGS.contains(&lower[k].as_str())
                && count >= 4
                && plain_gap(k + 1)
                && text[spans[k + 1].0..].chars().next().is_some_and(char::is_uppercase)
            {
                edits.push((spans[k + 1].1, ",", 0));
            }
        }

        // A sentence with a comma is more likely "Should you need it, call me".
        if count >= 2 && !sentence.contains(',') {
            let (first, second) = (lower[k].as_str(), lower[k + 1].as_str());
            // "Do it now" and "Have that signed" are orders, not questions.
            let order = matches!(first, "do" | "have") && matches!(second, "it" | "this" | "that" | "there");
            let asks = (ASK_VERBS.contains(&first) && ASK_SUBJECTS.contains(&second) && !order)
                || (ASK_WORDS.contains(&first) && ASK_VERBS.contains(&second));
            if asks {
                let body = sentence.trim_end();
                let tail = start + body.len();
                if body.ends_with('.') && !body.ends_with("..") {
                    edits.push((tail - 1, "?", 1));
                } else if body.chars().last().is_some_and(char::is_alphanumeric) {
                    edits.push((tail, "?", 0));
                }
            }
        }
    }
    edits.sort_by_key(|edit| edit.0);
    let mut out = String::with_capacity(text.len() + edits.len());
    let mut last = 0;
    for (at, put, replaces) in edits {
        out.push_str(&text[last..at]);
        out.push_str(put);
        last = at + replaces;
    }
    out.push_str(&text[last..]);
    out
}

/// Small joining words a rewrite may add when it stitches two fragments
/// together. Pronouns are left out on purpose: "them" must never become "her".
const JOINING_WORDS: [&str; 7] = ["a", "an", "the", "and", "to", "of", "that"];

/// Checks that an AI rewrite of dictated text only removed or tidied words.
/// Every word in `rewrite` must have been spoken (no more often than it was
/// spoken), apart from a few joining words, and every number that was spoken
/// must still be there. Punctuation and capitals are ignored.
/// On failure, says which word broke the rule.
pub fn rewrite_keeps_words(original: &str, rewrite: &str) -> Result<(), String> {
    use std::collections::HashMap;
    let spoken = lower_words(original);
    let mut left: HashMap<&str, usize> = HashMap::new();
    for word in &spoken {
        *left.entry(word.as_str()).or_insert(0) += 1;
    }
    let written = lower_words(rewrite);
    for word in &written {
        match left.get_mut(word.as_str()) {
            Some(count) if *count > 0 => *count -= 1,
            _ if JOINING_WORDS.contains(&word.as_str()) => {}
            _ => return Err(format!("it added \"{}\", which was not said", word)),
        }
    }
    for word in &spoken {
        if word.chars().any(|ch| ch.is_ascii_digit()) && !written.contains(word) {
            return Err(format!("it dropped the number {}", word));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restarts_and_doubles_left_by_fillers_are_collapsed() {
        assert_eq!(tidy("we need to we need to move the meeting"), "We need to move the meeting");
        assert_eq!(tidy("I think we should uh I think we should hire a driver"), "I think we should hire a driver");
        assert_eq!(tidy("I need it for the uh the board meeting"), "I need it for the board meeting");
        assert_eq!(tidy("We need to, we need to go. It was fine."), "We need to go. It was fine.");
        // Numbers said twice and a repeat across a sentence end are kept.
        assert_eq!(tidy("the code is 4 4 7"), "The code is 4 4 7");
        assert_eq!(tidy("We agreed. We agreed on the price."), "We agreed. We agreed on the price.");
    }

    #[test]
    fn punctuation_is_added_by_rule_and_words_are_untouched() {
        assert_eq!(
            add_punctuation("Hi Morgan thanks for the call. Yes we can do Friday. Can you send the form."),
            "Hi Morgan, thanks for the call. Yes, we can do Friday. Can you send the form?"
        );
        assert_eq!(add_punctuation("However the price went up. Where is the invoice"), "However, the price went up. Where is the invoice?");
        // Already punctuated, too short, or not really a question: left alone.
        for kept in [
            "Yes, we can do Friday.",
            "Okay then.",
            "Do it now.",
            "Have that signed by noon.",
            "Should you need anything, call me.",
            "What a day.",
            "When we met it was raining.",
            "Hello everyone.",
        ] {
            assert_eq!(add_punctuation(kept), kept);
        }
        let said = "Actually could we move it. I think so";
        assert_eq!(lower_words(&add_punctuation(said)), lower_words(said));
    }

    #[test]
    fn writing_styles_follow_fixed_rules() {
        let said = "Yeah I'm gonna send it over today. it's kinda late but we wanna close";
        assert_eq!(apply_style(said, "standard"), said);
        assert_eq!(
            apply_style(said, "professional"),
            "Yes I'm going to send it over today. It's kind of late but we want to close."
        );
        assert_eq!(apply_style("Sounds good. See you at 3.", "casual"), "Sounds good. See you at 3");
        assert_eq!(apply_style("Sounds good. See you at 3.", "very-casual"), "sounds good. see you at 3");
        // "I", acronyms, questions and trailing dots are left as they are.
        assert_eq!(apply_style("I think so. HR said yes. Are you sure?", "very-casual"), "I think so. HR said yes. are you sure?");
        assert_eq!(apply_style("Let me think...", "casual"), "Let me think...");
        assert_eq!(apply_style("  ", "professional"), "");
    }

    #[test]
    fn a_rewrite_may_remove_and_tidy_but_never_add_or_swap() {
        let said = "um so we met the met the buyers on tuesday and uh they asked for 3 quotes";
        // Filler and a restart removed, punctuation and capitals fixed.
        assert!(rewrite_keeps_words(said, "We met the buyers on Tuesday, and they asked for 3 quotes.").is_ok());
        // Two fragments joined with a small joining word.
        assert!(rewrite_keeps_words("I sent the form. signed copy", "I sent the signed copy of the form.").is_ok());
        // A pronoun swapped.
        assert!(rewrite_keeps_words("I sent them the form", "I sent her the form.").is_err());
        // A phrase that was never said.
        assert!(rewrite_keeps_words("I sent them the form", "I sent them the renewal form.").is_err());
        // A word used more often than it was said.
        assert!(rewrite_keeps_words("they asked for quotes", "They asked for quotes and quotes.").is_err());
        // A number changed, and a number dropped.
        assert!(rewrite_keeps_words(said, "We met the buyers on Tuesday and they asked for 4 quotes.").is_err());
        assert!(rewrite_keeps_words(said, "We met the buyers on Tuesday and they asked for quotes.").is_err());
    }

    #[test]
    fn spoken_openers_are_dropped_from_longer_sentences_only() {
        assert_eq!(
            tidy("So a couple of days ago I went to the office. Now the only odd thing was the door. Well, I think it went fine today."),
            "A couple of days ago I went to the office. The only odd thing was the door. I think it went fine today."
        );
        for kept in [
            "So do I.",
            "Now is fine.",
            "So far the plan has worked every time.",
            "Now that we have the quote we can send it.",
            "Well done on closing that account this week.",
            "I said so, and now we wait for the client.",
            "So that they can compare both of the plans, send two quotes.",
        ] {
            assert_eq!(tidy(kept), kept);
        }
    }

    fn vocab(lines: &[&str]) -> Vec<VocabEntry> {
        parse_vocabulary(lines)
    }

    #[test]
    fn vocabulary_fixes_misheard_words() {
        let entries = vocab(&["etna => Aetna", "signa -> Cigna", "blue cross => Blue Cross", "# a comment", ""]);
        assert_eq!(apply_vocabulary("I spoke to Etna and signa.", &entries), "I spoke to Aetna and Cigna.");
        assert_eq!(apply_vocabulary("the BLUE  cross plan", &entries), "the Blue Cross plan");
        assert_eq!(apply_vocabulary("Etna's quote", &entries), "Aetna's quote");
    }

    #[test]
    fn vocabulary_only_touches_whole_words() {
        let entries = vocab(&["etna => Aetna", "art => ART"]);
        assert_eq!(apply_vocabulary("Vietnam and the party start", &entries), "Vietnam and the party start");
        assert_eq!(apply_vocabulary("nothing to change", &entries), "nothing to change");
        assert_eq!(apply_vocabulary("", &entries), "");
    }

    #[test]
    fn a_plain_term_fixes_spelling_and_capitals() {
        let entries = vocab(&["UnitedHealthcare", "SpOken", "Medicare Advantage"]);
        assert_eq!(apply_vocabulary("spoken works with unitedhealthcare", &entries), "SpOken works with UnitedHealthcare");
        assert_eq!(apply_vocabulary("a medicare advantage plan", &entries), "a Medicare Advantage plan");
    }

    #[test]
    fn longer_phrases_win() {
        let entries = vocab(&["blue => Bleu", "blue cross => Blue Cross"]);
        assert_eq!(apply_vocabulary("blue cross and blue cheese", &entries), "Blue Cross and Bleu cheese");
    }

    #[test]
    fn tidy_drops_fillers() {
        assert_eq!(tidy("So, um, I think we should, uh, send it Friday."), "I think we should, send it Friday.");
        assert_eq!(tidy("Um, hello there."), "Hello there.");
        assert_eq!(tidy("Uh um okay. Um, the price is fine."), "Okay. The price is fine.");
        assert_eq!(tidy("I think so, um."), "I think so.");
    }

    #[test]
    fn tidy_collapses_stutters_but_not_emphasis() {
        assert_eq!(tidy("The the quote is is ready."), "The quote is ready.");
        assert_eq!(tidy("I, I, I can do Tuesday."), "I can do Tuesday.");
        assert_eq!(tidy("It was very very good and he had had enough."), "It was very very good and he had had enough.");
        assert_eq!(tidy("Call 5 5 5 0 1 0 0."), "Call 5 5 5 0 1 0 0.");
    }

    #[test]
    fn scratch_that_drops_the_sentence() {
        assert_eq!(tidy("Send it Monday. Actually make it Friday, scratch that. Send it Tuesday."), "Send it Monday. Send it Tuesday.");
        assert_eq!(tidy("Tell him no. Scratch that. Tell him yes."), "Tell him yes.");
        assert_eq!(tidy("Wrong start scratch that right start."), "Right start.");
    }

    #[test]
    fn tidy_leaves_clean_text_alone() {
        for text in [
            "Hi Dana, thanks for the time today.",
            "The premium is $1,250.50 a month, starting 3.5 weeks from now.",
            "Is that right? Yes!",
            "",
        ] {
            assert_eq!(tidy(text), text);
        }
        assert_eq!(tidy("um"), "");
        assert_eq!(tidy("café déjà vu, um, très bien"), "Café déjà vu, très bien");
    }
}
