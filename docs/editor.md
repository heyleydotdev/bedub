# Editor (v1)

The screen where a Project's Script is written: the list of Script lines with a composer for
the next line pinned below it.

## Layout

- The Page header shows the Project name with a muted Script status detail: idle
  `12 lines · 3 rendered`, and during a batch render `Rendering 3 of 8…` counting the lines
  in the started run (or `Rendering line 3 of 12…` for one line). The right Controls hold
  the split **Render** action — its caret menu offers **Force re-render** — or **Cancel**,
  then the primary **Export** action, which opens the Export dialog. Render is disabled when
  the Script is empty, a render is active (it becomes Cancel), no line has a usable Voice,
  or every renderable line already has rendered audio; Force re-render is disabled when the
  Script is empty or has no usable Voice. Export is disabled while a render is active or
  until at least one line has rendered audio. The page-level error, when there is one, sits
  in a danger band directly beneath the header and includes a line playback failure when
  the Line dialog is closed.
- The body is a vertical stack with no outer padding: the Script list fills the space and
  scrolls on its own; the composer is pinned to the bottom and never scrolls.
- The list has no column heading or line numbers and is virtualized: only the rows in
  view are built, so cost tracks the window rather than the Script length, and the kit's
  vertical scrollbar shows its position. Each line is a full-width fixed-height row
  (44px tall; 64px with a failure line) with `px_4 py_2`, 1px bottom borders, and one
  horizontal line at 12px: muted `Start → End` in Geist Mono at natural width, a natural
  `·`, the `72px` Voice slot holding a Model badge, then the line's text in Noto Sans
  Sinhala on one line with an ellipsis and the full text in a tooltip that appears only over
  the rendered text (not the empty row space after it) and in the accessible label, then the
  controls with 2px gaps. A downloaded Voice shows its 20px badge — its
  name in the Model colour on a tinted, bordered pill; a known Model that is
  not downloaded shows the same badge dimmed to 50%, with `Name (not downloaded)` in its
  tooltip and row accessible label. A Voice not in the catalogue shows muted
  `Name (not downloaded)`; no Voice shows muted `None`. The row loaded into the Composer
  has the `accent` fill; other rows hover with `muted` and all keep the normal arrow
  cursor. A single click loads the line into the Composer when no render is active, and a
  double-click opens its Line dialog. A Script with no lines shows a centred
  `No lines yet. Type below and press Enter.`
- Three always-visible 28px icon-only ghost controls with 14px icons sit at the right end of
  each row: **Play/Stop** with a circular playback-progress ring inside its button
  edge only while this line has active playback (playing, or paused from the Line dialog),
  **Render line** with a loading ring inside its button edge while queued or rendering (and a
  cancel action while that line renders), and **Expand**. Each has a tooltip and accessibility
  label, and its click does not load the Composer. All three share one 28px box and keep their
  bounds across states. Play is disabled until the line has readable audio and while the line
  is queued or rendering; the ring hides when idle, stopped or disabled and resets on Stop.
  Render line is disabled with `No Voice` or `Voice not downloaded` as its tooltip when the
  line cannot render, and while another render is active. A failed attempt adds one
  clamped danger line under the row reading `Last render failed: <cause>`, with the full
  cause in its tooltip; the extra height is fixed, never measured.
- The composer has no surface of its own: `px_4 py_4` around one `muted` box with a 1px
  border and the kit radius. The box stacks a borderless, transparent three-row Text field in
  Noto Sans Sinhala over one row: the Start and End fields at their natural Geist Mono
  width, the Voice selector (160px) in the same bordered field chrome with its Model dot
  before the selected name and a menu that opens upward, a compact `සිං`/`EN` toggle beside
  them, and a circular up-arrow button on the end edge.
  The button is disabled while the draft is empty or a render is active; its tooltip and
  accessibility label read Add line, or Save Changes while a line is loaded.
  Dragging horizontally on a Start or End segment scrubs it at the **Time field drag speed**
  chosen in Settings > Editor (0.25×, 0.5×, 1×, 2×, 4×; default 1× moves the pressed
  segment one unit per pixel). The Line dialog's Start/End fields use the same speed.
  The choice persists as `time_field_drag_speed`; older settings files default to 1× and
  invalid or non-finite stored values snap to the nearest allowed stop.
  End cannot be edited before Start in either the Composer or the Line dialog: End edits clamp
  at Start, and editing Start past End pushes End up to Start. Saving or rendering still
  requires End strictly after Start.

## Rendering and rendered audio

- **Render line** renders one Script line; the header **Render** action renders every Script
  line with a usable Voice that does not yet have rendered audio, in Script order, writing
  one WAV per line to `<Project>/audio/NNNN.wav` (numbered from 1, zero-padded to four
  digits). Lines without a usable Voice are skipped, and already-rendered audio is kept.
  **Force re-render** in Render's caret menu runs every Script line with a usable Voice,
  including lines that already have rendered audio, replacing each line's WAV only as it
  succeeds; a failed or cancelled line keeps its previous WAV.
- Render is disabled once every line with a usable Voice has rendered audio; Force
  re-render is always available when any line has a usable Voice. Only one render runs at a
  time. While a batch render is active the header control becomes **Cancel**; while Render
  line is active that row's Render line control becomes a busy cancel control. All other
  render controls are disabled and a line in the active render is not playable until it
  settles. Starting a render stops playback.
- While any render is active the Script is locked: the Composer fields and submit are
  disabled, single-click row edits do nothing, double-click still opens the read-only Line
  dialog, Delete stays visible but disabled in the row context menu, and the Line dialog
  editor is read-only with Save Changes disabled. The dialog's Render line control becomes
  Cancel while that line renders and is disabled while another render is active. A render keeps
  running when navigating to Settings or Logs; returning to the Project Browser, closing the
  Project or switching Projects cancels it. Navigating away from the Editor stops line
  playback.
- Rendered state is disk-backed: a readable `audio/NNNN.wav` matching a line's current text
  and Voice counts as rendered across Project reopen and app restart. Editing Start or End
  keeps it; committing a text or Voice change removes that line's WAV and stops its playback.
  Deleting a line removes its WAV and renumbers later WAVs down one slot so remaining lines
  keep their audio; out-of-range WAVs are ignored and a new line never inherits a stale one.
  Corrupt or unreadable WAVs count as not rendered.
- Duration is checked from rendered audio, not estimated from text. A line whose WAV is
  longer than its timeframe (`End − Start`) is an **overrun**: its **Expand** icon turns
  warning yellow and its tooltip and accessibility label name the overrun, and the Line
  dialog shows a warning alert beneath the Player naming the audio duration, timeframe and
  target End; closing the warning sets the draft End to `Start + audio duration`. The
  warning and yellow Expand clear as soon as the draft End fits, before saving. While the
  dialog is read-only the alert shows no close action and says playback and Export trim the
  end to fit. Saving that End clears the alert and yellow Expand after save and Project
  reopen without re-rendering. The full generated WAV stays on disk; row and Line
  dialog playback and Export stop at the timeframe, and the Line dialog player's times,
  slider and waveform reflect the trimmed length. Untimed lines have no warning or trim.
  Editing Start or End re-evaluates the overrun without re-rendering; the Line dialog
  reflects draft times before saving.
- A failed or cancelled render attempt preserves any existing WAV. A failure shows
  `Last render failed: <cause>` in the row's added danger line; the cause is session-only and
  clears on the next render attempt for that line or edit. A cancellation returns the line
  to its previous rendered state without error. Failures and write errors are written to
  the Log under the Synthesis source.
- The existing composer behaviours remain: typing and Enter adds a line at the bottom and
  scrolls to it; committing collapses breaks and repeated spaces to one space; clicking a
  row loads its four values into the Composer when idle; Start/End accept
  `MM:SS.mmm`, `MM:SS` or plain seconds and display canonically; blank text
  is refused inline; Escape asks before discarding an Unsaved draft and clears it; the Voice
  menu lists only downloaded Voices, each with its Model dot; untimed legacy lines show `—`;
  Delete is immediate from the row context menu with no confirmation or undo.

## Import subtitle

- The Editor Page header's standard **Import** action sits left of Render and is disabled
  while a render is active. It opens the file picker titled `Import subtitle` for one file.
  Only formats in the subtitle registry are accepted: SubRip (`.srt`) today, with more
  formats added through the registry. Other extensions are refused.
- The chosen file is read and parsed before any change: UTF-8 with an optional BOM,
  LF or CRLF line endings, and `HH:MM:SS,mmm` or `HH:MM:SS.mmm` timestamps with two or more
  hour digits. Each cue's text collapses to one line and trims its ends; simple `<...>` tags
  and `{...}` positioning codes are stripped. Cues with malformed timestamps, no text, or
  End not after Start are skipped; the whole file is refused when no usable cue remains.
- Imported lines keep the file's cue order and times, and take the first downloaded Voice
  when one exists (otherwise no Voice).
- When the current Script has lines and Settings > Editor's **Subtitle import** is **Ask**
  (the default), a dialog titled `Import subtitle` asks with **Cancel**, **New Project**
  (primary) and **Replace Script** (danger). Its description names the file, its usable
  line count and both outcomes. **Remember my choice** saves the chosen action as the
  Subtitle import setting; Cancel imports nothing and changes no setting. When the Script
  is empty, Ask imports straight into the current Project with no prompt; **Replace**
  always imports into the current Project, and **New Project** always creates a new one,
  even for an empty Script.
- **Replace Script** replaces the Script and deletes the Project's rendered
  `audio/NNNN.wav` files; with Auto-save on the replacement is written at once, and with
  Auto-save off it stays in memory until the existing save moments.
- **New Project** saves the current Project first, creates a Project named from the
  subtitle file's stem (falling back to the next `Untitled N` when blank) in the default
  Project location, and opens its Editor with the imported Script.
- If the Composer or Line dialog holds an Unsaved draft, choosing an import action first
  shows the existing discard confirmation, then imports only after Discard.
- Import failures (unreadable or non-UTF-8 file, unsupported extension, no usable cues, or
  creating the new Project) leave existing data untouched, appear in the Editor's danger
  band beneath the Page header, and are written to the Log under the Project source.
  Successful imports show no toast; the Editor updates in place.

## Export dialog

- Export is the Editor Page header's primary action, enabled only when no render is active
  and at least one line is rendered. It opens the export-only dialog titled `Export` and
  starts no work.
- Its details block uses labelled rows: `Project`, `Lines`, `Rendered` and `Not rendered`,
  followed by a progress bar showing the rendered share and the `Export as` WAV / MP3 choice.
- Its footer puts `Close` flush left and `Export` flush right. Export joins every currently
  rendered line in Script order with 250 ms of silence between lines, trimming each timed
  line to its `End − Start` timeframe; unrendered lines are left out. Untimed lines are not
  trimmed. The save path and name rules, mixed-sample-rate refusal, background save prompt
  and encode, and Log writes are unchanged. While the save prompt is open or encoding runs,
  every dismiss path is blocked, both footer actions are disabled, and `Export` reads
  `Exporting…`; the dialog shows no success outcome and late results after closing the
  Project or switching Projects are ignored.

## Line dialog

- The **Expand** button or a double-click on the row opens the Line dialog titled
  `Line N of M`; it does not load the Composer. The standard scrollable dialog body scrolls
  when its content outgrows the window, keeping the title and footer fixed and showing the
  kit's vertical scrollbar.
- The dialog uses its own vertical form instead of the Composer's compact one-row box: a
  `Text` field in Noto Sans Sinhala that opens 96px tall and can be resized by dragging the
  handle along its bottom edge (`96px`–`400px`, resetting each time the dialog opens), then
  one row with natural-width `Start` and `End` fields in Geist Mono, the Voice selector
  taking the remaining width (Model dot before the closed label and beside each menu option;
  a long name truncates with an ellipsis; its menu drops below the selector with a tray width
  of `max(selector width, 160px)`), and the shared compact `සිං`/`EN` Input mode
  toggle at the end. Field labels are omitted;
  `gap_3` spacing separates the form groups, `gap_2` separates the controls in the row, and
  `gap_4` separates the form, Player and alert sections while accessible names remain.
  Growing the Text field makes the standard dialog body scroll as it overflows.
  Validation and silent refusals show inline under the fields, except the End-after-Start
  refusal (`The end time must come after the start time.`): after a refused Save Changes or
  Render line it shows in the shared alert area beneath the Player as a danger-toned error
  alert with an error icon and no close action, and clears on any Start or End edit or a
  Voice choice. That area holds either the End refusal or an overrun warning, never both.
  An overrun warning alert sits beneath the Player; its close action sets the draft End to
  `Start + audio duration`, and it has no close action while the dialog is read-only.
  Pressing Enter in the fields or **Save Changes** validates, commits the change, saves
  under the Auto-save rule and closes the dialog; Cancel or Escape discards. While a render
  is active the form is read-only and Save Changes is disabled, but settled audio playback
  remains available.
- The player carries the row's 28px **Render line** icon control before the 28px circular
  Play/Pause button: `AudioLines` while renderable, a busy ring while the line waits in a
  batch render, and a `Square` cancel control while this line renders. It is disabled with
  `No Voice`, `Voice not downloaded` or `Wait for the render to finish` when unavailable,
  and while this line waits in a batch it shows its pending status with a muted ring. Its
  availability follows the draft Voice, so choosing a downloaded Voice for a previously
  unrenderable line enables Render line before Save Changes. Clicking it with edited fields
  validates and commits the draft first without closing the dialog (invalid fields show
  their refusal, the End-after-Start one in the alert area, and start nothing); with no
  edits it renders the saved line again without rewriting the saved line. A finished render
  leaves the dialog open with the new audio playable and never auto-plays it.
- The player reuses the Test voice player look — smooth curved 56-point waveform (a faint
  full curve under a foreground played prefix), 28px circular ghost Play/Pause, seek bar
  and mono times. Dragging the seek bar pauses audio and, on release, seeks and resumes if
  playback was running; seeking a paused player stays paused. The player panel is focusable
  with a visible focus ring: `Space` toggles Play/Pause and `Left`/`Right` seek back/forward
  5 seconds clamped to the clip, keeping the play/pause state. The shortcuts work while the
  player is focused or while its audio is playing and focus is not in a text field; an
  inactive player ignores them. Before first Play, `Left`/`Right` move the same preview start point as the seek
  bar. The row Play/Stop button and the dialog player share one per-line playback state:
  opening the dialog while the line plays shows its current position, seeking moves the
  shared playhead (the row ring stays visible only while that playback is active), and
  closing the dialog stops playback and hides the row ring. A line with no audio, or one
  still queued/rendering, has an inactive player. Playback errors show inline in the
  dialog player when open, or in the Editor danger band when closed.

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
  those lines load with no times and no Voice and show `—` in each time column.
- A malformed entry is skipped and its neighbours are kept. A `script` of another shape
  reads as empty.
- Rendered audio lives beside the Project in `audio/NNNN.wav`; it is not recorded in
  `project.json`.

## Out of scope (v1)

Dragging or reordering lines, bulk actions, undo, and validating times against neighbouring
lines.
