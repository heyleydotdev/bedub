# Design Standards

Bedub's dark desktop component library and style rules. Entry: rule, use, semantics; values in Binding.

## Foundations

### Colour

- **Theme** — Tokens only. Use: UI. Sem: closed palette.
- **Ground** — background, foreground, muted_foreground. Use: canvas/text/meta. Sem: text levels.
- **Surfaces** — secondary → popover → muted → accent. Use: depth. Sem: elevation.
- **Emphasis** — button_primary*; darker hover/press. Use: Main action. Sem: primary.
- **Lines** — 1px border/ring; never 3px; caret; selection. Use: edges/focus/edit. Sem: separator/focus.
- **Feedback** — danger error/destructive; warning pause; info download; danger_foreground close hover. Use: status. Sem: tone.

### Typography

- **Family** — Geist. Use: all text. Sem: default.
- **Roles** — Heading 15/530; Body 13.125/440; Status text_xs/440 queue only; never 700. Use: hierarchy. Sem: roles.
- **Sinhala** — SINHALA_FONT: Test voice, Script text, සිං/EN. Use: speech. Sem: language face.
- **Mono** — STATUS_FONT: queue %, Cause box, player times, Logs time. Use: fixed data. Sem: tabular; rest Geist.

### Spacing and Interaction

- **Spacing/Shape** — 4px grid; kit classes/radius; circular Composer up-arrow; medium default, compact/small density. Use: layout. Sem: scale/shape.
- **Keyboard** — reachable, visible focus; Enter submits, Escape clears/closes. Use: controls. Sem: keyboard path.
- **Naming** — icon-only tooltip+label; inputs aria label/placeholder. Use: controls. Sem: accessible.
- **States** — disabled while impossible, visible; one primary per surface; chrome recedes. Use: frame. Sem: states.
- **Feedback** — Danger band, dialog inline, Composer line; never header/other modal. Use: errors. Sem: adjacent.

## Components

### Button

- **Primary** — button_primary; one per surface. Use: Main action. Sem: button; label.
- **Standard/Outline** — default; Cancel no variant; Outline bordered. Use: Cancel/Reset. Sem: button.
- **Ghost** — hover fill; selected while toggled. Use: filters/menus/Voice/More. Sem: button; selected.
- **Danger** — destructive only. Use: Delete. Sem: destructive; consequence label.
- **Icon-only** — tooltip+label. Use: Back/Forward/Filters/More/Add line. Sem: button; required name.
- **States** — disabled while unavailable; compact/small density. Use: empty Draft/active segment. Sem: disabled/size.

### Segmented group

- **Group** — single/multi buttons on muted; selected pointer fill; no loose toggles. Use: Sort/log levels. Sem: group; selected.
- **Fit** — inline only if family fits 360px Controls at 1024px; else Filter popover. Use: filters. Sem: responsive choice.

### Input

- **Text** — filled chrome; placeholder; single line. Use: name/location/path. Sem: textbox; accessible name.
- **Search** — Search zone; muted bg; icon prefix; max 480px. Use: Projects/Logs. Sem: search textbox.
- **Time field** — HH:MM:SS.mmm; one tab stop; keys/drag per Binding. Use: Start/End. Sem: composite; labelled; max 99:59:59.999.
- **Combobox** — multi-select; non-searchable; All sources; comma labels; cleanable; stays open. Use: Logs Source. Sem: combobox; multiple.

### Textarea

- **Composer field** — transparent 3-row in Composer box; SINHALA_FONT; Type the line; Enter submits; aria Text. Use: Draft. Sem: textbox.
- **Test voice field** — Sinhala field + Input mode toggle. Use: Test voice. Sem: textbox; labelled Text.
- **Script text** — one line; collapses breaks/spaces. Use: line commit. Sem: one-line speech.

### Dropdown and Menu

- **Dropdown** — label+caret field; Voice opens upward. Use: Voice. Sem: button+menu; label.
- **More actions** — ghost ellipsis; More actions tooltip/label; TopRight; separator; danger item. Use: secondary actions. Sem: menu button.
- **Title-bar menu** — File/Edit/Help; availability on press; unavailable visible+disabled. Use: app actions. Sem: menu; disabled.
- **Context** — item actions; destructive last. Use: line/card menus. Sem: menu.

### Dialog

- **Surface** — popover body; 500px; 16px pad; title/description. Use: forms/info/confirm. Sem: dialog; title; focus trap.
- **Form** — first field focused; Edit Project Name preselected; inline error; Cause box. Use: create/edit/export/line. Sem: dialog.
- **Alert** — footer split equal; Cancel first focused; danger last. Use: delete/cancel/clear. Sem: alertdialog; safe focus.
- **Footer/Busy** — secondary Footer band, actions only; owned work locks Escape/backdrop/X, Cancel stays, unlocks on confirm. Use: dialog actions; Export/save/delete. Sem: footer; busy.
- **Line dialog** — `Line N of M`; scrolling body max 480px; editor (Composer fields, read-only while render active), shared Player, labelled details rows; Cancel/Update line footer. Use: Expand. Sem: dialog; form; editable fields disabled; player.
- **Export dialog** — export-only; rows Project/Lines/Rendered/Not rendered; rendered-share Progress; Export as; Close/Export footer. Use: Editor Export. Sem: dialog; form; busy.
- **Cause box** — muted bordered; verbatim cause in STATUS_FONT. Use: failed download/Synthesis/line render attempt. Sem: error detail.

### Popover

- **Trigger** — ghost; selected while active; label reports count. Use: Filters/Download queue. Sem: trigger; expanded/selected.
- **Panel** — popover surface; 12px pad; TopRight; live; Escape/outside closes; one column per family; Reset outline disabled when none. Use: filters/queue. Sem: popover; Reset.

### Field, Switch and Tag

- **Field/Switch** — label+description left, control right; label above in forms; switch checked. Use: settings/dialogs. Sem: labelled; switch.
- **Tag** — secondary outline chip. Use: Model facts. Sem: static metadata.

### Progress and Player

- **Progress** — bar 0–100: danger Failed, warning Paused, default download; circle in active button. Use: downloads. Sem: progressbar.
- **Row ring** — ProgressCircle around a row Play/Stop icon; determinate playback progress; Stop square; reset 0. Use: Script line play. Sem: progress; playback.
- **Status line** — Status bytes left, Mono percent right; Removing…. Use: queue only. Sem: status.
- **Player** — muted box; waveform; ghost Play/Pause; slider Playback position; Mono times; dim unused; inline error. Use: Test voice Take and Line dialog audio. Sem: playback; disabled.

### Sidebar and Frame

- **Settings sidebar** — chrome; 240px; icon items, active state; content beside. Use: Settings. Sem: nav.
- **Window** — dark; native hidden; TitleBar; app name, Back/Forward, menus, queue trigger at end. Use: frame. Sem: title bar; named controls.
- **Nav** — square flush TITLE_BAR_HEIGHT; ButtonRounded::None; pointer fill; Back/Forward tooltip+label; disabled at ends. Use: history. Sem: button; disabled.
- **Separator** — hairline between groups. Use: popovers/menus. Sem: separator.

### Label

- **Label** — Heading/Body/Status only; muted secondary; no ad hoc sizes. Use: all text. Sem: text role.

## Patterns

### Page header

- **Frame** — shared page_header(cx); 48px one line; title_bar + 1px bottom border; full width Browser/Editor/Logs, content top Settings; never wraps/look-alike. Use: screens. Sem: header.
- **Zones** — Identity 360px left: Heading + muted count/status, ellipsize. Search middle: max 480px, searchable only. Controls 360px right: filters/sort/Main/More; omit unused; medium. Use: frame. Sem: regions.
- **Actions** — one primary or none; More actions ellipsis menu with separator/danger. Use: actions. Sem: primary; menu.

### Filters

- **Inline** — only if family fits 360px Controls at 1024px; one Segmented group; no loose toggles. Use: single-family. Sem: choice group.
- **Popover** — otherwise; funnel Filters/Filters (N), selected off defaults; one column per family; live; Escape/outside closes; Reset disabled when none. Use: Logs. Sem: count; grouped.
- **Logs Source** — multi Combobox; non-searchable; All sources; comma labels; cleanable; stays open. Empty=all; subset=one; all four=none; Reset clears. Use: source. Sem: combobox; multiple.

### Errors

- **Danger band** — under Page header; 16×8px; Body danger; no fill/border; never header. Use: page errors. Sem: adjacent alert.

### Editor

- **Stack** — Page header (identity detail `N lines · R rendered` or `Rendering S of N…`), Danger band, Script lines, Composer pinned; only list scrolls. Empty: `No lines yet. Type below and press Enter.` muted Body. Use: Editor. Sem: regions.
- **Script line** — full bleed; no header; 16×12px; 1px bottom border; muted Meta (Start → End · Voice, —, (not downloaded)) above wrapped Sinhala Body; hover fill; click loads when idle; Delete danger disabled while rendering; failure line danger `Last render failed: cause`. Meta right end: always-visible ghost icon controls Play/Stop with row ring, Render line with busy/cancel indicator, Expand — tooltips, accessibility labels, click isolation. Use: line. Sem: list item.
- **Composer** — no outer surface; 16px pad; muted box, 1px border, kit radius; 3-row textarea over controls: Start/End Time, Voice, compact සිං/EN, circular primary up-arrow; Voice upward; fields/submit disabled during a render. Use: write. Sem: form.
- **Submit** — arrow disabled while trimmed Draft empty or a render is active; Add line/Update line; Enter/button appends/updates; Escape clears. Use: add/update. Sem: submit.
- **Composer line** — danger; Refusal (rejected Draft, cause) or Advisory (Needs about 2.8 s — the line has 2.0 s., live, non-blocking); clears on submit/Time edit. Use: Draft feedback. Sem: inline feedback.
- **Header actions** — Render all/Re-render all swapped for Cancel while active; disabled when Script empty or no usable Voice; Export primary disabled while active or before any line is rendered. Use: render/export. Sem: button; disabled.
- **Input mode** — සිං/EN toggles Transliteration/Latin; shared Test voice and Line dialog, remembered; label Input mode; keeps focus. Use: speech. Sem: toggle; pressed.

### Download queue

- **Queue** — trigger tone danger Failed / info Downloading / warning Paused; hidden when none unfinished; rows: voice, actions, Progress, Status; Separator; Removing…. Use: downloads. Sem: popover; progressbar.

## Binding

Bare names = cx.theme() tokens.

### GPUI and theme

- gpui-kit patterns + @gpui-kit skill; kit classes p_3/gap_4/rounded/text_sm; 4px spacing.
- src/theme.rs: Theme::change(ThemeMode::Dark, None, cx); Theme::update(cx, apply); colors = *ThemeColor::dark(), font_size px(15.), focus_ring false; overrides in apply(), button_primary* explicit.
- Fonts (src/main.rs): Geist[wght].ttf, GeistMono[wght].ttf, NotoSansSinhala[wdth,wght].ttf; font_family Geist; text_base 15, text_sm 13.125, text_xs Status; headings HEADING_WEIGHT 530, body BODY_WEIGHT 440, SINHALA_FONT, STATUS_FONT.
- src/assets.rs: icon_assets! layers Funnel, Download over default Assets; fallback kit bundle; named icons only; no SVGs. https://gpui-kit.com/docs/assets.md

### Button, Input and Menu

- Button: .primary() (button_primary*), default, .outline(), .ghost(), .danger(), .selected/.disabled, .compact/.small(), ButtonCustomVariant; up-arrow .primary().rounded_full_style(cx), IconName::ArrowUp; icon-only .tooltip+.accessibility_label.
- Segmented: ButtonGroup bg(muted) rounded(radius), buttons .ghost().selected(...); logs ButtonGroup::new("log-levels").multiple(true).w_full().bg(muted).
- Input: .bg(muted), IconName::Search prefix; Search…/Search logs…. TimeInput (src/time_input.rs): h_8, px_2p5, text_sm, input_background()/input, rounded(theme.radius), Role::TimeInput; keys Up/Down/Left/Right/Backspace/Delete/Enter (SubmitLine); max 99:59:59.999.
- Textarea: Composer aria_label("Text"), appearance(false), bordered(false), SINHALA_FONT; state placeholder("Type the line"), rows(3), submit_on_enter(true); Test voice h(px(76.)), disabled(busy), SINHALA_FONT, bg(muted).
- Menus: Voice Anchor::BottomLeft, VOICE_COLUMN_WIDTH 160.0; More actions IconName::Ellipsis, Anchor::TopRight, min_w 180, separator()/.danger(); Title-bar File/Edit/Help, MenuItem disabled(!state.can_*), MenuState on press, MENU_WIDTH 200.0, Undo/Redo shortcut note.

### Frame

- TitleBar::window_options() hides native bar; TitleBar bg(secondary) border_color(border); app name text_base HEADING_WEIGHT; menus; queue trigger end.
- Nav: nav_button_style(cx) foreground, hover secondary_hover, active secondary_active; .small().w/h(TITLE_BAR_HEIGHT).rounded(ButtonRounded::None).occlude(); Back/Forward tooltip+label, disabled at ends.

### Page header and Filters

- page_header(cx) (src/app.rs): HEADER_HEIGHT 48.0, px_4, bg(title_bar), border_b_1 border; HEADER_SIDE_WIDTH 360.0; identity min_w(0.) overflow_hidden, title text_base HEADING_WEIGHT text_ellipsis(), detail text_sm muted_foreground; search flex_1 px_6, SEARCH_WIDTH 480.0; controls gap_3.
- Sort ButtonGroup bg(muted) rounded(radius); More actions ghost Button, IconName::Ellipsis, Anchor::TopRight, separator(), .danger().
- Filters inline ButtonGroup like sort, .multiple(true); LOG_SOURCES App/Project/Download/Synthesis. Popover TopRight, FILTERS_WIDTH 300.0, POPOVER_PADDING 12.0; trigger ghost Button, IconName::Funnel, Filters/Filters (N).
- Panel: text_sm muted_foreground headings; Logs Source Combobox SearchableVec, multiple/not searchable, All sources, cleanable, wrapper h_8(). Footer bg(secondary), border_t_1 border, negative POPOVER_PADDING margins, rounded_b, px_4 py_3; Reset outline.

### Errors and Editor

- page_error: px_4 py_2 text_sm danger. Editor error includes page save error first, then row playback error when Line dialog closed.
- editor_view: Page header (editor_detail identity detail), page_error, flex_1 editor-script, Composer.
- Script line: px_4 py_3 gap_1, border_b_1 border, hover bg(accent), cursor_pointer; Delete danger disabled while rendering; Meta text_sm muted_foreground; text SINHALA_FONT; meta right controls 28px ghost circular/icon buttons gap_1.
- Play/Stop row button: ProgressCircle value playback*100 size 24 color foreground/muted child Icon Play/Square size 12; id script-line-N-play/progress; Play disabled until audio, Stop resets 0.
- Render line row button: ghost small IconName::AudioLines; pending ProgressCircle loading 24 muted; single active cancel ProgressCircle loading + Square; tooltip/aria reason or Cancel render line.
- Expand row button: ghost small IconName::Maximize2; opens Line dialog without row edit; all row control clicks stop propagation.
- Composer: px_4 py_4; box bg(muted) border_1 border rounded(radius); controls px_2 pb_2 gap_1; TIME_COLUMN_WIDTH 150.0; VOICE_COLUMN_WIDTH 160.0; up-arrow primary() IconName::ArrowUp rounded_full_style(cx); locked fields disabled while render active via TimeInput::disabled and Disableable.
- Composer line: px_2 pb_2 text_sm danger; Advisory needs-format, clears on TimeEdited.
- settings.sinhala_input shared; input_mode_toggle; script::line_from_fields; Escape resets (clear_composer).
- Render lifetime: render continues Settings/Logs, cancelled on Browser/Close/switch; rendering state in app `render: Option<RenderBatch>` (kind All/Line, jobs); disk-backed `rendered_lines: Vec<Option<LineAudio>>`; `last_render_failures` session-only; Store owns line WAV path/read/remove/shift.

### Dialogs

- Bodies bg(popover); DIALOG_WIDTH 500.0; open_dialog/open_alert_dialog; alert .pb(px(0.)).
- dialog_footer(cx): DialogFooter::new(), mx(px(-DIALOG_PADDING)), bg(secondary), BODY_WEIGHT, px_4 py_3; callers mb(px(-DIALOG_PADDING)); DIALOG_PADDING 16.0 (kit fixed; shortcut note).
- Alert actions .flex_1(); danger destructive; Cancel focused first; Edit Project Name select_all.
- Line dialog: open_line_dialog title `Line N of M`, width DIALOG_WIDTH; body id line-dialog-body max_h(px(480.)) overflow_y_scroll; editor copies Composer box with ids line-dialog-start/end/voice/input-mode; error/advisory danger line; shared player_box id line-dialog-play; details id line-dialog-details info_row labels Line/Start/End/Duration/Needs/Voice/Render/Audio/File; footer Cancel and disabled-when-locked primary Update line; Enter submits; dismiss stops shared player and clears handle.
- Export dialog: open_export_dialog only when idle and rendered_count>0; rows Project/Lines/Rendered/Not rendered; Progress id render-progress label "Rendered progress"; footer Close id render-close left and Export id render-export right; busy locks Close/Export/Escape.
- Cause box bg(muted), border_1 border, rounded(radius), p_3, text_sm, STATUS_FONT.

### Field, Progress and Sidebar

- Fields: setting_row Field label_fn; Form / horizontal label_width(px(360.)); Switch::new(id).checked(checked); Tag::secondary().outline().
- Progress::value(percent), .color(danger/warning); ProgressCircle; Separator::horizontal(); status text_xs muted, percent STATUS_FONT; REMOVING_LABEL "Removing…".
- Player: shared `player::player_box` used by Test voice and Line dialog; Slider playback label; ghost Play/Pause; times text_sm STATUS_FONT; box p_3 bg(muted), inactive opacity(0.5), inline error; waveform 56 bars, bar min 3 + peak*25, tick 50ms.
- LinePlayer: one shared line playback entity in app; row Play starts at 0/Stop resets, dialog Play/Pause/seek; progress_for_line; at most one line loaded; playback errors become inline dialog error or Editor danger band.
- Sidebar::new("settings-sidebar") collapsible(false) w(px(SETTINGS_SIDEBAR_WIDTH)) 240.0; SidebarMenu/SidebarMenuItem icon+active.
- Queue trigger ghost small TITLE_BAR_HEIGHT; popover Anchor::TopRight QUEUE_WIDTH 340.0; tone danger/info/warning.
