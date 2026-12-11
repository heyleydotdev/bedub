# 0005 — Store timed, voiced Script lines

## Status

Accepted. Supersedes the Script paragraph of [0001](0001-adopt-gpui-kit.md).

## Context

The Editor was one `Textarea`, and `project.json` stored the Script as an array of strings:
a line's text was its only data. The Editor now gives every Script line a start time, an
end time and a Voice. Text alone can no longer represent a line, and the field's shape is
the Project's saved work — the one thing a build must not lose on the floor.

## Decision

- `script` keeps its name and its order but becomes an array of objects:
  `{ "text", "start_ms", "end_ms", "voice" }`. Times are integer milliseconds; `voice` is
  the Voice's name. Unset values are absent.
- A line's data lives in the same entry as its text. There is no parallel array or sidecar
  file whose positions could drift from the Script.
- Files from older builds store strings. Those load as text-only lines with no timing and
  no Voice, and show `—` until edited.
- A malformed entry is skipped on its own; its neighbours still load. This replaces the old
  rule that any unexpected Script shape read as empty.
- The composer commits a line on Enter. The Script is written at once when Auto-save is on,
  and on Close Project, Back, Exit and window close otherwise. Typed-but-uncommitted text is
  not part of the Script.

## Considered Options

- **Keep `Vec<String>` and store times and Voices in parallel arrays**: two sources of truth
  keyed by position; deleting or inserting a line would silently pair the wrong data.
  Rejected.
- **Add a new `lines` field beside `script`**: a migration and two sources of truth for the
  same concept. Rejected.
- **Store times as formatted strings**: every read would parse and every write would
  format, with two spellings for one instant. Rejected; integer milliseconds and one
  display format are simpler.
- **Drop lines from older files**: destroys the user's work. Rejected.

## Consequences

- `Project.script` and `Store::save_script` change type. The Editor no longer parses a
  textarea on save.
- New files are not readable by older builds: their string-only fallback treats the Script
  as empty, and a save from such a build would erase the lines. There is no downgrade path.
- Auto-save now means "save on commit" rather than "save after typing pauses".
- Times and Voices are stored and displayed only; Synthesis does not consume them yet.
