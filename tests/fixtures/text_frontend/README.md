# Text frontend golden fixtures

Committed output of the pinned Python reference, consumed by the Rust ports in
#105 (romanizer) and #106 (encoder). CI reads these plain files; it never runs
Python.

- `golden.json` — `format: bedub.text-frontend.golden.v1`. Every case carries
  `name`, `sinhala` (the input text), `romanized` (the golden romanizer output),
  `token_ids` (golden ids after blank insertion) and, when applicable,
  `dropped_characters` and `note`. It also records the reference repository and
  revision, the reference SHA-256, the config filename and the tokenizer's
  pad/blank ids and `add_blank` flag.
- `Sanjaya_config.json` — byte-for-byte copy of the downloaded Model config,
  SHA-256 `7dfb7d75e64a530f1c9a0574df1bc303fecb4406f36d09239ebe1648c5b47eff`.

Regenerate `golden.json` with `tools/generate_text_frontend_fixtures.py` using
the Python environment from `tools/requirements.txt`.

## What the implementers must know

- `Sanjaya_config.json` is the real downloaded file, so it contains Python's
  `"max_text_len": Infinity`. Stock `serde_json` rejects that token; a reader
  must tolerate or normalise it before parsing.
- Cases with a `dropped_characters` field contain characters outside the model
  vocabulary. Coqui's `VitsCharacters` silently drops those. The Rust encoder
  must name a character instead (#97), so use these cases to assert the error,
  and the `token_ids` as the reference's drop behaviour.
- `multi_line` keeps `\n` in `romanized`; `VitsCharacters` drops it because it
  is not in the vocabulary.
- `consonant_vowel_18_l_below` romanizes to `ḹ`, which is not in the
  vocabulary, so its `token_ids` drop it.
- `sha_variants` locks the first table entry (`ş`) winning over the alternative
  (`ṣ`); the alternatives are listed in `sha_alternatives`.
- The five `config_test_sentence_*` inputs are already romanized in the config,
  so the romanizer leaves them unchanged.
