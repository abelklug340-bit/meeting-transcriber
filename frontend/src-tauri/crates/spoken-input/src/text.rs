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

    let tidy = normalise(&out);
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
