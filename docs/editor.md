# Editor (v1)

The screen where a Project's Script is written: a composer for the next Script line above the
Script list.

## Layout

- The Page header shows the Project name; the page-level save error, when there is one, sits
  in a danger band directly beneath it.
- The body is `p_6`. At its top is the composer: one row of four controls on the same
  columns as the list — Start and End fields (110px each), the Voice selector (160px), and
  the Text field taking the rest. The Text field is set in Noto Sans Sinhala.
- Under the composer is a muted `text_sm` hint: `Enter to add · Esc to clear`, or
  `Enter to update · Esc to cancel` while a line is loaded. A form error sits between the
  row and the hint.
- The list fills the rest and scrolls on its own: a muted column heading (`Start`, `End`,
  `Voice`, `Text`) above rows separated by 1px borders. Each row shows its line's values;
  the whole row is clickable. A Script with no lines shows a centred
  `No lines yet. Type above and press Enter.`

## Behaviour

- Typing a line and pressing Enter in any composer field adds it to the bottom of the
  Script. The form clears, the next draft's start follows the last line's end, and the
  Voice defaults to the last line's Voice, else the first downloaded Voice, else `None`.
- Clicking a row loads its four values into the composer. Enter updates that line in place
  and returns the form to add mode; adds always append to the bottom.
- Start and End accept `MM:SS.mmm`, `MM:SS` or plain seconds (`83.5`) and always display
  canonically (`00:01:23.500`). A new line starts at the previous line's end (0 for the
  first) and ends two seconds later; both are editable.
- Enter is refused, with the reason under the form, when a time cannot be read, when End is
  not after Start, or when the trimmed text is empty. Adding a line checks nothing against
  its neighbours: gaps and overlaps are allowed.
- Escape clears the form and its error and returns it to add mode. A line being edited is
  not changed.
- The Voice menu lists only downloaded Models' Voices; with none downloaded it says
  `No downloaded voices` and the selector reads `None`. A line whose stored Voice's Model is
  no longer downloaded keeps its Voice, shown muted and marked `(not downloaded)`; the
  composer can replace it.
- A line is deleted from its row's right-click context menu, immediately, without a
  confirmation. Deleting the line loaded in the composer clears the form. No undo.
- Times and Voices are stored and displayed; Synthesis does not use them yet.

## Saving

- Adding, updating and deleting a line write the Script at once when Auto-save is on. With
  Auto-save off they change it only in memory; Close Project, Back, Exit and window close
  still save. Typed-but-not-Entered composer text is not part of the Script and is not saved.
- Script lines are trimmed when they are committed, not while typing.

## Storage

- `project.json`'s `script` is an ordered array of objects:
  `{ "text", "start_ms", "end_ms", "voice" }`. Times are milliseconds; `voice` is the
  Voice's name. Unset times and Voice are absent.
- A file written before times and Voices existed stores `script` as an array of strings;
  those lines load with no times and no Voice and show `—` in the time columns.
- A malformed entry is skipped and its neighbours are kept. A `script` of another shape
  reads as empty.

## Out of scope (v1)

Inline row editing, reordering or dragging lines, bulk actions, undo, jumping the playhead,
validating times against neighbouring lines, and generating audio from Script lines.
