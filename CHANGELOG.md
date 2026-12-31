# Changelog

All notable changes to Bedub are recorded here. The newest release is first.

## 0.2.0 - 2027-01-01

### Added
- Back and Forward navigation between visited screens from the title bar; Escape dismisses the current page to the screen underneath.
- Confirmation before discarding an Unsaved draft when leaving the Editor.

### Fixed
- Title-bar Update and Download queue triggers stay clickable while an Update is available.

## 0.1.0 - 2026-12-19

### Added
- Project Browser to create, search, sort, rename and delete dubbing projects.
- Editor with timed Script lines, a composer for adding and editing lines, per-line playback, rendering and overrun detection.
- Transliteration: type Singlish in Sinhala fields and get Unicode Sinhala as you type, with a සිං/EN Input mode toggle.
- Models: download, pause, resume and remove the bundled Sinhala voice catalogue, with a live Download queue.
- Renderer: render one line, render every unrendered line, force re-render and fit overrun lines to their timeframe.
- Export rendered Script lines as one WAV or MP3 file trimmed to each line's timeframe.
- Logs: filterable in-app log of app, Project, download and synthesis events kept across restarts.
- Changelog page under Help.
- Automatic update checks against GitHub Releases every four hours while running, with a title-bar Update button and an update dialog that shows release notes, downloads the installer with progress, verifies its SHA-256 checksum and installs it.
- Windows per-user installer that bundles the DirectML runtime, keeps your data on uninstall by default and offers to delete your Bedub projects, models and settings when uninstalling.
