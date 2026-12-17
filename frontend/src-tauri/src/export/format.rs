//! Pure text formatting for team-folder exports.
//!
//! This file uses only the standard library so its tests can run on their own,
//! without building the rest of the app.

/// One transcript line, in the order it was spoken.
pub struct Line<'a> {
    pub start_seconds: Option<f64>,
    pub speaker: Option<&'a str>,
    pub text: &'a str,
}

pub const CSV_HEADER: &str = "Date,Agent,Title,Length,Outcome,Next step,Notes file,Call ID";

/// Make a string safe to use as a file or folder name on Windows and macOS.
pub fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let collapsed = collapse_whitespace(&cleaned);
    let trimmed = collapsed.trim_matches(|c: char| c == '.' || c == ' ');
    // Leave room in a filename for the date, full call identity and extension.
    let limited: String = trimmed.char_indices().take(80)
        .take_while(|(offset, c)| offset + c.len_utf8() <= 150)
        .map(|(_, c)| c).collect();
    let limited = limited.trim_end_matches(|c: char| c == '.' || c == ' ');
    if limited.is_empty() {
        "Untitled".to_string()
    } else {
        limited.to_string()
    }
}

pub fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `[mm:ss]`, or `[h:mm:ss]` past an hour.
pub fn format_timestamp(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 { seconds as u64 } else { 0 };
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("[{}:{:02}:{:02}]", h, m, s)
    } else {
        format!("[{:02}:{:02}]", m, s)
    }
}

/// `12 min`, `1 h 05 min`, or an empty string when the length is unknown.
pub fn format_duration(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| s.is_finite() && *s > 0.0) else {
        return String::new();
    };
    let minutes = ((seconds / 60.0).round() as u64).max(1);
    if minutes >= 60 {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    } else {
        format!("{} min", minutes)
    }
}

/// "You" (or the agent's name) for the microphone, "Them" for the call audio.
pub fn speaker_label(speaker: Option<&str>, my_name: &str) -> Option<String> {
    match speaker {
        Some("mic") => Some(if my_name.trim().is_empty() {
            "You".to_string()
        } else {
            my_name.trim().to_string()
        }),
        Some("system") => Some("Them".to_string()),
        _ => None,
    }
}

/// If the line is a heading (`## Title`, `**Title**`, `**Title:**`), its text.
fn heading_text(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.starts_with('#') {
        let text = trimmed.trim_start_matches('#').trim();
        let text = text.trim_matches('*').trim().trim_end_matches(':').trim();
        return (!text.is_empty()).then(|| text.to_string());
    }
    if trimmed.len() > 4 && trimmed.starts_with("**") && trimmed.ends_with("**") {
        let inner = &trimmed[2..trimmed.len() - 2];
        if !inner.contains("**") {
            let text = inner.trim().trim_end_matches(':').trim();
            return (!text.is_empty()).then(|| text.to_string());
        }
    }
    None
}

/// The body under a heading in the notes, up to the next heading.
/// Matching ignores case. Returns `None` if the heading is missing or empty.
pub fn extract_section(markdown: &str, heading: &str) -> Option<String> {
    let mut body: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in markdown.lines() {
        if let Some(title) = heading_text(line) {
            if inside {
                break;
            }
            inside = title.eq_ignore_ascii_case(heading);
            continue;
        }
        if inside {
            body.push(line);
        }
    }
    let text = body.join("\n").trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// A section flattened to one plain line for a spreadsheet cell.
pub fn section_as_cell(markdown: &str, heading: &str) -> String {
    let Some(section) = extract_section(markdown, heading) else {
        return String::new();
    };
    let plain: Vec<String> = section
        .lines()
        .map(|line| {
            let line = line.trim();
            let line = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .unwrap_or(line);
            line.replace("**", "")
        })
        .filter(|line| !line.trim().is_empty())
        .collect();
    let joined = collapse_whitespace(&plain.join("; "));
    if joined.chars().count() > 300 {
        let cut: String = joined.chars().take(297).collect();
        format!("{}...", cut.trim_end())
    } else {
        joined
    }
}

/// A short preview of a call: the Outcome line if the notes have one,
/// otherwise the first words of the transcript.
pub fn snippet(notes: Option<&str>, first_lines: &[&str]) -> String {
    if let Some(notes) = notes {
        let outcome = section_as_cell(notes, "Outcome");
        if !outcome.is_empty() {
            return truncate_chars(&outcome, 220);
        }
        let summary = section_as_cell(notes, "Summary");
        if !summary.is_empty() {
            return truncate_chars(&summary, 220);
        }
    }
    truncate_chars(&collapse_whitespace(&first_lines.join(" ")), 220)
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(3)).collect();
    format!("{}...", cut.trim_end())
}

fn csv_field(value: &str) -> String {
    let value = collapse_whitespace(value);
    // A leading = + - @ would be run as a formula by spreadsheet apps.
    let value = match value.chars().next() {
        Some('=') | Some('+') | Some('-') | Some('@') => format!("'{}", value),
        _ => value,
    };
    if value.contains(',') || value.contains('"') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// One spreadsheet row. Fields never contain line breaks, so one call is
/// always exactly one line of the file.
pub fn csv_row(fields: &[&str]) -> String {
    fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(",")
}

/// Add the row to the log, replacing the earlier row for the same call ID.
/// The call ID is the last column.
pub fn upsert_csv_row(existing: &str, call_id: &str, row: &str) -> String {
    let suffix = format!(",{}", csv_field(call_id));
    let mut lines: Vec<&str> = existing
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .collect();
    if lines.first().map(|l| *l != CSV_HEADER).unwrap_or(true) {
        lines.insert(0, CSV_HEADER);
    }
    let mut replaced = false;
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 1);
    for (i, line) in lines.iter().enumerate() {
        if i > 0 && line.ends_with(&suffix) {
            if !replaced {
                out.push(row.to_string());
                replaced = true;
            }
        } else {
            out.push((*line).to_string());
        }
    }
    if !replaced {
        out.push(row.to_string());
    }
    let mut text = out.join("\r\n");
    text.push_str("\r\n");
    text
}

/// The notes file: a header, the notes, then the full transcript.
pub fn build_markdown(
    title: &str,
    date: &str,
    agent: &str,
    length: &str,
    notes: Option<&str>,
    lines: &[Line],
    include_transcript: bool,
) -> String {
    let mut out = format!("# {}\n\n", collapse_whitespace(title));
    out.push_str(&format!("- Date: {}\n", date));
    if !agent.trim().is_empty() {
        out.push_str(&format!("- Agent: {}\n", agent.trim()));
    }
    if !length.is_empty() {
        out.push_str(&format!("- Length: {}\n", length));
    }
    out.push_str("\n## Notes\n\n");
    match notes.map(str::trim).filter(|n| !n.is_empty()) {
        Some(notes) => out.push_str(notes),
        None => out.push_str("_No notes have been written for this call yet._"),
    }
    if !include_transcript { out.push('\n'); return out; }
    out.push_str("\n\n## Transcript\n\n");
    if lines.is_empty() {
        out.push_str("_No transcript._\n");
    }
    for line in lines {
        let text = collapse_whitespace(line.text);
        if text.is_empty() {
            continue;
        }
        let time = line.start_seconds.map(format_timestamp).unwrap_or_default();
        let who = speaker_label(line.speaker, agent)
            .map(|s| format!("**{}:** ", s))
            .unwrap_or_default();
        let prefix = if time.is_empty() { String::new() } else { format!("{} ", time) };
        out.push_str(&format!("{}{}{}\n\n", prefix, who, text));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        assert_eq!(sanitize_file_name("Acme: Q4 review / pricing?"), "Acme Q4 review pricing");
        assert_eq!(sanitize_file_name("  ..  "), "Untitled");
        assert_eq!(sanitize_file_name("trailing dot."), "trailing dot");
        assert_eq!(sanitize_file_name(&"x".repeat(200)).chars().count(), 80);
        assert_eq!(sanitize_file_name(&"📞".repeat(80)), "📞".repeat(37));
        assert_eq!(sanitize_file_name("Zoë\tCall\n2"), "Zoë Call 2");
    }

    #[test]
    fn timestamps_and_lengths() {
        assert_eq!(format_timestamp(3.9), "[00:03]");
        assert_eq!(format_timestamp(125.0), "[02:05]");
        assert_eq!(format_timestamp(3725.0), "[1:02:05]");
        assert_eq!(format_timestamp(f64::NAN), "[00:00]");
        assert_eq!(format_duration(None), "");
        assert_eq!(format_duration(Some(20.0)), "1 min");
        assert_eq!(format_duration(Some(754.0)), "13 min");
        assert_eq!(format_duration(Some(3900.0)), "1 h 05 min");
    }

    #[test]
    fn speakers() {
        assert_eq!(speaker_label(Some("mic"), ""), Some("You".into()));
        assert_eq!(speaker_label(Some("mic"), " Dana "), Some("Dana".into()));
        assert_eq!(speaker_label(Some("system"), "Dana"), Some("Them".into()));
        assert_eq!(speaker_label(None, "Dana"), None);
        assert_eq!(speaker_label(Some("Audio"), "Dana"), None);
    }

    const NOTES: &str = "# Acme call\n\n**Outcome**\n\nThey want a proposal, pending budget sign-off. [04:10]\n\n## Needs and pain points\n- Slow reporting [01:02]\n- **Cost** of seats [02:30]\n\n**Next step:**\nSend proposal by Friday.\n\n## Follow-up message\nHi Sam,\n\nThanks for today.\n";

    #[test]
    fn sections_are_found_under_either_heading_style() {
        assert_eq!(
            extract_section(NOTES, "outcome").as_deref(),
            Some("They want a proposal, pending budget sign-off. [04:10]")
        );
        assert_eq!(extract_section(NOTES, "Next step").as_deref(), Some("Send proposal by Friday."));
        assert_eq!(
            extract_section(NOTES, "Follow-up message").as_deref(),
            Some("Hi Sam,\n\nThanks for today.")
        );
        assert_eq!(extract_section(NOTES, "Budget"), None);
        assert_eq!(extract_section("## Outcome\n\n## Next step\nCall back", "Outcome"), None);
    }

    #[test]
    fn cells_are_single_plain_lines() {
        assert_eq!(
            section_as_cell(NOTES, "Needs and pain points"),
            "Slow reporting [01:02]; Cost of seats [02:30]"
        );
        assert_eq!(section_as_cell(NOTES, "Missing"), "");
        let long = format!("## Outcome\n{}", "word ".repeat(200));
        assert!(section_as_cell(&long, "Outcome").chars().count() <= 300);
    }

    #[test]
    fn snippets_prefer_the_outcome() {
        assert!(snippet(Some(NOTES), &["hello"]).starts_with("They want a proposal"));
        assert_eq!(snippet(Some("## Other\nx"), &["Hi there.", "Thanks  for joining."]), "Hi there. Thanks for joining.");
        assert_eq!(snippet(None, &[]), "");
        assert!(snippet(None, &[&"a ".repeat(400)]).ends_with("..."));
    }

    #[test]
    fn csv_rows_escape_and_stay_on_one_line() {
        assert_eq!(csv_row(&["a", "b, c", "say \"hi\"", "two\nlines"]), "a,\"b, c\",\"say \"\"hi\"\"\",two lines");
        assert_eq!(csv_row(&["=SUM(A1)", "-5", "ok"]), "'=SUM(A1),'-5,ok");
    }

    #[test]
    fn log_rows_are_added_then_replaced() {
        let first = upsert_csv_row("", "id-1", &csv_row(&["2026-12-10", "Dana", "Acme", "", "", "", "a.md", "id-1"]));
        assert_eq!(first, format!("{}\r\n2026-12-10,Dana,Acme,,,,a.md,id-1\r\n", CSV_HEADER));
        let second = upsert_csv_row(&first, "id-2", &csv_row(&["2026-12-11", "Dana", "Beta", "", "", "", "b.md", "id-2"]));
        assert_eq!(second.lines().count(), 3);
        let updated = upsert_csv_row(&second, "id-1", &csv_row(&["2026-12-10", "Dana", "Acme", "5 min", "Won", "", "a.md", "id-1"]));
        let lines: Vec<&str> = updated.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], "2026-12-10,Dana,Acme,5 min,Won,,a.md,id-1");
        assert_eq!(lines[2], "2026-12-11,Dana,Beta,,,,b.md,id-2");
        // An ID that is only the tail of another ID must not match it.
        let other = upsert_csv_row(&updated, "1", &csv_row(&["d", "a", "t", "", "", "", "c.md", "1"]));
        assert_eq!(other.lines().count(), 4);
    }

    #[test]
    fn notes_file_has_notes_then_transcript() {
        let lines = [
            Line { start_seconds: Some(3.0), speaker: Some("mic"), text: "Hello  there" },
            Line { start_seconds: Some(9.0), speaker: Some("system"), text: "Hi" },
            Line { start_seconds: None, speaker: None, text: "Imported line" },
            Line { start_seconds: Some(12.0), speaker: Some("mic"), text: "   " },
        ];
        let md = build_markdown("Acme  call", "2026-12-10", "Dana", "13 min", Some("**Outcome**\nGood."), &lines, true);
        assert!(md.starts_with("# Acme call\n\n- Date: 2026-12-10\n- Agent: Dana\n- Length: 13 min\n\n## Notes\n\n**Outcome**\nGood.\n\n## Transcript\n\n"));
        assert!(md.contains("[00:03] **Dana:** Hello there\n\n[00:09] **Them:** Hi\n\nImported line\n\n"));
        assert!(!md.contains("[00:12]"));
        let empty = build_markdown("T", "2026-12-10", "", "", None, &[], true);
        assert!(empty.contains("_No notes have been written for this call yet._"));
        assert!(empty.contains("_No transcript._"));
        assert!(!empty.contains("Agent:"));
    }
}
