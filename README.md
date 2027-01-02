<!-- prettier-ignore -->
<div align="center">

# Bedub

**Turn written scripts into Sinhala speech: offline, local, and export-ready.**

[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-0078D4?style=flat-square&logo=windows&logoColor=white)](https://www.microsoft.com/windows)
[![Rust](https://img.shields.io/badge/Rust-stable-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/UI-GPUI%20Kit-8b5cf6?style=flat-square)](https://gpui-kit.com/)
[![Inference](https://img.shields.io/badge/Inference-DirectML-22c55e?style=flat-square)](#requirements)
[![Offline](https://img.shields.io/badge/Synthesis-offline%20after%20download-0ea5e9?style=flat-square)](#features)

[Features](#features) • [Requirements](#requirements) • [Getting started](#getting-started) • [How it works](#how-it-works) • [Documentation](#documentation)

</div>

Desktop app for dubbing written material into Sinhala speech with local AI voice models. Write a timed Script, render each line's audio, and export the project as WAV or MP3, all offline once the models are downloaded.

Built with Rust and [GPUI Kit](https://gpui-kit.com/).

## Features

- **Project Browser**: create, search, sort, rename and delete dubbing projects.
- **Editor**: timed Script lines with per-line Voice, playback, rendering and a composer for adding or editing lines.
- **Import subtitle**: turn a SubRip `.srt` file into Script lines, replacing the current Project's Script or starting a new Project from it.
- **Transliteration**: type Singlish in the composer or Test voice field and get Unicode Sinhala as you type (`kohomada` → කොහොමද); toggle `සිං`/`EN` for plain Latin.
- **Models**: download, pause, resume and remove the bundled Sinhala voice catalogue (Sanjaya, Roshan, Nipunika, Sanuki), with a live download queue.
- **Renderer**: run a single line, render all unrendered lines, force re-render, detect audio that overruns its line timeframe, and fit it on request.
- **Export**: join rendered lines in Script order into one WAV or MP3 file, trimmed to each line's timeframe.
- **Logs**: filterable in-app log of app, Project, download and synthesis events kept across restarts.
- **Changelog**: Help > Changelog shows the bundled release history offline.
- **Updates**: checks GitHub Releases every four hours while running, shows an Update trigger in the title bar when a newer version is available, and updates through a dialog with release notes, download progress and checksum verification.
- **Install**: a per-user Windows installer bundles the DirectML runtime; uninstalling can delete or keep your Bedub data.

## Requirements

- Windows x64
- A DirectML-capable GPU
- [Rust](https://rustup.rs/) (stable toolchain)

> [!NOTE]
> Speech synthesis runs in-process through ONNX Runtime with the DirectML execution provider. There is no CPU fallback, and DirectML availability is probed at startup.

## Getting started

```sh
cargo run
```

Build for release:

```sh
cargo build --release
```

Run the test suite and formatting checks (same as CI):

```sh
cargo fmt --check
cargo test --locked
```

## How it works

1. Create a Project in the Project Browser; it stores `project.json` under `%APPDATA%/com.heyleydotdev.bedub/projects/<id>/` by default, or in a folder you choose.
2. Open **File → Settings → Models** and download one or more voices. Models are stored under `%APPDATA%/com.heyleydotdev.bedub/models/`.
3. Write Script lines in the Editor, setting Start, End and Voice. Rendered audio is written to `<Project>/audio/NNNN.wav`.
4. Use **Render** for all unrendered lines and **Export** to save the joined audio where you choose.
5. Test a downloaded voice with arbitrary Sinhala text from **Settings → Models → Test voice**.

App logs live under `%APPDATA%/com.heyleydotdev.bedub/logs/`. Settings and custom project locations are kept in the same app-data folder. There is no migration from the old `%APPDATA%\Bedub` folder; existing data there stays untouched until moved manually.

## Releasing

1. Bump the version in `Cargo.toml`.
2. Add a matching `## <version> ` section to `CHANGELOG.md`.
3. Push the `v<version>` tag.
4. Verify the published GitHub Release carries the installer, `SHA256SUMS.txt` and the matching Changelog section.

The workflow rejects a tag whose version differs from `Cargo.toml` or has no non-empty Changelog section.

## Credits

- [dialoglk](https://huggingface.co/dialoglk) for the [SinhalaVITS-TTS](https://huggingface.co/dialoglk/SinhalaVITS-TTS-M1) voice models (Sanjaya, Roshan, Nipunika, Sanuki) and the upstream Sinhala romanizer that Bedub's transliteration is ported from.

## Documentation

- [Project Browser](docs/project-browser.md)
- [Editor](docs/editor.md)
- [Models](docs/models.md)
- [Glossary](GLOSSARY.md)
- [Design standards](DESIGN_STANDARDS.md) and [coding standards](CODING_STANDARDS.md)
- Architecture decisions in [docs/adr/](docs/adr/)

## Development notes

GPUI is not a direct dependency: it comes pinned inside `gpui-kit`. Do not add `gpui` or enable `gpui-fast` without migrating the whole dependency graph (see `docs/adr/0001-adopt-gpui-kit.md`).

Model export and text-frontend parity tooling live under `tools/`; test fixtures under `tests/fixtures/`.
