# Design Standards

Bedub's dark desktop interface for writing and voicing Sinhala speech. Covers look, language and behaviour; terms under Language or `GLOSSARY.md`, values under Binding.

## Principles

1. **Dark only, one palette.** All colour comes from the theme; the palette is closed.
2. **Chrome recedes; content leads.** Title bar, sidebar and Page header stay quiet against the page body.
3. **One frame across screens.** Page headers share fixed zones, so controls stay put across screens.
4. **One main action per surface.** At most one primary button per Page header; the rest is secondary or in More actions.
5. **Feedback stays beside its cause.** Page errors in the Danger band, dialog errors inline, refused Drafts in the Composer line — never in Page header or another modal.
6. **Sinhala is first-class.** Speech text uses the Sinhala face; every speech field accepts Transliteration.
7. **Every control has a keyboard path and a spoken name.** Focus visible; icon-only controls carry tooltips/labels; Escape/Enter match the surface.

## Language

### Frame and controls

- **Identity zone** — Page header fixed left: Page title + optional muted count/status. Avoid: title area
- **Search zone** — Page header flexible middle: search field. Avoid: search bar
- **Controls zone** — Page header fixed right: filters, sort, Main action, More actions. Avoid: toolbar
- **Main action** — Page header's primary button. Avoid: CTA
- **More actions** — Page header's ellipsis button + menu. Avoid: overflow
- **Segmented group** — adjacent buttons forming one single/multi-choice control. Avoid: pills
- **Filter popover** — funnel button + filter-family panel ending in Footer band. Avoid: filter drawer
- **Footer band** — `secondary` strip at dialog/popover bottom holding actions. Avoid: action bar
- **Danger band** — full-width danger strip under Page header for errors. Avoid: banner
- **Cause box** — bordered muted box with verbatim cause in Geist Mono. Avoid: code box

### Editor

- **Draft** — Composer contents before commit as a Script line. Avoid: input
- **Meta line** — muted Start → End · Voice above Script line text. Avoid: caption
- **Time field** — Composer's four-segment HH:MM:SS.mmm control. Avoid: time picker
- **Composer line** — danger line in Composer under controls (Refusal or Advisory). Avoid: error message
- **Refusal** — why a Draft was rejected as Script line. Avoid: validation error
- **Advisory** — estimate Draft speech outruns slot; still commits. Avoid: warning

### Type roles

- **Heading** — 15px/530; screen titles, cards, sections.
- **Body** — 13.125px/440; everything not Heading/Status.
- **Status** — text_xs/440; Download queue status lines only.

## Standards

### Frame

- Dark only: canvas ground; colours only from the theme.
- Window draws its own title bar; native hidden. App name, Back/Forward, Title-bar menus; Download queue trigger at end beside window controls.
- Back/Forward reuse window-control chrome: square, flush, filled only under pointer.
- Title bar, sidebar, status bar share chrome surface.

### Page header

- Band at top of screen content: full width on Project Browser, Editor, Logs; content-column top on Settings beside sidebar. Every screen draws the shared one, never a look-alike.
- 48px tall, title-bar surface, 1px bottom border; one line, never wraps or stacks a second toolbar.
- Left to right: **Identity zone** — fixed 360px, flush left; Heading Page title + optional muted Body count/status (`Projects 12`); long titles ellipsize. **Search zone** — searchable screens only; flexible middle, 24px side padding, field max 480px centred; equal fixed outer zones centre it. **Controls zone** — fixed 360px, flush end, equal to Identity; slots filters, sort, Main action, More actions; unused slots omitted, never disabled/empty; default medium size.
- Sort, when offered: compact Segmented group beside filters. Main action: single primary button or none. More actions: ellipsis icon button, tooltip/label "More actions", or none; other actions live there — items, separator, destructive items as danger.

### Filters

- Inline only when the whole family fits the 360px Controls zone at 1024px minimum window: one Segmented group in sort style, single/multiple choice, no loose toggles or labels.
- Otherwise (or several families, as on Logs): a Filter popover. Funnel icon button labelled `Filters`, reading `Filters (N)`, selected while N filters off defaults. One column per family under a muted Body heading. Changes live; Escape or outside click closes. Footer band with `Reset` outline button at end edge, disabled while nothing active.
- Logs Source is a multi-select Combobox instead of a Segmented group: non-searchable, `All sources` when empty, comma-joined selected labels when narrowed, cleanable, dropdown stays open while toggling. Empty selects every Log source; a proper non-empty subset counts as one active filter; selecting all four counts as none. Reset clears the selection.

### Errors

Errors never sit in the Page header. Page-level errors show in a Danger band directly beneath it, above the page body.

### Editor

- Stack: Page header, optional Danger band, Script lines, Composer pinned bottom; only Script line list scrolls. Empty Script: centred muted Body `No lines yet. Type below and press Enter.`
- Script line: full-bleed, no column header, 16px×12px padding, muted Meta line above, 1px bottom border; wrapped Body text in Sinhala face; hover fills full width with pointer fill.
- Composer: no surface or divider; 16px padding around one muted box, 1px border, kit radius. Box stacks borderless transparent 3-row textarea over a controls row: Start/End Time fields and Voice selector in same field chrome, compact `සිං`/`EN` toggle, circular primary up-arrow button at end; Voice menu opens upwards.
- Time field: one tab stop, four segments (hours, minutes, seconds, milliseconds) split by `:` and `.`. Click/Left/Right selects; Up/Down step one unit with carry into neighbours; sideways drag steps per pixel with same carry; digits fill and advance when full; Backspace/Delete zero; Tab leaves.
- `සිං`/`EN` toggles Draft Transliteration/plain Latin; shared with Test voice field and remembered.
- Up-arrow disabled while trimmed Draft empty; tooltip/label `Add line`/`Update line`. Enter/button commits Draft (append or update loaded line); Escape clears. Refusal shows in Composer line, cleared by next submit or Time field edit. Speech estimated over Start → End shows Advisory `Needs about 2.8 s — the line has 2.0 s.` — recomputed live, never blocks commit.
- A Script line is one line: committing collapses breaks/repeated spaces to one space, never storing a break.

### Typography

- Geist is the family, set once. Base 15px: Heading 15px, Body 13.125px; Body smallest except Status.
- Noto Sans Sinhala alongside Geist only for Sinhala speech: Test voice field, Editor Script line text, `සිං`/`EN` toggle. Geist lacks Sinhala glyphs.
- Two weights only: Heading 530, Body 440. Never 700.
- Geist Mono alongside Geist only for: Download queue progress % (tabular); Cause box cause text (failed-download dialog, Test voice failure box); Test voice player elapsed/total; Logs datetime (aligned). All other labels — including byte readout and Models prose — stay Geist.
- Status is the only role below Body, only on Download queue status lines: bytes/percentage under progress bar and `Removing…`.

### Colour

Colours come only from the theme, never a literal.

- **Ground** — near-black canvas; light default text/icons; secondary text (times, counts, empty states) dimmer.
- **Surfaces**, low to high: **Chrome** (title bar, sidebar, status bar, Footer band) → **Dialog/popover** → **Filled control** (project cards, inputs, search field, Composer box, Segmented groups) → **Pointer/active** (hovered card/Script line, selected Segmented segment, pressed Back/Forward).
- **Emphasis** — primary buttons use button-primary: active fill at rest, darker hovered/pressed, default text.
- **Lines/selection** — 1px borders/dividers use border colour; focused controls show 1px ring at tuned alpha, never kit's 3px; caret near-white; selection blue half opacity.
- **Feedback** — danger is kit default red for error text/destructive buttons; hovered title bar close mark uses dark danger foreground.

### Dialogs

- Actions live in Footer band, never body. Dialog surfaces: popover body, `secondary` Footer band.
- Alert dialog splits Footer band equally, buttons side by side full width; Cancel first as standard button (no variant/outline), focused on open; destructive danger button at end edge.
- Form dialog focuses first field on open; Edit Project Name preselected.
- Dialog reports failure inline, never stacks another modal; failure causes use Cause box.
- While dialog runs owned work, dismiss paths (Escape, backdrop, header X) disabled; `Cancel` stays in Footer band until work stops; unlocks on worker confirm.

## Binding

Bare names = cx.theme() tokens.

### GPUI

- gpui-kit patterns + @gpui-kit skill; kit classes (p_3, gap_4, rounded, text_sm) over raw px; 4px spacing; focused reusable components, existing states.
- src/theme.rs: Theme::change(ThemeMode::Dark, None, cx); Theme::update palette.
- src/assets.rs: icon_assets! layers Funnel, Download over default Assets; fallback kit bundle; only named icons bundled, full catalogue never registered; never copy SVGs. https://gpui-kit.com/docs/assets.md

### Frame

- Window options: TitleBar::window_options() (native bar hidden).
- TitleBar: app name (Heading), Back/Forward, Title-bar menus, Download queue trigger; secondary bg, border.
- Back/Forward: nav_button_style (foreground; hover secondary_hover; active secondary_active), square TITLE_BAR_HEIGHT (ButtonRounded::None), tooltips/labels Back/Forward.

### Page header

- page_header(cx) (src/app.rs): HEADER_HEIGHT = 48.0, px_4, bg(title_bar), border_b_1 border.
- page_identity(cx, title, detail): HEADER_SIDE_WIDTH = 360.0, min_w(0.), overflow_hidden; title Label text_base() HEADING_WEIGHT text_ellipsis(), detail text_sm() muted_foreground.
- page_search(field): flex_1, min_w(0.), px_6, centred, cap SEARCH_WIDTH = 480.0.
- page_controls(children): HEADER_SIDE_WIDTH, justify_end, gap_3.
- Sort: ButtonGroup, bg(muted), rounded(radius). More actions: ghost button, IconName::Ellipsis, Anchor::TopRight; items, separator(), destructive .danger().

### Filters

- Inline: ButtonGroup like sort_group (muted bg, kit radius); .multiple(true) multi, else single.
- Popover: Popover, Anchor::TopRight, FILTERS_WIDTH = 300.0, POPOVER_PADDING = 12.0; trigger ghost Button, IconName::Funnel, label Filters / Filters ({active}), .selected(active > 0).
- Sections: one column, text_sm muted_foreground headings. Logs Source: Combobox over SearchableVec of the source labels, .multiple(true).searchable(false) on ComboboxState, placeholder `All sources`, cleanable, full width inside an explicit-height wrapper; menu width matches trigger. Footer: bg(secondary), border_t_1 border, mx(-POPOVER_PADDING), mb(-POPOVER_PADDING), rounded_b, px_4 py_3; Reset .outline().

### Errors

- page_error(cx, error): px_4 py_2 text_sm text_color(danger); no fill/border.

### Editor

- editor_view: Page header, optional page_error, flex_1 editor-script, Composer.
- Script line: px_4 py_3 gap_1, border_b_1 border, hover bg(accent), cursor_pointer, menu Delete .danger(); Meta text_sm muted_foreground (—, (not downloaded)); text text_sm SINHALA_FONT.
- Composer: px_4 py_4; box bg(muted), border_1 border, rounded(radius); Textarea appearance(false) bordered(false), 3 rows, placeholder "Type the line", submit_on_enter(true), SINHALA_FONT; controls row px_2 pb_2 gap_1.
- Controls: Time TIME_COLUMN_WIDTH = 150.0; Voice VOICE_COLUMN_WIDTH = 160.0, Anchor::BottomLeft; toggle compact SINHALA_FONT; up-arrow .primary(), IconName::ArrowUp, rounded_full_style(cx).
- Composer line: px_2 pb_2 text_sm danger; Advisory format `Needs about {:.1} s — the line has {:.1} s.` (`\u{2014}`); clears on TimeEdited.
- Time field (src/time_input.rs): TimeInput, h_8, px_2p5, text_sm, tabular figures, input_background()/input, rounded(theme.radius); Hours/Minutes/Seconds/Millis, context composer-time; Up/Down/Left/Right/Backspace/Delete/Enter (SubmitLine); max 99:59:59.999.
- settings.sinhala_input shared; input_mode_toggle in Composer + Test voice.
- script::line_from_fields validates/collapses; Escape resets (clear_composer).

### Typography

- Fonts (src/main.rs): Geist[wght].ttf, GeistMono[wght].ttf, NotoSansSinhala[wdth,wght].ttf; theme.font_family = "Geist"; theme.font_size = px(15.) (text_base 15, text_sm 13.125, text_xs Status).
- src/app.rs: HEADING_WEIGHT = FontWeight(530.), BODY_WEIGHT = FontWeight(440.), SINHALA_FONT = "Noto Sans Sinhala", STATUS_FONT = "Geist Mono".
- SINHALA_FONT / STATUS_FONT: places named under Standards only.

### Colour

src/theme.rs: colors = *ThemeColor::dark(), font_size = px(15.), focus_ring = false, overrides: background neutral-900; foreground neutral-200; muted_foreground neutral-400; secondary/sidebar/title_bar/status_bar #1f1f1f; popover neutral-800; muted #292929; accent neutral-700; secondary_active #404040; button_primary/primary neutral-700; button_primary_hover/button_primary_active/primary_hover/primary_active #333333; button_primary_foreground/primary_foreground neutral-200; border #ffffff0d; ring #d4d4d459; caret neutral-50; selection blue-500 50%; danger kit default; danger_foreground neutral-900.

Notes: overrides kit dark palette in place; token names kit's; unlisted roles keep defaults. Derived tokens don't recompute, so button_primary* is set explicitly, not via primary. focus_ring = false. caret/selection pinned (kit defaults derive from near-black primary). Reference: GPUI Kit 17 tokens — https://gpui-kit.com/shell/styling.md#colours; surface = popover, destructive = danger, rest match Rust fields.

### Dialogs

- Bodies bg(popover); DIALOG_WIDTH = 500.0; forms open_dialog, alerts open_alert_dialog.
- dialog_footer(cx): DialogFooter::new(), mx(px(-DIALOG_PADDING)), bg(secondary), BODY_WEIGHT, px_4 py_3; callers add mb(px(-DIALOG_PADDING)); DIALOG_PADDING = 16.0 (kit padding fixed; shortcut: upgrade note).
- Alert actions .flex_1(); destructive .danger().
- Edit Project Name: select_all.
- Cause box bg(muted), border_1 border, rounded(radius), p_3, text_sm, STATUS_FONT.
