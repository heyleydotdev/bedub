# Editor (v1)

The screen where a Project's Script is written: the list of Script lines with a composer for
the next line pinned below it.

## Layout

- The Page header shows the Project name and holds the primary Render action; once a batch
  starts, a queue trigger appears beside it. The page-level save error, when there is one,
  sits in a danger band directly beneath it.
- The body is a vertical stack with no outer padding: the Script list fills the space and
  scrolls on its own; the composer is pinned to the bottom and never scrolls.
- The list has no column heading. Each line is a full-width row with `px_4 py_3`: a muted
  meta line (`Start → End · Voice`) above the line's text, set in Noto Sans Sinhala and
  wrapped in full; rows are separated by 1px borders and the whole row is clickable. A
  Script with no lines shows a centred `No lines yet. Type below and press Enter.`
- The composer has no surface of its own: `px_4 py_4` around one `muted` box with a 1px
  border and the kit radius. The box stacks a borderless, transparent three-row Text field in
  Noto Sans Sinhala over one row: the Start and End fields (110px each), the Voice selector
  (160px) in the same bordered field chrome, a compact `සිං`/`EN` toggle beside them, and a
  circular up-arrow button on the end edge.
  The button is disabled while the draft is empty; its tooltip and accessibility label read
  Add line, or Update line while a line is loaded.

## Behaviour

- Typing a line and pressing Enter in any composer field, or pressing the arrow, adds it to
  the bottom of the Script. The list scrolls to show the new line. The draft clears, the next
  draft's start follows the last line's end, and the Voice defaults to the last line's Voice,
  else the first downloaded Voice, else `None`. A Script line is stored as one line: a break
  typed with Shift+Enter is collapsed to a space when the line is committed.
- Clicking a row loads its four values into the composer. Enter or the arrow updates that line
  in place and returns the composer to add mode; adds always append to the bottom.
- The `සිං`/`EN` toggle switches the Text field between Transliteration and plain Latin; the
  choice is shared with the Test voice field and remembered across launches.
- Start and End accept `MM:SS.mmm`, `MM:SS` or plain seconds (`83.5`) and always display
  canonically (`00:01:23.500`). A new line starts at the previous line's end (0 for the
  first) and ends two seconds later; both are editable.
- Enter is refused when a time cannot be read, when End is not after Start, or when the
  trimmed text is empty; the refusal is silent, with no message under the composer. Adding a
  line checks nothing against its neighbours: gaps and overlaps are allowed.
- The composer estimates how long its text will take to speak from its romanized length and,
  when that exceeds Start → End, shows `Needs about 2.8 s — the line has 2.0 s.` in a danger
  line under the row. The estimate is advisory: Enter still adds the line.
- Escape clears the draft and returns the composer to add mode. A line being edited is not
  changed.
- The Voice menu lists only downloaded Models' Voices; with none downloaded it says
  `No downloaded voices` and the selector reads `None`. A line whose stored Voice's Model is
  no longer downloaded keeps its Voice, shown muted and marked `(not downloaded)`; the
  composer can replace it.
- A line is deleted from its row's right-click context menu, immediately, without a
  confirmation. Deleting the line loaded in the composer clears the draft. No undo.
- Render is the Page header's primary action. It synthesises every Script line in order,
  each with its line's Voice, and writes one WAV per line. It is disabled while the Script
  is empty and while a batch runs (it then reads `Rendering`).
- Once a batch starts, a queue trigger shows `settled/total` beside Render and opens a
  popover with the overall progress, the summary
  `N of N rendered, N skipped, N failed`, and one row per Script line: its number, text
  and state (`Queued`, `Rendering…`, `Done`, `Failed — <cause>`, `Skipped — <reason>` or
  `Cancelled`). Cancel stops the running line and drops every queued line; it is offered
  while the batch is active.
- Each rendered line is written to `<Project>/audio/NNNN.wav`, numbered from 1 and
  zero-padded to four digits; the folder is created on the first Render, and a re-Render
  overwrites each line's WAV. A line is skipped with `No Voice` or
  `Voice not downloaded`; a batch where every line is skipped still settles and reports.
- The batch is cleared and its jobs cancelled on returning to the Project Browser. It is
  kept when navigating to Settings or Logs, and it is never resumed after a restart.
  Failures and write errors are written to the Log under the Synthesis source.
- Times are stored and displayed; Render uses each line's Voice but not its times.

## Saving

- Adding, updating and deleting a line write the Script at once when Auto-save is on. With
  Auto-save off they change it only in memory; Close Project, Back, Exit and window close
  still save. Typed-but-not-Entered composer text is not part of the Script and is not saved.
- Script lines are single-line: committing collapses line breaks and repeated spaces to one
  space and trims the ends, not while typing.

## Storage

- `project.json`'s `script` is an ordered array of objects:
  `{ "text", "start_ms", "end_ms", "voice" }`. Times are milliseconds; `voice` is the
  Voice's name. Unset times and Voice are absent.
- A file written before times and Voices existed stores `script` as an array of strings;
  those lines load with no times and no Voice and show `—` for each time in the meta line.
- A malformed entry is skipped and its neighbours are kept. A `script` of another shape
  reads as empty.

## Out of scope (v1)

Inline row editing, reordering or dragging lines, bulk actions, undo, jumping the playhead,
and validating times against neighbouring lines.
