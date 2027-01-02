//! Subtitle files: the format registry and parsers that turn cues into Script lines.

use std::{fs, path::Path};

use crate::script::ScriptLine;

/// What Import says when a file has no well-formed cue with text and a timeframe.
pub const NO_USABLE_CUES_ERROR: &str = "No usable subtitle lines were found in this file.";

/// One readable Subtitle file format. Add a format here, with its parser and extensions,
/// and the picker and Import pick it up through the registry.
pub struct SubtitleFormat {
    /// Lowercase file extensions without the dot.
    pub extensions: &'static [&'static str],
    parse: fn(&str) -> Result<Vec<ScriptLine>, String>,
}

impl SubtitleFormat {
    /// Parses a decoded file body into Script lines, skipping malformed cues.
    pub fn parse(&self, text: &str) -> Result<Vec<ScriptLine>, String> {
        (self.parse)(text)
    }
}

/// Every format Import accepts, in picker order.
pub const FORMATS: &[SubtitleFormat] = &[SubtitleFormat {
    extensions: &["srt"],
    parse: parse_srt,
}];

/// The format whose extension matches `path`, case-insensitively.
pub fn format_for_path(path: &Path) -> Option<&'static SubtitleFormat> {
    let extension = path.extension()?.to_str()?;
    FORMATS.iter().find(|format| {
        format
            .extensions
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(extension))
    })
}

/// The extensions Import accepts, for file dialogs and refusal messages.
pub fn extensions() -> Vec<&'static str> {
    FORMATS
        .iter()
        .flat_map(|format| format.extensions.iter().copied())
        .collect()
}

/// Reads `path`, validates its format and UTF-8 encoding, and returns its usable Script lines.
pub fn parse_file(path: &Path) -> Result<Vec<ScriptLine>, String> {
    let format = format_for_path(path).ok_or_else(|| {
        let choices = extensions()
            .into_iter()
            .map(|extension| format!(".{extension}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!("Unsupported subtitle file type. Choose a {choices} file.")
    })?;
    let bytes =
        fs::read(path).map_err(|error| format!("Could not read the subtitle file: {error}"))?;
    let text = decode_utf8(&bytes)?;
    format.parse(text)
}

fn decode_utf8(bytes: &[u8]) -> Result<&str, String> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    std::str::from_utf8(bytes).map_err(|_| "The subtitle file is not valid UTF-8.".to_owned())
}

/// Parses SubRip cues in file order, skipping entries with bad times or no text.
fn parse_srt(text: &str) -> Result<Vec<ScriptLine>, String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = Vec::new();
    let mut cues = Vec::new();
    for line in normalized.lines().chain(std::iter::once("")) {
        if line.trim().is_empty() {
            if !lines.is_empty() {
                if let Some(cue) = parse_cue(&lines) {
                    cues.push(cue);
                }
                lines.clear();
            }
        } else {
            lines.push(line);
        }
    }
    if cues.is_empty() {
        Err(NO_USABLE_CUES_ERROR.to_owned())
    } else {
        Ok(cues)
    }
}

fn parse_cue(lines: &[&str]) -> Option<ScriptLine> {
    let timing_index = if lines[0].contains("-->") {
        0
    } else if lines.get(1).is_some_and(|line| line.contains("-->")) {
        1
    } else {
        return None;
    };
    let (start_text, end_text) = lines[timing_index].split_once("-->")?;
    let start = parse_timestamp(start_text.split_whitespace().next()?)?;
    let end = parse_timestamp(end_text.split_whitespace().next()?)?;
    if end <= start {
        return None;
    }
    let raw = lines[timing_index + 1..].join("\n");
    let text = strip_markup(&raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return None;
    }
    Some(ScriptLine {
        text,
        start_ms: Some(start),
        end_ms: Some(end),
        voice: None,
    })
}

/// Parses `HH:MM:SS,mmm` or `HH:MM:SS.mmm`, with hours growing past two digits.
fn parse_timestamp(value: &str) -> Option<u64> {
    let mut parts = value.split(':');
    let hours = parts.next()?;
    let minutes = parts.next()?;
    let rest = parts.next()?;
    if parts.next().is_some() || hours.len() < 2 || minutes.len() != 2 {
        return None;
    }
    let (seconds, millis) = rest.split_once(|c| c == ',' || c == '.')?;
    if seconds.len() != 2 || millis.len() != 3 {
        return None;
    }
    if ![hours, minutes, seconds, millis]
        .iter()
        .all(|part| part.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let hours: u64 = hours.parse().ok()?;
    let minutes: u64 = minutes.parse().ok()?;
    let seconds: u64 = seconds.parse().ok()?;
    let millis: u64 = millis.parse().ok()?;
    if minutes >= 60 || seconds >= 60 {
        return None;
    }
    hours
        .checked_mul(3_600_000)?
        .checked_add(minutes * 60_000)?
        .checked_add(seconds * 1_000)?
        .checked_add(millis)
}

/// Drops simple `<...>` tags and `{...}` positioning codes, keeping all other text.
fn strip_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '<' && character != '{' {
            out.push(character);
            continue;
        }
        let close = if character == '<' { '>' } else { '}' };
        let mut buffered = String::new();
        let mut closed = false;
        for next in chars.by_ref() {
            if next == close {
                closed = true;
                break;
            }
            buffered.push(next);
        }
        if !closed {
            out.push(character);
            out.push_str(&buffered);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn line(text: &str, start_ms: u64, end_ms: u64) -> ScriptLine {
        ScriptLine {
            text: text.to_owned(),
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
            voice: None,
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bedub-subtitle-{label}-{}",
            crate::project::now_millis()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn srt_cues_become_script_lines_in_file_order_with_their_times() {
        let body = "1\r\n00:00:01,000 --> 00:00:02,500\r\nFirst <i>line</i>\r\ncontinued\r\n\r\n\
                    2\r\n00:00:03.250 --> 00:00:04.750\r\n{\\an8}Second  line\r\n";

        let lines = parse_srt(body).unwrap();

        assert_eq!(
            lines,
            [
                line("First line continued", 1_000, 2_500),
                line("Second line", 3_250, 4_750),
            ]
        );
    }

    #[test]
    fn malformed_cues_are_skipped_without_losing_their_neighbours() {
        let body = "\
1
not a time --> 00:00:02,000
Bad timing

2
00:00:02,000 --> 00:00:02,000
Empty timeframe

3
00:00:03,000 --> 00:00:04,000
   

4
00:00:05,000 --> 00:00:06,000
Kept

5
00:00:07,000 --> 00:00:06,000
Reversed
";

        let lines = parse_srt(body).unwrap();

        assert_eq!(lines, [line("Kept", 5_000, 6_000)]);
    }

    #[test]
    fn a_file_without_any_usable_cue_is_refused() {
        assert_eq!(
            parse_srt("1\n00:00:01,000 --> 00:00:02,000\n\n").unwrap_err(),
            NO_USABLE_CUES_ERROR
        );
        assert_eq!(parse_srt("").unwrap_err(), NO_USABLE_CUES_ERROR);
    }

    #[test]
    fn hours_may_grow_past_two_digits() {
        assert_eq!(
            parse_srt("1\n100:00:00,000 --> 100:00:01,000\nLong\n").unwrap(),
            [line("Long", 360_000_000, 360_001_000)]
        );
    }

    #[test]
    fn extensions_select_the_parser_case_insensitively() {
        assert_eq!(
            format_for_path(&PathBuf::from("EPISODE.SRT")).map(|format| format.extensions),
            Some(&["srt"][..])
        );
    }

    #[test]
    fn the_registry_lists_the_accepted_extensions() {
        assert_eq!(extensions(), ["srt"]);
    }

    #[test]
    fn parse_file_strips_a_utf8_bom() {
        let dir = temp_dir("bom");
        let srt = dir.join("episode.srt");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"1\n00:00:00,000 --> 00:00:01,000\nHello\n");
        fs::write(&srt, bytes).unwrap();

        assert_eq!(parse_file(&srt).unwrap(), [line("Hello", 0, 1_000)]);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn parse_file_refuses_invalid_utf8() {
        let dir = temp_dir("invalid-utf8");
        let invalid = dir.join("invalid.srt");
        fs::write(&invalid, [0xFF, 0xFE, 0x00]).unwrap();

        assert_eq!(
            parse_file(&invalid).unwrap_err(),
            "The subtitle file is not valid UTF-8."
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn parse_file_refuses_an_unsupported_extension() {
        let dir = temp_dir("foreign-type");
        let foreign = dir.join("notes.txt");
        fs::write(&foreign, b"whatever").unwrap();

        assert_eq!(
            parse_file(&foreign).unwrap_err(),
            "Unsupported subtitle file type. Choose a .srt file."
        );

        let _ = fs::remove_dir_all(dir);
    }
}
