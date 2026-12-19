# 0004 — Play Test voice in the app and cancel running Synthesis

## Status

Accepted.

## Context

Test voice proved a Model ran by writing one fixed sentence to a WAV and opening it in the
default audio app. That leaves the app to type nothing, hear only the sample, and manage a
second application just to listen. The Models section needs a dialog where the user edits
the text, generates it, and plays the result in place.

Playing audio in-process needs an output backend, decoding, pause, seek and a playhead. The
worker also had to become stoppable: Close cannot be blocked on a job with no way out. ORT
exposes `RunOptions::terminate()` for an in-flight run and `SessionBuilder::canceler()` for an
in-flight load, so a real cancel is possible on both stages.

## Decision

- Use `rodio` 0.23 for playback, with only the `playback` and `wav` features. It gives one
  cross-platform output sink, a player with pause/seek/position, and a WAV decoder. The
  device opens lazily on the first Play; an unavailable device becomes an inline playback
  error, not a generation failure.
- The Test voice dialog owns presentation only: text, status, waveform and player. The app's
  single Synthesis worker stays the only engine; the app routes its stage and outcome to the
  dialog.
- Synthesis gains `Loading` and `Cancelling` states and an `Outcome` of `Audio`, `Failed` or
  `Cancelled`. Each job carries a `CancelToken`; the runner installs the native interrupt for
  its blocking call. `cancel()` sets the token, and the worker publishes `Cancelled` only
  after the call returns.
- While a job is active, every dismiss path is disabled. `Cancel` is available until the
  worker confirms; a cancelled job writes no file.
- The generated WAV is still written under `<app-data>/com.heyleydotdev.bedub/synthesis/<Voice>/` so the old
  artifact trail survives, but it is never opened automatically. `Open file` keeps the
  external-player path available.

## Considered Options

- **Windows `winmm`/MCI FFI**: no new dependency, but Windows-only, weaker playhead and seek,
  and more code than the rodio calls it replaces. Rejected; Bedub already has macOS/Linux
  branches for opening files.
- **Open the WAV in the default app from the dialog**: no playback code at all, but the
  player is the feature. Rejected.
- **Wait for the running inference instead of cancelling**: simpler engine, but Close would
  hang for the length of an inference with no escape. Rejected.
- **Cancel only between jobs**: the existing behaviour, but it does not satisfy "cancel
  generation"; a long run would still block Close. Rejected.

## Consequences

- The app gains `cpal` and Symphonia through rodio; the binary and build time grow.
- A cancelled load leaves no session resident, so the next job loads again. A cancelled run
  keeps its session, because ORT terminates the run, not the session.
- Cancellation is best-effort at the runtime level: `terminate()` returns immediately and the
  run stops as soon as ORT can. The status stays `Cancelling…` until it does; there is no
  timeout that would let Close race an ongoing write.
- `BEDUB` must bundle Noto Sans Sinhala for the text field; Geist has no Sinhala glyphs.
