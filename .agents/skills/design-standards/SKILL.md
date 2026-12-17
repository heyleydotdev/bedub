---
name: design-standards
description: Generate, refine, shorten or audit DESIGN_STANDARDS.md; update it after UI or theme changes and check it against the interface in code.
---

# Design Standards

Maintain `DESIGN_STANDARDS.md`: Bedub's visual, interaction and layout standard, written in Bedub's design language.

## Read first

1. `DESIGN_STANDARDS.md`, `GLOSSARY.md` (domain terms) and `CODING_STANDARDS.md`.
2. The UI code and tests for the area: `src/app.rs`, `src/theme.rs`, `src/time_input.rs`, `src/test_voice.rs`, `src/assets.rs`, `src/main.rs` and `tests/`.
3. Relevant feature docs under `docs/` for context only; code is truth.

## Structure contract

Keep the four layers in order; do not merge them:

1. **Principles** — short values that decide unlisted cases.
2. **Language** — Bedub UI terms, one-line definitions, `Avoid:` where a synonym is a trap. Domain terms stay in `GLOSSARY.md`; reuse them, never redefine them.
3. **Standards** — rules by part (`Frame`, `Page header`, `Filters`, `Errors`, `Editor`, `Typography`, `Colour`, `Dialogs`), written in the language, using always/never/may. No code tokens or file paths here.
4. **Binding** — exact values, token names, constants, kit/GPUI obligations and file paths, grouped under the same part names after GPUI.

## Workflow

### Generate

- Find facts from code first; never ask the user for anything you can look up.
- Interview the user only for decisions: one round of numbered questions with recommended answers, then wait for confirmation before writing.
- Write principles → language → standards → binding.

### Refine or audit

- Diff every Standards rule and Binding claim against the code and tests.
- Code is truth. Fix the standard to match code; if code conflicts with a rule, surface the conflict instead of silently keeping either.
- Flag stale `docs/*.md` contradictions in the reply; do not rewrite those docs unless asked.
- Keep existing terms and `Avoid:` lists unless the user changes them; add a term only when a reused concept lacks a name.

## Budget and checks

- `DESIGN_STANDARDS.md` stays at or under 14,000 characters. Check with `wc -m DESIGN_STANDARDS.md` and report the count.
- If an edit goes over, tighten wording or remove duplication; never drop a rule, a Binding fact, or a term to make room.
- Every Binding identifier, constant and path must exist in the repo; every Standards rule must be observable in the UI or tests.
- `GLOSSARY.md` stays domain-only with no implementation details. Change it only when domain meaning changes; offer an ADR only for a hard-to-reverse, surprising trade-off.
