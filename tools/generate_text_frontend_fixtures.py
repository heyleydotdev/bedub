"""Regenerate the text-frontend golden fixtures from the Python reference.

Developer-only; CI never runs this. Use the Python 3.11 environment from
``tools/requirements.txt`` (coqui-tts 0.28.0)::

    python tools/generate_text_frontend_fixtures.py

It imports the pinned upstream romanizer from ``tools/reference/romanizer.py``,
loads the committed ``Sanjaya_config.json`` into Coqui's ``VitsCharacters`` and
``TTSTokenizer``, and writes ``tests/fixtures/text_frontend/golden.json``.

The corpus is derived from the reference tables: every consonant+vowel sign
family, the ``ෂ`` alternatives, ZWJ removal, multi-line text and the config's
test sentences. Each case records the input text, the romanized golden string
and the golden token ids so #105 (romanizer) and #106 (encoder) can consume them
independently.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import logging
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REFERENCE = ROOT / "tools" / "reference" / "romanizer.py"
CONFIG = ROOT / "tests" / "fixtures" / "text_frontend" / "Sanjaya_config.json"
OUTPUT = ROOT / "tests" / "fixtures" / "text_frontend" / "golden.json"

UPSTREAM_REPO = "dialoglk/SinhalaVITS-TTS-M1"
UPSTREAM_REVISION = "033d0ed3a3783a782cbc6c2b06ddb794b159f11b"

SIGN_NAMES = {
    "": "inherent_a",
    "්": "halant",
    "ා": "aa",
    "ැ": "ae",
    "ෑ": "aee",
    "ි": "i",
    "ී": "ii",
    "ු": "u",
    "ූ": "uu",
    "ෙ": "e",
    "ේ": "ee",
    "ෛ": "ai",
    "ො": "o",
    "ෝ": "oo",
    "ෘ": "r_below",
    "ෲ": "rr_below",
    "ෞ": "au",
    "ෳ": "l_below",
}


def load_reference():
    spec = importlib.util.spec_from_file_location("reference_romanizer", REFERENCE)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def load_tokenizer(config):
    from TTS.tts.models.vits import VitsCharacters
    from TTS.tts.utils.text.tokenizer import TTSTokenizer

    characters = VitsCharacters(
        graphemes=config["characters"]["characters"],
        ipa_characters=config["characters"]["phonemes"],
        punctuations=config["characters"]["punctuations"],
        pad=config["characters"]["pad"],
    )
    return TTSTokenizer(use_phonemes=False, characters=characters, add_blank=config["add_blank"])


def encode(tokenizer, romanized):
    tokenizer.not_found_characters.clear()
    token_ids = tokenizer.text_to_ids(romanized)
    dropped = list(tokenizer.not_found_characters)
    tokenizer.not_found_characters.clear()
    return token_ids, dropped


def make_case(romanizer, tokenizer, name, sinhala, note=None):
    romanized = romanizer.sinhala_to_roman(sinhala)
    token_ids, dropped = encode(tokenizer, romanized)
    case = {"name": name, "sinhala": sinhala, "romanized": romanized, "token_ids": token_ids}
    if dropped:
        # VitsCharacters silently discards these; #106 must know they are outside the vocabulary.
        case["dropped_characters"] = dropped
    if note:
        case["note"] = note
    return case


def build_cases(romanizer, tokenizer, config):
    cases = [
        make_case(
            romanizer,
            tokenizer,
            "zwj_removed",
            "ක\u200dත\u200dර",
            "ZWJ is removed before any replacement.",
        )
    ]

    consonants = list(dict.fromkeys(source for source, _ in romanizer.ro_consonants))
    for index, (_, roman_suffix, sign) in enumerate(romanizer.ro_combinations, start=1):
        label = SIGN_NAMES.get(sign, f"sign_{index}")
        text = "".join(source + sign for source in consonants)
        cases.append(
            make_case(
                romanizer,
                tokenizer,
                f"consonant_vowel_{index:02d}_{label}",
                text,
                f"Every consonant with the {sign!r} vowel sign family; expected suffix {roman_suffix!r}.",
            )
        )

    cases.append(
        make_case(
            romanizer,
            tokenizer,
            "sha_variants",
            "ෂ ෂා ෂි ෂ්",
            "Both table spellings share the source ෂ; the first entry (ş) wins.",
        )
    )

    cases.append(
        make_case(
            romanizer,
            tokenizer,
            "multi_line",
            "කත\nෂම",
            "The romanizer keeps the newline; VitsCharacters drops it because it is outside the vocabulary.",
        )
    )

    for index, sentence in enumerate(config["test_sentences"], start=1):
        cases.append(
            make_case(
                romanizer,
                tokenizer,
                f"config_test_sentence_{index}",
                sentence[0],
                "Already romanized in the Model config; the romanizer leaves it unchanged.",
            )
        )

    return cases


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    logging.getLogger("TTS.tts.utils.text.tokenizer").setLevel(logging.ERROR)

    config = json.loads(CONFIG.read_text(encoding="utf-8"))
    romanizer = load_reference()
    tokenizer = load_tokenizer(config)
    characters = tokenizer.characters

    fixture = {
        "format": "bedub.text-frontend.golden.v1",
        "description": (
            "Golden romanizer and tokenizer output produced once by the pinned Python reference. "
            "Each case gives the input text, the romanized string and the token ids after blank insertion."
        ),
        "reference": {
            "repository": UPSTREAM_REPO,
            "revision": UPSTREAM_REVISION,
            "file": "tools/reference/romanizer.py",
            "sha256": sha256(REFERENCE),
        },
        "config": "Sanjaya_config.json",
        "tokenizer": {
            "pad": characters.pad,
            "blank": characters.blank,
            "pad_id": characters.pad_id,
            "blank_id": characters.blank_id,
            "add_blank": tokenizer.add_blank,
            "vocabulary_size": len(characters.vocab),
        },
        "sha_alternatives": [
            {"sinhala": "ෂ", "romanized": "ş", "note": "First table entry; the reference emits this."},
            {
                "sinhala": "ෂ",
                "romanized": "ṣ",
                "note": "Alternative table entry; never reached because the first match wins.",
            },
        ],
        "cases": build_cases(romanizer, tokenizer, config),
    }

    OUTPUT.write_text(json.dumps(fixture, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {OUTPUT} ({len(fixture['cases'])} cases)")


if __name__ == "__main__":
    main()
