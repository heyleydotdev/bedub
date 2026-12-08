# Design Standards

Dark only. Every color comes from `cx.theme()`; the palette lives in `src/theme.rs`.

## GPUI

- Follow gpui-kit patterns; use the @gpui-kit skill.
- The window draws its own title bar with `TitleBar`; build window options from
  `TitleBar::window_options()` so the native title bar stays hidden.
- Keep components focused, reusable, and on the existing state patterns.
- Use kit classes (`p_3`, `gap_4`, `rounded`, `text_sm`) over raw pixels.
- Spacing moves in 4px steps.

## Typography

Font family: `Geist`, set once in `src/main.rs`. Base size: `theme.font_size = 15`, so
`text_base` is 15px and `text_sm` 13.125px. `text_sm` is the smallest size except the
Download status line below.

Weights live in `src/app.rs`: `HEADING_WEIGHT = 530`, `BODY_WEIGHT = 440`. Never use 700.

`Geist Mono` is loaded alongside Geist for the Download queue's progress percentage, so its
digits stay tabular as they tick, and for the failed-download dialog's cause text in its code
box. Those are the only places Geist Mono may be used; every other label, including the
byte readout beside the percentage and prose in the Models section, stays Geist.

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

- `muted` `neutral-800` — background of project cards, text inputs, the search field, and the
  sort button group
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

## Reference

- GPUI Kit's 17 semantic tokens: https://gpui-kit.com/shell/styling.md#colours
- `surface` is `popover`; `destructive` is `danger`; the rest match the Rust fields.
- Icons and assets: https://gpui-kit.com/docs/assets.md — `src/main.rs` registers the default
  `Assets` (101 icons). Add catalog icons with `icon_assets!` or app files with `rust-embed`;
  never copy SVGs into the tree.
