---
name: design-standards
description: Generate, refine, shorten or audit DESIGN_STANDARDS.md; update it after UI or theme changes and check it against the interface in code.
---

# Design Standards

Maintain `DESIGN_STANDARDS.md` as Bedub's component library and style rules: title, rule, use case, semantics. No screen walkthroughs, prose explanations or implementation tutorials.

## Read first

1. `DESIGN_STANDARDS.md`, `GLOSSARY.md` (domain terms) and `CODING_STANDARDS.md`.
2. The UI code and tests for the area: `src/app.rs`, `src/theme.rs`, `src/time_input.rs`, `src/test_voice.rs`, `src/assets.rs`, `src/main.rs` and `tests/`.
3. Relevant feature docs under `docs/` for context only; code is truth.

## Structure contract

Keep two layers in order; do not merge them:

1. **Foundations, Components and Patterns** — the catalog. Foundations cover colour, typography, spacing/shape and interaction. Components are kit-level base components; Patterns are composed UI like Page header, Filters, Editor and Download queue. Every entry has the shape `**Name** — Rule. Use: one or two words. Sem: role, label, state, semantic colour/surface tokens.` Rules are one-line imperative fragments: no file paths, no raw styling calls, no paragraphs. Name a token or constant only when it is the rule. Do not walk through app screens or explain the app.
2. **Binding** — exact tokens, constants, file paths and kit/GPUI calls, grouped by component or concern. Bare names are `cx.theme()` tokens.

Keep existing component names and terms unless the user changes them; reuse domain terms from `GLOSSARY.md`, never redefine them. Add an entry only when a reused concept lacks a name. Every component/pattern entry states both Use and Sem.

## Workflow

### Generate

- Find facts from code first; never ask the user for anything you can look up.
- Interview the user only for decisions: one round of numbered questions with recommended answers, then wait for confirmation before writing.
- Write Foundations, Components, Patterns, then Binding.

### Refine or audit

- Diff every rule and Binding claim against the code and tests.
- Code is truth. Fix the standard to match code; if code conflicts with a rule, surface the conflict instead of silently keeping either.
- Flag stale `docs/*.md` contradictions in the reply; do not rewrite those docs unless asked.
- Keep rules terse: if an entry explains how the app works instead of stating a component rule, cut it back to title, rule, use case and semantics.

## Budget and checks

- `DESIGN_STANDARDS.md` stays at or under 14,000 characters. Check with `wc -m DESIGN_STANDARDS.md` and report the count.
- If an edit goes over, tighten wording or remove duplication first; keep every component/pattern entry and the Binding facts needed to implement the rules.
- Every Binding identifier, constant and path must exist in the repo; every rule must be observable in the UI or tests.
- `GLOSSARY.md` stays domain-only with no implementation details. Change it only when domain meaning changes; offer an ADR only for a hard-to-reverse, surprising trade-off.
