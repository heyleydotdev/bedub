//! A Script's lines: their text, timing and Voice.

use serde::{Deserialize, Deserializer, Serialize};

/// One Script line: a timed unit of speech, spoken by one Voice.
///
/// `start_ms` and `end_ms` are absent on lines written before Script lines were timed;
/// `voice` is the Voice's name and is absent when the line names none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptLine {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
}

/// Reads a Script of either shape: one object per line, or the bare text string older
/// builds wrote. An entry of neither shape is skipped, so one bad line cannot empty a Script.
pub fn deserialize_lines<'de, D>(deserializer: D) -> Result<Vec<ScriptLine>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(lines_from_json(serde_json::Value::deserialize(
        deserializer,
    )?))
}

fn lines_from_json(value: serde_json::Value) -> Vec<ScriptLine> {
    match value {
        serde_json::Value::Array(entries) => {
            entries.into_iter().filter_map(line_from_json).collect()
        }
        // shortcut: an unknown Script shape reads empty and the next save overwrites it; upgrade when older builds must read this shape.
        _ => Vec::new(),
    }
}

fn line_from_json(value: serde_json::Value) -> Option<ScriptLine> {
    match value {
        serde_json::Value::String(text) => Some(ScriptLine {
            text,
            ..ScriptLine::default()
        }),
        value @ serde_json::Value::Object(_) => serde_json::from_value(value).ok(),
        _ => None,
    }
}

/// `MM:SS.mmm`, minutes growing past two digits when a line runs that long.
pub fn format_time(ms: u64) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// How long a new line lasts when its End is left at the default.
pub const DEFAULT_LINE_MS: u64 = 2_000;

/// The next draft's Start, End and Voice, from the Script so far.
pub struct LineDefaults {
    pub start_ms: u64,
    pub end_ms: u64,
    pub voice: Option<String>,
}

/// The next line's defaults: Start follows the last line's End, End is two seconds
/// later, and Voice follows the last line or falls back to the first downloaded Voice.
pub fn line_defaults(lines: &[ScriptLine], first_downloaded_voice: Option<&str>) -> LineDefaults {
    let start_ms = lines.last().and_then(|line| line.end_ms).unwrap_or(0);
    let voice = lines
        .last()
        .and_then(|line| line.voice.clone())
        .or_else(|| first_downloaded_voice.map(str::to_owned));
    LineDefaults {
        start_ms,
        end_ms: start_ms.saturating_add(DEFAULT_LINE_MS),
        voice,
    }
}

/// The line a composer draft describes, or the inline message that refuses it.
pub fn line_from_fields(
    start: &str,
    end: &str,
    text: &str,
    voice: Option<String>,
) -> Result<ScriptLine, String> {
    let start =
        parse_time(start).map_err(|_| "Enter a start time like 0:12.500 or 12.5.".to_owned())?;
    let end = parse_time(end).map_err(|_| "Enter an end time like 0:12.500 or 12.5.".to_owned())?;
    if end <= start {
        return Err("The end time must come after the start time.".to_owned());
    }
    // A Script line is one line of speech: line breaks and repeated spaces collapse,
    // because the Voice models take a single line.
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err("Type the line's text.".to_owned());
    }
    Ok(ScriptLine {
        text: text.to_owned(),
        start_ms: Some(start),
        end_ms: Some(end),
        voice,
    })
}

/// Reads `MM:SS.mmm`, `MM:SS`, or plain seconds, and returns milliseconds.
pub fn parse_time(input: &str) -> Result<u64, String> {
    let input = input.trim();
    let invalid = || "Enter a time like 0:12.500 or 12.5.".to_owned();
    if input.is_empty() {
        return Err(invalid());
    }
    let (minutes, seconds) = match input.split_once(':') {
        Some((minutes, seconds)) => {
            // A second colon would make this a shape the editor does not show.
            if seconds.contains(':') {
                return Err(invalid());
            }
            let minutes = minutes.trim().parse::<u64>().map_err(|_| invalid())?;
            (Some(minutes), seconds.trim())
        }
        None => (None, input),
    };
    let seconds = seconds.parse::<f64>().map_err(|_| invalid())?;
    if !seconds.is_finite() || seconds < 0. {
        return Err(invalid());
    }
    // With minutes present the seconds part is a field, not a total.
    if minutes.is_some() && seconds >= 60. {
        return Err(invalid());
    }
    let millis = (seconds * 1000.).round() as u64;
    minutes
        .map_or(Some(0), |minutes| minutes.checked_mul(60_000))
        .and_then(|total| total.checked_add(millis))
        .ok_or_else(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_formats_as_minutes_seconds_and_milliseconds() {
        assert_eq!(format_time(0), "00:00.000");
        assert_eq!(format_time(83_500), "01:23.500");
        assert_eq!(format_time(7_432_100), "123:52.100");
    }

    #[test]
    fn the_canonical_shape_round_trips() {
        for ms in [0, 1, 999, 1_000, 59_999, 60_000, 3_599_999, 7_432_100] {
            assert_eq!(
                format_time(ms),
                format_time(parse_time(&format_time(ms)).unwrap())
            );
        }
    }

    #[test]
    fn minutes_seconds_and_plain_seconds_all_parse() {
        assert_eq!(parse_time("01:23.500"), Ok(83_500));
        assert_eq!(parse_time("1:23.5"), Ok(83_500));
        assert_eq!(parse_time("01:23"), Ok(83_000));
        assert_eq!(parse_time("83.5"), Ok(83_500));
        assert_eq!(parse_time(" 12 "), Ok(12_000));
        assert_eq!(parse_time("0.0005"), Ok(1));
    }

    #[test]
    fn a_malformed_time_is_refused() {
        for input in ["", "  ", "abc", "1:75", "1:2:3", "-1", "NaN", "inf"] {
            assert!(parse_time(input).is_err(), "{input:?} is not a time");
        }
    }

    #[test]
    fn text_lines_from_older_builds_load_without_timing_or_voice() {
        let lines = lines_from_json(serde_json::json!(["First", "Second"]));

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "First");
        assert_eq!(lines[0].start_ms, None);
        assert_eq!(lines[0].end_ms, None);
        assert_eq!(lines[0].voice, None);
    }

    #[test]
    fn a_timed_line_keeps_every_field() {
        let lines = lines_from_json(serde_json::json!([
            {"text": "First", "start_ms": 1000, "end_ms": 3000, "voice": "Sanjaya"}
        ]));

        assert_eq!(
            lines,
            [ScriptLine {
                text: "First".to_owned(),
                start_ms: Some(1_000),
                end_ms: Some(3_000),
                voice: Some("Sanjaya".to_owned()),
            }]
        );
    }

    #[test]
    fn a_bad_entry_is_skipped_without_losing_its_neighbours() {
        let lines = lines_from_json(serde_json::json!(["Kept", 7, {"text": "Also kept"}]));

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Kept");
        assert_eq!(lines[1].text, "Also kept");
    }

    #[test]
    fn an_object_without_text_is_skipped_without_losing_its_neighbours() {
        let lines = lines_from_json(serde_json::json!([
            {"text": "Kept", "start_ms": 0, "end_ms": 1000},
            {"start_ms": 5},
            {"text": "Also kept"}
        ]));

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Kept");
        assert_eq!(lines[1].text, "Also kept");
    }

    #[test]
    fn a_script_of_another_shape_reads_as_empty() {
        assert!(lines_from_json(serde_json::json!(7)).is_empty());
        assert!(lines_from_json(serde_json::json!({"text": "Not an array"})).is_empty());
    }

    #[test]
    fn a_time_too_large_to_store_is_refused() {
        assert_eq!(
            parse_time("18446744073709551615:00.000"),
            Err("Enter a time like 0:12.500 or 12.5.".to_owned())
        );
    }

    #[test]
    fn a_draft_becomes_a_trimmed_timed_line_with_its_voice() {
        let line = line_from_fields("0:01.500", "00:03", "  Hello  ", Some("Sanjaya".to_owned()));

        assert_eq!(
            line,
            Ok(ScriptLine {
                text: "Hello".to_owned(),
                start_ms: Some(1_500),
                end_ms: Some(3_000),
                voice: Some("Sanjaya".to_owned()),
            })
        );
    }

    #[test]
    fn a_draft_collapses_line_breaks_and_repeated_spaces() {
        let line = line_from_fields("0:01", "0:02", "  First\nsecond\t third  ", None).unwrap();

        assert_eq!(
            line.text, "First second third",
            "a Script line is stored as one line"
        );
    }

    #[test]
    fn a_draft_names_the_field_that_needs_fixing() {
        assert_eq!(
            line_from_fields("nope", "0:03", "Text", None),
            Err("Enter a start time like 0:12.500 or 12.5.".to_owned())
        );
        assert_eq!(
            line_from_fields("0:01", "nope", "Text", None),
            Err("Enter an end time like 0:12.500 or 12.5.".to_owned())
        );
        assert_eq!(
            line_from_fields("0:01", "0:01", "Text", None),
            Err("The end time must come after the start time.".to_owned())
        );
        assert_eq!(
            line_from_fields("0:01", "0:02", "   ", None),
            Err("Type the line's text.".to_owned())
        );
    }

    #[test]
    fn an_empty_script_defaults_the_next_line_to_the_first_two_seconds() {
        let defaults = line_defaults(&[], Some("Sanjaya"));

        assert_eq!((defaults.start_ms, defaults.end_ms), (0, DEFAULT_LINE_MS));
        assert_eq!(defaults.voice.as_deref(), Some("Sanjaya"));
    }

    #[test]
    fn the_next_line_follows_the_last_lines_end_and_voice() {
        let lines = [
            ScriptLine {
                text: "One".to_owned(),
                start_ms: Some(0),
                end_ms: Some(1_500),
                voice: Some("Sanjaya".to_owned()),
            },
            ScriptLine {
                text: "Two".to_owned(),
                start_ms: Some(1_500),
                end_ms: Some(4_000),
                voice: Some("Roshan".to_owned()),
            },
        ];

        let defaults = line_defaults(&lines, Some("Sanjaya"));

        assert_eq!((defaults.start_ms, defaults.end_ms), (4_000, 6_000));
        assert_eq!(
            defaults.voice.as_deref(),
            Some("Roshan"),
            "the Voice follows the line above"
        );
    }

    #[test]
    fn a_last_line_without_a_voice_falls_back_to_the_first_downloaded_voice() {
        let lines = [ScriptLine {
            text: "One".to_owned(),
            start_ms: Some(0),
            end_ms: Some(500),
            voice: None,
        }];

        assert_eq!(
            line_defaults(&lines, Some("Sanjaya")).voice.as_deref(),
            Some("Sanjaya")
        );
        assert_eq!(line_defaults(&lines, None).voice, None);
    }

    #[test]
    fn a_default_end_saturates_rather_than_overflowing() {
        let lines = [ScriptLine {
            text: "One".to_owned(),
            start_ms: Some(0),
            end_ms: Some(u64::MAX),
            voice: None,
        }];

        assert_eq!(line_defaults(&lines, None).end_ms, u64::MAX);
    }
}
