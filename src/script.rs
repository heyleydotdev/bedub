//! A Script's lines and the rule for where editing goes next.

/// Writes the text of line `index`, trimmed, adding empty lines up to `index` if needed.
pub fn set_line(lines: &mut Vec<String>, index: usize, text: &str) {
    while lines.len() <= index {
        lines.push(String::new());
    }
    lines[index] = text.trim().to_owned();
}

/// The line Enter should move to: the next one, added empty when `index` is the last.
pub fn advance_line(lines: &mut Vec<String>, index: usize) -> usize {
    while lines.len() < index + 2 {
        lines.push(String::new());
    }
    index + 1
}

/// Removes line `index` when it is blank; returns the line to edit and the caret at its end.
pub fn remove_blank_line(lines: &mut Vec<String>, index: usize) -> Option<(usize, usize)> {
    if !lines.get(index)?.trim().is_empty() {
        return None;
    }
    lines.remove(index);
    let line = index.saturating_sub(1);
    let caret = lines.get(line).map_or(0, String::len);
    Some((line, caret))
}

/// Pasted text as Script lines: one per line break, trimmed, without the final empty piece.
pub fn split_paste(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = normalized
        .split('\n')
        .map(|line| line.trim().to_owned())
        .collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_line_writes_the_first_line_of_an_empty_script() {
        let mut lines = Vec::new();

        set_line(&mut lines, 0, "  Hello there  ");

        assert_eq!(lines, ["Hello there"]);
    }

    #[test]
    fn set_line_updates_one_line_and_leaves_the_others_alone() {
        let mut lines = vec!["One".to_owned(), "Two".to_owned()];

        set_line(&mut lines, 1, "Second");

        assert_eq!(lines, ["One", "Second"]);
    }

    #[test]
    fn enter_on_the_last_line_adds_an_empty_line_below_it() {
        let mut lines = vec!["One".to_owned()];

        assert_eq!(advance_line(&mut lines, 0), 1);
        assert_eq!(lines, ["One", ""]);
    }

    #[test]
    fn enter_between_lines_moves_to_the_next_line_without_adding_one() {
        let mut lines = vec!["One".to_owned(), "Two".to_owned()];

        assert_eq!(advance_line(&mut lines, 0), 1);
        assert_eq!(lines, ["One", "Two"]);
    }

    #[test]
    fn backspace_in_a_blank_line_removes_it_and_ends_the_previous_line() {
        let mut lines = vec!["One".to_owned(), "  ".to_owned()];

        assert_eq!(remove_blank_line(&mut lines, 1), Some((0, 3)));
        assert_eq!(lines, ["One"]);
    }

    #[test]
    fn backspace_in_a_line_with_text_leaves_it_alone() {
        let mut lines = vec!["One".to_owned()];

        assert_eq!(remove_blank_line(&mut lines, 0), None);
        assert_eq!(lines, ["One"]);
    }

    #[test]
    fn removing_the_only_line_leaves_an_empty_script() {
        let mut lines = vec![String::new()];

        assert_eq!(remove_blank_line(&mut lines, 0), Some((0, 0)));
        assert!(lines.is_empty());
    }

    #[test]
    fn pasted_text_splits_on_every_kind_of_line_break() {
        assert_eq!(
            split_paste("One\nTwo\r\nThree\rFour"),
            ["One", "Two", "Three", "Four"]
        );
    }

    #[test]
    fn pasted_lines_are_trimmed_like_committed_lines() {
        assert_eq!(split_paste("  One  \n\t Two\t"), ["One", "Two"]);
    }

    #[test]
    fn pasted_text_keeps_blank_lines_but_not_the_final_break() {
        assert_eq!(split_paste("One\n\nTwo\n"), ["One", "", "Two"]);
    }
}
