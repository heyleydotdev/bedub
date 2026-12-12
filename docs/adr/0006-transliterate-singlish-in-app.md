# 0006 — Transliterate Singlish into Sinhala inside the app

## Status

Accepted.

## Context

Bedub's users write Sinhala, but Sinhala keyboards are the hard part. Windows ships only
Wijesekara layouts; phonetic ("type `ammaa`, get අම්මා") input comes from third-party
keyboards such as Helakuru and Keyman, which every user must install and enable before
Bedub is usable. GPUI's Windows backend is IMM32-only with no TSF support, so a keyboard
that installs as a text service may never reach Bedub's fields at all.

Bedub already bundles Noto Sans Sinhala, sets it on the two fields that hold speech text,
and stores the Script as Unicode. The synthesis pipeline romanizes Sinhala before tokenizing,
so any correct Unicode spelling works; the input method is the only missing piece.

## Decision

- Bedub transliterates typed Latin into Unicode Sinhala itself, in the Editor composer and
  the Test voice field. No OS keyboard is required.
- The scheme follows the published Sipon phonetic conventions: a consonant with no vowel
  becomes a dead consonant (`m` -> ම්), the vowel typed after it becomes its sign
  (`maa` -> මා), and Shift reaches the letters Latin lacks (`N` ණ, `L` ළ, `T` ඨ, `D` ඩ,
  `S` ශ). The rules are reimplemented from those conventions; none of that keyboard's
  code or data is copied.
- Conversion is rule-based only. There are no candidates, dictionary or word prediction;
  an ambiguous spelling converts to one reading, which the user retypes if it is wrong.
- The current word is held as Latin while it is being typed and re-rendered after every
  keystroke, so backspace removes the last Latin letter rather than a Sinhala cluster.
  A word is committed when the user types a separator.
- Each Sinhala field shows a `සිං`/`EN` toggle, and the two share one remembered Input mode,
  because Scripts mix Sinhala with English words and names.

## Considered Options

- **Require an OS phonetic keyboard (Keyman Sipon, Helakuru)**: no code, works in every app.
  Rejected as the only path: it is a first-run wall for non-technical users, and GPUI may
  not receive TSF-based keyboards at all.
- **Windows' built-in Sinhala layouts**: already installed, zero setup, but Wijesekara is a
  typewriter layout; few users can type phonetically on it.
- **Candidates and a dictionary, like Helakuru**: far better spelling quality, but it adds
  a popup UI, dictionary data and ranking. Deferred; the rule table is the part that must
  exist either way.
- **A custom Windows keyboard layout**: system-wide, but layouts cannot do the contextual
  lookahead phonetic input needs, and it still requires installation.

## Consequences

- Sinhala stays Unicode everywhere; the romanizer and model vocabulary are untouched.
- Spelling quality is bounded by the rule table. Common Singlish spellings that differ from
  the table will convert wrongly and must be corrected by retyping the word.
- The transliterator is a test-covered in-repo module; changing the scheme is a code change,
  not a user-installed driver.
- Zero-width joiner forms (rakaransaya, yansaya) are not produced; the romanizer strips ZWJ,
  so synthesis is unaffected and the plain consonant cluster is what gets stored.
- The pre-nasalized letters (ඳ, ඟ, ඬ, ඹ) have no key in the Sipon convention Bedub follows;
  writers spell them with their nasal plus consonant (`න්ද` for ඳ). Adding keys for them is
  the first candidate for a follow-up.
