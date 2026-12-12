# BEDUB

Desktop app for producing TTS audio from written material, using AI voice models.

- [GPUI Kit](https://gpui-kit.com/) — components, theming and the pinned GPUI it builds on
- [GPUI documentation](https://gpui-kit.com/docs/)

## Usage

- Ensure Rust is installed - [Rustup](https://rustup.rs/)
- Run your app with `cargo run`

## Typing Sinhala

Type Singlish in the Editor composer or the Test voice field and Bedub transliterates it as
you type (`ammaa` becomes අම්මා). The `සිං`/`EN` button in those fields switches to plain
Latin for English words and names, and the choice is remembered. An OS-level Sinhala
keyboard, such as Keyman's Sipon Phonetic, keeps working too.

GPUI is not a direct dependency: it comes pinned inside `gpui-kit`. Do not add `gpui`
or enable `gpui-fast` without migrating the whole dependency graph (see
`docs/adr/0001-adopt-gpui-kit.md`).
