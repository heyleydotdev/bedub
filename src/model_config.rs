//! Loads the downloaded Model config and encodes Sinhala text to token ids.

use std::collections::HashMap;

use serde_json::Value;

use crate::romanizer::sinhala_to_roman;

/// A downloaded Model config, reduced to what the text frontend needs.
#[derive(Debug)]
pub struct ModelConfig {
    sample_rate: u32,
    noise_scale: f32,
    inference_noise_scale: f32,
    noise_scale_dp: f32,
    inference_noise_scale_dp: f32,
    length_scale: f32,
    add_blank: bool,
    vocab: Vec<String>,
    char_to_id: HashMap<char, u32>,
    blank_id: u32,
}

impl ModelConfig {
    /// Loads a config from its JSON text.
    pub fn from_json(json: &str) -> Result<Self, String> {
        // Coqui writes Python's Infinity for this unused training field; serde_json cannot.
        // shortcut: only this exact spacing is rewritten, widen if the config format changes.
        let json = json.replace("\"max_text_len\": Infinity", "\"max_text_len\": null");
        let root: Value = serde_json::from_str(&json)
            .map_err(|error| format!("config is not valid JSON: {error}"))?;

        let pad = string(&root, "characters.pad")?;
        let blank = string(&root, "characters.blank")?;
        let characters = string(&root, "characters.characters")?;
        let punctuations = string(&root, "characters.punctuations")?;
        let add_blank = boolean(&root, "add_blank")?;
        let sample_rate = integer(&root, "audio.sample_rate")?;
        let noise_scale = decimal(&root, "model_args.noise_scale")?;
        let inference_noise_scale = decimal(&root, "model_args.inference_noise_scale")?;
        let noise_scale_dp = decimal(&root, "model_args.noise_scale_dp")?;
        let inference_noise_scale_dp = decimal(&root, "model_args.inference_noise_scale_dp")?;
        let length_scale = decimal(&root, "model_args.length_scale")?;

        // VitsCharacters: [pad, *punctuations, *characters, blank], then last-wins ids.
        let vocab: Vec<String> = std::iter::once(pad)
            .chain(punctuations.chars().map(String::from))
            .chain(characters.chars().map(String::from))
            .chain(std::iter::once(blank))
            .collect();
        let char_to_id = vocab
            .iter()
            .enumerate()
            .filter(|(_, token)| token.chars().count() == 1)
            .map(|(id, token)| (token.chars().next().unwrap(), id as u32))
            .collect();

        Ok(Self {
            sample_rate,
            noise_scale,
            inference_noise_scale,
            noise_scale_dp,
            inference_noise_scale_dp,
            length_scale,
            add_blank,
            blank_id: vocab.len() as u32 - 1,
            vocab,
            char_to_id,
        })
    }

    /// The rate the model's audio output is sampled at.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The scale of the speaker latent noise used for inference.
    pub fn inference_noise_scale(&self) -> f32 {
        self.inference_noise_scale
    }

    /// The scale of the duration predictor noise used for inference.
    pub fn inference_noise_scale_dp(&self) -> f32 {
        self.inference_noise_scale_dp
    }

    /// The scale applied to the predicted token durations.
    pub fn length_scale(&self) -> f32 {
        self.length_scale
    }

    /// Encodes Sinhala text to the token ids the model expects.
    pub fn encode(&self, sinhala: &str) -> Result<Vec<u32>, String> {
        let romanized = sinhala_to_roman(sinhala);
        let ids = romanized
            .chars()
            .map(|character| {
                self.char_to_id.get(&character).copied().ok_or_else(|| {
                    format!("character {character:?} is not in the model vocabulary")
                })
            })
            .collect::<Result<Vec<u32>, String>>()?;

        if !self.add_blank {
            return Ok(ids);
        }
        // intersperse_blank_char: a blank at every even index, ids at every odd one.
        let mut with_blanks = Vec::with_capacity(ids.len() * 2 + 1);
        with_blanks.push(self.blank_id);
        for id in ids {
            with_blanks.push(id);
            with_blanks.push(self.blank_id);
        }
        Ok(with_blanks)
    }
}

fn value_at<'a>(root: &'a Value, path: &str) -> Result<&'a Value, String> {
    path.split('.').try_fold(root, |value, key| {
        value
            .get(key)
            .ok_or_else(|| format!("config is missing `{path}`"))
    })
}

fn string(root: &Value, path: &str) -> Result<String, String> {
    value_at(root, path)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("config field `{path}` must be a string"))
}

fn boolean(root: &Value, path: &str) -> Result<bool, String> {
    value_at(root, path)?
        .as_bool()
        .ok_or_else(|| format!("config field `{path}` must be a boolean"))
}

fn integer(root: &Value, path: &str) -> Result<u32, String> {
    value_at(root, path)?
        .as_u64()
        .and_then(|count| u32::try_from(count).ok())
        .ok_or_else(|| format!("config field `{path}` must be a non-negative integer"))
}

fn decimal(root: &Value, path: &str) -> Result<f32, String> {
    value_at(root, path)?
        .as_f64()
        .map(|number| number as f32)
        .ok_or_else(|| format!("config field `{path}` must be a number"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::golden;
    use serde_json::json;

    const CONFIG_JSON: &str = include_str!("../tests/fixtures/text_frontend/Sanjaya_config.json");

    fn minimal_config() -> String {
        r#"{
            "characters": {
                "characters": "ab",
                "punctuations": " ",
                "pad": "<PAD>",
                "blank": "<BLNK>"
            },
            "add_blank": false,
            "audio": { "sample_rate": 22050 },
            "model_args": {
                "noise_scale": 1.0,
                "inference_noise_scale": 0.667,
                "noise_scale_dp": 1.0,
                "inference_noise_scale_dp": 1.0,
                "length_scale": 1.0
            }
        }"#
        .to_owned()
    }

    fn config_with(path: &[&str], replacement: Option<Value>) -> String {
        let mut value: Value = serde_json::from_str(&minimal_config()).unwrap();
        let (last, parents) = path.split_last().unwrap();
        let mut target = &mut value;
        for key in parents {
            target = &mut target[*key];
        }
        match replacement {
            Some(replacement) => target[*last] = replacement,
            None => {
                target.as_object_mut().unwrap().remove(*last);
            }
        }
        serde_json::to_string(&value).unwrap()
    }

    #[test]
    fn the_real_config_loads_every_listed_field() {
        let config = ModelConfig::from_json(CONFIG_JSON).unwrap();
        let golden = golden();

        assert_eq!(config.sample_rate(), 22_050);
        assert!(config.add_blank);
        assert_eq!(config.noise_scale, 1.0);
        assert_eq!(config.inference_noise_scale(), 0.667);
        assert_eq!(config.noise_scale_dp, 1.0);
        assert_eq!(config.inference_noise_scale_dp(), 1.0);
        assert_eq!(config.length_scale(), 1.0);
        assert_eq!(config.vocab.len(), golden.tokenizer.vocabulary_size);
        assert_eq!(config.blank_id, golden.tokenizer.blank_id);
        assert_eq!(config.vocab.first().unwrap(), "<PAD>");
        assert_eq!(config.vocab.last().unwrap(), "<BLNK>");
    }

    #[test]
    fn every_golden_case_without_dropped_characters_encodes_exactly() {
        let config = ModelConfig::from_json(CONFIG_JSON).unwrap();

        for case in golden().cases {
            if case.dropped_characters.is_empty() {
                assert_eq!(
                    config.encode(&case.sinhala).unwrap(),
                    case.token_ids,
                    "case {}",
                    case.name
                );
            }
        }
    }

    #[test]
    fn a_golden_case_with_dropped_characters_errors_naming_the_dropped_character() {
        let config = ModelConfig::from_json(CONFIG_JSON).unwrap();

        for case in golden().cases {
            let Some(dropped) = case.dropped_characters.first() else {
                continue;
            };
            let character = dropped.chars().next().unwrap();
            let error = config.encode(&case.sinhala).unwrap_err();
            assert!(
                error.contains(&format!("{character:?}")),
                "case {} returned {error}",
                case.name
            );

            let cleaned = case
                .dropped_characters
                .iter()
                .fold(case.romanized.clone(), |text, dropped| {
                    text.replace(dropped.as_str(), "")
                });
            assert_eq!(
                config.encode(&cleaned).unwrap(),
                case.token_ids,
                "case {} differs beyond the dropped characters",
                case.name
            );
        }
    }

    #[test]
    fn the_configs_sample_rate_reaches_the_wav_header() {
        let config = ModelConfig::from_json(CONFIG_JSON).unwrap();
        let mut wav = Vec::new();

        crate::wav::write_wav(&mut wav, &[0.0], config.sample_rate).unwrap();

        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 22_050);
    }

    #[test]
    fn a_character_outside_the_vocabulary_errors_naming_it() {
        let config = ModelConfig::from_json(CONFIG_JSON).unwrap();

        let error = config.encode("ක💥").unwrap_err();

        assert!(error.contains('💥'), "{error}");
    }

    #[test]
    fn add_blank_inserts_a_blank_before_between_and_after_characters() {
        let config = ModelConfig::from_json(CONFIG_JSON).unwrap();

        // Golden zwj_removed: k = 35, a = 25, blank = 67.
        assert_eq!(config.encode("ක").unwrap(), [67, 35, 67, 25, 67]);
    }

    #[test]
    fn without_add_blank_the_ids_are_contiguous() {
        let json = CONFIG_JSON.replace("\"add_blank\": true", "\"add_blank\": false");
        let config = ModelConfig::from_json(&json).unwrap();

        assert_eq!(config.encode("ක").unwrap(), [35, 25]);
    }

    #[test]
    fn a_missing_listed_field_errors_naming_it() {
        let cases: [(&[&str], &str); 4] = [
            (&["add_blank"], "add_blank"),
            (&["characters", "pad"], "characters.pad"),
            (&["audio", "sample_rate"], "audio.sample_rate"),
            (&["model_args", "length_scale"], "model_args.length_scale"),
        ];

        for (path, field) in cases {
            let error = ModelConfig::from_json(&config_with(path, None)).unwrap_err();
            assert!(error.contains(field), "{path:?} returned {error}");
        }
    }

    #[test]
    fn a_malformed_listed_field_errors_naming_it() {
        let cases: [(&[&str], Value, &str); 4] = [
            (&["add_blank"], json!("yes"), "add_blank"),
            (
                &["audio", "sample_rate"],
                json!("22050"),
                "audio.sample_rate",
            ),
            (
                &["characters", "characters"],
                json!(5),
                "characters.characters",
            ),
            (
                &["model_args", "noise_scale"],
                json!("loud"),
                "model_args.noise_scale",
            ),
        ];

        for (path, bad, field) in cases {
            let error = ModelConfig::from_json(&config_with(path, Some(bad))).unwrap_err();
            assert!(error.contains(field), "{path:?} returned {error}");
        }
    }
}
