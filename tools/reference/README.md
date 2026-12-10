# Reference Sinhala romanizer (developer-only)

`romanizer.py` is an unmodified copy of the upstream romanizer from
`dialoglk/SinhalaVITS-TTS-M1` at revision
`033d0ed3a3783a782cbc6c2b06ddb794b159f11b`:

    https://huggingface.co/dialoglk/SinhalaVITS-TTS-M1/resolve/033d0ed3a3783a782cbc6c2b06ddb794b159f11b/romanizer.py

- Size: 2,877 bytes
- SHA-256: `ca8ddcc74c40f6aa21d80b0ec851c3bd410351dd69fa1e697aa5982e289dc06e`

It is committed only as the source of truth for the Rust port (#105) and for
regenerating the golden fixtures in `tests/fixtures/text_frontend/`. The app
does not ship Python, though the current Model catalogue still lists
`romanizer.py` among the files it downloads. CI never runs it.

Regenerate the fixtures with `tools/generate_text_frontend_fixtures.py`.
