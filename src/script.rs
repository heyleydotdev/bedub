//! A Script's lines and the text they are edited as.

/// The Script lines of `text`: one per line break, each trimmed.
pub fn lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| line.trim().to_owned())
        .collect()
}

/// The text a Script's lines are edited as.
pub fn text(lines: &[String]) -> String {
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_written_on_several_lines_becomes_one_line_per_line() {
        assert_eq!(
            lines("First line\nSecond line"),
            ["First line", "Second line"]
        );
    }

    #[test]
    fn every_line_is_trimmed_like_it_was_on_commit() {
        assert_eq!(lines("  One  \n\t Two\t"), ["One", "Two"]);
    }

    #[test]
    fn an_empty_script_is_one_empty_line() {
        assert_eq!(lines(""), [""]);
    }

    #[test]
    fn a_final_line_break_keeps_an_empty_line_for_the_next_line() {
        assert_eq!(lines("One\n"), ["One", ""]);
    }

    #[test]
    fn every_kind_of_line_break_starts_a_new_line() {
        assert_eq!(
            lines("One\r\nTwo\rThree\nFour"),
            ["One", "Two", "Three", "Four"]
        );
    }

    #[test]
    fn lines_round_trip_through_text() {
        let lines = ["One".to_owned(), "".to_owned(), "Two".to_owned()];

        assert_eq!(super::lines(&text(&lines)), ["One", "", "Two"]);
    }
}
