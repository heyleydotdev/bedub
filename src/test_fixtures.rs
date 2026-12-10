//! Golden text-frontend fixtures shared by the romanizer and tokenizer tests.

use serde::Deserialize;

const GOLDEN_JSON: &str = include_str!("../tests/fixtures/text_frontend/golden.json");

#[derive(Deserialize)]
pub struct Golden {
    pub tokenizer: GoldenTokenizer,
    pub cases: Vec<GoldenCase>,
}

#[derive(Deserialize)]
pub struct GoldenTokenizer {
    pub blank_id: u32,
    pub vocabulary_size: usize,
}

#[derive(Deserialize)]
pub struct GoldenCase {
    pub name: String,
    pub sinhala: String,
    pub romanized: String,
    pub token_ids: Vec<u32>,
    #[serde(default)]
    pub dropped_characters: Vec<String>,
}

pub fn golden() -> Golden {
    serde_json::from_str(GOLDEN_JSON).unwrap()
}
