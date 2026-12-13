# Design Standards

Dark only. Every color comes from `cx.theme()`; the palette lives in `src/theme.rs`.

## GPUI

- Follow gpui-kit patterns; use the @gpui-kit skill.
- The window draws its own title bar with `TitleBar`; build window options from
  `TitleBar::window_options()` so the native title bar stays hidden.
- Keep components focused, reusable, and on the existing state patterns.
- Use kit classes (`p_3`, `gap_4`, `rounded`, `text_sm`) over raw pixels.
- Spacing moves in 4px steps.

## Page header

The band under the title bar is the Page header: it names the screen and holds the controls
that act on it. Every screen draws one with `page_header(cx)`, never a look-alike row. It is
48px tall, `title_bar` background, 1px bottom border, `px_4`, and stays one line — it never
wraps and never stacks a second toolbar underneath.

Order, left to right:

1. **Page title** — `text_base` / `HEADING_WEIGHT`, flush left. A muted `text_sm` count or
   status may follow it (`Projects 12`, `Logs 340 of 900 entries`). The identity zone is a
   fixed 360px (`HEADER_SIDE_WIDTH`); a long title truncates with an ellipsis rather than
   push the bar out of shape.
2. **Search** — only where the page lists something searchable. It takes the middle: a
   `flex_1` zone, `px_6` on both sides, with the field stretched to at most 480px and
   centred. The identity and controls zones are equal and fixed, so the field sits at the
   centre of the bar on every screen.
3. **Filters** — see the rule below.
4. **Sort** — when ordering is offered, one compact control beside the filters.
5. **Main action** — the single `.primary()` button on the bar, or none.
6. **More actions** — an `ellipsis` icon button, tooltip and accessibility label "More
   actions", or none. Every non-primary action lives in it: items first, a separator, then
   destructive items styled `.danger()`.

Filters, sort, the main action and more actions share the right-hand controls zone: a fixed
360px, flush to the end edge, with the same equal width as the identity. A slot the page has
no use for is omitted, not disabled or emptied. Controls use the default (medium) size so the
bar reads as one row.

A long-running batch may put one compact status trigger beside the main action, showing its
count (`3/12`) and opening a popover with the queue and its progress. It is a status control,
not a second toolbar.

### Filters

Show filters inline only when the whole family fits the 360px controls zone at the window's
1024px minimum: one segmented button group in the sort group's style, with a single or
multiple selection. No loose toggles, no labels of their own.

When the family does not fit — or there are more than one family, as on Logs — it goes into a
popover: one `funnel` icon button labelled `Filters`, which reads `Filters (N)` and is
`.selected()` when N filters are off their defaults. Each family is its own section with a
muted `text_sm` heading, in one column. Changes apply live, Esc or an outside click closes.
The popover carries a footer band like a dialog: `secondary` background, a top border, bled to
the surface's edges, with a `Reset` outline button on the end edge. Reset is disabled while
nothing is active.

### Errors

Errors never sit in the Page header. Show them in a danger band directly beneath it, above
the page body.

## Editor

The Editor is a vertical stack: Page header, the Script's lines, then the composer pinned
to the bottom. Only the line list scrolls; the composer never does. Lines are full-bleed rows
with no column header: `px_4 py_3`, a muted meta line (Start → End · Voice) above the wrapped
Script text, and a bottom border; hover paints the row's full width. The composer has no
background or divider of its own: `px_4 py_4` around one `muted` box with a 1px border and the
kit radius. The box stacks a borderless, transparent three-row textarea over one row: two
`HH:MM:SS.mmm` time fields and the Voice selector in the same bordered field chrome on the
start edge, a compact `සිං`/`EN` toggle beside them, and a circular `primary` up-arrow button
on the end edge. A time field is one tab stop of four segments — hours, minutes, seconds and
milliseconds, separated by `:` and `.`. A click, Left or Right selects one segment; Up and
Down step it by one unit and carry into its neighbours; dragging a segment sideways steps it a
unit per pixel with the same carry; digits fill it and advance when it cannot take another;
Backspace and Delete zero it; Tab leaves the field. The toggle switches the field between
Transliteration and plain Latin, and its choice is remembered. The Voice menu opens upwards,
since the button sits on the bottom edge. The button is
disabled while the draft has no text; its accessibility label and tooltip are Add line or
Update line. Enter or the button adds or updates the line; Esc clears the draft. A refused
draft shows its reason in a danger line under the row, cleared by the next submit or a time
edit. A draft whose text is estimated to need more time than its Start → End allows shows
`Needs about 2.8 s — the line has 2.0 s.` in that same line; it is advisory and never stops
the line from being added. A Script line is one line: committing collapses line breaks and
repeated spaces to one space, so the stored text never holds a break.

## Typography

Font family: `Geist`, set once in `src/main.rs`. Base size: `theme.font_size = 15`, so
`text_base` is 15px and `text_sm` 13.125px. `text_sm` is the smallest size except the
Download status line below.

`Noto Sans Sinhala` is loaded alongside Geist and used only where the user types or reads
Sinhala speech text: the Test voice field and the Editor's line text. Geist has no Sinhala
glyphs.

Weights live in `src/app.rs`: `HEADING_WEIGHT = 530`, `BODY_WEIGHT = 440`. Never use 700.

`Geist Mono` is loaded alongside Geist for the Download queue's progress percentage, so its
digits stay tabular as they tick, for the cause text in the code box of the failed-download
dialog and the Test voice failure box, for the Test voice player's elapsed and total times,
and for the Logs page's datetime column, so its digits stay aligned row to row. Those are
the only places Geist Mono may be used; every other label, including the byte readout beside
the percentage and prose in the Models section, stays Geist.

### Heading Base

- 15px (`text_base`) / 530
- Screen titles, cards, sections

### Text

- 13.125px (`text_sm`) / 440
- Everything else

### Download status

- `text_xs` / 440
- The Download queue's status line under its progress bar; nothing else goes below `text_sm`

## Colors

### Ground

- `background` `neutral-900` — window canvas behind everything
- `foreground` `neutral-200` — default text and icons
- `muted_foreground` `neutral-400` — secondary text: update times, counts, empty states

### Surfaces

- `muted` `#292929` — background of project cards, text inputs, the search field, the Editor
  composer box, and the segmented filter and sort button groups; a step above the popover,
  whose surface is the same neutral
- `accent` `neutral-700` — background of a card under the pointer
- `popover` `neutral-800` — background of dialogs and popovers
- `secondary` `#1f1f1f` — background of the dialog footer band, sidebar, title bar, status bar
- `secondary_active` `#404040` — background of the selected sort button and the pressed
  Back/Forward button

### Emphasis

A `.primary()` button paints from the `button_primary` tokens, not from `primary`:

- `button_primary` `neutral-700` — background
- `button_primary_hover` / `button_primary_active` `#333333` — background under the
  pointer / pressed
- `button_primary_foreground` `neutral-200` — text

`primary`, `primary_hover` / `primary_active`, `primary_foreground` carry the same values.
`theme.rs` sets both sets; the button tokens do not derive at runtime.

### Chrome

- `border` `#ffffff0d` — 1px borders and dividers
- `ring` `#d4d4d459` — 1px outline drawn around the focused control (`focus_ring` is off)
- `caret` `neutral-50` — blinking caret inside inputs
- `selection` `blue-500` at 50% — fill behind selected text

### Feedback

- `danger` — kit default; text of error labels and background of destructive buttons
- `danger_foreground` `neutral-900` — hovered title bar close mark; the kit paints the close icon with it

### Palette notes

- `src/theme.rs` overrides the kit's dark palette in place. Token names are the kit's, and
  unlisted roles keep kit defaults.
- A color override does not recompute derived component tokens, so `theme.rs` sets
  `button_primary*` explicitly instead of relying on `primary`.
- `caret` and `selection` are pinned because kit defaults derive from the near-black `primary`.

## Dialogs

- Actions live in the dialog footer (`DialogFooter`), never in the body.
- Alert dialogs share the dialog surfaces: `popover` body, `secondary` footer band.
- Alert dialogs split the footer: each action is `flex_1`, so the buttons sit side by
  side and share the full width.
- Cancel comes first and uses the standard button (no variant, no `.outline()`); in an
  alert it also takes focus on open, and the destructive action is the danger button on
  the end edge.
- A form dialog focuses its first field on open; the Edit Project Name is selected so
  typing replaces it.
- A dialog reports its own failure inline; it never stacks another modal on itself.
- While a dialog is running work it owns, every dismiss path (Escape, backdrop, header X)
  is disabled. A `Cancel` action stays in the footer until the work stops; the dialog
  unlocks only once the worker confirms.

## Reference

- GPUI Kit's 17 semantic tokens: https://gpui-kit.com/shell/styling.md#colours
- `surface` is `popover`; `destructive` is `danger`; the rest match the Rust fields.
- Icons and assets: https://gpui-kit.com/docs/assets.md — `src/assets.rs` layers the catalog
  icons Bedub needs (currently `Funnel`) over the default `Assets` with `icon_assets!`; both
  loading and listing fall back to the kit's default bundle, so only the named icons are
  bundled and the full catalogue is never registered; never copy SVGs into the tree.
