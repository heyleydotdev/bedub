//! A Script's lines and the text they are edited as.

/// The Script lines of `text`: one per line break, each trimmed. Empty text has no lines.
pub fn parse_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| line.trim().to_owned())
        .collect()
}

/// The text a Script's lines are edited as.
pub fn join_lines(lines: &[String]) -> String {
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_written_on_several_lines_becomes_one_line_per_line() {
        assert_eq!(
            parse_lines("First line\nSecond line"),
            ["First line", "Second line"]
        );
    }

    #[test]
    fn every_line_is_trimmed_like_it_was_on_commit() {
        assert_eq!(parse_lines("  One  \n\t Two\t"), ["One", "Two"]);
    }

    #[test]
    fn an_empty_script_has_no_lines() {
        assert!(parse_lines("").is_empty());
    }

    #[test]
    fn a_final_line_break_keeps_an_empty_line_for_the_next_line() {
        assert_eq!(parse_lines("One\n"), ["One", ""]);
    }

    #[test]
    fn every_kind_of_line_break_starts_a_new_line() {
        assert_eq!(
            parse_lines("One\r\nTwo\rThree\nFour"),
            ["One", "Two", "Three", "Four"]
        );
    }

    #[test]
    fn lines_round_trip_through_text() {
        let lines = ["One".to_owned(), "".to_owned(), "Two".to_owned()];

        assert_eq!(join_lines(&lines), "One\n\nTwo");
        assert_eq!(parse_lines("One\n\nTwo"), ["One", "", "Two"]);
    }
}
