# BEDUB

Desktop app for producing TTS audio from written material, using AI voice models.

- [GPUI Kit](https://gpui-kit.com/) — components, theming and the pinned GPUI it builds on
- [GPUI documentation](https://gpui-kit.com/docs/)

## Usage

- Ensure Rust is installed - [Rustup](https://rustup.rs/)
- Run your app with `cargo run`

GPUI is not a direct dependency: it comes pinned inside `gpui-kit`. Do not add `gpui`
or enable `gpui-fast` without migrating the whole dependency graph (see
`docs/adr/0001-adopt-gpui-kit.md`).
