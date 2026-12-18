# BEDUB

GPUI desktop app (Rust). See `README.md` for build/run commands.

Icons: gpui-kit bundles only 101 default icons; add other `IconName`s to `ExtraIcons` in `src/assets.rs` or they render blank.

## Agent skills

### Issue tracker

GitHub issues in `heyleydotdev/bedub`, via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default vocabulary: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` + `docs/adr/` at the repo root. See `docs/agents/domain.md`.

### Design standards

Read `DESIGN_STANDARDS.md`. To generate, refine, shorten or audit it, use the `design-standards` skill.
