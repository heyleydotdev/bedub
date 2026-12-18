# 0002 — Structured JSON Lines logging with an in-app Logs page

## Status

Superseded in part by ADR 0007. The JSON Lines file, Logs page and redaction remain; the
file writer, rotation, Clear action and failure banner are superseded by the tracing stack.

## Context

Bedub had no logging: a failure surfaced once in a dialog or banner and then vanished, so a
user could not show what led to it. The app already keeps per-user data under
`app_data_dir()`, has no async runtime, and must stay responsive while a viewer holds
thousands of rows.

## Decision

Bedub writes its own Log entries as JSON Lines under `<app_data>/logs/`, one object per line
with time, level, source, message and optional Project or Model ids. Files rotate by size at
2 MB, keeping three. A hand-rolled `logging` module owns the file behind a mutex and writes
synchronously, because the app records events rather than progress; a panic hook writes
through the same path. The Help > Logs page loads only the newest 5,000 entries, renders
them in a virtualized list, appends live entries while open, and frees them on close.
Filters cover level, source and free text. The home directory is redacted from messages;
Script text, Project names and secrets are never logged.

## Considered Options

- **`tracing` plus `tracing-subscriber`**: captures gpui's internal events, but adds a
  filter stack and still needs a custom layer for the in-app feed. Rejected for a feature
  that records only Bedub's own events.
- **One JSON array rewritten on append**: easier to read as a whole, but slower and
  corruptible on a crash. JSON Lines keeps every complete line.
- **Daily rotation**: needs local-date bookkeeping for little benefit; size rotation keeps
  the folder bounded without date handling.

## Consequences

- gpui's internal `tracing` events stay invisible in the Log; install a subscriber if they
  become necessary.
- The Logs page shows the newest 5,000 entries; older ones remain on disk until rotation.
- Synchronous writes run on the UI thread, so a slow disk briefly pauses the window when an
  entry is written; rotation, several file operations, is the heaviest write. The app logs
  events, not per-frame or per-poll work, so this is a click-time cost, not a steady one.
  `app_data_dir()` is assumed to be a local disk; a redirected or network folder may freeze
  the window. `flush` does not `fsync`, so a power loss can still drop the newest entries.

## Amendment — issue #75

The newest entries are read on the background executor when the page opens, not on the UI
thread; the page shows a loading state until they arrive and starts its live tail after
that snapshot lands. A failed rotation no longer disables logging: the current file keeps
taking writes, rotation retries on the next write, and the first rotation failure is recorded.
A failure that stops logging (opening or writing the file) is recorded too, replacing a
rotation warning since it means entries are no longer saved, and only the first stop is
kept; it is shown as a line on the Logs page, and Clear retries opening the file. The panic
hook takes only non-blocking locks and appends without rotating, so a panic raised while a
write holds the sink cannot wait on it or on the failure record. The live feed still
drops entries when its 256-entry buffer is full; they remain on disk and the page shows
only the newest 5,000.
