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

const FILLERS: [&str; 7] = ["parking", "uh", "uhm", "umm", "uhh", "erm", "er"];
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

    let tidy = merge_afterthoughts(&merge_corrections(&drop_repeats(&normalise(&out))));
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

/// Small words that cannot anchor a correction: they repeat in any sentence.
const PLAIN_WORDS: [&str; 30] = [
    "a", "an", "the", "to", "of", "in", "on", "at", "for", "and", "or", "but", "is", "are", "was", "were", "it", "i",
    "you", "we", "they", "he", "she", "my", "your", "our", "this", "that", "with", "by",
];
/// What people say when they take back the last thing they said. The first
/// group is only ever a correction; "no" and "actually" need more evidence.
const STRONG_MARKERS: [&[&str]; 4] = [&["no", "wait"], &["i", "mean"], &["or", "rather"], &["sorry"]];
const WEAK_MARKERS: [&[&str]; 2] = [&["no"], &["actually"]];

/// "two options no three options" keeps the corrected version: "three
/// options". A correction is only applied when the words after the marker
/// repeat a word from just before it (here "options"), or, for the strong
/// markers, when a name or number is swapped for another ("Tuesday sorry
/// Wednesday"). It only ever deletes.
fn merge_corrections(text: &str) -> String {
    let mut text = text.to_string();
    for _ in 0..8 {
        let spans = word_spans(&text);
        let lower = lower_words(&text);
        // True when nothing but spaces and commas sits between words i and i+1.
        let soft = |i: usize| text[spans[i].1..spans[i + 1].0].chars().all(|c| c.is_whitespace() || c == ',');
        let mut cut = None;
        'search: for m in 1..spans.len() {
            for (markers, strong) in [(&STRONG_MARKERS[..], true), (&WEAK_MARKERS[..], false)] {
                for marker in markers {
                    let after = m + marker.len();
                    if after >= spans.len() || lower[m..after] != **marker {
                        continue;
                    }
                    // The words being replaced, the marker and the replacement share a sentence.
                    let first_before = m.saturating_sub(4);
                    let last_after = (after + 2).min(spans.len() - 1);
                    // The speech model often puts a full stop at a hesitation: "four chairs. No five chairs".
                    let loose = |i: usize| text[spans[i].1..spans[i + 1].0].chars().all(|c| c.is_whitespace() || c == ',' || c == '.');
                    if !(m - 1..after).all(loose) {
                        continue;
                    }
                    let crossed = !(m - 1..after).all(soft);
                    // An anchor: a telling word right after the marker that was also said just before it.
                    for k in (0..=last_after - after).rev() {
                        let word = lower[after + k].as_str();
                        if PLAIN_WORDS.contains(&word) || marker.contains(&word) || !(after..after + k).all(soft) {
                            continue;
                        }
                        let Some(a) = (first_before..m).rev().find(|&i| lower[i] == word) else { continue };
                        // "no" and "actually" are ordinary words, so they only count as a
                        // correction in the tight shape "two options no three options".
                        if (!strong || crossed) && (a != m - 1 || k == 0 || a < k || lower[a - k..a] == lower[after..after + k]) {
                            continue;
                        }
                        // Across a full stop, "No" may simply open the next sentence, so only a
                        // number replaced by a number counts: "four chairs. No five chairs".
                        if !strong && crossed && !(k == 1 && is_number(&lower[a - 1]) && is_number(&lower[after])) {
                            continue;
                        }
                        if a >= k && a - k >= first_before.min(a) && (a - k..m - 1).all(soft) && a - k < m {
                            cut = Some((a - k, after));
                            break 'search;
                        }
                    }
                    if strong {
                        let (before_word, after_word) = (&text[spans[m - 1].0..spans[m - 1].1], &text[spans[after].0..spans[after].1]);
                        let both = |test: fn(char) -> bool| {
                            before_word.chars().next().is_some_and(test) && after_word.chars().next().is_some_and(test)
                        };
                        let starts_sentence = sentence_starts(&text).contains(&spans[m - 1].0);
                        // Across a full stop the replacement has to stand alone: "Thursday. No wait. Friday."
                        let alone = after + 1 == spans.len() || text[spans[after].1..spans[after + 1].0].contains(|c: char| ".?!".contains(c));
                        if (crossed && !alone) || after_word == "I" {
                            continue;
                        }
                        if both(|c| c.is_ascii_digit()) || (both(char::is_uppercase) && !starts_sentence && before_word != "I") {
                            cut = Some((m - 1, after));
                            break 'search;
                        }
                    }
                }
            }
        }
        let Some((from, to)) = cut else { break };
        // A replacement the model capitalised as a new sentence goes back to how the replaced word was written.
        let was_lower = text[spans[from].0..].chars().next().is_some_and(char::is_lowercase);
        let mut rest = text[spans[to].0..].to_string();
        if was_lower && lower[to] != "i" && !lower[to].starts_with("i'") {
            if let Some(first) = rest.chars().next() {
                rest.replace_range(..first.len_utf8(), &first.to_lowercase().to_string());
            }
        }
        text = format!("{}{}", &text[..spans[from].0], rest);
    }
    text
}

const NUMBER_WORDS: [&str; 28] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "thirty", "forty", "fifty", "sixty",
    "seventy", "eighty", "ninety", "hundred",
];

fn is_number(word: &str) -> bool {
    NUMBER_WORDS.contains(&word) || word.chars().all(|c| c.is_ascii_digit())
}

const ARTICLES: [&str; 3] = ["a", "an", "the"];

/// "I bought a ladder. A six foot ladder." is one thought said in two goes:
/// "I bought a six foot ladder." Applies only when a sentence is followed by
/// a fragment that is nothing but an article, describing words and a noun the
/// sentence just used.
fn merge_afterthoughts(text: &str) -> String {
    let mut text = merge_stop_afterthoughts(text);
    // "a ladder, a six foot ladder." is the same thing with a comma. Try each
    // comma as a full stop and keep the result only when the fragment merged.
    let mut from = 0;
    while let Some(found) = text[from..].find(", ") {
        let at = from + found;
        from = at + 2;
        let next = &text[at + 2..];
        let article = next.split(' ').next().unwrap_or("");
        let end = next.find(|c: char| ".?!,".contains(c)).unwrap_or(next.len());
        let closes = next[end..].chars().next().map_or(true, |c| c == '.');
        if !ARTICLES.contains(&article) || !closes || !(3..=5).contains(&next[..end].split(' ').count()) {
            continue;
        }
        let mut tried = format!("{}. ", &text[..at]);
        push_capitalised(&mut tried, next);
        let merged = merge_stop_afterthoughts(&tried);
        if merged != tried {
            text = merged;
            from = 0;
        }
    }
    text
}

fn merge_stop_afterthoughts(text: &str) -> String {
    let mut text = text.to_string();
    for _ in 0..8 {
        let spans = word_spans(&text);
        let lower = lower_words(&text);
        let starts = sentence_starts(&text);
        let mut merged = None;
        for n in 1..starts.len() {
            let Some(f) = spans.iter().position(|&(s, _)| s == starts[n]) else { continue };
            let Some(first) = spans.iter().position(|&(s, _)| s == starts[n - 1]) else { continue };
            let end = starts.get(n + 1).map_or(spans.len(), |&next| spans.iter().position(|&(s, _)| s == next).unwrap_or(spans.len()));
            let size = end - f;
            // The fragment: article, one to three describing words, noun; and the sentence before ends with a full stop.
            if !(3..=5).contains(&size) || !ARTICLES.contains(&lower[f].as_str()) {
                continue;
            }
            if !text[spans[f - 1].1..spans[f].0].trim().eq(".") || !(f..end - 1).all(|i| text[spans[i].1..spans[i + 1].0] == *" ") {
                continue;
            }
            let noun = lower[end - 1].as_str();
            let Some(j) = (first..f).rev().find(|&i| lower[i] == noun) else { continue };
            let Some(i) = (j.saturating_sub(3).max(first)..j).rev().find(|&i| ARTICLES.contains(&lower[i].as_str())) else { continue };
            if !(i..j).all(|w| text[spans[w].1..spans[w + 1].0] == *" ") {
                continue;
            }
            let had: Vec<&str> = (i + 1..j).map(|w| lower[w].as_str()).collect();
            let extra: Vec<&str> = (f + 1..end - 1).filter(|&w| !had.contains(&lower[w].as_str())).map(|w| &text[spans[w].0..spans[w].1]).collect();
            if extra.is_empty() {
                continue;
            }
            // Keep the sentence's own article when it already had describing words.
            let article = if had.is_empty() { text[spans[f].0..spans[f].1].to_lowercase() } else { text[spans[i].0..spans[i].1].to_string() };
            let article = if starts.contains(&spans[i].0) { let mut a = String::new(); push_capitalised(&mut a, &article); a } else { article };
            let mut phrase = article;
            for w in i + 1..j {
                phrase.push(' ');
                phrase.push_str(&text[spans[w].0..spans[w].1]);
            }
            for word in extra {
                phrase.push(' ');
                phrase.push_str(word);
            }
            phrase.push(' ');
            phrase.push_str(&text[spans[j].0..spans[j].1]);
            // Everything from the fragment's start to its closing punctuation goes.
            let mut after = spans[end - 1].1;
            let tail: String = text[after..].chars().take_while(|c| *c == '.' || c.is_whitespace()).collect();
            after += tail.len();
            let rest = text[after..].to_string();
            let kept_end = text[spans[j].1..spans[f].0].trim_end().to_string();
            let mut joined = format!("{}{}{}", &text[..spans[i].0], phrase, kept_end);
            if !rest.is_empty() {
                joined.push(' ');
                joined.push_str(&rest);
            }
            merged = Some(joined);
            break;
        }
        match merged {
            Some(next) => text = next,
            None => break,
        }
    }
    text
}

/// Punctuation and layout said out loud, for people who want full control:
/// "new line", "new paragraph", "comma", "full stop", "question mark",
/// "exclamation mark". Off unless switched on, because these are also
/// ordinary words.
pub fn spoken_punctuation(text: &str) -> String {
    const SPOKEN: [(&[&str], &str); 7] = [
        (&["new", "paragraph"], "\n\n"),
        (&["new", "line"], "\n"),
        (&["question", "mark"], "?"),
        (&["exclamation", "mark"], "!"),
        (&["exclamation", "point"], "!"),
        (&["full", "stop"], "."),
        (&["comma"], ","),
    ];
    let spans = word_spans(text);
    let lower = lower_words(text);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut k = 0;
    while k < spans.len() {
        let hit = SPOKEN.iter().find(|(said, _)| k + said.len() <= spans.len() && lower[k..k + said.len()] == **said);
        let Some((said, mark)) = hit else {
            k += 1;
            continue;
        };
        // The mark replaces the words and any punctuation the speech model put around them.
        let before = text[copied..spans[k].0].trim_end_matches(|c: char| c.is_whitespace() || ",.?!".contains(c));
        out.push_str(before);
        out.push_str(mark);
        copied = spans[k + said.len() - 1].1;
        let skipped: usize = text[copied..].chars().take_while(|c| c.is_whitespace() || ",.?!".contains(*c)).map(char::len_utf8).sum();
        copied += skipped;
        if !mark.ends_with('\n') && copied < text.len() {
            out.push(' ');
        }
        k += said.len();
    }
    out.push_str(&text[copied..]);
    // A capital after every sentence end and line break.
    let mut result = String::with_capacity(out.len());
    let mut capital = true;
    for ch in out.chars() {
        if capital && ch.is_alphabetic() {
            result.extend(ch.to_uppercase());
            capital = false;
        } else {
            result.push(ch);
            if ch.is_alphanumeric() {
                capital = false;
            }
        }
        if is_sentence_end(ch) || ch == '\n' {
            capital = true;
        }
    }
    lower_after_commas(result.trim())
}

const HOURS: [&str; 12] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
const MINUTE_TENS: [(&str, u8); 6] = [("ten", 10), ("fifteen", 15), ("twenty", 20), ("thirty", 30), ("forty", 40), ("fifty", 50)];

/// "at four thirty" is a time the speech model wrote in words: "at 4:30".
/// Same guard as for digits: only after a time word and before what clearly
/// follows a time.
fn spoken_times(text: &str) -> String {
    let spans = word_spans(text);
    let lower = lower_words(text);
    let mut edits = Vec::new();
    for k in 0..spans.len().saturating_sub(2) {
        let Some(hour) = HOURS.iter().position(|h| *h == lower[k + 1]) else { continue };
        let Some(&(_, tens)) = MINUTE_TENS.iter().find(|(word, _)| *word == lower[k + 2]) else { continue };
        if !TIME_WORDS.contains(&lower[k].as_str()) || !(k + 1..k + 2).all(|i| text[spans[i].1..spans[i + 1].0] == *" ") {
            continue;
        }
        // "forty five": a unit after twenty, thirty, forty or fifty.
        let unit = lower.get(k + 3).and_then(|w| HOURS[..9].iter().position(|u| u == w)).filter(|_| {
            tens >= 20 && text[spans[k + 2].1..spans[k + 3].0] == *" "
        });
        let last = if unit.is_some() { k + 3 } else { k + 2 };
        let follows = last + 1 == spans.len()
            || AFTER_TIME.contains(&lower[last + 1].as_str())
            || text[spans[last].1..spans[last + 1].0].contains(|c: char| ".,?!".contains(c));
        if follows {
            let minutes = tens + unit.map_or(0, |u| u as u8 + 1);
            edits.push((spans[k + 1].0, spans[last].1, format!("{}:{:02}", hour + 1, minutes)));
        }
    }
    let mut out = text.to_string();
    for (start, end, time) in edits.into_iter().rev() {
        out.replace_range(start..end, &time);
    }
    out
}

/// Words that carry a sentence on. Capitalised straight after a comma they
/// are the speech model's mistake: "eggs, And bread".
const JOINERS: [&str; 7] = ["and", "but", "or", "because", "which", "with", "to"];

fn lower_after_commas(text: &str) -> String {
    let mut out = text.to_string();
    for (start, end) in word_spans(text) {
        let word = &text[start..end];
        if start >= 2 && &text[start - 2..start] == ", " && JOINERS.contains(&word.to_lowercase().as_str()) && word != word.to_lowercase() {
            out.replace_range(start..end, &word.to_lowercase());
        }
    }
    out
}

/// Words common enough that a capital on one mid-sentence is never a name.
const COMMON_WORDS: &[&str] = &[
    "the", "a", "an", "is", "are", "was", "were", "be", "been", "they", "we", "he", "she", "it", "you", "this", "that",
    "these", "those", "have", "has", "had", "will", "would", "can", "could", "should", "do", "does", "did", "not", "in",
    "on", "at", "of", "for", "from", "by", "about", "as", "if", "when", "then", "so", "there", "here", "what", "who",
    "how", "why", "where", "my", "your", "our", "their", "his", "her", "its", "me", "him", "them", "us", "said", "says",
    "went", "go", "going", "get", "got", "make", "made", "take", "took", "see", "saw", "know", "think", "want", "need",
    "like", "just", "also", "very", "really", "some", "any", "all", "more", "told", "asked", "called", "sent", "gave",
    "came", "left", "before", "after",
];

/// A word after one of these cannot be the end of a sentence.
const UNFINISHED: [&str; 22] = [
    "if", "of", "the", "a", "an", "to", "and", "or", "but", "when", "that", "because", "with", "for", "my", "your",
    "our", "their", "his", "her", "in", "on",
];

/// Joins the pieces of one dictation that were transcribed separately. The
/// speech model treats each piece as a whole sentence, so a join can carry a
/// full stop and a capital the speaker never meant: "on Monday. And I told
/// them" and "they Said". `names` are words that keep their capital.
pub fn join_pieces(pieces: &[String], names: &[String]) -> String {
    let mut out = String::new();
    for piece in pieces.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        if out.is_empty() {
            out.push_str(piece);
            continue;
        }
        let first: String = piece.chars().take_while(|c| c.is_alphanumeric() || *c == '\'').collect();
        let lower = first.to_lowercase();
        // "what happens if one." + "One of them can't work": a word said again after a
        // hesitation, which the model closed as a sentence. Only when the words before
        // it leave the sentence plainly unfinished ("if one"), so that "we went there."
        // + "There was no one in." keeps its full stop and both words.
        let before = lower_words(&out);
        let repeated = out.ends_with('.')
            && !out.ends_with("..")
            && before.len() >= 2
            && before[before.len() - 1] == lower
            && UNFINISHED.contains(&before[before.len() - 2].as_str())
            && !KEEP_DOUBLED.contains(&lower.as_str())
            && !lower.chars().all(|c| c.is_ascii_digit());
        if repeated {
            out.pop();
            out.push_str(&piece[first.len()..]);
            continue;
        }
        let word_count = piece.split_whitespace().count();
        let carries_on = JOINERS.contains(&lower.as_str()) && (lower != "to" || word_count <= 4);
        if carries_on && out.ends_with('.') && !out.ends_with("..") {
            out.pop();
        }
        let open = !out.ends_with(|c: char| ".?!".contains(c));
        let is_name = lower == "i" || lower.starts_with("i'") || names.iter().any(|n| n.split_whitespace().next() == Some(first.as_str()));
        out.push(' ');
        if open && !is_name && (carries_on || COMMON_WORDS.contains(&lower.as_str())) {
            out.push_str(&lower);
            out.push_str(&piece[first.len()..]);
        } else {
            out.push_str(piece);
        }
    }
    out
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
const TIME_WORDS: [&str; 6] = ["at", "by", "around", "until", "before", "after"];
const AFTER_TIME: [&str; 16] = [
    "am", "pm", "on", "and", "or", "to", "from", "for", "in", "today", "tomorrow", "tonight", "so", "but", "if", "at",
];
const GREETINGS: [&str; 3] = ["hi", "hello", "hey"];
const ASK_VERBS: [&str; 15] = [
    "do", "does", "did", "can", "could", "would", "will", "should", "is", "are", "am", "was", "were", "have", "has",
];
const ASK_SUBJECTS: [&str; 10] = ["you", "we", "they", "i", "he", "she", "it", "there", "this", "that"];
const ASK_OWNERS: [&str; 4] = ["the", "my", "your", "our"];
const ASK_PAIRS: [(&str, &str); 6] =
    [("what", "time"), ("how", "many"), ("how", "much"), ("how", "long"), ("how", "often"), ("which", "one")];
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
            let third = lower.get(k + 2).filter(|_| count >= 3).map_or("", String::as_str);
            let asks = (ASK_VERBS.contains(&first) && ASK_SUBJECTS.contains(&second) && !order)
                // "Is the warehouse open": not "do" or "have", which give orders ("Do the dishes").
                || (ASK_VERBS.contains(&first) && !matches!(first, "do" | "have") && ASK_OWNERS.contains(&second))
                || (ASK_WORDS.contains(&first) && ASK_VERBS.contains(&second))
                || (ASK_PAIRS.contains(&(first, second)) && ASK_VERBS.contains(&third));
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

    let mut out = lower_after_commas(&spoken_times(&out));

    // "at 4 30" is a time: "at 4:30".
    let spans = word_spans(&out);
    let lower = lower_words(&out);
    let mut colons = Vec::new();
    for k in 0..spans.len().saturating_sub(2) {
        let (hour, minute) = (lower[k + 1].as_str(), lower[k + 2].as_str());
        let is_time = TIME_WORDS.contains(&lower[k].as_str())
            && hour.len() <= 2
            && hour.parse::<u8>().is_ok_and(|h| (1..=12).contains(&h))
            && minute.len() == 2
            && minute.parse::<u8>().is_ok_and(|m| m < 60)
            && out[spans[k + 1].1..spans[k + 2].0] == *" "
            // "at 10 15 people are coming" is not a time: only what clearly follows a time counts.
            && (k + 3 == spans.len()
                || AFTER_TIME.contains(&lower[k + 3].as_str())
                || out[spans[k + 2].1..spans[k + 3].0].contains(|c: char| ".,?!".contains(c)));
        if is_time {
            colons.push(spans[k + 1].1);
        }
    }
    for at in colons.into_iter().rev() {
        out.replace_range(at..at + 1, ":");
    }

    // A capital at the start of every sentence, and a full stop to close.
    let mut finished = String::with_capacity(out.len() + 1);
    let mut last = 0;
    for start in sentence_starts(&out) {
        finished.push_str(&out[last..start]);
        let first = out[start..].chars().next().unwrap_or(' ');
        finished.extend(first.to_uppercase());
        last = start + first.len_utf8();
    }
    finished.push_str(&out[last..]);
    if word_spans(&finished).len() >= 3 && finished.chars().last().is_some_and(char::is_alphanumeric) {
        finished.push('.');
    }
    // Last, because the full stop in "Mrs." must not be read as a sentence end above.
    spoken_titles(&finished)
}

/// Words after which "misses" before a name is the title, not the verb:
/// "Hello, misses Schultz" but not "Everyone misses Dana".
const BEFORE_TITLE: [&str; 24] = [
    "is", "was", "hello", "hi", "hey", "dear", "to", "for", "with", "from", "and", "or", "call", "tell", "ask", "thank", "thanks",
    "see", "meet", "email", "text", "morning", "afternoon", "evening",
];

/// The speech model spells titles the way they sound: "misses Schultz",
/// "mister Lee". Before a capitalised name they are written "Mrs." and "Mr.".
fn spoken_titles(text: &str) -> String {
    let spans = word_spans(text);
    let lower = lower_words(text);
    let starts = sentence_starts(text);
    let mut out = text.to_string();
    for k in (0..spans.len().saturating_sub(1)).rev() {
        let title = match lower[k].as_str() {
            "mister" => "Mr.",
            "missus" | "missis" => "Mrs.",
            "misses" => {
                let opens = starts.contains(&spans[k].0);
                let after_comma = k > 0 && text[spans[k - 1].1..spans[k].0].contains(',');
                let after_cue = k > 0 && BEFORE_TITLE.contains(&lower[k - 1].as_str());
                if !(opens || after_comma || after_cue) {
                    continue;
                }
                "Mrs."
            }
            _ => continue,
        };
        let name = &text[spans[k + 1].0..spans[k + 1].1];
        if text[spans[k].1..spans[k + 1].0] == *" " && name.chars().next().is_some_and(char::is_uppercase) && name != "I" {
            out.replace_range(spans[k].0..spans[k].1, title);
        }
    }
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
    #[test]
    fn titles_before_names() {
        assert_eq!(add_punctuation("Hello, misses Schultz."), "Hello, Mrs. Schultz.");
        assert_eq!(add_punctuation("please call mister Lee about the invoice"), "Please call Mr. Lee about the invoice.");
        assert_eq!(add_punctuation("is misses Okafor coming on Friday"), "Is Mrs. Okafor coming on Friday.");
        assert_eq!(add_punctuation("did you email misses Okafor"), "Did you email Mrs. Okafor?");
        assert_eq!(add_punctuation("Everyone misses Dana on the team."), "Everyone misses Dana on the team.");
        assert_eq!(add_punctuation("He misses Chicago in the winter."), "He misses Chicago in the winter.");
    }

    #[test]
    fn handles_text_shaped_like_the_speech_model_writes_it() {
        assert_eq!(tidy("We need four chairs. No five chairs for the meeting room."), "We need five chairs for the meeting room.");
        assert_eq!(tidy("Book the room for Thursday. No wait. Friday."), "Book the room for Friday.");
        assert_eq!(tidy("Yesterday I bought a ladder, a six foot ladder."), "Yesterday I bought a six foot ladder.");
        assert_eq!(add_punctuation("My flight lands at four thirty and the hotel is an hour away."), "My flight lands at 4:30 and the hotel is an hour away.");
        assert_eq!(add_punctuation("We open at seven forty five on weekdays."), "We open at 7:45 on weekdays.");
        assert_eq!(add_punctuation("Bring milk, eggs, And bread"), "Bring milk, eggs, and bread.");
        for kept in [
            "We ordered four chairs. No one told the warehouse.",
            "Call him on Thursday. Sorry. Things are busy this week.",
            "Did they send four chairs? No five chairs came.",
            "I packed a ladder, a drill and a level.",
            "She looked at four thirty houses in a week.",
        ] {
            assert_eq!(add_punctuation(&tidy(kept)), kept);
        }
    }

    #[test]
    fn joins_pieces_without_false_sentence_breaks() {
        let pieces = |list: &[&str]| list.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert_eq!(join_pieces(&pieces(&["They wanted to know what happens if one.", "One of them can't work."]), &[]),
            "They wanted to know what happens if one of them can't work.");
        assert_eq!(join_pieces(&pieces(&["Yesterday we went there.", "There was no one in."]), &[]), "Yesterday we went there. There was no one in.");
        assert_eq!(join_pieces(&pieces(&["I told him that.", "That was a mistake."]), &[]), "I told him that. That was a mistake.");
        assert_eq!(join_pieces(&pieces(&["I'm sending the paperwork on Monday.", "And I told them I'd call on Wednesday.", "To check in."]), &[]),
            "I'm sending the paperwork on Monday and I told them I'd call on Wednesday to check in.");
        assert_eq!(join_pieces(&pieces(&["I called the supplier and they", "Said the shipment is delayed."]), &[]), "I called the supplier and they said the shipment is delayed.");
        assert_eq!(join_pieces(&pieces(&["Then I spoke to", "Marcus about the lease."]), &[]), "Then I spoke to Marcus about the lease.");
        assert_eq!(join_pieces(&pieces(&["We met on Monday.", "The contract is signed."]), &[]), "We met on Monday. The contract is signed.");
        assert_eq!(join_pieces(&pieces(&["Is it ready?", "And when can we ship?"]), &[]), "Is it ready? And when can we ship?");
    }

    #[test]
    fn corrections_keep_the_last_version_and_never_ordinary_words() {
        assert_eq!(tidy("we need four chairs no five chairs"), "We need five chairs");
        assert_eq!(tidy("book the room for Thursday no wait Friday"), "Book the room for Friday");
        assert_eq!(tidy("give it to the sales team I mean the support team"), "Give it to the support team");
        for kept in [
            "There is no parking no shade and no water at the site",
            "She said no actually she said no twice",
            "The answer is no wait for my email before you ship",
            "I mean it when I say the deadline is firm",
            "Send it to Maria Lopez and Maria Chen",
        ] {
            assert_eq!(tidy(kept), kept);
        }
    }

    #[test]
    fn afterthoughts_join_only_a_bare_description() {
        assert_eq!(tidy("she adopted a dog. a small brown dog"), "She adopted a small brown dog.");
        assert_eq!(tidy("He bought a car. A week later he sold it"), "He bought a car. A week later he sold it");
        assert_eq!(tidy("I painted the fence. The old fence was grey"), "I painted the fence. The old fence was grey");
    }

    #[test]
    fn times_capitals_and_closing_stops() {
        assert_eq!(add_punctuation("the train leaves at 7 45 from platform 2"), "The train leaves at 7:45 from platform 2.");
        assert_eq!(add_punctuation("the meeting is at 10 15 people are coming"), "The meeting is at 10 15 people are coming.");
        assert_eq!(add_punctuation("is the warehouse open on Sunday"), "Is the warehouse open on Sunday?");
        assert_eq!(add_punctuation("what time does the bakery open"), "What time does the bakery open?");
        assert_eq!(add_punctuation("do the dishes before you leave"), "Do the dishes before you leave.");
        assert_eq!(add_punctuation("thanks"), "Thanks");
    }

    #[test]
    fn spoken_punctuation_only_when_said() {
        assert_eq!(spoken_punctuation("first item new line second item"), "First item\nSecond item");
        assert_eq!(spoken_punctuation("are we done question mark"), "Are we done?");
        assert_eq!(spoken_punctuation("bring milk comma eggs comma and bread full stop"), "Bring milk, eggs, and bread.");
    }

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
