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
- **Model colours** — catalogue Models have identity hues: Sanjaya blue `#60a5fa`, Roshan emerald `#34d399`, Nipunika pink `#f472b6`, Sanuki amber `#fbbf24`; dot/badge paired with the name, never colour alone. Use: Model identity. Sem: identity.

### Typography

- **Family** — Geist. Use: all text. Sem: default.
- **Roles** — Heading 15/530; Body 13.125/440; Compact Script row 12/440; Status text_xs/440 queue only; never 700. Use: hierarchy. Sem: roles.
- **Sinhala** — SINHALA_FONT: Test voice, Script text, සිං/EN. Use: speech. Sem: language face.
- **Mono** — STATUS_FONT: queue %, Cause box, player times, Start/End time fields, Script row times, Logs time. Use: fixed data. Sem: tabular; rest Geist.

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
- **Time field** — HH:MM:SS.mmm in STATUS_FONT at natural width; one tab stop; keys/drag per Binding, drag speed multiplied by the Time field drag speed setting. Use: Start/End. Sem: composite; labelled; max 99:59:59.999.
- **Combobox** — multi-select; non-searchable; All sources; comma labels; cleanable; stays open. Use: Logs Source. Sem: combobox; multiple.

### Textarea

- **Composer field** — transparent 3-row in Composer box; SINHALA_FONT; Type the line; Enter submits; aria Text. Use: Draft. Sem: textbox.
- **Test voice field** — Sinhala field + Input mode toggle. Use: Test voice. Sem: textbox; labelled Text.
- **Script text** — one line; collapses breaks/spaces. Use: line commit. Sem: one-line speech.

### Dropdown and Menu

- **Dropdown** — label+caret field; Voice menu matches the selector width, opening upward in the Composer and downward below the selector in the Line dialog. Use: Voice. Sem: button+menu; label.
- **More actions** — ghost ellipsis; More actions tooltip/label; TopRight; separator; danger item. Use: secondary actions. Sem: menu button.
- **Title-bar menu** — File/Edit/Help; availability on press; unavailable visible+disabled. Use: app actions. Sem: menu; disabled.
- **Context** — item actions; destructive last. Use: line/card menus. Sem: menu.

### Dialog

- **Surface** — popover body; 500px; 16px pad; title/description. Use: forms/info/confirm. Sem: dialog; title; focus trap.
- **Update dialog** — width 500px; title `Update Bedub`; names available version and running version; scrollable release notes (max 220px, small block renderer); body alone shows downloading/installing status with Progress and label, or failure muted Cause-style box id `update-error`; footer Later disabled while busy and primary Update enabled when ready, disabled while busy, Retry after failure (no swapped busy label or spinner); busy locks Escape/backdrop; Update trigger opens it. Use: Help update flow. Sem: dialog; busy; inline error.
- **Form** — first field focused; Edit Project Name preselected; inline error; Cause box. Use: create/edit/export/line. Sem: dialog.
- **Alert** — footer split equal; Cancel first focused; danger last. Use: delete/cancel/clear. Sem: alertdialog; safe focus.
- **Footer/Busy** — secondary Footer band, actions only; owned work locks Escape/backdrop/X, Cancel stays, unlocks on confirm. Use: dialog actions; Export/save/delete. Sem: footer; busy.
- **Line dialog** — `Line N of M`; standard scrollable dialog body (kit scrollbar when overflow, title/footer fixed); unlabeled vertical form spaced `gap_3` (resizable Text 96–400px with bottom-edge drag handle, then one row: natural-width Start/End in mono, flex-1 Voice selector whose long name ellipsizes and whose menu drops below at max(selector width, 160px) tray minimum, compact input mode; read-only while render active), shared Player with leading 28px circular Render line control before 28px circular Play/Pause, an alert area beneath the Player holding either an interactive overrun warning using kit Alert whose close action updates the draft End (no close action while read-only) or the End-after-Start refusal as a kit error Alert with no close action; Cancel/Save Changes footer. Use: Expand or row double-click. Sem: dialog; form; editable fields disabled; player; alert.
- **Export dialog** — export-only; rows Project/Lines/Rendered/Not rendered; rendered-share Progress; Export as; Close/Export footer. Use: Editor Export. Sem: dialog; form; busy.
- **Import subtitle dialog** — 500px alert with title `Import subtitle`, description naming the file, usable line count and both outcomes; body holds the kit Checkbox `Remember my choice` (tab stop after the footer) with muted `You can change this later in Settings > Editor.`; footer split equal: Cancel default and focused first, New Project primary, Replace Script danger last. Use: Subtitle import when Ask and the Script has lines. Sem: alertdialog; choice; remembered default.
- **Cause box** — muted bordered; verbatim cause in STATUS_FONT. Use: failed download/Synthesis/line render attempt. Sem: error detail.

### Popover

- **Trigger** — ghost; selected while active; label reports count. Use: Filters/Download queue. Sem: trigger; expanded/selected.
- **Panel** — popover surface; 12px pad; TopRight; live; Escape/outside closes; one column per family; Reset outline disabled when none. Use: filters/queue. Sem: popover; Reset.

### Field, Switch and Tag

- **Field/Switch** — label+description left, control right; label above in forms; checked switch indigo-500, unchecked and theme primary neutral. Use: settings/dialogs. Sem: labelled; switch.
- **Tag** — secondary outline chip. Use: Model facts. Sem: static metadata.
- **Model dot** — 8px Model-colour dot before the name in Models card titles and Voice selectors (closed field and menu options); omitted when no Model matches. Use: identity. Sem: paired with visible name.
- **Model badge** — 20px rounded pill in the 72px Script row Voice slot: 12px Model-colour name, 12% colour fill, 35% colour border (no dot); dimmed to 50% when not downloaded with tooltip/aria `Name (not downloaded)`. Use: Script row Voice. Sem: Model tag; full label in row aria.

### Progress and Player

- **Progress** — bar 0–100: danger Failed, warning Paused, default download; circle in active button. Use: downloads. Sem: progressbar.
- **Row ring** — 24px progress ring inset 2px inside the 28px row button, 2px stroke; shown only while active: determinate playback progress on Play/Stop, loading on Render line. Use: Script line controls. Sem: progress; playback.
- **Status line** — Status bytes left, Mono percent right; Removing…. Use: queue only. Sem: status.
- **Player** — focusable muted box; smooth curved waveform; 28px circular ghost Play/Pause; leading optional 28px circular icon control (Line dialog's Render line) before Play/Pause; slider Playback position; Space play/pause and Left/Right ±5s while focused or playing outside text fields; Mono times; dim unused; inline error. Use: Test voice Take and Line dialog audio. Sem: playback; disabled.

### Sidebar and Frame

- **Settings sidebar** — chrome; 240px; icon items, active state; content beside. Use: Settings. Sem: nav.
- **Window** — dark; native hidden; TitleBar; app name, Back/Forward, menus, Update trigger when available before queue trigger at end. Use: frame. Sem: title bar; named controls.
- **Nav** — square flush TITLE_BAR_HEIGHT; ButtonRounded::None; pointer fill; Back/Forward tooltip+label; disabled at ends. Use: history. Sem: button; disabled.
- **Separator** — hairline between groups. Use: popovers/menus. Sem: separator.

### Label

- **Label** — Heading/Body/Status only; muted secondary; no ad hoc sizes. Use: all text. Sem: text role.

## Patterns

### Page header

- **Frame** — shared page_header(cx); 48px one line; title_bar + 1px bottom border; full width Browser/Editor/Logs/Changelog, content top Settings; never wraps/look-alike. Use: screens. Sem: header.
- **Changelog page** — Help > Changelog; page header identity `Changelog` with no search or controls; scrollable body max 720px, 16px padding; bundled Changelog rendered as headings/paragraphs/bullets newest first. Use: release history offline. Sem: page; static content.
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
- **Script line** — full-width, full-bleed; no header; no line numbers; virtualized; fixed 44px row (64px failed): 16×8px, 1px bottom border; one line at 12px: muted Meta Start → End in STATUS_FONT (natural width, natural arrow/dot), 72px Voice slot holding the Model badge (or muted `None`/unknown label), flexible Sinhala text one-line ellipsis with full-text tooltip on the rendered text only, then controls with 2px gaps; selected `accent` fill while loaded in Composer, hover `muted`, arrow cursor; single click loads Composer when idle, double-click opens Line dialog; Delete danger disabled while rendering; failed row adds clamped danger `Last render failed: cause` line at 12px with full-cause tooltip. Meta right end: always-visible ghost icon controls Play/Stop with row ring, Render line with busy/cancel indicator, Expand — tooltips, accessibility labels, click isolation; Expand's icon turns warning yellow and names the overrun when rendered audio exceeds the timeframe, following the open Line dialog's draft timeframe before saving. Use: line. Sem: virtual list item.
- **Composer** — no outer surface; 16px pad; muted box, 1px border, kit radius; 3-row textarea over controls: natural-width Start/End Time, Voice, compact සිං/EN, circular primary up-arrow; Voice upward; fields/submit disabled during a render. Use: write. Sem: form.
- **Submit** — arrow disabled while trimmed Draft empty or a render is active; Add line/Save Changes; Enter/button appends/saves changes; Escape clears. Use: add/save. Sem: submit.
- **Composer line** — danger; Refusal (rejected Draft, cause); clears on submit/Time edit. Use: Draft feedback. Sem: inline feedback.
- **Header actions** — standard Import left of the split Render (caret menu Force re-render; both swapped for Cancel while active), then primary Export; Import disabled while a render is active; Render disabled when Script empty, no usable Voice, or every renderable line already rendered; Force re-render disabled when Script empty or no usable Voice; Export primary disabled while active or before any line is rendered. Use: import/render/export. Sem: button; disabled.
- **Input mode** — සිං/EN toggles Transliteration/Latin; shared Composer, Test voice and Line dialog, remembered; compact fixed-width toggle (same width for both labels) so neighbors do not shift; label Input mode; keeps focus. Use: speech. Sem: toggle; pressed.

### Download queue

- **Queue** — trigger tone danger Failed / info Downloading / warning Paused; hidden when none unfinished; rows: voice, actions, Progress, Status; Separator; Removing…. Use: downloads. Sem: popover; progressbar.

## Binding

Bare names = cx.theme() tokens.

### GPUI and theme

- gpui-kit patterns + @gpui-kit skill; kit classes p_3/gap_4/rounded/text_sm; 4px spacing.
- src/theme.rs: Theme::change(ThemeMode::Dark, None, cx); Theme::update(cx, apply); colors = *ThemeColor::dark(), font_size px(15.), focus_ring false; overrides in apply(), button_primary* explicit.
- Fonts (src/main.rs): Geist[wght].ttf, GeistMono[wght].ttf, NotoSansSinhala[wdth,wght].ttf; font_family Geist; text_base 15, text_sm 13.125, text_xs Status; SCRIPT_ROW_FONT_SIZE 12; headings HEADING_WEIGHT 530, body BODY_WEIGHT 440, SINHALA_FONT, STATUS_FONT.
- src/models.rs: CATALOGUE Model.color hex; src/app.rs: model_color via try_parse_color, color_dot, voice_select_label/voice_menu_item show dots, model_badge row badge.
- src/assets.rs: icon_assets! layers Funnel, Download, AudioLines, Maximize2 over default Assets; fallback kit bundle; named icons only; logo.svg is served as a full-colour image asset, not through the monochrome icon pipeline. https://gpui-kit.com/docs/assets.md

### Button, Input and Menu

- Button: .primary() (button_primary*), default, .outline(), .ghost(), .danger(), .selected/.disabled, .compact/.small(), ButtonCustomVariant; up-arrow .primary().rounded_full_style(cx), IconName::ArrowUp; icon-only .tooltip+.accessibility_label.
- Segmented: ButtonGroup bg(muted) rounded(radius), buttons .ghost().selected(...); logs ButtonGroup::new("log-levels").multiple(true).w_full().bg(muted).
- Input: .bg(muted), IconName::Search prefix; Search…/Search logs…. TimeInput (src/time_input.rs): h_8, px_2p5, text_sm, STATUS_FONT, input_background()/input, rounded(theme.radius), Role::TimeInput; keys Up/Down/Left/Right/Backspace/Delete/Enter (SubmitLine); drag moves the pressed segment at settings.time_field_drag_speed units per px (stops 0.25×/0.5×/1×/2×/4×; settings model owns DRAG_SPEEDS, drag_speed_stop/drag_speed_at, normalize_drag_speed snapping ≤0→0.25×, NaN→1×, +∞→4×, finite to nearest stop); End field floor is current Start (edits clamp; raising Start past End clamps End up); max 99:59:59.999.
- Textarea: Composer aria_label("Text"), appearance(false), bordered(false), SINHALA_FONT; state placeholder("Type the line"), rows(3), submit_on_enter(true); Test voice h(px(76.)), disabled(busy), SINHALA_FONT, bg(muted); Line dialog h(px(96..400)) resized by bottom-edge drag handle (96–400px, resets per open), w_full, SINHALA_FONT, bg(muted), aria Text, no visible label.
- Menus: Composer Voice Anchor::BottomLeft, Voice menu fixed at `script_line_draft::VOICE_MIN_WIDTH` 160.0; Line dialog Voice Anchor::TopLeft, menu min_w/max_w at max(selector prepaint width, `VOICE_MIN_WIDTH`) so the tray matches the selector with a 160px minimum; closed Voice selectors use voice_select_label (Model dot + truncating label), options voice_menu_item (dot + option, accessibility label); More actions IconName::Ellipsis, Anchor::TopRight, ACTION_MENU_WIDTH 180.0, separator()/.danger(); Render caret menu state captured on press with can_force_rerender, ACTION_MENU_WIDTH 180.0; Title-bar File/Edit/Help, MenuItem disabled(!state.can_*), MenuState on press, MENU_WIDTH 200.0, Undo/Redo shortcut note.

### Frame

- TitleBar::window_options() hides native bar; TitleBar bg(secondary) border_color(border); app name text_base HEADING_WEIGHT; menus; update trigger before queue trigger end; window controls end. While a dialog is open, TitleBar is deferred at priority POPUP_PRIORITY - 1 so it paints above dialogs and its drag and window controls remain usable, while the app controls render without handlers until the dialog closes; with no dialog open it renders normally to preserve Edit-menu focus capture.
- Nav: nav_button_style(cx) foreground, hover secondary_hover, active secondary_active; .small().w/h(TITLE_BAR_HEIGHT).rounded(ButtonRounded::None).occlude(); Back/Forward tooltip+label, disabled at ends.
- Update trigger: ghost small w/h TITLE_BAR_HEIGHT rounded(ButtonRounded::None).occlude(), IconName::RefreshCw with info colour, tooltip/aria `Update available`, id `update-available`; shown only while a newer Release is available; opens Update dialog.

### Page header and Filters

- page_header(cx) (src/app.rs): HEADER_HEIGHT 48.0, px_4, bg(title_bar), border_b_1 border; HEADER_SIDE_WIDTH 360.0; identity min_w(0.) overflow_hidden, title text_base HEADING_WEIGHT text_ellipsis(), detail text_sm muted_foreground; search flex_1 px_6, SEARCH_WIDTH 480.0; controls gap_3.
- Sort ButtonGroup bg(muted) rounded(radius); More actions ghost Button, IconName::Ellipsis, Anchor::TopRight, separator(), .danger().
- Filters inline ButtonGroup like sort, .multiple(true); LOG_SOURCES App/Project/Download/Synthesis. Popover TopRight, FILTERS_WIDTH 300.0, POPOVER_PADDING 12.0; trigger ghost Button, IconName::Funnel, Filters/Filters (N).
- Panel: text_sm muted_foreground headings; Logs Source Combobox SearchableVec, multiple/not searchable, All sources, cleanable, wrapper h_8(). Footer bg(secondary), border_t_1 border, negative POPOVER_PADDING margins, rounded_b, px_4 py_3; Reset outline.

### Errors and Editor

- page_error: px_4 py_2 text_sm danger. Editor error includes page save error first, then row playback error when Line dialog closed; Subtitle import failures show here and log under the Project source.
- editor_view: Page header (editor_detail identity detail), page_error, flex_1 editor-script (v_virtual_list with cached fixed row sizes, Scrollbar vertical), Composer.
- Script line: w_full, h 44px (failure 64px), px_4 py_2, border_b_1 border, single line at 12px with natural-width STATUS_FONT Start/End (no fixed time width), natural arrow/dot, fixed SCRIPT_VOICE_WIDTH 72 slot (model_badge in Model-colour text / muted None / unknown label; not-downloaded badge dimmed 50% + tooltip/aria description), flexible Sinhala text truncate + tooltip on the text element only, selected bg(accent), otherwise hover bg(muted), arrow cursor; single click loads Composer, double-click opens Line dialog; Delete danger disabled while rendering; Meta muted_foreground; text SINHALA_FONT truncate; meta right controls one 28px shared base size group: ghost circular icon buttons gap(px(2.)) with 14px glyphs; failure line w_full h 20px, 12px danger truncate + tooltip. Rows are w_full so the virtual list lays them across the viewport.
- Play/Stop row button: ghost circle Icon Play/Square 14; 24px button-edge Ring inset 2px, 2px stroke, color foreground/muted, shown only during active line playback (playing or paused from Line dialog; hidden idle/stopped/disabled); id script-line-N-play/progress; Play disabled until audio, Stop resets 0.
- Render line row button: ghost circle 28px IconName::AudioLines; pending/cancel show the button-edge loading Ring (muted when waiting, foreground with Square 14 when cancelling); tooltip/aria reason or Cancel render line.
- Expand row button: ghost circle 28px IconName::Maximize2; opens Line dialog without row edit; all row control clicks stop propagation; warns with yellow icon and tooltip/aria naming the overrun when audio is longer than the timeframe.
- Composer: px_4 py_4; box bg(muted) border_1 border rounded(radius); script_line_draft::controls px_2 pb_2 gap_1; Start/End TimeInputs flex_none at natural width (no fixed TIME_COLUMN_WIDTH); Voice fixed at script_line_draft::VOICE_MIN_WIDTH 160.0; up-arrow primary() IconName::ArrowUp rounded_full_style(cx); locked fields disabled while render active via TimeInput::disabled and Disableable.
- Composer line: px_2 pb_2 text_sm danger; refusal clears on TimeEdited.
- settings.sinhala_input shared; sinhala_field::input_mode_toggle; sinhala_field::input_mode_button compact w 41px; script::line_from_fields; Escape resets (clear_composer).
- Render lifetime: render continues Settings/Logs, cancelled on Browser/Close/switch; `OpenScript` owns the open Script plus its render batch (kind All/Line, jobs), disk-backed rendered line audio and session-only last render failures; Store still owns line WAV path/read/remove/shift.

### Dialogs

- Bodies bg(popover); DIALOG_WIDTH 500.0; open_dialog/open_alert_dialog; alert .pb(px(0.)).
- dialog_footer(cx): DialogFooter::new(), mx(px(-DIALOG_PADDING)), bg(secondary), BODY_WEIGHT, px_4 py_3; callers mb(px(-DIALOG_PADDING)); DIALOG_PADDING 16.0 (kit fixed; shortcut note).
- Alert actions .flex_1(); danger destructive; Cancel focused first; Edit Project Name select_all.
- Line dialog: open_line_dialog title `Line N of M`, width DIALOG_WIDTH; body id line-dialog-body no inner scroll (kit Dialog body overflow_y_scrollbar handles scrolling with title/footer fixed); unlabeled vertical form id line-dialog-editor gap_3 (resizable Textarea aria Text h 96–400 via bottom-edge drag handle id line-dialog-text-resize reset per open; single row gap_2 with natural-width flex_none Start/End TimeInputs, flex_1 min_w(0) Voice selector whose long label truncates and whose TopLeft menu matches max(selector width, 160) tray minimum, compact input_mode_button; no visible labels, accessible names kept); inline error danger line for refusals other than the End-after-Start one; shared player_box id line-dialog-play with row render_line_button id line-dialog-render and ring line-dialog-render-progress before 28px circular Play/Pause (commits draft only when changed and validates first; disabled no Voice/not downloaded/other render; Cancel while this line renders); playback, slider, times and clipped waveform trimmed to draft timeframe; alert area beneath player holds either overrun warning id line-dialog-overrun (wins if both apply), interactive kit Alert id line-dialog-overrun-alert warning with TriangleAlert and note whose close action sets draft End to Start + audio duration (no on_close while read-only), or the refused End-after-Start draft as id line-dialog-end-error with aria_description full refusal and kit error Alert id line-dialog-end-error-alert danger with CircleX and no close action (cleared on any time edit or Voice choice); no details block; footer Cancel and disabled-when-locked primary Save Changes; Enter submits; dismiss stops shared player and clears handle.
- Render split: DropdownButton id render-actions, primary Button id render label Render, caret popup, menu item Force re-render; disabled states per Header actions; while active single Cancel id render-cancel; progress detail counts started run lines; Export passes each line's script::timeframe to export::write, which truncates PCM to timeframe samples.
- Export dialog: open_export_dialog only when idle and rendered_count>0; rows Project/Lines/Rendered/Not rendered; Progress id render-progress label "Rendered progress"; footer Close id render-close left and Export id render-export right; busy locks Close/Export/Escape.
- Cause box bg(muted), border_1 border, rounded(radius), p_3, text_sm, STATUS_FONT.

### Field, Progress and Sidebar

- Fields: setting_row Field label_fn with labels left, compact controls right-aligned, slider filling its control column, and a 24px label/control gap; Form / horizontal label_width(px(360.)) with hairline Separator between adjacent rows inset to the card content padding (16px vertical spacing, none at ends); Switch::new(id).checked(checked).color(indigo-500); Tag::secondary().outline(); Settings > Editor Time field drag speed Slider id settings-time-drag-speed with 1×4px ticks and number-only stop labels 0.25×/0.5×/1×/2×/4× centered on the stops (16px inset), active label foreground and others muted, persisted as settings.time_field_drag_speed; Settings > Editor Subtitle import row id settings-subtitle-import uses a three-segment ButtonGroup on muted, Ask default / New Project / Replace, persisted as settings.subtitle_import. Settings sections show no description block.
- Progress::value(percent), .color(danger/warning); ProgressCircle; Separator::horizontal(); status text_xs muted, percent STATUS_FONT; REMOVING_LABEL "Removing…".
- Player: `PlayerPanel` (src/player.rs) renders shared `player::player_box` for Test voice and Line dialog; focusable outer box id `{play_id}-box` track_focus with focus ring; optional leading control before Play/Pause (Line dialog Render line button); 28px circular ghost Play/Pause via `row_control_button`, tooltip/accessibility `Play (Space)`/`Pause (Space)`; Slider label `Playback position — Left and Right seek 5 seconds`; times text_sm STATUS_FONT; box p_3 bg(muted), inactive opacity(0.5), inline error; waveform 56-point natural `LineChart`, fixed y 0..1 with 2px padding, full curve foreground 0.2 + played prefix foreground, non-interactive/no axes/grid/tooltip/appear, tick 50ms; seek drag pauses and release seeks then resumes only if playing; `player_key` maps unmodified Space/Left/Right; shortcuts active when player contains focus or audio is playing outside text fields, 5s clamped seek keeps play/pause state, inactive ignores.
- ClipPlayer: the app's shared `ClipPlayer` serves Script rows and the Line dialog; TestVoice embeds its own `ClipPlayer` for Takes with no Script line identity; one clip plays at a time; playback errors carry the Script line (or none for a Take), shown inline in the dialog or Editor danger band; Takes keep their clip metadata at rest for slider/shortcuts; one shared player seeks/clamps while keeping pause state, stops at 0, and reports `progress_for_line`.
- Sidebar::new("settings-sidebar") collapsible(false) w(px(SETTINGS_SIDEBAR_WIDTH)) 240.0; SidebarMenu/SidebarMenuItem icon+active.
- Queue trigger: wrapper `.occlude()`, trigger ghost small TITLE_BAR_HEIGHT; popover Anchor::TopRight QUEUE_WIDTH 340.0; tone danger/info/warning. Update trigger sits immediately before it when available; Queue hidden while nothing unfinished.
- Changelog blocks: heading ≤2 text_base HEADING_WEIGHT; deeper headings text_sm HEADING_WEIGHT muted; paragraph/bullet text_sm foreground; bullets 2px gap with muted dot; bundled CHANGELOG.md parsed without Markdown dependency.
