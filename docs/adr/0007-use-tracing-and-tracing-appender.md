# 0007 — Use tracing and tracing-appender for instrumentation and persistent Logs

## Status

Accepted. Supersedes ADR 0002's rejection of tracing and its hand-rolled file writer.

## Context

ADR 0002 chose a hand-rolled synchronous JSON Lines writer and explicitly rejected
`tracing` plus `tracing-subscriber`, because the app only recorded its own user-facing
events. Debugging the app has since grown to need structured context (spans) and
developer-level diagnostics across the UI, downloads and synthesis worker threads.

We decided to adopt the tracing ecosystem's documented pattern: `tracing` for
instrumentation, `tracing-subscriber` for layers, `tracing-appender` for persistent file
output, and a custom layer for collecting events for the in-app Logs page.

## Decision

- All Bedub instrumentation uses `tracing` macros and spans. Bedub targets only
  (`bedub` and children) are captured; dependency internals stay out.
- The user-facing Log contract stays: Error/Warn/Info only, the four Log sources
  (App, Project, Download, Synthesis), message plus optional Project/Model ids, home-folder
  redaction, newest 5,000 entries in the page, and filters.
- Events carry an explicit `source` field or inherit it from an enclosing span; events
  without one are dropped rather than silently labelled App. `project` and `model` ids
  inherit from the nearest enclosing span unless the event sets them; span fields never
  carry names, Script text or paths.
- A `LogLayer` collects Info+ Bedub events into `Entry` values and broadcasts them through
  the existing bounded `mpsc` feed to `BedubApp` (the existing GPUI entity), which drains
  the feed on the UI thread and calls `cx.notify()`.
- Persistent Logs use a `tracing-subscriber` JSON formatter layer writing flattened JSON
  Events (including the span list) to `tracing-appender`'s non-blocking
  `RollingFileAppender`: daily UTC rotation, files named `bedub.YYYY-MM-DD.jsonl`,
  `max_log_files(4)`. The `WorkerGuard` is kept alive in `main` until exit.
- The Logs page reads the tracing JSON Lines files back into `Entry`. Legacy
  `bedub.jsonl` files are left on disk but ignored.
- A dev-only `tracing-subscriber` fmt layer writes Bedub targets at Debug level, including
  span open/close events, to stderr in debug builds. Release builds write only the Log file.
- The panic hook emits a tracing Error event (best effort) before running the previous hook.
- ADR 0002's custom `Sink`, size rotation, failure banner and Logs-page Clear action are
  removed.
- A serialized-line writer wrapper redacts the home folder (including its JSON-escaped
  form) before the appender writes it.

## Considered Options

- **Keep the hand-rolled synchronous Sink** (ADR 0002): rejected after deciding to follow
  the tracing ecosystem's appender/layer pattern; the old implementation cannot express
  spans or structured fields.
- **Keep the custom writer and use tracing only as a macro facade**: rejected because it
  would not use `tracing-appender`'s documented non-blocking rolling writer.
- **Standard `fmt::layer().json()` output with the existing `Entry` JSON parser**: rejected
  because the file schema differs; the reader now parses tracing JSON and span fields.
- **Separate GPUI entity updated directly by the layer**: rejected because layers run on
  worker threads while GPUI entities must be touched on the UI thread; the existing
  channel plus `BedubApp` tail task already provides reactive updates.

## Consequences

- Files rotate by UTC day, not by size; an active day can grow until midnight UTC and at
  most four daily files are kept.
- Writes happen on `tracing-appender`'s worker thread with its default lossy buffer, so a
  crash or hard exit can lose the newest entries; the panic hook is best-effort.
- `tracing-appender` keeps the active file open and has no close/reopen API, so the Logs
  page cannot clear the active file on Windows; Clear was removed and daily pruning bounds
  disk use.
- Runtime write/rotation errors from the appender go to stderr; the in-app failure banner
  is gone. An appender initialization failure is reported on stderr and falls back to a
  sink writer while keeping the live feed and dev trace working.
- Old `bedub.jsonl` log entries are not shown in the Logs page after the upgrade.
- The global subscriber must be installed before worker threads spawn; `main` initializes
  logging before starting GPUI, and `Synthesis` captures the current dispatcher so tests can
  install a scoped subscriber.
