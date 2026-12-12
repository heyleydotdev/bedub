//! Transliterates Latin ("Singlish") text into Unicode Sinhala as the user types.
//!
//! Follows the convention of the Sipon phonetic keyboard: a consonant with no vowel
//! becomes a dead consonant (`m` -> ම්), and the vowel typed after it becomes its sign
//! (`maa` -> මා). Letters Latin lacks use Shift (`N` ණ, `L` ළ, `T` ඨ, `D` ඩ, `S` ශ).
//! The scheme itself is documented here rather than copied from that keyboard's data.

use gpui_kit::component::input::{InputEdit, Rope};

/// A matched unit of the Latin input.
#[derive(Clone, Copy)]
enum Token {
    Vowel {
        independent: &'static str,
        sign: &'static str,
    },
    Consonant(&'static str),
    /// The anusvara (`ං`), which takes no hal.
    Anusvara,
    /// Anything Latin cannot express: digits, punctuation, unknown letters.
    Other(char),
}

/// Longest pattern first so `aa` wins over `a` and `th` over `t`.
const TOKENS: &[(&str, Token)] = &[
    (
        "aee",
        Token::Vowel {
            independent: "ඈ",
            sign: "ෑ",
        },
    ),
    (
        "ruu",
        Token::Vowel {
            independent: "ඎ",
            sign: "ෲ",
        },
    ),
    (
        "aa",
        Token::Vowel {
            independent: "ආ",
            sign: "ා",
        },
    ),
    (
        "ae",
        Token::Vowel {
            independent: "ඇ",
            sign: "ැ",
        },
    ),
    (
        "ai",
        Token::Vowel {
            independent: "ඓ",
            sign: "ෛ",
        },
    ),
    (
        "au",
        Token::Vowel {
            independent: "ඖ",
            sign: "ෞ",
        },
    ),
    (
        "ee",
        Token::Vowel {
            independent: "ඒ",
            sign: "ේ",
        },
    ),
    (
        "ii",
        Token::Vowel {
            independent: "ඊ",
            sign: "ී",
        },
    ),
    (
        "oo",
        Token::Vowel {
            independent: "ඕ",
            sign: "ෝ",
        },
    ),
    (
        "uu",
        Token::Vowel {
            independent: "ඌ",
            sign: "ූ",
        },
    ),
    (
        "ru",
        Token::Vowel {
            independent: "ඍ",
            sign: "ෘ",
        },
    ),
    ("chh", Token::Consonant("ඡ")),
    ("thh", Token::Consonant("ථ")),
    ("dhh", Token::Consonant("ඪ")),
    ("kh", Token::Consonant("ඛ")),
    ("gh", Token::Consonant("ඝ")),
    ("ch", Token::Consonant("ච")),
    ("jh", Token::Consonant("ඣ")),
    ("th", Token::Consonant("ත")),
    ("dh", Token::Consonant("ධ")),
    ("sh", Token::Consonant("ෂ")),
    ("ng", Token::Anusvara),
    ("ny", Token::Consonant("ඤ")),
    ("ph", Token::Consonant("ඵ")),
    ("bh", Token::Consonant("භ")),
    (
        "a",
        Token::Vowel {
            independent: "අ",
            sign: "",
        },
    ),
    (
        "e",
        Token::Vowel {
            independent: "එ",
            sign: "ෙ",
        },
    ),
    (
        "i",
        Token::Vowel {
            independent: "ඉ",
            sign: "ි",
        },
    ),
    (
        "o",
        Token::Vowel {
            independent: "ඔ",
            sign: "ො",
        },
    ),
    (
        "u",
        Token::Vowel {
            independent: "උ",
            sign: "ු",
        },
    ),
    ("k", Token::Consonant("ක")),
    ("g", Token::Consonant("ග")),
    ("c", Token::Consonant("ච")),
    ("j", Token::Consonant("ජ")),
    ("t", Token::Consonant("ට")),
    ("d", Token::Consonant("ද")),
    ("n", Token::Consonant("න")),
    ("p", Token::Consonant("ප")),
    ("b", Token::Consonant("බ")),
    ("m", Token::Consonant("ම")),
    ("y", Token::Consonant("ය")),
    ("r", Token::Consonant("ර")),
    ("l", Token::Consonant("ල")),
    ("w", Token::Consonant("ව")),
    ("v", Token::Consonant("ව")),
    ("s", Token::Consonant("ස")),
    ("h", Token::Consonant("හ")),
    ("f", Token::Consonant("ෆ")),
];

/// Shifted consonants, which Latin letters cannot otherwise reach.
const SHIFTED: &[(char, &str)] = &[('N', "ණ"), ('L', "ළ"), ('T', "ඨ"), ('D', "ඩ"), ('S', "ශ")];

/// Transliterates one Latin word. Separators (spaces, punctuation) are passed through.
pub fn transliterate(word: &str) -> String {
    let word = lowercase_sentence_start(word);
    let tokens = tokenize(&word);
    let mut out = String::new();
    let mut index = 0;
    while index < tokens.len() {
        match tokens[index] {
            Token::Consonant(base) => {
                out.push_str(base);
                match tokens.get(index + 1) {
                    Some(Token::Vowel { sign, .. }) => {
                        out.push_str(sign);
                        index += 2;
                    }
                    _ => {
                        out.push('්');
                        index += 1;
                    }
                }
            }
            Token::Vowel { independent, .. } => {
                out.push_str(independent);
                index += 1;
            }
            Token::Anusvara => {
                out.push('ං');
                index += 1;
            }
            Token::Other(character) => {
                out.push(character);
                index += 1;
            }
        }
    }
    out
}

/// The word being typed: its Latin source and where its Sinhala rendering sits.
#[derive(Default)]
pub struct LatinTyping {
    word: Option<ComposingWord>,
    /// Bumped by [`LatinTyping::reset`], so a queued rewrite can tell it is stale.
    epoch: u64,
    /// A rewrite is queued but has not landed; the next edit's offsets describe
    /// the text before it, so the word cannot be extended.
    pending: bool,
}

struct ComposingWord {
    latin: String,
    start: usize,
    rendered_len: usize,
}

/// The Sinhala rewrite to put over the user's edit.
pub struct Replacement {
    /// The byte range of the field text this rewrite replaces.
    pub range: std::ops::Range<usize>,
    /// The Sinhala text to put in its place.
    pub text: String,
}

impl LatinTyping {
    /// Stops composing. The field keeps the Sinhala it already shows.
    pub fn reset(&mut self) {
        self.word = None;
        self.pending = false;
        self.epoch += 1;
    }

    /// The queued rewrite has landed; the next edit starts from the rewritten text.
    pub fn applied(&mut self) {
        self.pending = false;
    }

    /// The current generation; a rewrite scheduled for another one must not run.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Reacts to one input edit event. Only a single plain edit is composing
    /// input; a paste, undo or selection change stops the word.
    pub fn on_edits(&mut self, edits: &[(InputEdit, Rope)]) -> Option<Replacement> {
        match edits {
            [(edit, after)] => {
                let inserted = after.slice(edit.start_byte..edit.new_end_byte).to_string();
                self.on_edit(edit.start_byte, edit.old_end_byte, &inserted)
            }
            _ => {
                self.reset();
                None
            }
        }
    }

    /// Reacts to one edit: the user replaced `start..old_end` with `inserted`.
    /// Returns the rewrite to apply, or `None` when the text is left alone.
    pub fn on_edit(&mut self, start: usize, old_end: usize, inserted: &str) -> Option<Replacement> {
        if self.pending {
            // The queued rewrite has not landed, so these offsets describe text
            // that is about to change. Leave the typing as typed, like a paste,
            // and drop the rewrite.
            self.reset();
            return None;
        }
        if self
            .word
            .as_ref()
            .is_some_and(|word| start == word.start && inserted == transliterate(&word.latin))
        {
            // Our own rewrite of the word, already applied; it is not user input.
            return None;
        }
        let letter = (inserted.len() == 1 && inserted.as_bytes()[0].is_ascii_alphabetic())
            .then_some(inserted);
        let Some(mut word) = self.word.take() else {
            let letter = letter?;
            let text = transliterate(letter);
            let rendered_len = text.len();
            self.word = Some(ComposingWord {
                latin: letter.to_owned(),
                start,
                rendered_len,
            });
            return self.rewrite(start..start + letter.len(), text);
        };
        let end = word.start + word.rendered_len;
        if let Some(letter) = letter {
            if start == end && old_end == start {
                word.latin.push_str(letter);
                let text = transliterate(&word.latin);
                word.rendered_len = text.len();
                let range_end = end + letter.len();
                let range_start = word.start;
                self.word = Some(word);
                return self.rewrite(range_start..range_end, text);
            }
        } else if start == end && old_end == start {
            // A separator or a paste ends the word; its Sinhala is already written.
            return None;
        }
        if inserted.is_empty() && old_end > start && old_end == end && start >= word.start {
            word.latin.pop();
            let text = transliterate(&word.latin);
            let range = word.start..start;
            if word.latin.is_empty() {
                return self.rewrite(range, text);
            }
            word.rendered_len = text.len();
            self.word = Some(word);
            return self.rewrite(range, text);
        }
        None
    }

    /// Queues one rewrite for the field to apply after this update.
    fn rewrite(&mut self, range: std::ops::Range<usize>, text: String) -> Option<Replacement> {
        self.pending = true;
        Some(Replacement { range, text })
    }
}

/// Treats a capitalised word (`Sinhala`, `Nimal`) as plain text; elsewhere capitals
/// are the shifted letters.
fn lowercase_sentence_start(word: &str) -> String {
    let mut characters = word.chars();
    let Some(first) = characters.next() else {
        return String::new();
    };
    if first.is_ascii_uppercase() && !characters.any(|character| character.is_ascii_uppercase()) {
        let mut lowered = first.to_ascii_lowercase().to_string();
        lowered.push_str(&word[first.len_utf8()..]);
        lowered
    } else {
        word.to_owned()
    }
}

fn tokenize(word: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut rest = word;
    while let Some(character) = rest.chars().next() {
        if !character.is_ascii_alphabetic() {
            tokens.push(Token::Other(character));
            rest = &rest[character.len_utf8()..];
            continue;
        }
        if let Some((_, base)) = SHIFTED.iter().find(|(shifted, _)| *shifted == character) {
            tokens.push(Token::Consonant(base));
            rest = &rest[1..];
            continue;
        }
        if let Some((pattern, token)) = TOKENS.iter().find(|(pattern, _)| rest.starts_with(pattern))
        {
            tokens.push(*token);
            rest = &rest[pattern.len()..];
            continue;
        }
        // An unknown capital still behaves as its lowercase single letter.
        let lowercase = character.to_ascii_lowercase().to_string();
        match TOKENS.iter().find(|(pattern, _)| *pattern == lowercase) {
            Some((_, token)) => tokens.push(*token),
            None => tokens.push(Token::Other(character)),
        }
        rest = &rest[1..];
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::{transliterate, LatinTyping};

    #[test]
    fn consonants_take_the_vowel_that_follows() {
        assert_eq!(transliterate("ammaa"), "අම්මා");
        assert_eq!(transliterate("amma"), "අම්ම");
        assert_eq!(transliterate("mama"), "මම");
        assert_eq!(transliterate("api"), "අපි");
        assert_eq!(transliterate("kohomada"), "කොහොමද");
        assert_eq!(transliterate("aayuboowan"), "ආයුබෝවන්");
    }

    #[test]
    fn a_consonant_without_a_vowel_gets_hal() {
        assert_eq!(transliterate("k"), "ක්");
        assert_eq!(transliterate("yanna"), "යන්න");
        assert_eq!(transliterate("kanda"), "කන්ද");
        assert_eq!(transliterate("sthuthi"), "ස්තුති");
    }

    #[test]
    fn ng_is_the_anusvara() {
        assert_eq!(transliterate("singhala"), "සිංහල");
        assert_eq!(transliterate("machang"), "මචං");
    }

    #[test]
    fn shifted_letters_reach_the_other_consonants() {
        assert_eq!(transliterate("puLuvan"), "පුළුවන්");
        assert_eq!(transliterate("puluwan"), "පුලුවන්");
        assert_eq!(transliterate("kaNDa"), "කණ්ඩ");
    }

    #[test]
    fn a_capitalised_word_is_not_a_shifted_letter() {
        assert_eq!(transliterate("Sinhala"), transliterate("sinhala"));
        assert_eq!(transliterate("Nimal"), "නිමල්");
    }

    #[test]
    fn separators_pass_through() {
        assert_eq!(transliterate("12"), "12");
        assert_eq!(transliterate("?"), "?");
    }

    /// Applies the user's edit the way the field does, then the rewrite.
    fn type_into(
        typing: &mut LatinTyping,
        text: &mut String,
        start: usize,
        old_end: usize,
        inserted: &str,
    ) {
        text.replace_range(start..old_end, inserted);
        if let Some(replacement) = typing.on_edit(start, old_end, inserted) {
            typing.applied();
            text.replace_range(replacement.range, &replacement.text);
        }
    }

    #[test]
    fn live_typing_rewrites_the_word_as_it_grows() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        for letter in ["a", "m", "m", "a", "a"] {
            let end = text.len();
            type_into(&mut typing, &mut text, end, end, letter);
        }
        assert_eq!(text, "අම්මා");
    }

    #[test]
    fn backspace_rewinds_the_latin_word() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        for letter in ["a", "m"] {
            let end = text.len();
            type_into(&mut typing, &mut text, end, end, letter);
        }
        assert_eq!(text, "අම්");
        // The field deletes the last grapheme (ම්), then the word re-renders as අ.
        let start = text.len() - "ම්".len();
        let end = text.len();
        type_into(&mut typing, &mut text, start, end, "");
        assert_eq!(text, "අ");
    }

    #[test]
    fn a_separator_ends_the_word_and_the_next_letter_starts_another() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        for letter in ["a", "m", "m", "a", " "] {
            let end = text.len();
            type_into(&mut typing, &mut text, end, end, letter);
        }
        assert_eq!(text, "අම්ම ");
        let end = text.len();
        type_into(&mut typing, &mut text, end, end, "b");
        assert_eq!(text, "අම්ම බ්");
    }

    #[test]
    fn a_paste_is_left_as_typed() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        type_into(&mut typing, &mut text, 0, 0, "hello there");
        assert_eq!(text, "hello there");
    }

    #[test]
    fn the_composing_word_ignores_its_own_rewrite() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        text.push('a');
        let replacement = typing
            .on_edit(0, 0, "a")
            .expect("the first letter is replaced with Sinhala");
        typing.applied();
        text.replace_range(replacement.range.clone(), &replacement.text);

        // The field reports the programmatic rewrite as an edit of its own.
        assert!(
            typing
                .on_edit(replacement.range.start, text.len(), &replacement.text)
                .is_none(),
            "the rewrite is not user input and must not be rendered again"
        );
        assert_eq!(text, "අ");

        // The word survives the echo: the next keystroke extends it.
        let end = text.len();
        type_into(&mut typing, &mut text, end, end, "m");
        assert_eq!(text, "අම්");
    }

    #[test]
    fn a_reset_starts_a_new_generation_and_a_fresh_word() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        type_into(&mut typing, &mut text, 0, 0, "a");
        let queued = typing.epoch();

        typing.reset();
        assert_ne!(
            queued,
            typing.epoch(),
            "a rewrite queued before the reset is stale"
        );

        // The cleared field starts over: the next letter is a new word.
        let mut text = String::new();
        type_into(&mut typing, &mut text, 0, 0, "m");
        assert_eq!(text, "ම්");
    }

    #[test]
    fn an_undo_replacement_stops_composing_without_rewriting() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        for letter in ["a", "m", "m", "a", "a"] {
            let end = text.len();
            type_into(&mut typing, &mut text, end, end, letter);
        }
        assert_eq!(text, "අම්මා");

        // Undo replays the word's previous rendering as one replacement. It
        // starts at the word and ends at the word's end, but it is not a backspace.
        let rendered_len = text.len();
        text.replace_range(0..rendered_len, "අම්මa");
        assert!(
            typing.on_edit(0, rendered_len, "අම්මa").is_none(),
            "the undo result is left alone"
        );

        // Composing stopped: the next letter starts a new word at the cursor.
        let end = text.len();
        type_into(&mut typing, &mut text, end, end, "b");
        assert_eq!(text, "අම්මaබ්");
    }

    #[test]
    fn a_second_edit_before_the_rewrite_lands_leaves_the_text_as_typed() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        text.push('a');
        let queued = typing
            .on_edit(0, 0, "a")
            .expect("the first letter is replaced with Sinhala");
        let epoch = typing.epoch();

        // The rewrite is still queued when the next keystroke arrives, so its
        // offsets describe the text before the rewrite.
        text.push('m');
        assert!(
            typing.on_edit(1, 1, "m").is_none(),
            "a second edit before the rewrite lands is left alone"
        );
        assert_ne!(epoch, typing.epoch(), "the queued rewrite is dropped");

        // The field discards the stale rewrite; the text it typed stays Latin.
        if typing.epoch() == epoch {
            text.replace_range(queued.range, &queued.text);
        }
        assert_eq!(text, "am");

        // Typing afterwards starts a fresh word rather than extending the old one.
        let end = text.len();
        type_into(&mut typing, &mut text, end, end, "b");
        assert_eq!(text, "amබ්");
    }

    #[test]
    fn a_digit_inside_the_word_stops_composing_and_passes_through() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        type_into(&mut typing, &mut text, 0, 0, "a");
        let end = text.len();
        type_into(&mut typing, &mut text, end, end, "m");
        assert_eq!(text, "අම්");

        // A digit inside the rendered word is not composing input.
        text.replace_range(3..3, "1");
        assert!(
            typing.on_edit(3, 3, "1").is_none(),
            "a digit is left as typed"
        );
        assert_eq!(text, "අ1ම්");

        // Composing stopped: the next letter starts a new word at the cursor.
        let end = text.len();
        type_into(&mut typing, &mut text, end, end, "k");
        assert_eq!(text, "අ1ම්ක්");
    }

    #[test]
    fn replacing_a_selection_at_the_word_start_stops_composing() {
        let mut typing = LatinTyping::default();
        let mut text = String::new();
        for letter in ["a", "m", "m", "a", "a"] {
            let end = text.len();
            type_into(&mut typing, &mut text, end, end, letter);
        }
        assert_eq!(text, "අම්මා");

        // Selecting the word and typing a letter replaces it as one edit.
        let selected = text.len();
        text.replace_range(0..selected, "a");
        assert!(
            typing.on_edit(0, selected, "a").is_none(),
            "a selection replacement is not a keystroke and is left alone"
        );
        assert_eq!(text, "a");

        // Composing stopped: the next letter starts a new word at the cursor.
        let end = text.len();
        type_into(&mut typing, &mut text, end, end, "m");
        assert_eq!(text, "aම්");
    }
}
