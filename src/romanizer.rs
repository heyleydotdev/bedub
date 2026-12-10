//! Ports the reference Sinhala romanizer (`tools/reference/romanizer.py`).

/// Standalone vowels, diacritics and signs, in reference order.
const SPECIALS: &[(&str, &str)] = &[
    ("ඓ", "ai"),
    ("ඖ", "au"),
    ("ඍ", "ṛ"),
    ("ඎ", "ṝ"),
    ("ඐ", "ḹ"),
    ("අ", "a"),
    ("ආ", "ā"),
    ("ඇ", "æ"),
    ("ඇ", "Æ"),
    ("ඈ", "ǣ"),
    ("ඉ", "i"),
    ("ඊ", "ī"),
    ("උ", "u"),
    ("ඌ", "ū"),
    ("එ", "e"),
    ("ඒ", "ē"),
    ("ඔ", "o"),
    ("ඕ", "ō"),
    ("ඞ්", "ṅ"),
    ("ං", "ṁ"),
    ("ං", "ṃ"),
    ("ඃ", "ḥ"),
    ("ඃ", "Ḥ"),
];

/// Consonants, in reference order.
const CONSONANTS: &[(&str, &str)] = &[
    ("ඛ", "kh"),
    ("ඨ", "ṭh"),
    ("ඝ", "gh"),
    ("ඡ", "ch"),
    ("ඣ", "jh"),
    ("ඦ", "ñj"),
    ("ඪ", "ḍh"),
    ("ඬ", "ṇḍ"),
    ("ථ", "th"),
    ("ධ", "dh"),
    ("ඵ", "ph"),
    ("භ", "bh"),
    ("ඹ", "mb"),
    ("ඳ", "ṉd"),
    ("ඟ", "ṉg"),
    ("ඥ", "gn"),
    ("ක", "k"),
    ("ග", "g"),
    ("ච", "c"),
    ("ජ", "j"),
    ("ඤ", "ñ"),
    ("ට", "ṭ"),
    ("ඩ", "ḍ"),
    ("ණ", "ṇ"),
    ("ත", "t"),
    ("ද", "d"),
    ("න", "n"),
    ("ප", "p"),
    ("බ", "b"),
    ("ම", "m"),
    ("ය", "y"),
    ("ර", "r"),
    ("ල", "l"),
    ("ව", "v"),
    ("ශ", "ś"),
    ("ෂ", "ş"),
    ("ෂ", "ṣ"),
    ("ස", "s"),
    ("හ", "h"),
    ("ළ", "ḷ"),
    ("ෆ", "f"),
];

/// Consonant+vowel sign combinations as (prefix, suffix, vowel sign).
const COMBINATIONS: &[(&str, &str, &str)] = &[
    ("", "", "්"),
    ("", "a", ""),
    ("", "ā", "ා"),
    ("", "æ", "ැ"),
    ("", "ǣ", "ෑ"),
    ("", "i", "ි"),
    ("", "ī", "ී"),
    ("", "u", "ු"),
    ("", "ū", "ූ"),
    ("", "e", "ෙ"),
    ("", "ē", "ේ"),
    ("", "ai", "ෛ"),
    ("", "o", "ො"),
    ("", "ō", "ෝ"),
    ("", "ṛ", "ෘ"),
    ("", "ṝ", "ෲ"),
    ("", "au", "ෞ"),
    ("", "ḹ", "ෳ"),
];

/// Romanizes Sinhala text the way the reference model expects.
pub fn sinhala_to_roman(text: &str) -> String {
    let text = text.replace('\u{200D}', "");
    let text = replace_all(&text, consonant_vowel_pairs());
    replace_all(&text, special_pairs())
}

fn consonant_vowel_pairs() -> Vec<(String, String)> {
    COMBINATIONS
        .iter()
        .flat_map(|&(prefix, suffix, sign)| {
            CONSONANTS.iter().map(move |&(sinhala, roman)| {
                (
                    format!("{sinhala}{sign}"),
                    format!("{prefix}{roman}{suffix}"),
                )
            })
        })
        .collect()
}

fn special_pairs() -> Vec<(String, String)> {
    SPECIALS
        .iter()
        .map(|&(sinhala, roman)| (sinhala.to_owned(), roman.to_owned()))
        .collect()
}

fn replace_all(text: &str, mut mapping: Vec<(String, String)>) -> String {
    // Longest source first, so a vowel sign cannot pre-empt a consonant+vowel pair.
    mapping.sort_by_key(|(sinhala, _)| std::cmp::Reverse(sinhala.chars().count()));
    mapping
        .into_iter()
        .fold(text.to_owned(), |text, (sinhala, roman)| {
            text.replace(&sinhala, &roman)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    const GOLDEN_JSON: &str = include_str!("../tests/fixtures/text_frontend/golden.json");

    #[derive(Deserialize)]
    struct Golden {
        cases: Vec<GoldenCase>,
    }

    #[derive(Deserialize)]
    struct GoldenCase {
        name: String,
        sinhala: String,
        romanized: String,
    }

    #[test]
    fn every_golden_case_romanizes_exactly_as_the_reference() {
        let golden: Golden = serde_json::from_str(GOLDEN_JSON).unwrap();

        for case in golden.cases {
            assert_eq!(
                sinhala_to_roman(&case.sinhala),
                case.romanized,
                "case {}",
                case.name
            );
        }
    }
}
