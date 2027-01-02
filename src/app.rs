use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

use gpui_kit::assets::IconName;
use gpui_kit::base::{
    input::{InputBaseState, InputContextMenuCapabilities, InputModeKind},
    plot::shape::{Arc as PlotArc, ArcData},
    InteractiveElementExt as _, Progress as BaseProgress,
};
use gpui_kit::component::{
    button::{
        Button, ButtonCustomVariant, ButtonGroup, ButtonRounded, ButtonVariants as _,
        DropdownButton,
    },
    checkbox::Checkbox,
    dialog::{DialogEntrance, DialogFooter},
    form::{Field, Form},
    input::{
        AnyInputState, Copy as CopyAction, Cut as CutAction, Input, InputEvent, InputState,
        Paste as PasteAction, Redo as RedoAction, SelectAll as SelectAllAction, Undo as UndoAction,
    },
    label::Label,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem},
    popover::Popover,
    progress::{Progress, ProgressCircle},
    scroll::Scrollbar,
    separator::Separator,
    sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    switch::Switch,
    tag::Tag,
    theme::try_parse_color,
    tooltip::Tooltip,
    v_virtual_list, ActiveTheme as _, Disableable as _, GlobalState, Icon, Selectable as _,
    Sizable as _, ThemeStyled as _, TitleBar, VirtualListScrollHandle, WindowExt as _,
    TITLE_BAR_HEIGHT,
};
use gpui_kit::{prelude::*, *};

use crate::{
    assets::LOGO_PATH,
    changelog,
    downloads::{Download, DownloadState, Downloads},
    export::{self, Format},
    line_dialog,
    logging::{self},
    logs_page::LogsPage,
    models,
    open_script::{self, OpenScript},
    player::{ClipPlayer, LineAudio},
    project::{app_data_dir, now_millis, untitled_name, visible_projects, Project, Sort, Store},
    script::{self, ScriptLine},
    script_line_draft::{self, ControlsOptions, ScriptLineDraft, ScriptLineDraftEvent},
    settings, subtitle,
    synthesis::{self, JobState, Synthesis},
    test_voice, time_input, update,
};

/// Narrowest a Project card may get; the grid only adds a column once it fits.
const CARD_MIN_WIDTH: f32 = 230.;
/// Past this many columns the cards widen instead, so wide windows do not turn them into slivers.
const GRID_MAX_COLS: u16 = 6;
/// Model cards carry tags and a split action, so they need more room than Project cards.
const MODEL_CARD_MIN_WIDTH: f32 = 280.;
/// The catalogue is small; four cards per row is enough.
const MODEL_GRID_MAX_COLS: u16 = 4;
/// The grid's `gap_4`, in px; column math runs before layout applies the class.
const GRID_GAP: f32 = 16.;
/// The Browser grid's `p_6` on both sides, in px (24 each); move with the grid padding.
const GRID_PADDING: f32 = 48.;
/// The Page header band shared by every screen.
const HEADER_HEIGHT: f32 = 48.;
/// Each side of the Page header. Equal and fixed, so the search between them is centred.
const HEADER_SIDE_WIDTH: f32 = 360.;
/// The Page header's search field; the middle zone centres it and never exceeds this.
const SEARCH_WIDTH: f32 = 480.;
/// The Settings page's section sidebar; the content column takes the rest.
const SETTINGS_SIDEBAR_WIDTH: f32 = 240.;
/// Compact Script line row height: 28px controls over py_2, fixed for the virtual list.
const SCRIPT_ROW_HEIGHT: f32 = 44.;
/// The extra danger line a failed Script line adds under its row.
const SCRIPT_ROW_FAILURE_LINE_HEIGHT: f32 = 20.;
/// A failed Script line's fixed row height; never measured.
const SCRIPT_ROW_FAILED_HEIGHT: f32 = SCRIPT_ROW_HEIGHT + SCRIPT_ROW_FAILURE_LINE_HEIGHT;
/// Compact text size for Script line row meta, text and badge.
const SCRIPT_ROW_FONT_SIZE: f32 = 12.;
/// Fixed width of the Voice badge column in a Script line row.
const SCRIPT_VOICE_WIDTH: f32 = 72.;
/// Height of the Model badge in a Script line row.
const SCRIPT_BADGE_HEIGHT: f32 = 20.;
/// Diameter of a Model identity dot in cards and Voice selectors.
const MODEL_DOT_SIZE: f32 = 8.;
/// Shared base size of the Script line's Play, Render line and Expand controls.
const ROW_CONTROL_SIZE: f32 = 28.;
/// Glyph size inside those controls.
const ROW_CONTROL_ICON: f32 = 14.;
/// The row progress ring's painted diameter, inset 2px inside the control.
const ROW_RING_SIZE: f32 = 24.;
/// The row progress ring's stroke width.
const ROW_RING_STROKE: f32 = 2.;
const DIALOG_WIDTH: f32 = 500.;
/// The dialog surface's inner padding; the footer band bleeds by this much to reach its edges.
pub(crate) const DIALOG_PADDING: f32 = 16.;
/// The download queue popover's width.
const QUEUE_WIDTH: f32 = 340.;
const REMOVING_LABEL: &str = "Removing…";
/// The title bar's dropdown panels; the kit's default fits the short labels too tightly.
const MENU_WIDTH: f32 = 200.;
/// Width of the compact action menus (More actions, model actions, row and Render menus).
pub(crate) const ACTION_MENU_WIDTH: f32 = 180.;
/// The download status readout mixes numbers with labels, so its digits must be tabular;
/// Geist Mono also keeps the player's times and cause boxes aligned. Loaded in `main.rs`.
pub(crate) const STATUS_FONT: &str = "Geist Mono";
/// Heading text: 15px at the theme's base size, a touch over normal.
pub(crate) const HEADING_WEIGHT: FontWeight = FontWeight(530.);
/// Everything that is not a heading; inherited from each view root.
pub(crate) const BODY_WEIGHT: FontWeight = FontWeight(440.);
/// The font that carries Sinhala; Geist has no Sinhala glyphs.
pub(crate) const SINHALA_FONT: &str = "Noto Sans Sinhala";

/// One Script line row's fixed height, with or without its failure line.
fn script_row_height(failed: bool) -> Pixels {
    px(if failed {
        SCRIPT_ROW_FAILED_HEIGHT
    } else {
        SCRIPT_ROW_HEIGHT
    })
}

/// The Script line's shared row control: a 28px circular ghost button.
pub(crate) fn row_control_button(id: impl Into<ElementId>, cx: &App) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .w(px(ROW_CONTROL_SIZE))
        .h(px(ROW_CONTROL_SIZE))
        .p_0()
        .rounded_full_style(cx)
}

/// The row control's progress ring: 24px across, 2px stroke, inset 2px from
/// the button edge. The kit's ProgressCircle fixes its stroke at 15%, too thick here.
#[derive(IntoElement)]
struct RowRing {
    id: ElementId,
    value: f32,
    loading: bool,
    color: Hsla,
    children: Vec<AnyElement>,
}

impl RowRing {
    fn new(id: ElementId) -> Self {
        Self {
            id,
            value: 0.,
            loading: false,
            color: Default::default(),
            children: Vec::new(),
        }
    }

    fn value(mut self, value: f32) -> Self {
        self.value = value.clamp(0., 100.);
        self
    }

    fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    fn color(mut self, color: Hsla) -> Self {
        self.color = color;
        self
    }
}

impl ParentElement for RowRing {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for RowRing {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let value = self.value;
        let loading = self.loading;
        let color = self.color;
        let ring = if loading {
            ring_arc(0., 0., color)
                .with_animation(
                    "row-ring-loading",
                    Animation::new(Duration::from_secs(1)).repeat(),
                    move |_, delta| {
                        let end = ease_in_out(delta) * 100.;
                        let start = ease_in_out(((delta - 0.5) / 0.5).clamp(0., 1.)) * 100.;
                        ring_arc(start, end, color)
                    },
                )
                .into_any_element()
        } else {
            ring_arc(0., value, color).into_any_element()
        };
        BaseProgress::new(self.id)
            .value(value)
            .indeterminate(loading)
            .size(px(ROW_RING_SIZE))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .children(self.children)
            .child(ring)
    }
}

fn ring_arc(start: f32, end: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let outer = bounds.size.width.min(bounds.size.height).as_f32() / 2.;
            let arc = PlotArc::new()
                .inner_radius((outer - ROW_RING_STROKE).max(0.))
                .outer_radius(outer);
            arc.paint(
                &ArcData::new(&(), 0, 100., 0., std::f32::consts::TAU),
                color.opacity(0.2),
                &bounds,
                window,
            );
            if end > 0. {
                let start_angle = (start / 100.) * std::f32::consts::TAU;
                let end_angle = (end / 100.) * std::f32::consts::TAU;
                arc.paint(
                    &ArcData::new(&(), 1, end, start_angle, end_angle),
                    color,
                    &bounds,
                    window,
                );
            }
        },
    )
    .absolute()
    .size_full()
}

/// What a Script line's Render line control shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderLineAction {
    Cancel,
    Pending(&'static str),
    Render,
    Disabled(&'static str),
}

/// The shared row/dialog Render line control: AudioLines, a busy ring, or Cancel.
pub(crate) fn render_line_button(
    id: ElementId,
    progress_id: ElementId,
    action: RenderLineAction,
    cx: &App,
    on_render: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_cancel: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    match action {
        RenderLineAction::Cancel => row_control_button(id, cx)
            .tooltip("Cancel render line")
            .accessibility_label("Cancel render line")
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                on_cancel(event, window, cx);
            })
            .child(
                RowRing::new(progress_id)
                    .loading(true)
                    .color(cx.theme().foreground)
                    .child(
                        Icon::new(IconName::Square)
                            .size(px(ROW_CONTROL_ICON))
                            .text_color(cx.theme().foreground),
                    ),
            )
            .into_any_element(),
        RenderLineAction::Pending(status) => row_control_button(id, cx)
            .disabled(true)
            .tooltip(status)
            .accessibility_label(status)
            .child(
                RowRing::new(progress_id)
                    .loading(true)
                    .color(cx.theme().muted_foreground),
            )
            .into_any_element(),
        RenderLineAction::Render => row_control_button(id, cx)
            .icon(IconName::AudioLines)
            .tooltip("Render line")
            .accessibility_label("Render line")
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                on_render(event, window, cx);
            })
            .into_any_element(),
        RenderLineAction::Disabled(tooltip) => row_control_button(id, cx)
            .icon(IconName::AudioLines)
            .tooltip(tooltip)
            .accessibility_label(tooltip)
            .disabled(true)
            .into_any_element(),
    }
}

/// How often the Download and Synthesis timers wake to collect progress.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

actions!(
    bedub,
    [
        NextField,
        CloseProject,
        Exit,
        About,
        Settings,
        Logs,
        Changelog,
        Back,
        Forward,
        SubmitLine
    ]
);

/// The topmost window, for global actions that need one; headless windows have no platform focus.
fn front_window(cx: &App) -> Option<AnyWindowHandle> {
    cx.active_window().or_else(|| cx.windows().first().copied())
}

/// Runs a view-changing action after the current update, because a global action has
/// no window of its own.
fn on_window_action<A: Action>(
    cx: &mut App,
    app: WeakEntity<BedubApp>,
    action: fn(&mut BedubApp, &mut Window, &mut Context<BedubApp>),
) {
    App::on_action(cx, move |_: &A, cx| {
        let app = app.clone();
        cx.defer(move |cx| {
            if let Some(window) = front_window(cx) {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = app.update(cx, |this, cx| action(this, window, cx));
                });
            }
        });
    });
}

/// Binds the application-wide shortcuts; registered once at startup.
pub fn bind_keys(cx: &mut App) {
    crate::time_input::bind_keys(cx);
    cx.bind_keys([
        KeyBinding::new("tab", NextField, Some("new-project")),
        KeyBinding::new("ctrl-w", CloseProject, None),
        KeyBinding::new("alt-left", Back, None),
        KeyBinding::new("alt-right", Forward, None),
    ]);
}

/// A screen the title bar's back and forward chevrons can return to.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Location {
    Browser,
    Editor(String),
    Settings { under: Option<String> },
    Logs { under: Option<String> },
    Changelog { under: Option<String> },
}

/// The History move a Back, Forward or Escape takes.
#[derive(Clone, Copy)]
enum HistoryMove {
    Back,
    Forward,
    Dismiss,
}

/// One parsed Subtitle file ready to import.
#[derive(Clone)]
struct ImportedSubtitle {
    /// The chosen file's name, named in the Import subtitle prompt.
    file_name: String,
    /// The new Project's name on New Project, from the file's stem.
    project_name: String,
    /// The usable cues, already carrying the imported Voice.
    lines: Vec<ScriptLine>,
}

/// What Import does with a parsed Subtitle file once an action is chosen.
#[derive(Clone, Copy)]
enum ImportAction {
    Replace,
    NewProject,
}

impl From<ImportAction> for settings::SubtitleImport {
    fn from(action: ImportAction) -> Self {
        match action {
            ImportAction::Replace => Self::Replace,
            ImportAction::NewProject => Self::NewProject,
        }
    }
}

/// An action held while the user confirms discarding an Unsaved draft.
#[derive(Clone)]
enum PendingAction {
    CloseProject,
    Navigate(Location),
    History {
        index: usize,
        movement: HistoryMove,
    },
    Exit,
    CloseWindow,
    StartUpdate,
    ClearDraft,
    ImportSubtitle {
        action: ImportAction,
        remember: bool,
        import: ImportedSubtitle,
    },
}

/// One entry in the Settings page's sidebar. Models lists the Model catalogue; the
/// rest are placeholders until the options they name exist.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum SettingsSection {
    #[default]
    General,
    Editor,
    Models,
    Downloads,
    Advanced,
}

impl SettingsSection {
    const ALL: [Self; 5] = [
        Self::General,
        Self::Editor,
        Self::Models,
        Self::Downloads,
        Self::Advanced,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Editor => "Editor",
            Self::Models => "Models",
            Self::Downloads => "Downloads",
            Self::Advanced => "Advanced",
        }
    }

    // Only the icons bundled with the default assets.
    fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings2,
            Self::Editor => IconName::FileText,
            Self::Models => IconName::Cpu,
            Self::Downloads => IconName::ArrowDown,
            Self::Advanced => IconName::HardDrive,
        }
    }
}

/// The trail of visited locations, with a cursor for Back and Forward.
struct History {
    entries: Vec<Location>,
    index: usize,
    /// In Project Browser mode, the entry Back left so Forward can restore it.
    forward: Option<usize>,
}

impl History {
    fn new() -> Self {
        Self {
            entries: vec![Location::Browser],
            index: 0,
            forward: None,
        }
    }

    /// Adds a new destination, dropping any Forward trail, and does nothing when already there.
    fn record(&mut self, location: Location) {
        if self.entries.get(self.index) == Some(&location) {
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(location);
        self.index = self.entries.len() - 1;
        self.forward = None;
    }

    /// Drops any Forward trail while staying on the current entry.
    fn clear_forward(&mut self) {
        self.entries.truncate(self.index + 1);
        self.forward = None;
    }

    /// The nearest previous entry that still exists.
    fn previous_available(&self, available: impl Fn(&Location) -> bool) -> Option<usize> {
        (0..self.index)
            .rev()
            .find(|&index| available(&self.entries[index]))
    }

    /// The nearest following entry that still exists.
    fn next_available(&self, available: impl Fn(&Location) -> bool) -> Option<usize> {
        (self.index + 1..self.entries.len()).find(|&index| available(&self.entries[index]))
    }

    /// The last Project Browser entry at or before the cursor.
    fn browser_before_current(&self) -> Option<usize> {
        (0..=self.index)
            .rev()
            .find(|&index| matches!(self.entries[index], Location::Browser))
    }

    /// Where Back moves under `mode`.
    fn back_target_index(
        &self,
        mode: settings::NavigationMode,
        current: &Location,
        available: impl Fn(&Location) -> bool,
    ) -> Option<usize> {
        match mode {
            settings::NavigationMode::History => self.previous_available(available),
            settings::NavigationMode::ProjectBrowser if matches!(current, Location::Browser) => {
                None
            }
            settings::NavigationMode::ProjectBrowser => self.browser_before_current(),
        }
    }

    /// Where Forward moves under `mode`.
    fn forward_target_index(
        &self,
        mode: settings::NavigationMode,
        current: &Location,
        available: impl Fn(&Location) -> bool,
    ) -> Option<usize> {
        match mode {
            settings::NavigationMode::History => self.next_available(available),
            settings::NavigationMode::ProjectBrowser if matches!(current, Location::Browser) => {
                self.forward.filter(|&index| {
                    self.entries
                        .get(index)
                        .is_some_and(|location| available(location))
                })
            }
            settings::NavigationMode::ProjectBrowser => None,
        }
    }

    /// Whether Back can move under `mode`.
    fn can_go_back(
        &self,
        mode: settings::NavigationMode,
        current: &Location,
        available: impl Fn(&Location) -> bool,
    ) -> bool {
        self.back_target_index(mode, current, available).is_some()
    }

    /// Whether Forward can move under `mode`.
    fn can_go_forward(
        &self,
        mode: settings::NavigationMode,
        current: &Location,
        available: impl Fn(&Location) -> bool,
    ) -> bool {
        self.forward_target_index(mode, current, available)
            .is_some()
    }

    /// Moves the cursor after a Back, remembering the left screen for Project Browser Forward.
    fn commit_back(&mut self, mode: settings::NavigationMode, target: usize) {
        match mode {
            settings::NavigationMode::History => self.index = target,
            settings::NavigationMode::ProjectBrowser => {
                self.forward = (self.index != target).then_some(self.index);
                self.index = target;
            }
        }
    }

    /// Moves the cursor after a Forward, consuming the Project Browser Forward target.
    fn commit_forward(&mut self, mode: settings::NavigationMode, target: usize) {
        self.index = target;
        if matches!(mode, settings::NavigationMode::ProjectBrowser) {
            self.forward = None;
        }
    }
}

/// What the Download queue trigger's icon says about the downloads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum QueueTone {
    Failed,
    Downloading,
    Paused,
}

/// A failure outranks running work, which outranks a pause. Only called while a
/// download is unfinished, so a pause is the floor.
fn queue_tone(downloads: &[Download]) -> QueueTone {
    let states = || downloads.iter().map(|download| download.state);
    if states().any(|state| state == DownloadState::Failed) {
        QueueTone::Failed
    } else if states()
        .any(|state| matches!(state, DownloadState::Downloading | DownloadState::Removing))
    {
        QueueTone::Downloading
    } else {
        QueueTone::Paused
    }
}

/// Whether the queue still has work worth showing in the title bar.
fn has_unfinished_downloads(downloads: &[Download]) -> bool {
    downloads
        .iter()
        .any(|download| download.state.is_unfinished())
}

/// Whether a Downloaded Model can start a Test voice job.
fn can_test_voice(state: JobState) -> bool {
    !matches!(
        state,
        JobState::Queued | JobState::Loading | JobState::Running | JobState::Cancelling
    )
}

/// The Line dialog's read-only facts, rebuilt from the app on every frame.
#[derive(Clone, Debug)]
pub(crate) struct LineDialogSnapshot {
    pub audio: Option<LineAudio>,
    pub pending: bool,
    pub read_only: bool,
    pub render_action: RenderLineAction,
}

/// The Export dialog's format choice, its open Save As prompt and the last result.
#[derive(Default)]
struct RenderExport {
    format: Format,
    /// The OS Save As dialog is open; a chosen path has not come back yet.
    asking: bool,
    /// The audio is encoding on the background executor.
    running: bool,
    result: Option<Result<PathBuf, String>>,
}

impl RenderExport {
    /// Forgets the last result but keeps the chosen format.
    fn reset(&mut self) {
        self.asking = false;
        self.running = false;
        self.result = None;
    }

    /// The dialog owns the screen while it waits on the OS or the encoder.
    fn busy(&self) -> bool {
        self.asking || self.running
    }
}

/// `Export as` on the left and its format choice on the right.
fn export_section(app: &Entity<BedubApp>, export: &RenderExport, cx: &App) -> AnyElement {
    let button = |format: Format| {
        let label = format.label();
        let app = app.clone();
        Button::new(label)
            .label(label)
            .ghost()
            .selected(export.format == format)
            .on_click(move |_, _, cx| {
                app.update(cx, |app, cx| {
                    app.render_export.format = format;
                    cx.notify();
                });
            })
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .w_full()
        .pt_3()
        .child(
            Label::new("Export as")
                .text_sm()
                .text_color(cx.theme().foreground),
        )
        .child(
            ButtonGroup::new("render-export-format")
                .disabled(export.busy())
                .bg(cx.theme().muted)
                .rounded(cx.theme().radius)
                .child(button(Format::Wav))
                .child(button(Format::Mp3)),
        )
        .into_any_element()
}

/// A Voice's label: its name, `(not downloaded)` when missing, or `None`.
pub(crate) fn voice_label(voice: Option<&str>, downloaded: &[&str]) -> String {
    match voice {
        Some(name) if !downloaded.contains(&name) => format!("{name} (not downloaded)"),
        Some(name) => name.to_owned(),
        None => "None".to_owned(),
    }
}

/// The catalogue Model a Voice name belongs to, whether or not it is downloaded.
pub(crate) fn catalogue_model(voice: &str) -> Option<&'static models::Model> {
    models::CATALOGUE
        .iter()
        .find(|model| model.voice.name == voice)
}

/// The parsed identity colour of a catalogue Model.
pub(crate) fn model_color(model: &models::Model) -> Hsla {
    try_parse_color(model.color).expect("catalogue Model colour")
}

/// A Model's identity dot in cards and Voice selectors.
pub(crate) fn color_dot(id: impl Into<ElementId>, color: Hsla) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .size(px(MODEL_DOT_SIZE))
        .flex_none()
        .rounded_full()
        .bg(color)
        .into_any_element()
}

/// The closed Voice selector's content: a Model dot before the selected label.
pub(crate) fn voice_select_label(
    dot_id: &'static str,
    voice: Option<&str>,
    downloaded: &[&str],
) -> AnyElement {
    let mut row = div().flex().items_center().gap_2().min_w(px(0.));
    if let Some(color) = voice.and_then(catalogue_model).map(model_color) {
        row = row.child(color_dot(dot_id, color));
    }
    row.child(
        Label::new(voice_label(voice, downloaded))
            .min_w(px(0.))
            .truncate(),
    )
    .into_any_element()
}

/// One downloaded-Voice option in a Voice selector menu, with its Model dot.
pub(crate) fn voice_menu_item(voice: &'static str) -> PopupMenuItem {
    let color = catalogue_model(voice).map(model_color);
    let dot_id = ElementId::Name(format!("voice-option-{voice}-dot").into());
    PopupMenuItem::element(move |_, _| {
        let mut row = div().flex().items_center().gap_2();
        if let Some(color) = color {
            row = row.child(color_dot(dot_id.clone(), color));
        }
        row.child(Label::new(voice))
    })
    .accessibility_label(voice)
}

/// The Model badge naming a Voice in a Script line row.
fn model_badge(id: impl Into<ElementId>, model: &models::Model, downloaded: bool) -> AnyElement {
    let color = model_color(model);
    div()
        .id(id)
        .test_support()
        .flex()
        .items_center()
        .h(px(SCRIPT_BADGE_HEIGHT))
        .max_w(px(SCRIPT_VOICE_WIDTH))
        .px(px(6.))
        .rounded_full()
        .bg(color.opacity(0.12))
        .border_1()
        .border_color(color.opacity(0.35))
        .when(!downloaded, |this| this.opacity(0.5))
        .child(
            Label::new(model.voice.name)
                .min_w(px(0.))
                .truncate()
                .text_size(px(SCRIPT_ROW_FONT_SIZE))
                .text_color(color),
        )
        .into_any_element()
}

/// A Script line row's fixed-width Voice slot: the Model badge, unknown label or
/// `None`; only a known Model that is not downloaded gets the tooltip and aria.
fn script_row_voice_cell(
    index: usize,
    voice: Option<&str>,
    label: &str,
    downloaded: &[&str],
    muted: Hsla,
) -> AnyElement {
    let mut tip = None;
    let content = match voice {
        Some(name) => match catalogue_model(name) {
            Some(model) => {
                let is_downloaded = downloaded.contains(&name);
                if !is_downloaded {
                    tip = Some(label.to_owned());
                }
                model_badge(
                    ElementId::Name(format!("script-line-{index}-badge").into()),
                    model,
                    is_downloaded,
                )
            }
            None => Label::new(label.to_owned())
                .w_full()
                .min_w(px(0.))
                .truncate()
                .text_size(px(SCRIPT_ROW_FONT_SIZE))
                .text_color(muted)
                .into_any_element(),
        },
        None => Label::new(label.to_owned())
            .text_size(px(SCRIPT_ROW_FONT_SIZE))
            .text_color(muted)
            .into_any_element(),
    };
    let mut cell = div()
        .id(ElementId::Name(format!("script-line-{index}-voice").into()))
        .test_support()
        .w(px(SCRIPT_VOICE_WIDTH))
        .flex_none()
        .flex()
        .items_center()
        .min_w(px(0.))
        .child(content);
    if let Some(tip) = tip {
        cell = cell
            .aria_description(tip.clone())
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
    }
    cell.into_any_element()
}

fn log_render_failure(model: Option<usize>, cause: &str) {
    match model {
        Some(model) => tracing::error!(
            source = "synthesis",
            model = %models::CATALOGUE[model].repo,
            "{}",
            cause
        ),
        None => tracing::error!(source = "synthesis", "{}", cause),
    }
}

fn log_export_failure(cause: &str) {
    tracing::error!(source = "synthesis", "{}", cause);
}

/// One control a Download queue row can offer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum QueueAction {
    Pause,
    Resume,
    Retry,
    Cancel,
}

impl QueueAction {
    fn label(self) -> &'static str {
        match self {
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::Retry => "Retry",
            Self::Cancel => "Cancel",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Pause => IconName::Pause,
            Self::Resume => IconName::Play,
            Self::Retry => IconName::RefreshCw,
            Self::Cancel => IconName::Close,
        }
    }
}

/// The controls a Download queue row offers.
fn queue_actions(state: DownloadState) -> &'static [QueueAction] {
    const NONE: &[QueueAction] = &[];
    const PAUSE_CANCEL: &[QueueAction] = &[QueueAction::Pause, QueueAction::Cancel];
    const RESUME_CANCEL: &[QueueAction] = &[QueueAction::Resume, QueueAction::Cancel];
    const RETRY_CANCEL: &[QueueAction] = &[QueueAction::Retry, QueueAction::Cancel];
    match state {
        DownloadState::NotDownloaded | DownloadState::Downloaded | DownloadState::Removing => NONE,
        DownloadState::Downloading => PAUSE_CANCEL,
        DownloadState::Paused => RESUME_CANCEL,
        DownloadState::Failed => RETRY_CANCEL,
    }
}

pub const APP_NAME: &str = "Bedub";
const ABOUT_DESCRIPTION: &str =
    "Desktop app for producing TTS audio from written material, using AI voice models.";

/// The focused text field as the menu trigger saw it.
#[derive(Clone, Copy)]
struct TextFieldSnapshot {
    capabilities: InputContextMenuCapabilities,
    has_text: bool,
    all_selected: bool,
}

/// The app state every menu item's availability is derived from.
#[derive(Clone, Copy, Default)]
struct MenuState {
    has_project: bool,
    text: Option<TextFieldSnapshot>,
}

impl MenuState {
    fn can_close_project(self) -> bool {
        self.has_project
    }

    fn can_edit(self) -> bool {
        self.text
            .is_some_and(|text| text.capabilities.is_editable())
    }

    fn can_cut(self) -> bool {
        self.text
            .is_some_and(|text| text.capabilities.is_editable() && text.capabilities.is_copyable())
    }

    fn can_copy(self) -> bool {
        self.text
            .is_some_and(|text| text.capabilities.is_copyable())
    }

    fn can_paste(self) -> bool {
        self.can_edit()
    }

    // shortcut: Undo/Redo stay enabled on an empty history, upgrade when the kit can report undo state.
    fn can_undo(self) -> bool {
        self.can_edit()
    }

    fn can_redo(self) -> bool {
        self.can_undo()
    }

    fn can_select_all(self) -> bool {
        self.text
            .is_some_and(|text| text.has_text && !text.all_selected)
    }
}

/// The Editor header's Render availability, captured when its caret trigger is pressed.
#[derive(Clone, Copy, Default)]
struct RenderMenuState {
    has_lines: bool,
    has_renderable_line: bool,
    has_missing: bool,
}

impl RenderMenuState {
    fn can_force_rerender(self) -> bool {
        self.has_lines && self.has_renderable_line
    }

    fn can_render(self) -> bool {
        self.can_force_rerender() && self.has_missing
    }
}

/// The text capabilities, text length and selection of any kit text input.
fn read_text_capabilities<M: InputModeKind>(
    state: &InputBaseState<M>,
) -> (InputContextMenuCapabilities, usize, std::ops::Range<usize>) {
    (
        state.context_menu_capabilities(),
        state.text().len(),
        state.selected_range(),
    )
}

/// The focused field's text capabilities, or `None` when no text field has focus.
fn text_capabilities(window: &mut Window, cx: &mut App) -> Option<TextFieldSnapshot> {
    let input = window.focused_input(cx)?;
    let (capabilities, text_len, selected) = match &input {
        AnyInputState::Input(state) => read_text_capabilities(state.read(cx)),
        AnyInputState::Textarea(state) => read_text_capabilities(state.read(cx)),
        AnyInputState::Editor(state) => read_text_capabilities(state.read(cx)),
        // The kit's OTP state exposes no text capabilities, and Bedub has no OTP field.
        AnyInputState::Otp(_) => return None,
    };
    Some(TextFieldSnapshot {
        capabilities,
        has_text: text_len > 0,
        all_selected: selected == (0..text_len),
    })
}

/// The title-bar menus for `state`; each conditional item's disabled flag comes from a predicate.
fn app_menus(state: MenuState) -> Vec<Menu> {
    vec![
        Menu::new("File").items([
            MenuItem::action("Settings", Settings),
            MenuItem::separator(),
            MenuItem::action("Close Project", CloseProject).disabled(!state.can_close_project()),
            MenuItem::separator(),
            MenuItem::action("Exit", Exit),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", UndoAction).disabled(!state.can_undo()),
            MenuItem::action("Redo", RedoAction).disabled(!state.can_redo()),
            MenuItem::separator(),
            MenuItem::action("Cut", CutAction).disabled(!state.can_cut()),
            MenuItem::action("Copy", CopyAction).disabled(!state.can_copy()),
            MenuItem::action("Paste", PasteAction).disabled(!state.can_paste()),
            MenuItem::separator(),
            MenuItem::action("Select All", SelectAllAction).disabled(!state.can_select_all()),
        ]),
        Menu::new("Help").items([
            MenuItem::action("Changelog", Changelog),
            MenuItem::action("Logs", Logs),
            MenuItem::separator(),
            MenuItem::action(format!("About {APP_NAME}"), About),
        ]),
    ]
}

/// Adds one title-bar menu's items to its dropdown panel.
fn fill_menu(mut menu: PopupMenu, items: &[OwnedMenuItem]) -> PopupMenu {
    for item in items {
        menu = match item {
            OwnedMenuItem::Action {
                name,
                action,
                disabled,
                ..
            } => menu.menu_with_disabled(name.clone(), action.boxed_clone(), *disabled),
            OwnedMenuItem::Separator => menu.separator(),
            // No Bedub menu defines a submenu or a system menu yet.
            OwnedMenuItem::Submenu(_) | OwnedMenuItem::SystemMenu(_) => menu,
        };
    }
    menu
}

/// The Page header band shared by every screen: title row over the content.
pub(crate) fn page_header(cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .h(px(HEADER_HEIGHT))
        .px_4()
        .bg(cx.theme().title_bar)
        .border_b_1()
        .border_color(cx.theme().border)
}

/// The Page header's identity: the page title and an optional muted count.
pub(crate) fn page_identity(
    cx: &App,
    title: impl Into<SharedString>,
    detail: Option<String>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_3()
        .flex_none()
        .w(px(HEADER_SIDE_WIDTH))
        .min_w(px(0.))
        .overflow_hidden()
        .child(
            Label::new(title)
                .text_base()
                .font_weight(HEADING_WEIGHT)
                .min_w(px(0.))
                .text_ellipsis(),
        )
        .when_some(detail, |this, detail| {
            this.child(
                Label::new(detail)
                    .flex_none()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
        })
        .into_any_element()
}

/// The Page header's controls, flush to the end edge in the same fixed width as the
/// identity zone so the search stays centred.
pub(crate) fn page_controls(children: impl IntoIterator<Item = AnyElement>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .flex_none()
        .w(px(HEADER_SIDE_WIDTH))
        .justify_end()
        .children(children)
}

/// The Page header's middle: the search field, centred and capped so the bar keeps shape.
pub(crate) fn page_search(field: impl IntoElement) -> Div {
    div()
        .flex_1()
        .min_w(px(0.))
        .px_6()
        .flex()
        .justify_center()
        .child(div().w_full().max_w(px(SEARCH_WIDTH)).child(field))
}

/// A Page header's error, shown below the controls instead of inside them.
pub(crate) fn page_error(cx: &App, error: String) -> AnyElement {
    div()
        .px_4()
        .py_2()
        .text_sm()
        .text_color(cx.theme().danger)
        .child(Label::new(error))
        .into_any_element()
}

/// Navigation chevrons reuse the title bar's window-control chrome: square, flush
/// and filled only under the pointer.
fn nav_button_style(cx: &App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .foreground(cx.theme().foreground)
        .hover(cx.theme().secondary_hover)
        .active(cx.theme().secondary_active)
}

fn nav_button(
    cx: &App,
    id: &'static str,
    icon: IconName,
    tooltip: &'static str,
    disabled: bool,
) -> Button {
    Button::new(id)
        .custom(nav_button_style(cx))
        .small()
        .w(TITLE_BAR_HEIGHT)
        .h(TITLE_BAR_HEIGHT)
        .rounded(ButtonRounded::None)
        // Keep the title bar's drag area from swallowing the click.
        .occlude()
        .icon(icon)
        .tooltip(tooltip)
        .accessibility_label(tooltip)
        .disabled(disabled)
}

/// One settings row: the title and its explanation on the left, the control on the right.
fn setting_row(title: &'static str, description: &'static str, control: AnyElement) -> Field {
    Field::new()
        .label_fn(move |_, cx| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    Label::new(title)
                        .text_sm()
                        .text_color(cx.theme().foreground),
                )
                .child(
                    Label::new(description)
                        .text_sm()
                        .font_weight(BODY_WEIGHT)
                        .text_color(cx.theme().muted_foreground),
                )
        })
        .child(
            // Field's 4px inner gap plus 20px makes the 24px label/control gap.
            div()
                .w_full()
                .pl(px(20.))
                .flex()
                .justify_end()
                .child(control),
        )
}

/// The Editor's top form: the four fields of the Script line being added or updated.
struct Composer {
    draft: Entity<ScriptLineDraft>,
    /// The Script line being updated, or `None` while the form adds to the bottom.
    editing: Option<usize>,
    /// Why the last submit was refused; shown under the form until the next
    /// submit or time edit.
    error: Option<String>,
}

pub struct BedubApp {
    store: Store,
    projects: Vec<Project>,
    sort: Sort,
    search: Entity<InputState>,
    open_script: Option<OpenScript>,
    settings_open: bool,
    settings_section: SettingsSection,
    /// The app-wide settings the Settings page edits.
    settings: settings::Settings,
    settings_path: PathBuf,
    /// The Time field drag speed Slider in Settings > Editor.
    settings_drag_speed: Entity<SliderState>,
    /// The Settings page root; Escape needs focus inside the page to reach it.
    settings_focus: FocusHandle,
    logs_page: Entity<LogsPage>,
    /// The bundled Changelog page, opened from Help.
    changelog_open: bool,
    /// The Changelog page root; Escape needs focus inside the page to reach it.
    changelog_focus: FocusHandle,
    history: History,
    /// The newer Release the update checker found; shows the title-bar trigger.
    update_available: Option<update::Release>,
    /// What the Update dialog shows while an update is prepared.
    update_phase: update::Phase,
    /// Bytes of the update installer downloaded so far.
    update_progress: Arc<AtomicU64>,
    /// Bumped for every download so a stale worker or progress ticker stops.
    update_generation: u64,
    /// Whether the update checker task has started.
    update_checking: bool,
    /// Downloads and verifies an update; tests swap in a fake.
    update_download: update::DownloadFn,
    /// Starts the downloaded installer; tests swap in a fake.
    update_installer: update::InstallFn,
    /// Asks the platform to quit; tests swap in a fake to observe the update handoff.
    update_quit: fn(&mut App),
    downloads: Downloads,
    downloads_ticking: bool,
    /// The engine that owns the ONNX session; it lives as long as the app.
    synthesis: Synthesis,
    synthesis_ticking: bool,
    /// The Export dialog's format choice and last result.
    render_export: RenderExport,
    /// Whether the Import subtitle prompt's Remember my choice checkbox is ticked.
    import_remember: bool,
    /// The app's shared line playback engine.
    line_player: Entity<ClipPlayer>,
    /// The open Line dialog and the line it edits.
    line_dialog: Option<Entity<line_dialog::LineDialog>>,
    /// The open Test voice dialog and the Model it tests; one at a time.
    test_voice: Option<(usize, Entity<test_voice::TestVoice>)>,
    /// Where Test voice writes WAVs; app data in the app, a temp folder in tests.
    synthesis_dir: PathBuf,
    /// Opens a finished Test voice WAV; tests swap in a no-op.
    open_test_voice: fn(&Path) -> std::io::Result<()>,
    composer: Composer,
    /// Fixed row heights for the Editor's virtual Script list.
    script_row_sizes: Rc<Vec<Size<Pixels>>>,
    /// The Editor list's scroll position; adding a line jumps it to the bottom.
    editor_scroll: VirtualListScrollHandle,
    /// The focus active when a title-bar menu trigger was pressed; its dropdown
    /// dispatches there so Edit reaches the field being edited.
    menu_focus: Option<FocusHandle>,
    /// The field's text capabilities from the same press, so Edit availability
    /// and its action refer to the same field.
    menu_text: Option<TextFieldSnapshot>,
    /// The Editor header's Render availability captured when its caret trigger is pressed.
    render_menu: RenderMenuState,
    error: Option<String>,
    _search_sub: Subscription,
    _composer_subs: Vec<Subscription>,
    _line_player_sub: Subscription,
    _settings_drag_speed_sub: Subscription,
}

impl BedubApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = Store::new();
        let settings_path = settings::path();
        let settings = settings::load(&settings_path);
        let this = cx.entity().downgrade();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search\u{2026}"));
        let search_sub = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });

        let drag_speed = settings.time_field_drag_speed;
        let settings_drag_speed = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max((settings::DRAG_SPEEDS.len() - 1) as f32)
                .step(1.0)
                .default_value(settings::drag_speed_stop(drag_speed) as f32)
        });
        let settings_drag_speed_sub =
            cx.subscribe(&settings_drag_speed, |this, _, event: &SliderEvent, cx| {
                let SliderValue::Single(value) = (match event {
                    SliderEvent::Change(value) | SliderEvent::Release(value) => *value,
                }) else {
                    return;
                };
                let index = value
                    .round()
                    .clamp(0.0, (settings::DRAG_SPEEDS.len() - 1) as f32)
                    as usize;
                this.set_time_field_drag_speed(settings::drag_speed_at(index), cx);
            });
        let draft = cx.new(|cx| ScriptLineDraft::new(window, cx, this.clone(), drag_speed));
        let mut composer_subs = Vec::new();
        composer_subs.push(cx.subscribe_in(
            &draft,
            window,
            |this, _, event: &ScriptLineDraftEvent, window, cx| match event {
                ScriptLineDraftEvent::TextChanged | ScriptLineDraftEvent::VoiceChanged => {
                    cx.notify();
                }
                ScriptLineDraftEvent::TimeChanged => {
                    this.composer.error = None;
                    cx.notify();
                }
                ScriptLineDraftEvent::Submitted => this.submit_composer(window, cx),
            },
        ));

        let logs_page = cx.new(|cx| LogsPage::new(window, cx, logging::dir()));

        let line_player = cx.new(|_| ClipPlayer::new());
        let line_player_sub = cx.observe(&line_player, |_, _, cx| cx.notify());

        let window_close = this.clone();
        window.on_window_should_close(cx, move |window, cx| {
            window_close
                .update(cx, |this, cx| {
                    if this.prompt_discard_unsaved(window, cx, PendingAction::CloseWindow) {
                        return false;
                    }
                    this.save_before_close(window, cx)
                })
                .unwrap_or(true)
        });

        // Global so Ctrl+W works with nothing focused, not only inside the Editor;
        // the window lets Close Project drop the Script focus the Editor leaves behind.
        on_window_action::<CloseProject>(cx, this.clone(), BedubApp::close_project);
        on_window_action::<Exit>(cx, this.clone(), BedubApp::exit_app);
        // Global so Back and Forward work with nothing focused, not only inside the window tree.
        on_window_action::<Back>(cx, this.clone(), BedubApp::history_back);
        on_window_action::<Forward>(cx, this.clone(), BedubApp::history_forward);
        // Global so the title-bar menus still act after navigation leaves focus on a
        // field the new screen no longer shows: the menu dispatches along that stale
        // path, which never reaches this view's `on_action` handlers. The deferred
        // dispatch also lets the menu dismiss before About takes focus.
        on_window_action::<About>(cx, this.clone(), BedubApp::open_about);
        on_window_action::<Settings>(cx, this.clone(), BedubApp::open_settings);
        on_window_action::<Logs>(cx, this.clone(), BedubApp::open_logs);
        on_window_action::<Changelog>(cx, this.clone(), BedubApp::open_changelog);

        Self {
            projects: store.list(),
            store,
            sort: settings.sort,
            search,
            open_script: None,
            settings_open: false,
            settings_section: SettingsSection::default(),
            settings,
            settings_path,
            settings_drag_speed,
            settings_focus: cx.focus_handle(),
            logs_page,
            changelog_open: false,
            changelog_focus: cx.focus_handle(),
            history: History::new(),
            update_available: None,
            update_phase: update::Phase::Ready,
            update_progress: Arc::new(AtomicU64::new(0)),
            update_generation: 0,
            update_checking: false,
            update_download: update::download,
            update_installer: update::launch_installer,
            update_quit: |cx| cx.quit(),
            downloads: Downloads::load(),
            downloads_ticking: false,
            synthesis: Synthesis::load(),
            synthesis_ticking: false,
            render_export: RenderExport::default(),
            import_remember: false,
            line_player,
            line_dialog: None,
            test_voice: None,
            synthesis_dir: app_data_dir().join("synthesis"),
            open_test_voice: logging::open_file,
            composer: Composer {
                draft,
                editing: None,
                error: None,
            },
            script_row_sizes: Rc::new(Vec::new()),
            editor_scroll: VirtualListScrollHandle::new(),
            menu_focus: None,
            menu_text: None,
            render_menu: RenderMenuState::default(),
            error: None,
            _search_sub: search_sub,
            _composer_subs: composer_subs,
            _line_player_sub: line_player_sub,
            _settings_drag_speed_sub: settings_drag_speed_sub,
        }
    }

    fn reload(&mut self) {
        self.projects = self.store.list();
    }

    /// Startup work with side effects; the window calls this once the app exists,
    /// while tests keep their fake downloads untouched.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if let Some(release) = update::dev::release() {
            tracing::info!(
                source = "app",
                "Simulating Bedub {} update",
                release.version
            );
            self.update_available = Some(release);
            self.update_download = update::dev::download;
            self.update_installer = update::dev::install;
            self.update_quit = update::dev::quit;
            cx.notify();
        }
        if !cfg!(debug_assertions) && !cfg!(test) {
            self.start_update_checker(cx);
        }
        if self.settings.resume_downloads && self.downloads.resume_paused() {
            self.pump_downloads(cx);
            cx.notify();
        }
    }

    /// Checks GitHub Releases at startup and every four hours until a newer Release appears.
    fn start_update_checker(&mut self, cx: &mut Context<Self>) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        cx.spawn(async move |this, cx| loop {
            let result = cx
                .background_executor()
                .spawn(async { update::check(update::API_URL, env!("CARGO_PKG_VERSION")) })
                .await;
            let found = this
                .update(cx, |this, cx| match result {
                    Ok(Some(release)) => {
                        tracing::info!(source = "app", "Bedub {} is available", release.version);
                        this.update_available = Some(release);
                        cx.notify();
                        true
                    }
                    Ok(None) => false,
                    Err(error) => {
                        tracing::warn!(source = "app", "Update check failed: {}", error);
                        false
                    }
                })
                .unwrap_or(true);
            if found {
                break;
            }
            cx.background_executor().timer(update::CHECK_INTERVAL).await;
        })
        .detach();
    }

    fn set_default_sort(&mut self, sort: Sort, cx: &mut Context<Self>) {
        self.settings.sort = sort;
        self.sort = sort;
        self.persist_settings(cx);
    }

    fn set_auto_save(&mut self, auto_save: bool, cx: &mut Context<Self>) {
        self.settings.auto_save = auto_save;
        self.persist_settings(cx);
    }

    fn set_resume_downloads(&mut self, resume: bool, cx: &mut Context<Self>) {
        self.settings.resume_downloads = resume;
        self.persist_settings(cx);
    }

    /// Switches how Back and Forward work, clearing the Forward trail at once.
    fn set_navigation_mode(&mut self, mode: settings::NavigationMode, cx: &mut Context<Self>) {
        if self.settings.navigation_mode == mode {
            return;
        }
        self.settings.navigation_mode = mode;
        self.history.clear_forward();
        self.persist_settings(cx);
    }

    /// Changes what Import subtitle does when the Script already has lines.
    fn set_subtitle_import(&mut self, action: settings::SubtitleImport, cx: &mut Context<Self>) {
        if self.settings.subtitle_import == action {
            return;
        }
        self.settings.subtitle_import = action;
        self.persist_settings(cx);
    }

    /// Whether the Sinhala text fields transliterate typed Latin.
    pub(crate) fn sinhala_input(&self) -> bool {
        self.settings.sinhala_input
    }

    /// Switches every Sinhala text field between transliteration and plain Latin.
    pub(crate) fn set_sinhala_input(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.sinhala_input = enabled;
        self.persist_settings(cx);
    }

    /// Changes how fast Start/End time segments scrub while dragging.
    fn set_time_field_drag_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        let speed = settings::normalize_drag_speed(speed);
        if self.settings.time_field_drag_speed == speed {
            return;
        }
        self.settings.time_field_drag_speed = speed;
        self.composer
            .draft
            .update(cx, |draft, cx| draft.set_drag_speed(speed, cx));
        self.persist_settings(cx);
    }

    /// Writes the settings on every change; a failed write keeps the value for
    /// this run rather than blocking the UI.
    fn persist_settings(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = settings::save(&self.settings, &self.settings_path) {
            tracing::warn!(source = "app", "Could not save settings: {}", error);
        }
        cx.notify();
    }

    fn menu_state(&self) -> MenuState {
        MenuState {
            has_project: self.open_script.is_some(),
            text: self.menu_text,
        }
    }

    /// The Editor header's Render availability at this moment.
    fn render_menu_state(&self) -> RenderMenuState {
        let downloaded = self.downloaded_voice_names();
        let Some(open) = self.open_script.as_ref() else {
            return RenderMenuState::default();
        };
        RenderMenuState {
            has_lines: !open.script().is_empty(),
            has_renderable_line: open.any_renderable(&downloaded),
            has_missing: open.has_missing_render(&downloaded),
        }
    }

    /// The custom title bar. It paints above dialogs so its frame controls stay
    /// usable, while its app controls stay inert until the dialog closes.
    fn title_bar(&self, dialog_open: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.current_location(cx);
        let mode = self.settings.navigation_mode;
        let can_back = self
            .history
            .can_go_back(mode, &current, |location| self.location_available(location));
        let can_forward = self
            .history
            .can_go_forward(mode, &current, |location| self.location_available(location));
        let controls_enabled = !dialog_open;

        let mut back = nav_button(cx, "nav-back", IconName::ChevronLeft, "Back", !can_back);
        if controls_enabled {
            back = back.on_click(cx.listener(|this, _, window, cx| this.history_back(window, cx)));
        }
        let mut forward = nav_button(
            cx,
            "nav-forward",
            IconName::ChevronRight,
            "Forward",
            !can_forward,
        );
        if controls_enabled {
            forward = forward
                .on_click(cx.listener(|this, _, window, cx| this.history_forward(window, cx)));
        }

        // Occlude the dialog layer below: its backdrop registers a Drag control
        // hitbox painted earlier, which otherwise wins the Windows control-area
        // hit test over the minimize, maximize and close buttons.
        div().occlude().child(
            TitleBar::new()
                .bg(cx.theme().secondary)
                .border_color(cx.theme().border)
                // On Linux the kit close button removes the window directly,
                // bypassing the should-close save that native decorations run.
                .on_close_window(cx.listener(|this, _, window, cx| {
                    if this.prompt_discard_unsaved(window, cx, PendingAction::CloseWindow) {
                        return;
                    }
                    if this.save_before_close(window, cx) {
                        window.remove_window();
                    }
                }))
                .child(
                    Label::new(APP_NAME)
                        .text_base()
                        .font_weight(HEADING_WEIGHT)
                        .mr_4(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .mr_2()
                        .child(back)
                        .child(forward),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_1()
                        .min_w(px(0.))
                        .h_full()
                        .child(self.title_bar_menus(controls_enabled, cx)),
                )
                .child(self.update_button(controls_enabled, cx))
                .child(self.downloads_button(controls_enabled, cx)),
        )
    }

    /// The title bar's File/Edit/Help triggers. Each trigger's panel is built when it
    /// opens, so the disabled states follow the Project at that moment.
    fn title_bar_menus(&self, controls_enabled: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let app = cx.entity().downgrade();
        // Occlude on the container, behind the dropdown's own popup hitboxes, so the
        // title bar's drag area never sees the click and the menus still open.
        div()
            .flex()
            .items_center()
            .h_full()
            .gap_x_1()
            .occlude()
            .children(app_menus(self.menu_state()).into_iter().map(|menu| {
                let name = menu.name.clone();
                let app = app.clone();
                let button = Button::new(name.clone())
                    .label(name.clone())
                    .small()
                    .py_0p5()
                    .compact()
                    .ghost();
                if !controls_enabled {
                    return button.into_any_element();
                }
                button
                    // The title bar paints before page content, so this capture runs
                    // before a field's click-outside blur: Edit acts on the field the
                    // user was typing in, not on the dropdown.
                    .capture_any_mouse_down(cx.listener(
                        |this, event: &MouseDownEvent, window, cx| {
                            if event.button == MouseButton::Left {
                                this.menu_focus = window.focused(cx);
                                this.menu_text = text_capabilities(window, cx);
                            }
                        },
                    ))
                    .dropdown_menu(move |menu, _, cx| {
                        let items = app
                            .read_with(cx, |app, _| {
                                app_menus(app.menu_state())
                                    .into_iter()
                                    .find(|candidate| candidate.name == name)
                                    .map(|candidate| candidate.owned().items)
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default();
                        let menu = fill_menu(
                            menu.accessibility_label(name.clone()).min_w(px(MENU_WIDTH)),
                            &items,
                        );
                        let focus = app
                            .read_with(cx, |app, _| app.menu_focus.clone())
                            .ok()
                            .flatten();
                        match focus {
                            Some(focus) => menu.action_context(focus),
                            None => menu,
                        }
                    })
                    .into_any_element()
            }))
    }

    fn open_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = untitled_name(&self.projects);
        let location = self.store.default_location().display().to_string();
        let app = cx.entity().downgrade();
        let view = cx.new(|cx| NewProject::new(app, name, location, window, cx));
        let actions = cx.new(|cx| NewProjectActions::new(view.clone(), cx));
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .title("New Project")
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .entrance(DialogEntrance::None)
                .child(view.clone())
                .footer(actions.clone())
        });
    }

    /// Creates the Project and lists it; an error stays with the dialog.
    fn create_project(&mut self, name: &str, location: &str) -> Result<(), String> {
        let _span = tracing::info_span!("project.create").entered();
        let project = self.store.create(name, &PathBuf::from(location.trim()))?;
        tracing::info!(source = "project", project = %project.id, "Created project");
        self.error = None;
        self.reload();
        Ok(())
    }

    fn open_project(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let _span = tracing::info_span!("project.open", project = %id).entered();
        match self.store.touch(id) {
            Ok(project) => {
                tracing::info!(source = "project", project = %project.id, "Opened project");
                self.show_editor(&project, window, cx);
                self.history.record(Location::Editor(id.to_owned()));
                cx.notify();
            }
            Err(e) => {
                tracing::error!(source = "project", "{}", e);
                self.error = Some(e);
            }
        }
    }

    /// Loads a Project into the Editor and shows it, without touching its modified time.
    fn show_editor(&mut self, project: &Project, window: &mut Window, cx: &mut Context<Self>) {
        // A batch and its rendered state belong to one Project; jumping to another must
        // not expose the wrong audio.
        let same_project = self
            .open_script
            .as_ref()
            .is_some_and(|open| open.project().id == project.id);
        if same_project {
            if let Some(open) = self.open_script.as_mut() {
                open.refresh_project(project);
            }
        } else {
            self.clear_render();
            self.stop_line_playback(cx);
            self.open_script = Some(OpenScript::open(&self.store, project));
        }
        self.rebuild_script_row_sizes();
        self.reset_composer(window, cx);
        window.focus(&self.composer.draft.read(cx).focus_handle(cx), cx);
        self.settings_open = false;
        self.close_logs(cx);
        self.error = None;
    }

    fn stop_line_playback(&mut self, cx: &mut Context<Self>) {
        self.line_player.update(cx, |player, cx| player.stop(cx));
    }

    fn stop_playback_if_line(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.line_player.read(cx).active_line() == Some(index) {
            self.line_player.update(cx, |player, cx| player.stop(cx));
        }
    }

    /// Rebuilds the virtual Script list's fixed row heights from the open Script.
    fn rebuild_script_row_sizes(&mut self) {
        let Some(open) = self.open_script.as_ref() else {
            self.script_row_sizes = Rc::new(Vec::new());
            return;
        };
        self.script_row_sizes = Rc::new(
            (0..open.script().len())
                .map(|index| size(px(0.), script_row_height(open.is_failed(index))))
                .collect(),
        );
    }

    /// The screen the app is showing, in the shape history records.
    fn current_location(&self, cx: &App) -> Location {
        let under = self.open_project_id();
        if self.logs_page.read(cx).is_open() {
            Location::Logs { under }
        } else if self.changelog_open {
            Location::Changelog { under }
        } else if self.settings_open {
            Location::Settings { under }
        } else if let Some(open) = &self.open_script {
            Location::Editor(open.project().id.clone())
        } else {
            Location::Browser
        }
    }

    fn open_project_id(&self) -> Option<String> {
        self.open_script
            .as_ref()
            .map(|open| open.project().id.clone())
    }

    /// A screen is reachable unless it is an Editor whose Project was deleted.
    fn location_available(&self, location: &Location) -> bool {
        match location {
            Location::Editor(id) => self.projects.iter().any(|project| &project.id == id),
            Location::Browser
            | Location::Settings { .. }
            | Location::Logs { .. }
            | Location::Changelog { .. } => true,
        }
    }

    /// Shows a recorded location; a Project deleted since it was recorded returns false.
    fn apply_location(
        &mut self,
        location: &Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let leaving_editor = self.open_script.is_some()
            && !self.settings_open
            && !self.logs_page.read(cx).is_open()
            && !self.changelog_open
            && !matches!(location, Location::Editor(id)
                if self.open_script.as_ref().is_some_and(|open| &open.project().id == id));
        if leaving_editor {
            self.stop_line_playback(cx);
        }
        if !matches!(location, Location::Logs { .. }) {
            self.close_logs(cx);
        }
        if !matches!(location, Location::Changelog { .. }) {
            self.changelog_open = false;
        }
        match location {
            Location::Browser => {
                self.clear_render();
                self.open_script = None;
                self.stop_line_playback(cx);
                self.rebuild_script_row_sizes();
                self.settings_open = false;
                self.error = None;
                // The Browser shows no text field, so no hidden field may keep focus and Edit's target.
                window.blur(cx);
                true
            }
            Location::Editor(id) => {
                let Some(project) = self
                    .projects
                    .iter()
                    .find(|project| &project.id == id)
                    .cloned()
                else {
                    return false;
                };
                self.show_editor(&project, window, cx);
                true
            }
            Location::Settings { under } => {
                self.apply_project_under(under, window, cx);
                self.settings_open = true;
                self.error = None;
                window.focus(&self.settings_focus, cx);
                true
            }
            Location::Logs { under } => {
                self.apply_project_under(under, window, cx);
                self.show_logs(window, cx);
                true
            }
            Location::Changelog { under } => {
                self.apply_project_under(under, window, cx);
                self.show_changelog(window, cx);
                true
            }
        }
    }

    /// Restores the Project behind an overlay, or clears it when the Project is gone.
    fn apply_project_under(
        &mut self,
        under: &Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(project) = Self::project_under(under, &self.projects) {
            self.show_editor(&project, window, cx);
        } else {
            self.clear_render();
            self.open_script = None;
            self.rebuild_script_row_sizes();
        }
    }

    fn project_under(under: &Option<String>, projects: &[Project]) -> Option<Project> {
        under
            .as_ref()
            .and_then(|id| projects.iter().find(|project| &project.id == id).cloned())
    }

    /// Navigates to a location, saving the Script first and clearing the Forward trail.
    fn navigate_to(&mut self, location: Location, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_location(cx) == location {
            return;
        }
        if self.prompt_discard_unsaved(window, cx, PendingAction::Navigate(location.clone())) {
            return;
        }
        self.navigate_to_now(location, window, cx);
    }

    fn navigate_to_now(&mut self, location: Location, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_for_leave(window, cx) {
            cx.notify();
            return;
        }
        if self.apply_location(&location, window, cx) {
            self.history.record(location);
        }
        cx.notify();
    }

    fn close_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_script.is_none() {
            cx.notify();
            return;
        }
        if self.prompt_discard_unsaved(window, cx, PendingAction::CloseProject) {
            return;
        }
        self.close_project_now(window, cx);
    }

    fn close_project_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_for_leave(window, cx) {
            cx.notify();
            return;
        }
        let _span = tracing::info_span!("project.close").entered();
        let id = self.open_project_id();
        self.apply_location(&Location::Browser, window, cx);
        self.history.record(Location::Browser);
        if let Some(id) = id {
            tracing::info!(source = "project", project = %id, "Closed project");
        }
        cx.notify();
    }

    /// Settings sits above the Browser and Editor; opening it saves the Script and keeps
    /// the Project open, so Back returns to the Editor.
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let under = self.open_project_id();
        self.navigate_to(Location::Settings { under }, window, cx);
    }

    fn open_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let under = self.open_project_id();
        self.navigate_to(Location::Logs { under }, window, cx);
    }

    fn open_changelog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let under = self.open_project_id();
        self.navigate_to(Location::Changelog { under }, window, cx);
    }

    fn show_changelog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.changelog_open = true;
        self.settings_open = false;
        self.close_logs(cx);
        self.error = None;
        window.focus(&self.changelog_focus, cx);
        cx.notify();
    }

    fn show_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.error = None;
        self.logs_page.update(cx, |page, cx| page.open(window, cx));
        cx.notify();
    }

    fn close_logs(&mut self, cx: &mut Context<Self>) {
        self.logs_page.update(cx, |page, cx| page.close(cx));
    }

    /// Saves, shows the recorded location at `index`, then commits the history cursor.
    fn show_history_entry(
        &mut self,
        index: usize,
        movement: HistoryMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.save_for_leave(window, cx) {
            cx.notify();
            return false;
        }
        let location = self.history.entries[index].clone();
        if !self.apply_location(&location, window, cx) {
            return false;
        }
        let mode = self.settings.navigation_mode;
        match movement {
            HistoryMove::Back => self.history.commit_back(mode, index),
            HistoryMove::Forward => self.history.commit_forward(mode, index),
            HistoryMove::Dismiss => self.history.index = index,
        }
        cx.notify();
        true
    }

    fn history_target(&self, movement: HistoryMove, cx: &App) -> Option<usize> {
        let current = self.current_location(cx);
        let mode = self.settings.navigation_mode;
        match movement {
            HistoryMove::Back => self
                .history
                .back_target_index(mode, &current, |location| self.location_available(location)),
            HistoryMove::Forward => self
                .history
                .forward_target_index(mode, &current, |location| self.location_available(location)),
            HistoryMove::Dismiss => self
                .history
                .previous_available(|location| self.location_available(location)),
        }
    }

    fn navigate_history(
        &mut self,
        movement: HistoryMove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.history_target(movement, cx) else {
            return;
        };
        if self.prompt_discard_unsaved(window, cx, PendingAction::History { index, movement }) {
            return;
        }
        self.show_history_entry(index, movement, window, cx);
    }

    fn history_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_history(HistoryMove::Back, window, cx);
    }

    fn history_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_history(HistoryMove::Forward, window, cx);
    }

    /// Escape leaves a page for the screen underneath, independent of Back mode.
    fn dismiss_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The previous available entry is the screen underneath, even after an
        // overlay was opened from another overlay and skipping deleted Projects.
        let Some(index) = self.history_target(HistoryMove::Dismiss, cx) else {
            return;
        };
        self.show_history_entry(index, HistoryMove::Dismiss, window, cx);
    }

    fn start_download(&mut self, index: usize, cx: &mut Context<Self>) {
        self.downloads.start(index);
        self.pump_downloads(cx);
        cx.notify();
    }

    fn pause_download(&mut self, index: usize, cx: &mut Context<Self>) {
        self.downloads.pause(index);
        cx.notify();
    }

    fn resume_download(&mut self, index: usize, cx: &mut Context<Self>) {
        self.downloads.resume(index);
        self.pump_downloads(cx);
        cx.notify();
    }

    fn retry_download(&mut self, index: usize, cx: &mut Context<Self>) {
        self.downloads.retry(index);
        self.pump_downloads(cx);
        cx.notify();
    }

    fn cancel_download(&mut self, index: usize, cx: &mut Context<Self>) {
        self.downloads.cancel(index);
        self.synthesis.release(index);
        self.drop_render_model(index, cx);
        self.pump_downloads(cx);
        cx.notify();
    }

    /// Cancel deletes what it stored, so it asks first, like Delete.
    fn open_cancel_download_dialog(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        let stored = self.downloads.snapshots().get(index).map_or(0, |d| d.bytes);
        let title = format!("Cancel download of \"{}\"?", model.voice.name);
        let description = format!(
            "This removes the {} already downloaded. This cannot be undone.",
            models::format_mb(stored)
        );
        let app = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let app = app.clone();
            alert
                .entrance(DialogEntrance::None)
                .bg(cx.theme().popover)
                .pb(px(0.))
                .title(title.clone())
                .description(description.clone())
                .footer(
                    dialog_footer(cx)
                        .child(
                            Button::new("cancel-download-keep")
                                .label("Keep")
                                .flex_1()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("cancel-download-confirm")
                                .label("Cancel download")
                                .danger()
                                .flex_1()
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    let _ =
                                        app.update(cx, |this, cx| this.cancel_download(index, cx));
                                }),
                        ),
                )
        });
    }

    fn delete_download(&mut self, index: usize, cx: &mut Context<Self>) {
        self.downloads.delete(index);
        self.synthesis.release(index);
        self.drop_render_model(index, cx);
        self.pump_downloads(cx);
        cx.notify();
    }

    /// One timer drives every running download, and stops when none is left.
    fn pump_downloads(&mut self, cx: &mut Context<Self>) {
        if self.downloads_ticking {
            return;
        }
        self.downloads_ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL_INTERVAL).await;
            let running = this
                .update(cx, |this, cx| {
                    let running = this.downloads.poll();
                    if !running {
                        this.downloads_ticking = false;
                    }
                    cx.notify();
                    running
                })
                .unwrap_or(false);
            if !running {
                break;
            }
        })
        .detach();
    }

    /// Opens the Test voice dialog for a downloaded Model. It starts idle; Generate
    /// submits whatever text the user has typed.
    fn open_test_voice_dialog(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.downloads[index].state != DownloadState::Downloaded || self.test_voice.is_some() {
            return;
        }
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        let voice = model.voice.name;
        let app = cx.entity().downgrade();
        let view = cx.new(|cx| test_voice::TestVoice::new(app, index, window, cx));
        let actions = cx.new(|cx| test_voice::TestVoiceActions::new(view.clone(), cx));
        let focus = view.read(cx).focus_handle(cx);
        self.test_voice = Some((index, view.clone()));

        window.open_dialog(cx, move |dialog, _, cx| {
            let close_view = view.clone();
            dialog
                .title(format!("Test voice \u{2014} {voice}"))
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .entrance(DialogEntrance::None)
                .on_cancel(move |_, _, cx| {
                    if close_view.read(cx).busy() {
                        return false;
                    }
                    close_view.update(cx, |view, cx| view.dismiss(cx));
                    true
                })
                .child(view.clone())
                .footer(actions.clone())
        });
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
    }

    /// Queues the dialog's text on the shared Synthesis worker.
    pub(crate) fn submit_test_voice(
        &mut self,
        index: usize,
        text: String,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if self.downloads[index].state != DownloadState::Downloaded {
            return None;
        }
        let job = self.synthesis.submit(index, text);
        self.pump_synthesis(cx);
        Some(job)
    }

    /// Asks the worker to stop the dialog's job; the dialog unlocks when the worker
    /// confirms with a `Cancelled` outcome.
    pub(crate) fn cancel_test_voice(&mut self, job: Option<u64>, _cx: &mut Context<Self>) {
        if let Some(job) = job {
            self.synthesis.cancel_ids(&[job]);
        }
    }

    /// The dialog calls this before it closes, so a stale view never receives a result.
    pub(crate) fn clear_test_voice(&mut self) {
        self.test_voice = None;
    }

    /// Opens a written take in the platform's audio app.
    pub(crate) fn open_test_voice_file(&self, path: &Path) -> std::io::Result<()> {
        (self.open_test_voice)(path)
    }

    /// Copies the worker's stage into the open dialog so its status line follows.
    // shortcut: the stage is per Model, so a Render job for the same Model can drive the
    // dialog's status; revisit if Render and Test voice must visibly run at once.
    fn sync_test_voice(&mut self, cx: &mut Context<Self>) {
        let Some((model, view)) = self.test_voice.as_ref() else {
            return;
        };
        let state = self
            .synthesis
            .snapshots()
            .get(*model)
            .map(|snapshot| snapshot.state);
        let view = view.clone();
        if let Some(state) = state {
            view.update(cx, |view, cx| view.job_changed(state, cx));
        }
    }

    /// One timer collects every finished Synthesis job, and stops when none is left.
    fn pump_synthesis(&mut self, cx: &mut Context<Self>) {
        if self.synthesis_ticking {
            return;
        }
        self.synthesis_ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL_INTERVAL).await;
            let running = this
                .update_in(cx, |this, window, cx| {
                    let running = loop {
                        // Read the states before draining: the worker publishes a result
                        // and its Idle state in one lock, so an Idle read means no result
                        // can still be on its way.
                        let running = this
                            .synthesis
                            .snapshots()
                            .iter()
                            .any(|snapshot| snapshot.state != JobState::Idle);
                        match this.synthesis.take_finished() {
                            Some(finished) => this.finish_synthesis(finished, window, cx),
                            None => break running,
                        }
                    };
                    this.sync_test_voice(cx);
                    this.notify_line_dialog(cx);
                    if !running {
                        this.synthesis_ticking = false;
                    }
                    cx.notify();
                    running
                })
                .unwrap_or(false);
            if !running {
                break;
            }
        })
        .detach();
    }

    /// Writes a successful take and hands it to the dialog, or reports the failure there.
    fn finish_test_voice(
        &mut self,
        finished: synthesis::Finished,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = finished.model;
        let Some((dialog_model, view)) = self.test_voice.as_ref().map(|(m, v)| (*m, v.clone()))
        else {
            return;
        };
        if dialog_model != index {
            return;
        }
        if view.read(cx).job() != Some(finished.id) {
            return;
        }
        // Cancel may land after the worker published its result but before this tick
        // drained it; the click still wins, and no file is written.
        if view.read(cx).cancelling() {
            view.update(cx, |view, cx| view.cancelled(cx));
            return;
        }
        match finished.outcome {
            synthesis::Outcome::Audio(bytes) => {
                let voice = models::CATALOGUE[index].voice.name;
                match synthesis::write_test_voice(&self.synthesis_dir, voice, &bytes) {
                    Ok(path) => {
                        view.update(cx, |view, cx| view.completed(path, &bytes, window, cx));
                    }
                    Err(cause) => {
                        tracing::error!(
                            source = "synthesis",
                            model = %models::CATALOGUE[index].repo,
                            "{}",
                            cause
                        );
                        view.update(cx, |view, cx| view.failed(cause, cx));
                    }
                }
            }
            synthesis::Outcome::Failed(cause) => {
                view.update(cx, |view, cx| view.failed(cause, cx));
            }
            synthesis::Outcome::Cancelled => {
                view.update(cx, |view, cx| view.cancelled(cx));
            }
        }
    }

    /// Submits the Script's renderable lines in order. A plain Render takes only lines
    /// without audio; Force re-render takes every renderable line, rendered or not.
    fn start_render(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.render_active() {
            return;
        }
        let downloaded = self.downloaded_voice_names();
        let started = {
            let (Some(open), synthesis) = (self.open_script.as_mut(), &mut self.synthesis) else {
                return;
            };
            open.start_render(force, &downloaded, |model, text| {
                synthesis.submit(model, text)
            })
        };
        if !started {
            return;
        }
        self.stop_line_playback(cx);
        self.render_export.reset();
        self.pump_synthesis(cx);
        self.rebuild_script_row_sizes();
        cx.notify();
    }

    /// Submits one Script line for rendering.
    pub(crate) fn start_render_line(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.render_active() {
            return;
        }
        let downloaded = self.downloaded_voice_names();
        let started = {
            let (Some(open), synthesis) = (self.open_script.as_mut(), &mut self.synthesis) else {
                return;
            };
            open.start_render_line(index, &downloaded, |model, text| {
                synthesis.submit(model, text)
            })
        };
        if !started {
            return;
        }
        self.stop_line_playback(cx);
        self.render_export.reset();
        self.pump_synthesis(cx);
        self.rebuild_script_row_sizes();
        cx.notify();
    }

    pub(crate) fn render_active(&self) -> bool {
        self.open_script
            .as_ref()
            .is_some_and(OpenScript::render_active)
    }

    /// The stage of a line waiting inside an active render, when it has a job.
    fn line_pending_status(&self, index: usize) -> Option<&'static str> {
        let job = self.open_script.as_ref()?.queued_job(index)?;
        Some(match self.synthesis.job_state(job) {
            JobState::Loading => "Loading model\u{2026}",
            JobState::Running | JobState::Cancelling => "Rendering\u{2026}",
            _ => "Waiting",
        })
    }

    fn line_pending(&self, index: usize) -> bool {
        self.line_pending_status(index).is_some()
    }

    /// Stops the batch: queued jobs never run and their lines settle as Cancelled.
    fn cancel_render_batch(&mut self) -> bool {
        let jobs = self
            .open_script
            .as_mut()
            .map_or_else(Vec::new, OpenScript::cancel_render);
        if jobs.is_empty() {
            return false;
        }
        self.synthesis.cancel_ids(&jobs);
        true
    }

    pub(crate) fn cancel_render(&mut self, cx: &mut Context<Self>) {
        if self.cancel_render_batch() {
            self.notify_line_dialog(cx);
            cx.notify();
        }
    }

    /// Cancels from inside the Line dialog, which notifies its own view.
    pub(crate) fn cancel_render_from_dialog(&mut self, cx: &mut Context<Self>) {
        if self.cancel_render_batch() {
            cx.notify();
        }
    }

    /// Drops the batch and stops its jobs when the Editor leaves its Project.
    fn clear_render(&mut self) {
        self.render_export.reset();
        let jobs = self
            .open_script
            .as_mut()
            .map_or_else(Vec::new, OpenScript::clear_render);
        if !jobs.is_empty() {
            self.synthesis.cancel_ids(&jobs);
        }
    }

    fn notify_line_dialog(&self, cx: &mut Context<Self>) {
        if let Some(dialog) = self.line_dialog.clone() {
            dialog.update(cx, |_, cx| cx.notify());
        }
    }

    /// Routes a finished job to the Render batch or the Test voice dialog that owns it.
    fn finish_synthesis(
        &mut self,
        finished: synthesis::Finished,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rendered = self
            .open_script
            .as_ref()
            .is_some_and(|open| open.is_render_job(finished.id));
        if rendered {
            self.finish_render(finished, cx);
        } else {
            self.finish_test_voice(finished, window, cx);
        }
    }

    /// Writes a finished Render line's audio, or records why it failed.
    fn finish_render(&mut self, finished: synthesis::Finished, cx: &mut Context<Self>) {
        let job = finished.id;
        let outcome = match finished.outcome {
            synthesis::Outcome::Audio(bytes) => open_script::RenderOutcome::Audio(bytes),
            synthesis::Outcome::Failed(cause) => open_script::RenderOutcome::Failed(cause),
            synthesis::Outcome::Cancelled => open_script::RenderOutcome::Cancelled,
        };
        let settled = {
            let store = &self.store;
            self.open_script
                .as_mut()
                .and_then(|open| open.finish_render(store, job, outcome))
        };
        if let Some(settled) = settled {
            if let Some(cause) = settled.failure {
                log_render_failure(settled.model, &cause);
            }
            self.rebuild_script_row_sizes();
            self.notify_line_dialog(cx);
        }
        cx.notify();
    }

    /// Settles Render lines whose Model is being released, so the batch cannot hang.
    fn drop_render_model(&mut self, model: usize, cx: &mut Context<Self>) {
        let failed = self
            .open_script
            .as_mut()
            .map_or_else(Vec::new, |open| open.drop_model(model));
        if !failed.is_empty() {
            for _ in failed {
                log_render_failure(Some(model), open_script::MODEL_REMOVED_CAUSE);
            }
            self.rebuild_script_row_sizes();
        }
        self.notify_line_dialog(cx);
        cx.notify();
    }

    fn open_delete_model_dialog(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        let title = format!("Delete \"{}\"?", model.voice.name);
        let description = format!(
            "This removes {} of model files from disk. This cannot be undone.",
            models::format_mb(model.bytes())
        );
        let app = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let app = app.clone();
            alert
                .entrance(DialogEntrance::None)
                .bg(cx.theme().popover)
                .pb(px(0.))
                .title(title.clone())
                .description(description.clone())
                .footer(
                    dialog_footer(cx)
                        .child(
                            Button::new("delete-model-cancel")
                                .label("Cancel")
                                .flex_1()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("delete-model-confirm")
                                .label("Delete")
                                .danger()
                                .flex_1()
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    let _ =
                                        app.update(cx, |this, cx| this.delete_download(index, cx));
                                }),
                        ),
                )
        });
    }

    /// Whether the Editor holds an Unsaved draft.
    fn has_unsaved_draft(&self, cx: &App) -> bool {
        matches!(self.current_location(cx), Location::Editor(_))
            && (self.composer.draft.read(cx).edited(cx)
                || self
                    .line_dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.read(cx).draft_edited(cx)))
    }

    /// Opens the discard confirmation for `action` and returns true when the Editor holds an
    /// Unsaved draft; otherwise returns false and leaves `action` to the caller.
    fn prompt_discard_unsaved(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: PendingAction,
    ) -> bool {
        if !self.has_unsaved_draft(cx) {
            return false;
        }
        let app = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let app = app.clone();
            let action = action.clone();
            alert
                .entrance(DialogEntrance::None)
                .bg(cx.theme().popover)
                .pb(px(0.))
                .title("Discard unsaved changes?")
                .description("Leaving the Editor will discard the unsaved Script line.")
                .footer(
                    dialog_footer(cx)
                        .child(
                            Button::new("discard-unsaved-cancel")
                                .label("Cancel")
                                .flex_1()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("discard-unsaved-confirm")
                                .label("Discard")
                                .danger()
                                .flex_1()
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    let action = action.clone();
                                    let _ = app.update(cx, |this, cx| {
                                        this.run_pending_action(action, window, cx);
                                    });
                                }),
                        ),
                )
        });
        cx.notify();
        true
    }

    /// Drops the Editor's Unsaved draft and closes any open Line dialog after the user confirms.
    fn discard_unsaved_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.composer.draft.read(cx).edited(cx) {
            self.reset_composer(window, cx);
        }
        if self.line_dialog.take().is_some() {
            self.stop_line_playback(cx);
            window.close_dialog(cx);
        }
    }

    fn run_pending_action(
        &mut self,
        action: PendingAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PendingAction::CloseProject => self.close_project_now(window, cx),
            PendingAction::Navigate(location) => self.navigate_to_now(location, window, cx),
            PendingAction::History { index, movement } => {
                self.show_history_entry(index, movement, window, cx);
            }
            PendingAction::Exit => self.exit_now(window, cx),
            PendingAction::CloseWindow => {
                if self.save_before_close(window, cx) {
                    window.remove_window();
                }
            }
            PendingAction::StartUpdate => {
                self.discard_unsaved_draft(window, cx);
                self.start_update_download_now(cx);
            }
            PendingAction::ClearDraft => {
                self.discard_unsaved_draft(window, cx);
                self.clear_composer_now(window, cx);
            }
            PendingAction::ImportSubtitle {
                action,
                remember,
                import,
            } => {
                self.discard_unsaved_draft(window, cx);
                self.run_import_now(action, remember, import, window, cx);
            }
        }
    }

    /// Saves the Script and, once it succeeds, drops any Unsaved draft before leaving.
    fn save_for_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.save_script() {
            return false;
        }
        self.discard_unsaved_draft(window, cx);
        true
    }

    fn save_before_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let saved = self.save_for_leave(window, cx);
        if saved {
            tracing::info!(source = "app", "Bedub closing");
        }
        saved
    }

    fn exit_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompt_discard_unsaved(window, cx, PendingAction::Exit) {
            return;
        }
        self.exit_now(window, cx);
    }

    fn exit_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_for_leave(window, cx) {
            tracing::info!(source = "app", "Bedub exiting");
            cx.quit();
        } else {
            cx.notify();
        }
    }

    fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.open_dialog(cx, |dialog, _, cx| {
            dialog
                .title(format!("About {APP_NAME}"))
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .entrance(DialogEntrance::None)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .font_weight(BODY_WEIGHT)
                        .child(
                            div()
                                .id("about-logo")
                                .test_support()
                                .role(Role::Image)
                                .aria_label(format!("{APP_NAME} logo"))
                                .child(img(LOGO_PATH).size(px(64.))),
                        )
                        .child(Label::new(APP_NAME).text_base().font_weight(HEADING_WEIGHT))
                        .child(
                            Label::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                                .text_sm()
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            Label::new(ABOUT_DESCRIPTION)
                                .text_sm()
                                .text_color(cx.theme().muted_foreground),
                        ),
                )
                .footer(
                    dialog_footer(cx).mb(px(-DIALOG_PADDING)).child(
                        Button::new("about-close")
                            .label("Close")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                )
        });
    }

    /// Opens the Update dialog for the Release the update checker found.
    fn open_update_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(release) = self.update_available.clone() else {
            return;
        };
        self.update_generation += 1;
        self.update_phase = update::Phase::Ready;
        self.update_progress.store(0, Ordering::Relaxed);
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let Some(owner) = app.upgrade() else {
                return dialog;
            };
            let (phase, received) = {
                let state = owner.read(cx);
                (
                    state.update_phase.clone(),
                    state.update_progress.load(Ordering::Relaxed),
                )
            };
            let busy = phase.busy();
            let body = update_dialog_body(&release, &phase, received, cx);
            let footer = update_dialog_footer(owner, &phase, busy, cx);
            let cancel_app = app.clone();
            dialog
                .title("Update Bedub")
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .entrance(DialogEntrance::None)
                .on_cancel(move |_, _, cx| {
                    let Some(owner) = cancel_app.upgrade() else {
                        return true;
                    };
                    !owner.read(cx).update_phase.busy()
                })
                .child(body)
                .footer(footer)
        });
    }

    /// Downloads and verifies the available update, then starts the installer.
    fn start_update_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.update_phase.busy() {
            return;
        }
        if self.prompt_discard_unsaved(window, cx, PendingAction::StartUpdate) {
            return;
        }
        self.start_update_download_now(cx);
    }

    fn start_update_download_now(&mut self, cx: &mut Context<Self>) {
        let Some(release) = self.update_available.clone() else {
            return;
        };
        if self.update_phase.busy() {
            return;
        }
        self.update_generation += 1;
        let generation = self.update_generation;
        self.update_phase = update::Phase::Downloading;
        self.update_progress.store(0, Ordering::Relaxed);
        let progress = Arc::clone(&self.update_progress);
        let download = self.update_download;
        let dir = update::download_dir();
        tracing::info!(
            source = "app",
            "Downloading Bedub {} update",
            release.version
        );

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { download(&release, &dir, &progress) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.update_generation != generation {
                    return;
                }
                match result {
                    Ok(path) => {
                        this.update_phase = update::Phase::Installing;
                        cx.notify();
                        if let Err(error) = this.apply_update(&path, cx) {
                            if this.update_generation == generation {
                                this.update_phase = update::Phase::Failed(error);
                                cx.notify();
                            }
                        }
                    }
                    Err(error) => {
                        tracing::warn!(source = "app", "Update download failed: {}", error);
                        this.update_phase = update::Phase::Failed(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();

        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL_INTERVAL).await;
            let keep = this
                .update(cx, |this, cx| {
                    if this.update_generation != generation
                        || this.update_phase != update::Phase::Downloading
                    {
                        return false;
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
        cx.notify();
    }

    /// Saves the Script, starts the installer and quits so it can replace Bedub.
    fn apply_update(&mut self, installer: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        if !self.save_script() {
            let cause = self
                .error
                .clone()
                .unwrap_or_else(|| "Could not save the Script before updating.".to_owned());
            tracing::warn!(
                source = "app",
                "Could not save the Script before updating: {}",
                cause
            );
            return Err(cause);
        }
        if let Err(error) = (self.update_installer)(installer) {
            tracing::warn!(
                source = "app",
                "Could not start the update installer: {}",
                error
            );
            return Err(error);
        }
        tracing::info!(source = "app", "Starting Bedub update installer");
        (self.update_quit)(cx);
        Ok(())
    }

    /// Returns whether the Script made it to disk, so Exit can refuse to quit.
    fn save_script(&mut self) -> bool {
        let Some(project_id) = self
            .open_script
            .as_ref()
            .map(|open| open.project().id.clone())
        else {
            return true;
        };
        let _span = tracing::info_span!("project.save", project = %project_id).entered();
        let result = {
            let store = &self.store;
            self.open_script
                .as_mut()
                .expect("the open Script")
                .save(store)
        };
        match result {
            Ok(()) => {
                self.reload();
                self.error = None;
                true
            }
            Err(e) => {
                tracing::error!(source = "project", project = %project_id, "{}", e);
                self.error = Some(e);
                false
            }
        }
    }

    /// The Voices that can speak now: only a downloaded Model's Voice.
    pub(crate) fn downloaded_voice_names(&self) -> Vec<&'static str> {
        models::CATALOGUE
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                self.downloads
                    .snapshots()
                    .get(*index)
                    .is_some_and(|download| download.state == DownloadState::Downloaded)
            })
            .map(|(_, model)| model.voice.name)
            .collect()
    }

    /// Puts the form back in add mode, with the next line's defaults.
    fn reset_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let script = self
            .open_script
            .as_ref()
            .map(|open| open.script().to_vec())
            .unwrap_or_default();
        let defaults =
            script::line_defaults(&script, self.downloaded_voice_names().first().copied());
        self.composer.editing = None;
        self.composer.error = None;
        self.composer.draft.update(cx, |draft, cx| {
            draft.set_fields(
                defaults.start_ms,
                defaults.end_ms,
                "",
                defaults.voice,
                window,
                cx,
            )
        });
    }

    /// Loads a Script line into the composer so Enter updates it in place.
    fn edit_line(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.render_active() {
            return;
        }
        let Some(line) = self
            .open_script
            .as_ref()
            .and_then(|open| open.script().get(index))
            .cloned()
        else {
            return;
        };
        self.composer.editing = Some(index);
        self.composer.error = None;
        self.composer
            .draft
            .update(cx, |draft, cx| draft.load_line(&line, window, cx));
        window.focus(&self.composer.draft.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    fn clear_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_script.is_none() {
            return;
        }
        if self.prompt_discard_unsaved(window, cx, PendingAction::ClearDraft) {
            return;
        }
        self.clear_composer_now(window, cx);
    }

    fn clear_composer_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_composer(window, cx);
        window.focus(&self.composer.draft.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    /// Adds the form's line to the bottom, or updates the line it was loaded from.
    fn submit_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_script.is_none() || self.render_active() {
            return;
        }
        let line = match self.composer.draft.read(cx).line(cx) {
            Ok(line) => line,
            Err(message) => {
                self.composer.error = Some(message);
                cx.notify();
                return;
            }
        };
        let editing = self.composer.editing.filter(|&index| {
            self.open_script
                .as_ref()
                .is_some_and(|open| index < open.script().len())
        });
        let result = {
            let store = &self.store;
            let open = self.open_script.as_mut().expect("the open Script");
            match editing {
                Some(index) => open
                    .update_line(store, index, line)
                    .map(|audio_changed| (index, audio_changed)),
                None => open.add_line(store, line).map(|index| (index, true)),
            }
        };
        let (index, audio_changed) = match result {
            Ok(updated) => updated,
            Err(cause) => {
                self.composer.error = Some(cause);
                cx.notify();
                return;
            }
        };
        if audio_changed {
            self.stop_playback_if_line(index, cx);
        }
        if editing.is_none() {
            // Only a new line moves the list; an update keeps the reader's place.
            self.editor_scroll.scroll_to_bottom();
        }
        self.rebuild_script_row_sizes();
        self.save_after_change();
        self.reset_composer(window, cx);
        window.focus(&self.composer.draft.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    fn delete_line(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.render_active() {
            return;
        }
        let Some(open) = self.open_script.as_ref() else {
            return;
        };
        if index >= open.script().len() {
            return;
        }
        let result = {
            let store = &self.store;
            self.open_script
                .as_mut()
                .expect("the open Script")
                .delete_line(store, index)
        };
        if let Err(cause) = result {
            tracing::error!(source = "synthesis", "{}", cause);
            self.error = Some(cause);
            cx.notify();
            return;
        }
        self.stop_line_playback(cx);
        self.rebuild_script_row_sizes();
        self.render_export.reset();
        self.save_after_change();
        match self.composer.editing {
            Some(editing) if editing == index => {
                self.reset_composer(window, cx);
                window.focus(&self.composer.draft.read(cx).focus_handle(cx), cx);
            }
            Some(editing) if editing > index => self.composer.editing = Some(editing - 1),
            _ => {}
        }
        cx.notify();
    }

    /// Writes a committed change now, unless Auto-save is off; navigation and close always do.
    fn save_after_change(&mut self) {
        if self.settings.auto_save {
            self.save_script();
        }
    }

    fn open_edit_dialog(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.projects.iter().find(|p| p.id == id) else {
            return;
        };
        let name = project.name.clone();
        let app = cx.entity().downgrade();
        let view = cx.new(|cx| EditProject::new(app, id.to_owned(), name, window, cx));
        let actions = cx.new(|cx| EditProjectActions::new(view.clone(), cx));
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .title("Edit Project")
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .entrance(DialogEntrance::None)
                .child(view.clone())
                .footer(actions.clone())
        });
    }

    fn rename_project(
        &mut self,
        id: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.store.rename(id, name)?;
        self.error = None;
        self.reload();
        cx.notify();
        Ok(())
    }

    fn open_delete_dialog(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.projects.iter().find(|p| p.id == id) else {
            return;
        };
        let name = project.name.clone();
        let app = cx.entity().downgrade();
        let id = id.to_owned();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let app = app.clone();
            let id = id.clone();
            alert
                .entrance(DialogEntrance::None)
                .bg(cx.theme().popover)
                // The footer band owns the bottom edge; the surface's own
                // bottom padding would clip it.
                .pb(px(0.))
                .title(format!("Delete \"{name}\"?"))
                .description(
                    "This permanently deletes the project and its files. This cannot be undone.",
                )
                // Full-width actions side by side, per DESIGN_STANDARDS.
                .footer(
                    dialog_footer(cx)
                        .child(
                            Button::new("delete-cancel")
                                .label("Cancel")
                                .flex_1()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("delete-confirm")
                                .label("Delete")
                                .danger()
                                .flex_1()
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    let id = id.clone();
                                    let _ = app.update(cx, |this, cx| this.delete_project(&id, cx));
                                }),
                        ),
                )
        });
    }

    fn delete_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let _span = tracing::info_span!("project.delete", project = %id).entered();
        match self.store.delete(id) {
            Ok(()) => {
                tracing::info!(source = "project", project = %id, "Deleted project");
                self.error = None;
            }
            Err(e) => {
                tracing::error!(source = "project", project = %id, "{}", e);
                self.error = Some(e);
            }
        }
        self.reload();
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.blur_search(window, cx);
        }
    }

    /// Escape leaves the Settings or Logs page; dialogs render outside this tree
    /// and handle their own.
    fn on_root_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "escape" {
            return;
        }
        if self.settings_open || self.logs_page.read(cx).is_open() || self.changelog_open {
            self.dismiss_page(window, cx);
        } else if self.open_script.is_some() {
            self.clear_composer(window, cx);
        }
    }

    fn blur_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.read(cx).focus_handle(cx).is_focused(window) {
            window.blur(cx);
        }
    }

    fn sort_group(&self, cx: &mut Context<Self>) -> ButtonGroup {
        let app = cx.entity();
        let button = |label: &'static str, sort: Sort| {
            let app = app.clone();
            Button::new(label)
                .label(label)
                .ghost()
                .selected(self.sort == sort)
                .on_click(move |_, _, cx| {
                    app.update(cx, |this, cx| {
                        this.sort = sort;
                        cx.notify();
                    });
                })
        };
        // Unpadded so the group is exactly as tall as its Medium buttons, like inputs.
        ButtonGroup::new("sort")
            .bg(cx.theme().muted)
            .rounded(cx.theme().radius)
            .child(button("Last modified", Sort::Modified))
            .child(button("Name A\u{2013}Z", Sort::Name))
    }

    fn card(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.entity();
        let id = project.id.clone();

        let title = Label::new(project.name.clone())
            .id(ElementId::Name(format!("name-{id}").into()))
            .text_base()
            .font_weight(HEADING_WEIGHT)
            .whitespace_nowrap()
            .overflow_hidden()
            .into_any_element();

        let footer = Label::new(format!("Updated {}", ago(project.updated_at)))
            .id(ElementId::Name(format!("updated-{id}").into()))
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .into_any_element();

        let menu_app = app.clone();
        let menu_id = id.clone();
        let open = {
            let app = cx.entity();
            let id = id.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let id = id.clone();
                app.update(cx, |this, cx| this.open_project(&id, window, cx));
            }
        };

        div()
            .id(ElementId::Name(format!("card-{id}").into()))
            .flex()
            .flex_col()
            .justify_between()
            .gap_2()
            .w_full()
            .min_h(px(110.))
            .p_3()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted)
            .border_1()
            .border_color(cx.theme().border)
            .cursor_pointer()
            .hover({
                let hover = cx.theme().accent;
                move |style| style.bg(hover)
            })
            .on_click(open)
            .context_menu(move |menu, _, _| {
                let menu = menu.min_w(px(200.));
                let rename_app = menu_app.clone();
                let rename_id = menu_id.clone();
                let delete_app = menu_app.clone();
                let delete_id = menu_id.clone();
                menu.item(PopupMenuItem::new("Edit").on_click(move |_, window, cx| {
                    let id = rename_id.clone();
                    rename_app.update(cx, |this, cx| this.open_edit_dialog(&id, window, cx));
                }))
                .separator()
                .item(
                    PopupMenuItem::new("Delete")
                        .danger()
                        .on_click(move |_, window, cx| {
                            let id = delete_id.clone();
                            delete_app
                                .update(cx, |this, cx| this.open_delete_dialog(&id, window, cx));
                        }),
                )
            })
            .child(title)
            .child(footer)
            .into_any_element()
    }

    fn browser(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.entity();
        let query = self.search.read(cx).value().to_string();
        let visible = visible_projects(&self.projects, &query, self.sort);
        let width = window.viewport_size().width.as_f32();
        let cols = grid_cols(width, CARD_MIN_WIDTH, GRID_MAX_COLS);
        let empty = if self.projects.is_empty() {
            "No projects yet. Create one."
        } else {
            "No projects match your search."
        };

        let create = Button::new("create")
            .primary()
            .icon(IconName::Plus)
            .label("New Project")
            .on_click(move |_, window, cx| {
                app.update(cx, |this, cx| this.open_new_project(window, cx));
            });

        let header = page_header(cx)
            .id("browser-header")
            .child(page_identity(
                cx,
                "Projects",
                Some(self.projects.len().to_string()),
            ))
            .child(
                page_search(
                    Input::new(&self.search)
                        .id("search")
                        .bg(cx.theme().muted)
                        .prefix(
                            Icon::new(IconName::Search).text_color(cx.theme().muted_foreground),
                        ),
                )
                // The dialog overlays the Browser, so only blur our own field.
                .on_mouse_down_out(cx.listener(|this, _, window, cx| this.blur_search(window, cx))),
            )
            .child(page_controls([
                self.sort_group(cx).into_any_element(),
                create.into_any_element(),
            ]));

        let mut grid = div().grid().grid_cols(cols).gap_4();
        if visible.is_empty() {
            grid = grid.child(
                Label::new(empty)
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            );
        } else {
            for project in visible {
                grid = grid.child(self.card(project, cx));
            }
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .font_weight(BODY_WEIGHT)
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key))
            .child(header)
            .when_some(self.error.clone(), |this, error| {
                this.child(page_error(cx, error))
            })
            .child(
                div()
                    .id("grid")
                    .flex_1()
                    .min_h(px(0.))
                    .p_6()
                    .overflow_y_scroll()
                    .child(grid),
            )
            .into_any_element()
    }

    /// The Model catalogue grid, sized to the width actually available to its cards.
    fn model_grid(&self, available_width: f32, cx: &mut Context<Self>) -> AnyElement {
        let cols = grid_cols(available_width, MODEL_CARD_MIN_WIDTH, MODEL_GRID_MAX_COLS);

        let mut grid = div().grid().grid_cols(cols).items_start().gap_4();
        for (index, model) in models::CATALOGUE.iter().enumerate() {
            grid = grid.child(self.model_card(index, model, cx));
        }
        grid.into_any_element()
    }

    /// The Settings screen: section sidebar beside the selected section's content.
    fn settings_page(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let section = self.settings_section;
        let content = if section == SettingsSection::Models {
            // The catalogue sits beside the sidebar, so it only gets what is left.
            let width = window.viewport_size().width.as_f32() - SETTINGS_SIDEBAR_WIDTH;
            self.model_grid(width, cx)
        } else {
            self.settings_form(section, cx)
        };

        let header =
            page_header(cx)
                .id("settings-header")
                .child(page_identity(cx, section.label(), None));

        div()
            .flex()
            .size_full()
            .font_weight(BODY_WEIGHT)
            .overflow_hidden()
            .track_focus(&self.settings_focus)
            // Keep focus inside the page so Escape reaches its key handler.
            .on_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                this.settings_focus.focus(window, cx);
            }))
            .child(self.settings_sidebar(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .child(header)
                    .child(
                        div()
                            .id("settings-content")
                            .flex_1()
                            .min_h(px(0.))
                            .p_6()
                            .overflow_y_scroll()
                            .child(content),
                    ),
            )
            .into_any_element()
    }

    fn settings_form(&self, section: SettingsSection, cx: &mut Context<Self>) -> AnyElement {
        let rows = match section {
            SettingsSection::General => {
                vec![self.default_sort_row(cx), self.navigation_mode_row(cx)]
            }
            SettingsSection::Editor => vec![
                self.auto_save_row(cx),
                self.time_field_drag_speed_row(cx),
                self.subtitle_import_row(cx),
            ],
            SettingsSection::Downloads => vec![self.resume_downloads_row(cx)],
            SettingsSection::Advanced => vec![self.data_folder_row(cx)],
            SettingsSection::Models => Vec::new(),
        };

        let mut form = Form::horizontal().label_width(px(360.));
        for (index, row) in rows.into_iter().enumerate() {
            if index > 0 {
                form = form.child(
                    Field::new().label_indent(false).child(
                        div()
                            .id(ElementId::Name(format!("settings-divider-{index}").into()))
                            .test_support()
                            .w_full()
                            .py_2()
                            .child(Separator::horizontal().h(px(1.))),
                    ),
                );
            }
            form = form.child(row);
        }

        div()
            .id("settings-card")
            .test_support()
            .w_full()
            .p_4()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted)
            .border_1()
            .border_color(cx.theme().border)
            .child(form)
            .into_any_element()
    }

    fn choice_row<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        title: &'static str,
        description: &'static str,
        current: T,
        options: Vec<(&'static str, &'static str, T)>,
        select: fn(&mut Self, T, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Field {
        let app = cx.entity();
        let buttons = options.into_iter().map(|(button_id, label, value)| {
            let app = app.clone();
            Button::new(button_id)
                .label(label)
                .ghost()
                .selected(current == value)
                .on_click(move |_, _, cx| {
                    app.update(cx, |this, cx| select(this, value, cx));
                })
        });
        setting_row(
            title,
            description,
            ButtonGroup::new(id)
                .bg(cx.theme().muted)
                .rounded(cx.theme().radius)
                .children(buttons)
                .into_any_element(),
        )
    }

    fn default_sort_row(&self, cx: &mut Context<Self>) -> Field {
        self.choice_row(
            "settings-sort",
            "Default sort",
            "The order the Project Browser opens in.",
            self.settings.sort,
            vec![
                ("settings-sort-modified", "Last modified", Sort::Modified),
                ("settings-sort-name", "Name A\u{2013}Z", Sort::Name),
            ],
            Self::set_default_sort,
            cx,
        )
    }

    fn navigation_mode_row(&self, cx: &mut Context<Self>) -> Field {
        self.choice_row(
            "settings-navigation",
            "Back and Forward",
            "What the title bar buttons, Alt+Left/Right and mouse Back/Forward do. History walks every screen; Project Browser returns Back to the Project Browser and Forward to the last screen.",
            self.settings.navigation_mode,
            vec![
                (
                    "settings-navigation-history",
                    "History",
                    settings::NavigationMode::History,
                ),
                (
                    "settings-navigation-project-browser",
                    "Project Browser",
                    settings::NavigationMode::ProjectBrowser,
                ),
            ],
            Self::set_navigation_mode,
            cx,
        )
    }

    fn subtitle_import_row(&self, cx: &mut Context<Self>) -> Field {
        self.choice_row(
            "settings-subtitle-import",
            "Subtitle import",
            "What importing a subtitle does when the Script already has lines.",
            self.settings.subtitle_import,
            vec![
                ("settings-import-ask", "Ask", settings::SubtitleImport::Ask),
                (
                    "settings-import-new-project",
                    "New Project",
                    settings::SubtitleImport::NewProject,
                ),
                (
                    "settings-import-replace",
                    "Replace",
                    settings::SubtitleImport::Replace,
                ),
            ],
            Self::set_subtitle_import,
            cx,
        )
    }

    fn auto_save_row(&self, cx: &mut Context<Self>) -> Field {
        self.switch_row(
            "settings-auto-save",
            "Auto-save",
            "Save after adding, updating or deleting a line. Closing, navigation and exit always save.",
            self.settings.auto_save,
            Self::set_auto_save,
            cx,
        )
    }

    fn time_field_drag_speed_row(&self, cx: &mut Context<Self>) -> Field {
        let active = settings::drag_speed_stop(self.settings.time_field_drag_speed);
        let last = (settings::DRAG_SPEEDS.len() - 1) as f32;
        let mut ticks = div().relative().w_full().h(px(4.));
        let mut labels = div().relative().w_full().h(px(16.));
        for (index, speed) in settings::DRAG_SPEEDS.iter().enumerate() {
            let fraction = index as f32 / last;
            let color = if index == active {
                cx.theme().foreground
            } else {
                cx.theme().muted_foreground
            };
            ticks = ticks.child(
                div()
                    .id(ElementId::Name(
                        format!("settings-time-drag-speed-tick-{index}").into(),
                    ))
                    .test_support()
                    .absolute()
                    .left(relative(fraction))
                    .ml(-px(0.5))
                    .top(px(0.))
                    .w(px(1.))
                    .h(px(4.))
                    .bg(color),
            );
            labels = labels.child(
                div()
                    .absolute()
                    .left(relative(fraction))
                    .ml(-px(24.))
                    .top(px(0.))
                    .w(px(48.))
                    .flex()
                    .justify_center()
                    .child(
                        Label::new(time_input::drag_speed_label(*speed))
                            .text_xs()
                            .font_family(STATUS_FONT)
                            .text_color(color),
                    ),
            );
        }
        setting_row(
            "Time field drag speed",
            "How fast dragging a Start/End time segment changes its value.",
            div()
                .flex()
                .flex_col()
                .w_full()
                .px(px(16.))
                .child(
                    div()
                        .id("settings-time-drag-speed")
                        .test_support()
                        .w_full()
                        .child(
                            Slider::new(&self.settings_drag_speed)
                                .accessibility_label("Time field drag speed"),
                        ),
                )
                .child(ticks)
                .child(labels)
                .into_any_element(),
        )
    }

    fn resume_downloads_row(&self, cx: &mut Context<Self>) -> Field {
        self.switch_row(
            "settings-resume-downloads",
            "Resume at startup",
            "Continue partial Model downloads when Bedub opens.",
            self.settings.resume_downloads,
            Self::set_resume_downloads,
            cx,
        )
    }

    fn switch_row(
        &self,
        id: &'static str,
        title: &'static str,
        description: &'static str,
        checked: bool,
        set: fn(&mut Self, bool, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Field {
        let app = cx.entity();
        setting_row(
            title,
            description,
            Switch::new(id)
                .checked(checked)
                .color(try_parse_color("indigo-500").expect("indigo-500 is a kit colour"))
                .on_click(move |checked, _, cx| {
                    let checked = *checked;
                    app.update(cx, |this, cx| set(this, checked, cx));
                })
                .into_any_element(),
        )
    }

    fn data_folder_row(&self, cx: &mut Context<Self>) -> Field {
        setting_row(
            "Data folder",
            "Projects, Models, logs and finished audio live here.",
            div()
                .flex()
                .items_center()
                .gap_3()
                .w_full()
                .child(
                    div().flex_1().min_w(px(0.)).child(
                        Label::new(app_data_dir().display().to_string())
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .whitespace_nowrap()
                            .overflow_hidden(),
                    ),
                )
                .child(
                    Button::new("settings-open-data")
                        .label("Open folder")
                        .on_click(|_, _, _| {
                            if let Err(error) = logging::open_folder(&app_data_dir()) {
                                tracing::warn!(
                                    source = "app",
                                    "Could not open the data folder: {}",
                                    error
                                );
                            }
                        }),
                )
                .into_any_element(),
        )
    }

    fn settings_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.entity();
        let mut menu = SidebarMenu::new();
        for section in SettingsSection::ALL {
            let app = app.clone();
            menu = menu.child(
                SidebarMenuItem::new(section.label())
                    .icon(section.icon())
                    .active(section == self.settings_section)
                    .on_click(move |_, window, cx| {
                        app.update(cx, |this, cx| {
                            if this.settings_section != section {
                                this.settings_section = section;
                                cx.notify();
                            }
                            this.settings_focus.focus(window, cx);
                        });
                    }),
            );
        }

        Sidebar::new("settings-sidebar")
            .collapsible(false)
            .w(px(SETTINGS_SIDEBAR_WIDTH))
            .child(menu)
            .into_any_element()
    }

    /// The Changelog page: the bundled release history from Help > Changelog.
    fn changelog_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let header = page_header(cx)
            .id("changelog-header")
            .child(page_identity(cx, "Changelog", None))
            .child(div().flex_1());

        let body = div()
            .id("changelog-content")
            .test_support()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p_4()
            .child(
                div()
                    .w_full()
                    .max_w(px(720.))
                    .child(changelog::render_blocks(changelog::bundled(), cx)),
            );

        div()
            .flex()
            .flex_col()
            .size_full()
            .font_weight(BODY_WEIGHT)
            .overflow_hidden()
            .track_focus(&self.changelog_focus)
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn open_model_info_dialog(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        let title = model.voice.name.to_owned();
        let rows = [
            ("Repository", model.repo.to_owned()),
            ("Upstream", model.upstream.to_owned()),
            ("Size", models::format_mb(model.bytes())),
            (
                "Gender",
                if model.voice.female { "Female" } else { "Male" }.to_owned(),
            ),
            ("Language", models::LANGUAGE.to_owned()),
            ("Architecture", models::ARCHITECTURE.to_owned()),
            ("Licence", models::LICENCE.to_owned()),
        ];

        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .title(title.clone())
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .entrance(DialogEntrance::None)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .font_weight(BODY_WEIGHT)
                        .children(rows.iter().map(|(label, value)| info_row(label, value, cx))),
                )
                .footer(
                    dialog_footer(cx).mb(px(-DIALOG_PADDING)).child(
                        Button::new("model-info-close")
                            .label("Close")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                )
        });
    }

    fn open_download_error_dialog(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        let title = format!("Downloading {} failed", model.voice.name);
        let cause = self.downloads[index]
            .error
            .clone()
            .unwrap_or_else(|| "The download failed for an unknown reason.".to_owned());
        open_cause_dialog(title, None, cause, "download-error-close", window, cx);
    }

    fn model_card(
        &self,
        index: usize,
        model: &models::Model,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tags = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(tag(if model.voice.female { "Female" } else { "Male" }))
            .child(tag(models::LANGUAGE))
            .child(tag(models::ARCHITECTURE))
            .child(tag(models::LICENCE));

        div()
            .flex()
            .flex_col()
            .justify_between()
            .gap_3()
            .w_full()
            .p_4()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.))
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(color_dot(
                                        ElementId::Name(format!("model-card-{index}-dot").into()),
                                        model_color(model),
                                    ))
                                    .child(
                                        Label::new(model.voice.name)
                                            .text_base()
                                            .font_weight(HEADING_WEIGHT),
                                    ),
                            )
                            .child(
                                Label::new(model.repo)
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .whitespace_nowrap()
                                    .overflow_hidden(),
                            ),
                    )
                    .child(tags),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(self.model_actions(index, model, cx)),
            )
            .into_any_element()
    }

    fn model_actions(
        &self,
        index: usize,
        model: &models::Model,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = cx.entity();
        let download = self.downloads[index].clone();
        let state = download.state;
        let test_voice_enabled = (state == DownloadState::Downloaded)
            .then(|| can_test_voice(self.synthesis.snapshots()[index].state));
        let id = |suffix: &str| ElementId::Name(format!("{suffix}-{index}").into());

        let action = match state {
            DownloadState::NotDownloaded => {
                let app = app.clone();
                Button::new(id("download"))
                    .primary()
                    .icon(IconName::ArrowDown)
                    .label("Download")
                    .on_click(move |_, _, cx| {
                        app.update(cx, |this, cx| this.start_download(index, cx));
                    })
            }
            DownloadState::Downloading => {
                let app = app.clone();
                Button::new(id("pause"))
                    .primary()
                    .icon(
                        ProgressCircle::new(id("download-progress"))
                            .value(download.percent(model.bytes()))
                            .color(cx.theme().primary_foreground),
                    )
                    .label("Pause")
                    .on_click(move |_, _, cx| {
                        app.update(cx, |this, cx| this.pause_download(index, cx));
                    })
            }
            DownloadState::Paused => {
                let app = app.clone();
                Button::new(id("resume"))
                    .primary()
                    .icon(
                        ProgressCircle::new(id("download-progress"))
                            .value(download.percent(model.bytes()))
                            .color(cx.theme().primary_foreground),
                    )
                    .label("Resume")
                    .on_click(move |_, _, cx| {
                        app.update(cx, |this, cx| this.resume_download(index, cx));
                    })
            }
            DownloadState::Downloaded => Button::new(id("downloaded"))
                .primary()
                .icon(IconName::CircleCheck)
                .label("Downloaded")
                .disabled(true),
            DownloadState::Failed => {
                let app = app.clone();
                Button::new(id("retry"))
                    .primary()
                    .icon(IconName::RefreshCw)
                    .label("Retry")
                    .on_click(move |_, _, cx| {
                        app.update(cx, |this, cx| this.retry_download(index, cx));
                    })
            }
            DownloadState::Removing => Button::new(id("removing"))
                .primary()
                .icon(IconName::LoaderCircle)
                .label(REMOVING_LABEL)
                .disabled(true),
        };

        let mut row = div().flex().items_center().gap_2();
        if state == DownloadState::Failed {
            let error_app = app.clone();
            row = row.child(
                Button::new(id("error-info"))
                    .ghost()
                    .icon(IconName::TriangleAlert)
                    .text_color(cx.theme().danger)
                    .tooltip("Error info")
                    .accessibility_label("Error info")
                    .on_click(move |_, window, cx| {
                        error_app.update(cx, |this, cx| {
                            this.open_download_error_dialog(index, window, cx)
                        });
                    }),
            );
        }

        row.child(
            DropdownButton::new(id("model-actions"))
                .button(action)
                .menu_accessibility_label("Model options")
                .dropdown_menu(move |menu, _, _| {
                    let info_app = app.clone();
                    let mut menu = menu.min_w(px(ACTION_MENU_WIDTH)).item(
                        PopupMenuItem::new("Model Info").on_click(move |_, window, cx| {
                            info_app.update(cx, |this, cx| {
                                this.open_model_info_dialog(index, window, cx)
                            });
                        }),
                    );

                    if state == DownloadState::Downloaded {
                        let test_app = app.clone();
                        menu = menu.item(
                            PopupMenuItem::new("Test voice")
                                .disabled(!test_voice_enabled.unwrap_or(false))
                                .on_click(move |_, window, cx| {
                                    test_app.update(cx, |this, cx| {
                                        this.open_test_voice_dialog(index, window, cx)
                                    });
                                }),
                        );
                    }

                    if state.can_cancel() {
                        let cancel_app = app.clone();
                        menu = menu.separator().item(PopupMenuItem::new("Cancel").on_click(
                            move |_, window, cx| {
                                cancel_app.update(cx, |this, cx| {
                                    this.open_cancel_download_dialog(index, window, cx)
                                });
                            },
                        ));
                    } else if state == DownloadState::Downloaded {
                        let delete_app = app.clone();
                        menu =
                            menu.separator()
                                .item(PopupMenuItem::new("Delete").danger().on_click(
                                    move |_, window, cx| {
                                        delete_app.update(cx, |this, cx| {
                                            this.open_delete_model_dialog(index, window, cx)
                                        });
                                    },
                                ));
                    }

                    menu
                }),
        )
        .into_any_element()
    }

    /// The title bar's update trigger: shown while a newer Release is available,
    /// immediately before the downloads trigger and the window controls.
    fn update_button(&self, controls_enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        if self.update_available.is_none() {
            return div().into_any_element();
        }
        let button = Button::new("update-available")
            .ghost()
            .small()
            .size(TITLE_BAR_HEIGHT)
            .rounded(ButtonRounded::None)
            .occlude()
            .icon(Icon::new(IconName::RefreshCw).text_color(cx.theme().info))
            .tooltip("Update available")
            .accessibility_label("Update available");
        if controls_enabled {
            button
                .on_click(cx.listener(|this, _, window, cx| this.open_update_dialog(window, cx)))
                .into_any_element()
        } else {
            button.into_any_element()
        }
    }

    /// The title bar's downloads trigger: a window-control-sized button whose icon
    /// colour reports the queue state, plus the queue popover. Hidden while nothing
    /// is downloading, paused or failed.
    fn downloads_button(&self, controls_enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        if !has_unfinished_downloads(self.downloads.snapshots()) {
            return div().into_any_element();
        }
        let color = match queue_tone(self.downloads.snapshots()) {
            QueueTone::Failed => cx.theme().danger,
            QueueTone::Downloading => cx.theme().info,
            QueueTone::Paused => cx.theme().warning,
        };
        let trigger = Button::new("downloads")
            .ghost()
            .small()
            .size(TITLE_BAR_HEIGHT)
            .rounded(ButtonRounded::None)
            .icon(Icon::new(IconName::ArrowDown).text_color(color))
            .tooltip("Downloads")
            .accessibility_label("Downloads");
        if !controls_enabled {
            return trigger.into_any_element();
        }

        // Occlude the wrapper, not the trigger: the popover listens for the press on
        // its own wrapper, and blocking that would keep the queue from opening.
        div()
            .occlude()
            .child(
                Popover::new("downloads-popover")
                    .anchor(Anchor::TopRight)
                    .w(px(QUEUE_WIDTH))
                    .trigger(trigger)
                    .child(self.download_queue(cx)),
            )
            .into_any_element()
    }

    fn download_queue(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut queue = div().flex().flex_col().gap_3().w_full().child(
            Label::new("Downloads")
                .text_base()
                .font_weight(HEADING_WEIGHT),
        );

        let app = cx.entity();
        let mut first = true;
        for (index, (model, download)) in models::CATALOGUE
            .iter()
            .zip(self.downloads.snapshots().iter())
            .enumerate()
        {
            if matches!(
                download.state,
                DownloadState::NotDownloaded | DownloadState::Downloaded
            ) {
                continue;
            }
            if !first {
                queue = queue.child(Separator::horizontal());
            }
            first = false;

            let mut bar = Progress::new(ElementId::Name(format!("queue-progress-{index}").into()))
                .value(download.percent(model.bytes()));
            match download.state {
                DownloadState::Failed => bar = bar.color(cx.theme().danger),
                DownloadState::Paused => bar = bar.color(cx.theme().warning),
                _ => {}
            }

            let mut actions = div().flex().items_center().gap_1();
            for &action in queue_actions(download.state) {
                let app = app.clone();
                let button = Button::new(ElementId::Name(
                    format!("queue-{}-{index}", action.label().to_lowercase()).into(),
                ))
                .ghost()
                .small()
                .icon(action.icon())
                .tooltip(action.label())
                .accessibility_label(action.label())
                .on_click(move |_, window, cx| {
                    app.update(cx, |this, cx| match action {
                        QueueAction::Pause => this.pause_download(index, cx),
                        QueueAction::Resume => this.resume_download(index, cx),
                        QueueAction::Retry => this.retry_download(index, cx),
                        QueueAction::Cancel => this.open_cancel_download_dialog(index, window, cx),
                    });
                });
                actions = actions.child(button);
            }

            let status_line = div()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .child(
                    div().flex_1().min_w(px(0.)).child(
                        Label::new(format!(
                            "{} of {}",
                            models::format_mb(download.bytes),
                            models::format_mb(model.bytes())
                        ))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                    ),
                )
                .child(
                    Label::new(format!("{:.0}%", download.percent(model.bytes())))
                        .text_xs()
                        .font_family(STATUS_FONT)
                        .text_color(cx.theme().muted_foreground),
                );

            let mut row = div().flex().flex_col().gap_1().w_full().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .child(
                        div().flex_1().min_w(px(0.)).child(
                            Label::new(model.voice.name)
                                .text_sm()
                                .font_weight(HEADING_WEIGHT)
                                .text_color(cx.theme().foreground),
                        ),
                    )
                    .child(actions),
            );
            row = if download.state == DownloadState::Removing {
                row.child(
                    Label::new(REMOVING_LABEL)
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                )
            } else {
                row.child(bar).child(status_line)
            };
            queue = queue.child(row);
        }

        queue.into_any_element()
    }

    fn open_line_dialog(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.line_dialog.is_some() {
            return;
        }
        let Some(open) = self.open_script.as_ref() else {
            return;
        };
        let Some(line) = open.script().get(index).cloned() else {
            return;
        };
        let total = open.script().len();
        let app = cx.entity().downgrade();
        let player = self.line_player.clone();
        let drag_speed = self.settings.time_field_drag_speed;
        let view = cx.new(|cx| {
            line_dialog::LineDialog::new(app, player, index, &line, drag_speed, window, cx)
        });
        let actions = cx.new(|cx| line_dialog::LineDialogActions::new(view.clone(), cx));
        let focus = view.read(cx).focus_handle(cx);
        self.line_dialog = Some(view.clone());
        let close_view = view.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let close_view = close_view.clone();
            dialog
                .title(format!("Line {} of {}", index + 1, total))
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .entrance(DialogEntrance::None)
                .on_cancel(move |_, _, cx| {
                    close_view.update(cx, |view, cx| view.dismiss(cx));
                    true
                })
                .child(view.clone())
                .footer(actions.clone())
        });
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
    }

    pub(crate) fn clear_line_dialog(&mut self, cx: &mut Context<Self>) {
        self.line_dialog = None;
        cx.notify();
    }

    /// Renders one line for the Line dialog, committing an edited draft first.
    pub(crate) fn render_line_from_dialog(
        &mut self,
        index: usize,
        draft: Option<ScriptLine>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.render_active() {
            return Err("Wait for the render to finish".to_owned());
        }
        if let Some(line) = draft {
            self.update_line_from_dialog(index, line, cx)?;
        }
        self.start_render_line(index, cx);
        Ok(())
    }

    /// Commits an edit made in the Line dialog, invalidating audio only when text or Voice changed.
    pub(crate) fn update_line_from_dialog(
        &mut self,
        index: usize,
        line: ScriptLine,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let audio_changed = {
            let store = &self.store;
            let Some(open) = self.open_script.as_mut() else {
                return Err("The Project is no longer open.".to_owned());
            };
            open.update_line(store, index, line)?
        };
        if audio_changed {
            self.stop_playback_if_line(index, cx);
        }
        self.rebuild_script_row_sizes();
        self.save_after_change();
        Ok(())
    }

    /// Whether a Script line's rendered audio overruns its timeframe, including
    /// an unsaved draft timeframe while its Line dialog is open.
    pub(crate) fn overrun_warning(&self, index: usize, cx: &App) -> bool {
        let draft = self.line_dialog.as_ref().and_then(|dialog| {
            let dialog = dialog.read(cx);
            dialog.edits_line(index).then(|| dialog.draft_timeframe(cx))
        });
        self.open_script
            .as_ref()
            .is_some_and(|open| open.overrun(index, draft))
    }

    /// The Line dialog's current audio, or `None` when the line is gone.
    /// `draft_voice` lets the render action reflect an unsaved Voice choice.
    pub(crate) fn line_dialog_snapshot(
        &self,
        index: usize,
        draft_voice: Option<&str>,
    ) -> Option<LineDialogSnapshot> {
        let open = self.open_script.as_ref()?;
        open.script().get(index)?;
        let downloaded = self.downloaded_voice_names();
        Some(LineDialogSnapshot {
            audio: open.rendered_audio(index).cloned(),
            pending: self.line_pending(index),
            read_only: self.render_active(),
            render_action: self.render_line_action(index, draft_voice, &downloaded),
        })
    }

    /// The Editor Page header's Render / Force re-render or Cancel action.
    fn render_button(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.render_active() {
            return Button::new("render-cancel")
                .label("Cancel")
                .tooltip("Cancel the render")
                .accessibility_label("Cancel the render")
                .on_click(cx.listener(|this, _, _, cx| this.cancel_render(cx)))
                .into_any_element();
        }
        let state = self.render_menu_state();
        let force_disabled = !state.can_force_rerender();
        let render_disabled = !state.can_render();
        let tooltip = if !state.has_lines {
            "Add a line to render"
        } else if !state.has_renderable_line {
            "No lines have a usable Voice"
        } else if !state.has_missing {
            "All lines with a usable Voice are rendered"
        } else {
            "Render lines without audio"
        };
        let app = cx.entity();
        div()
            .flex()
            .flex_none()
            .items_center()
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, _| {
                this.render_menu = this.render_menu_state();
            }))
            .child(
                DropdownButton::new("render-actions")
                    .disabled(force_disabled)
                    .menu_accessibility_label("Render options")
                    .button(
                        Button::new("render")
                            .label("Render")
                            .tooltip(tooltip)
                            .accessibility_label("Render")
                            .disabled(render_disabled)
                            .on_click(cx.listener(|this, _, _, cx| this.start_render(false, cx))),
                    )
                    .dropdown_menu(move |menu, _, cx| {
                        let state = app.read_with(cx, |app, _| app.render_menu);
                        let force_app = app.clone();
                        menu.min_w(px(ACTION_MENU_WIDTH)).item(
                            PopupMenuItem::new("Force re-render")
                                .disabled(!state.can_force_rerender())
                                .on_click(move |_, _, cx| {
                                    force_app.update(cx, |this, cx| this.start_render(true, cx));
                                }),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The Editor Page header's standard action; it picks a Subtitle file to import.
    fn import_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let disabled = self.open_script.is_none() || self.render_active();
        Button::new("import-subtitle")
            .label("Import")
            .tooltip("Import subtitle")
            .accessibility_label("Import subtitle")
            .disabled(disabled)
            .on_click(cx.listener(|this, _, _, cx| this.open_import_picker(cx)))
            .into_any_element()
    }

    /// The Editor Page header's main action; it opens the Export dialog.
    fn export_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let ready = self
            .open_script
            .as_ref()
            .is_some_and(|open| !open.script().is_empty() && open.rendered_count() > 0)
            && !self.render_active();
        Button::new("export-open")
            .primary()
            .icon(IconName::Download)
            .label("Export")
            .disabled(!ready)
            .tooltip("Export rendered audio")
            .accessibility_label("Export")
            .on_click(cx.listener(|this, _, window, cx| this.open_export_dialog(window, cx)))
            .into_any_element()
    }

    /// Opens the export-only Export dialog for the open Project.
    fn open_export_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open_script.as_ref() else {
            return;
        };
        if self.render_active() || open.rendered_count() == 0 {
            return;
        }
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let Some(owner) = app.upgrade() else {
                return dialog;
            };
            let cancel_app = app.clone();
            let state = owner.read(cx);
            let project_name = state
                .open_script
                .as_ref()
                .map(|open| open.project().name.clone())
                .unwrap_or_default();
            let total = state
                .open_script
                .as_ref()
                .map_or(0, |open| open.script().len());
            let rendered = state
                .open_script
                .as_ref()
                .map_or(0, |open| open.rendered_count());
            let not_rendered = total.saturating_sub(rendered);
            let busy = state.render_export.busy();
            let can_export = rendered > 0 && !busy;
            let progress = if total == 0 {
                0.
            } else {
                rendered as f32 / total as f32 * 100.
            };

            let body = div()
                .flex()
                .flex_col()
                .gap_4()
                .w_full()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .w_full()
                        .child(info_row("Project", &project_name, cx))
                        .child(info_row("Lines", &total.to_string(), cx))
                        .child(info_row("Rendered", &rendered.to_string(), cx))
                        .child(info_row("Not rendered", &not_rendered.to_string(), cx)),
                )
                .child(
                    Progress::new(ElementId::Name("render-progress".into()))
                        .accessibility_label("Rendered progress")
                        .value(progress),
                )
                .child(export_section(&owner, &state.render_export, cx));

            let close = Button::new("render-close")
                .label("Close")
                .disabled(busy)
                .on_click(|_, window, cx| window.close_dialog(cx))
                .into_any_element();
            let export = {
                let app = owner.clone();
                Button::new("render-export")
                    .primary()
                    .label(if busy { "Exporting\u{2026}" } else { "Export" })
                    .disabled(!can_export)
                    .on_click(move |_, _, cx| {
                        app.update(cx, |app, cx| app.start_export(cx));
                    })
                    .into_any_element()
            };

            dialog
                .title("Export")
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .entrance(DialogEntrance::None)
                .on_cancel(move |_, _, cx| {
                    let Some(owner) = cancel_app.upgrade() else {
                        return true;
                    };
                    !owner.read(cx).render_export.busy()
                })
                .child(body)
                .footer(
                    dialog_footer(cx)
                        .mb(px(-DIALOG_PADDING))
                        .justify_between()
                        .child(close)
                        .child(export),
                )
        });
    }

    /// Opens the file picker for a Subtitle file, then imports the chosen file.
    fn open_import_picker(&mut self, cx: &mut Context<Self>) {
        if self.render_active() {
            return;
        }
        let Some(project_id) = self.open_project_id() else {
            return;
        };
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import subtitle".into()),
        });
        cx.spawn(async move |this, cx| {
            let chosen = paths.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !this.owns_project(&project_id) || this.render_active() {
                    return;
                }
                let paths = match chosen {
                    Ok(Ok(Some(paths))) => paths,
                    Ok(Ok(None)) => return,
                    Ok(Err(error)) => {
                        this.fail_import(format!("Could not open the file dialog: {error}"), cx);
                        return;
                    }
                    Err(_) => return,
                };
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                this.import_subtitle_path(path, window, cx);
            });
        })
        .detach();
    }

    /// Parses the chosen file, then replaces this Script or opens the Import subtitle prompt.
    fn import_subtitle_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let mut lines = match subtitle::parse_file(&path) {
            Ok(lines) => lines,
            Err(cause) => {
                self.fail_import(cause, cx);
                return;
            }
        };
        let voice = self
            .downloaded_voice_names()
            .first()
            .copied()
            .map(str::to_owned);
        for line in &mut lines {
            line.voice = voice.clone();
        }
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "subtitle".to_owned());
        let project_name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().trim().to_owned())
            .filter(|stem| !stem.is_empty())
            .unwrap_or_else(|| untitled_name(&self.projects));
        let import = ImportedSubtitle {
            file_name,
            project_name,
            lines,
        };
        let empty_script = self
            .open_script
            .as_ref()
            .is_some_and(|open| open.script().is_empty());
        let action = match self.settings.subtitle_import {
            settings::SubtitleImport::Ask if empty_script => ImportAction::Replace,
            settings::SubtitleImport::Ask => {
                self.open_import_choice_dialog(import, window, cx);
                return;
            }
            settings::SubtitleImport::Replace => ImportAction::Replace,
            settings::SubtitleImport::NewProject => ImportAction::NewProject,
        };
        self.run_import_action(action, false, import, window, cx);
    }

    /// Asks whether the imported Script replaces this Project's Script or starts a new Project.
    fn open_import_choice_dialog(
        &mut self,
        import: ImportedSubtitle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.import_remember = false;
        let app = cx.entity().downgrade();
        let count = import.lines.len();
        let line_word = if count == 1 { "line" } else { "lines" };
        let description = format!(
            "{} has {count} {line_word}. New Project saves this Project and opens the new one in the Editor. Replace Script replaces this Project's Script and deletes its rendered audio.",
            import.file_name
        );
        window.open_dialog(cx, move |dialog, _, cx| {
            let checkbox_app = app.clone();
            let checked = app
                .read_with(cx, |app, _| app.import_remember)
                .unwrap_or(false);
            // The dialog's first tab stop is its safe Cancel action; the checkbox follows it.
            let checkbox = Checkbox::new("import-remember")
                .label("Remember my choice")
                .tab_index(1)
                .checked(checked)
                .on_change(move |checked, _, cx| {
                    let checked = *checked;
                    let _ = checkbox_app.update(cx, |app, cx| {
                        app.import_remember = checked;
                        cx.notify();
                    });
                });
            let helper = Label::new("You can change this later in Settings > Editor.")
                .text_sm()
                .text_color(cx.theme().muted_foreground);
            let new_project = {
                let app = app.clone();
                let import = import.clone();
                Button::new("import-new-project")
                    .label("New Project")
                    .primary()
                    .flex_1()
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let import = import.clone();
                        let _ = app.update(cx, |app, cx| {
                            app.choose_import(ImportAction::NewProject, import, window, cx);
                        });
                    })
            };
            let replace = {
                let app = app.clone();
                let import = import.clone();
                Button::new("import-replace")
                    .label("Replace Script")
                    .danger()
                    .flex_1()
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let import = import.clone();
                        let _ = app.update(cx, |app, cx| {
                            app.choose_import(ImportAction::Replace, import, window, cx);
                        });
                    })
            };
            dialog
                .entrance(DialogEntrance::None)
                .bg(cx.theme().popover)
                .width(px(DIALOG_WIDTH))
                .overlay_closable(true)
                .title("Import subtitle")
                .child(
                    div()
                        .id("import-choice-body")
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            Label::new(description.clone())
                                .text_sm()
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(checkbox)
                                .child(helper),
                        ),
                )
                .footer(
                    dialog_footer(cx)
                        .mb(px(-DIALOG_PADDING))
                        .child(
                            Button::new("import-cancel")
                                .label("Cancel")
                                .flex_1()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(new_project)
                        .child(replace),
                )
        });
        cx.notify();
    }

    /// Runs the chosen import action, remembering it only when it succeeds.
    fn choose_import(
        &mut self,
        action: ImportAction,
        import: ImportedSubtitle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let remember = self.import_remember;
        self.run_import_action(action, remember, import, window, cx);
    }

    /// Confirms discarding an Unsaved draft, then runs the chosen import.
    fn run_import_action(
        &mut self,
        action: ImportAction,
        remember: bool,
        import: ImportedSubtitle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prompt_discard_unsaved(
            window,
            cx,
            PendingAction::ImportSubtitle {
                action,
                remember,
                import: import.clone(),
            },
        ) {
            return;
        }
        self.run_import_now(action, remember, import, window, cx);
    }

    fn run_import_now(
        &mut self,
        action: ImportAction,
        remember: bool,
        import: ImportedSubtitle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let succeeded = match action {
            ImportAction::Replace => self.import_replace(import, window, cx),
            ImportAction::NewProject => self.import_new_project(import, window, cx),
        };
        if succeeded && remember {
            self.set_subtitle_import(action.into(), cx);
        }
    }

    /// Replaces this Project's Script and deletes its rendered audio, saving when Auto-save is on.
    fn import_replace(
        &mut self,
        import: ImportedSubtitle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(project_id) = self.open_project_id() else {
            return false;
        };
        let result = {
            let store = &self.store;
            self.open_script
                .as_mut()
                .expect("the open Script")
                .replace_script(store, &import.lines)
        };
        if let Err(cause) = result {
            self.fail_import(cause, cx);
            return false;
        }
        self.stop_line_playback(cx);
        self.rebuild_script_row_sizes();
        self.render_export.reset();
        self.error = None;
        self.save_after_change();
        self.reset_composer(window, cx);
        window.focus(&self.composer.draft.read(cx).focus_handle(cx), cx);
        Self::log_import(&project_id, import.lines.len());
        cx.notify();
        true
    }

    /// Saves this Project, creates a new one from the imported lines and shows its Editor.
    fn import_new_project(
        &mut self,
        import: ImportedSubtitle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.save_for_leave(window, cx) {
            cx.notify();
            return false;
        }
        let location = self.store.default_location().to_path_buf();
        let project = match self.store.create(&import.project_name, &location) {
            Ok(project) => project,
            Err(cause) => {
                self.fail_import(cause, cx);
                return false;
            }
        };
        let saved = match self.store.save_script(&project.id, &import.lines) {
            Ok(saved) => saved,
            Err(cause) => {
                if let Err(cleanup) = self.store.delete(&project.id) {
                    tracing::warn!(
                        source = "project",
                        project = %project.id,
                        "Could not remove the unfinished project: {}",
                        cleanup
                    );
                }
                self.fail_import(cause, cx);
                return false;
            }
        };
        tracing::info!(source = "project", project = %saved.id, "Created project");
        Self::log_import(&saved.id, import.lines.len());
        self.reload();
        self.open_project(&saved.id, window, cx);
        cx.notify();
        true
    }

    /// Logs a completed Subtitle import under its Project source.
    fn log_import(project_id: &str, lines: usize) {
        tracing::info!(
            source = "project",
            project = %project_id,
            "Imported subtitle ({} lines)",
            lines
        );
    }

    /// Shows a Subtitle import failure in the Editor danger band and logs it under the Project.
    fn fail_import(&mut self, cause: String, cx: &mut Context<Self>) {
        match self.open_project_id() {
            Some(project_id) => {
                tracing::error!(source = "project", project = %project_id, "Subtitle import failed: {}", cause)
            }
            None => tracing::error!(source = "project", "Subtitle import failed: {}", cause),
        }
        self.error = Some(cause);
        cx.notify();
    }

    /// Whether the open Project is still `project_id`.
    fn owns_project(&self, project_id: &str) -> bool {
        self.open_script
            .as_ref()
            .is_some_and(|open| open.project().id == project_id)
    }

    /// The folder to export `project_id` from, or records why it is missing.
    fn export_folder(&mut self, project_id: &str, cx: &mut Context<Self>) -> Option<PathBuf> {
        match self.store.folder(project_id) {
            Ok(folder) => Some(folder),
            Err(_) => {
                self.fail_export("The Project's folder is missing.".to_owned(), cx);
                None
            }
        }
    }

    /// Asks where to save, then joins every rendered line into one file there.
    fn start_export(&mut self, cx: &mut Context<Self>) {
        if self.render_export.busy() {
            return;
        }
        if self.render_active() {
            return;
        }
        let (lines, project_id, name) = {
            let Some(open) = self.open_script.as_ref() else {
                return;
            };
            let lines = open.export_lines();
            if lines.is_empty() {
                return;
            }
            let project_id = open.project().id.clone();
            let name = export::file_stem(&open.project().name, &project_id);
            (lines, project_id, name)
        };
        let format = self.render_export.format;
        let Some(folder) = self.export_folder(&project_id, cx) else {
            return;
        };
        let suggested = format!("{name}.{}", format.extension());
        let chosen = cx.prompt_for_new_path(&folder, Some(&suggested));
        self.render_export.asking = true;
        self.render_export.result = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let chosen = chosen.await;
            let _ = this.update(cx, |this, cx| {
                // A closed Project's late choice belongs to nobody.
                if !this.owns_project(&project_id) {
                    return;
                }
                this.render_export.asking = false;
                let chosen = match chosen {
                    Ok(Ok(path)) => Ok(path),
                    Ok(Err(error)) => Err(format!("Could not open the save dialog: {error}")),
                    Err(_) => Err("The save dialog closed unexpectedly.".to_owned()),
                };
                match chosen {
                    Ok(Some(target)) => {
                        this.encode_export(target, &project_id, format, lines, cx);
                    }
                    Ok(None) => cx.notify(),
                    Err(cause) => this.fail_export(cause, cx),
                }
            });
        })
        .detach();
    }

    /// Encodes the rendered lines into the chosen file, picking the extension's format.
    fn encode_export(
        &mut self,
        target: PathBuf,
        project_id: &str,
        format: Format,
        lines: Vec<(usize, Option<Duration>)>,
        cx: &mut Context<Self>,
    ) {
        let (target, format) = export::save_target(target, format);
        self.render_export.format = format;
        let Some(folder) = self.export_folder(project_id, cx) else {
            return;
        };
        let project_id = project_id.to_owned();
        let export_span =
            tracing::info_span!("export", source = "synthesis", project = %project_id);
        self.render_export.running = true;
        self.render_export.result = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let path = target.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _guard = export_span.enter();
                    export::write(&folder, &target, format, &lines)
                })
                .await
                .map(|()| path);
            let _ = this.update(cx, |this, cx| {
                if !this.owns_project(&project_id) {
                    return;
                }
                if let Err(cause) = &result {
                    log_export_failure(cause);
                }
                this.render_export.running = false;
                this.render_export.result = Some(result);
                cx.notify();
            });
        })
        .detach();
    }
    /// Records and logs an Export that could not run; the dialog itself shows no outcome.
    fn fail_export(&mut self, cause: String, cx: &mut Context<Self>) {
        log_export_failure(&cause);
        self.render_export.result = Some(Err(cause));
        cx.notify();
    }

    /// The muted Page header status: render progress or the Script's rendered count.
    fn editor_detail(&self) -> String {
        let Some(open) = self.open_script.as_ref() else {
            return "0 lines \u{00b7} 0 rendered".to_owned();
        };
        let total = open.script().len();
        if let Some(progress) = open.render_progress() {
            return match progress.kind {
                open_script::RenderKind::All => format!(
                    "Rendering {} of {}\u{2026}",
                    progress.settled, progress.total
                ),
                open_script::RenderKind::Line(index) => {
                    format!("Rendering line {} of {}\u{2026}", index + 1, total)
                }
            };
        }
        format!(
            "{} line{} \u{00b7} {} rendered",
            total,
            if total == 1 { "" } else { "s" },
            open.rendered_count()
        )
    }

    fn editor_view(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        let controls = vec![
            self.import_button(cx),
            self.render_button(cx),
            self.export_button(cx),
        ];
        let playback_error = if self.line_dialog.is_none() {
            self.line_player.read(cx).error().map(str::to_owned)
        } else {
            None
        };
        let error = self.error.clone().or(playback_error);
        let lines = if project.script.is_empty() {
            div()
                .id("editor-empty")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Label::new("No lines yet. Type below and press Enter.")
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
                .into_any_element()
        } else {
            let list = v_virtual_list(
                cx.entity(),
                "editor-script",
                self.script_row_sizes.clone(),
                move |this, range, _, cx| {
                    let downloaded = this.downloaded_voice_names();
                    range
                        .filter_map(|index| {
                            let line = this.open_script.as_ref()?.script().get(index)?;
                            Some(this.script_row(index, line, &downloaded, cx))
                        })
                        .collect()
                },
            )
            .track_scroll(&self.editor_scroll);
            div()
                .relative()
                .flex_1()
                .min_h(px(0.))
                .child(list)
                .child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&self.editor_scroll)
                            .id("editor-script-scrollbar")
                            .viewport_from_layout(),
                    ),
                )
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .font_weight(BODY_WEIGHT)
            .child(
                page_header(cx)
                    .id("editor-header")
                    .child(page_identity(
                        cx,
                        project.name.as_str(),
                        Some(self.editor_detail()),
                    ))
                    .child(div().flex_1())
                    .child(page_controls(controls)),
            )
            .when_some(error, |this, error| this.child(page_error(cx, error)))
            .child(
                div()
                    .id("editor-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .child(lines)
                    .child(self.composer_view(cx)),
            )
            .into_any_element()
    }

    fn composer_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let locked = self.render_active();
        let downloaded = self.downloaded_voice_names();
        let danger = cx.theme().danger;
        let empty = self.composer.draft.read(cx).text(cx).trim().is_empty();
        let message = self.composer.error.clone();
        let submit_label = if self.composer.editing.is_some() {
            "Save Changes"
        } else {
            "Add line"
        };
        let controls = script_line_draft::controls(
            &self.composer.draft,
            ControlsOptions {
                start_id: "composer-start",
                end_id: "composer-end",
                voice_id: "composer-voice",
                voice_dot_id: "composer-voice-dot",
                input_mode_id: "composer-input-mode",
                disabled: locked,
                // The composer sits on the bottom edge, so the menu grows upwards.
                voice_anchor: Anchor::BottomLeft,
                fill_voice: false,
                sinhala_input: self.settings.sinhala_input,
                downloaded: &downloaded,
            },
            cx,
        )
        .gap_1()
        .px_2()
        .pb_2()
        .child(div().flex_1())
        .child(
            Button::new("composer-submit")
                .primary()
                .icon(IconName::ArrowUp)
                .rounded_full_style(cx)
                .disabled(empty || locked)
                .tooltip(submit_label)
                .accessibility_label(submit_label)
                .on_click(cx.listener(|this, _, window, cx| this.submit_composer(window, cx))),
        );

        div()
            .px_4()
            .py_4()
            .child(
                div()
                    .id("editor-composer")
                    .on_action(cx.listener(|this, _: &SubmitLine, window, cx| {
                        this.submit_composer(window, cx)
                    }))
                    .flex()
                    .flex_col()
                    .bg(cx.theme().muted)
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius)
                    .child(
                        self.composer
                            .draft
                            .read(cx)
                            .textarea(cx)
                            .appearance(false)
                            .bordered(false)
                            .disabled(locked),
                    )
                    .child(controls)
                    .when_some(message, |this, message| {
                        this.child(
                            div()
                                .px_2()
                                .pb_2()
                                .text_sm()
                                .text_color(danger)
                                .child(Label::new(message)),
                        )
                    }),
            )
            .into_any_element()
    }

    fn toggle_line_playback(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.line_pending(index) {
            return;
        }
        let Some((path, duration)) = self
            .open_script
            .as_ref()
            .and_then(|open| open.playback_clip(index))
        else {
            return;
        };
        let stopping = {
            let player = self.line_player.read(cx);
            player.active_line() == Some(index) && player.is_playing()
        };
        if stopping {
            self.line_player.update(cx, |player, cx| player.stop(cx));
        } else {
            self.line_player.update(cx, |player, cx| {
                player.play_from_start(index, path, duration, cx)
            });
        }
        cx.notify();
    }

    /// The row's Play/Stop control, with a ring showing playback progress.
    fn play_control(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let audio_present = self
            .open_script
            .as_ref()
            .is_some_and(|open| open.is_rendered(index));
        let pending = self.line_pending(index);
        let enabled = audio_present && !pending;
        let (active_playback, playing, progress) = {
            let player = self.line_player.read(cx);
            let active_line = player.active_line() == Some(index);
            (
                active_line && player.error_for_line(index).is_none(),
                active_line && player.is_playing(),
                player.progress_for_line(index) * 100.0,
            )
        };
        let label = if playing { "Stop" } else { "Play" };
        let tooltip = if !audio_present {
            "Render this line to play it"
        } else if pending {
            "Wait for the render to finish"
        } else {
            label
        };
        let icon = if playing {
            IconName::Square
        } else {
            IconName::Play
        };
        let color = if enabled {
            cx.theme().foreground
        } else {
            cx.theme().muted_foreground
        };
        let id = ElementId::Name(format!("script-line-{index}-play").into());
        let icon = Icon::new(icon).size(px(ROW_CONTROL_ICON)).text_color(color);
        let content = if active_playback {
            RowRing::new(ElementId::Name(
                format!("script-line-{index}-play-progress").into(),
            ))
            .value(progress)
            .color(color)
            .child(icon)
            .into_any_element()
        } else {
            icon.into_any_element()
        };
        row_control_button(id, cx)
            .tooltip(tooltip)
            .accessibility_label(format!("{label} line {}", index + 1))
            .disabled(!enabled)
            .child(content)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_line_playback(index, cx);
            }))
            .into_any_element()
    }

    /// What the Render line control offers for one Script line and Voice choice.
    pub(crate) fn render_line_action(
        &self,
        index: usize,
        voice: Option<&str>,
        downloaded: &[&str],
    ) -> RenderLineAction {
        let active = self.render_active();
        let single_active = self
            .open_script
            .as_ref()
            .is_some_and(|open| open.is_single_line_render(index));
        if single_active {
            return RenderLineAction::Cancel;
        }
        if let Some(status) = self.line_pending_status(index) {
            return RenderLineAction::Pending(status);
        }
        match (open_script::voice_target(voice, downloaded), active) {
            (Err(reason), _) => RenderLineAction::Disabled(reason),
            (Ok(_), true) => RenderLineAction::Disabled("Wait for the render to finish"),
            (Ok(_), false) => RenderLineAction::Render,
        }
    }

    /// The row's Render line / cancel / busy indicator control.
    fn render_line_control(
        &self,
        index: usize,
        line: &ScriptLine,
        downloaded: &[&str],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = cx.entity();
        let cancel_app = app.clone();
        render_line_button(
            ElementId::Name(format!("script-line-{index}-render").into()),
            ElementId::Name(format!("script-line-{index}-render-progress").into()),
            self.render_line_action(index, line.voice.as_deref(), downloaded),
            cx,
            move |_, _, cx| {
                app.update(cx, |app, cx| app.start_render_line(index, cx));
            },
            move |_, _, cx| {
                cancel_app.update(cx, |app, cx| app.cancel_render(cx));
            },
        )
    }

    fn script_row(
        &self,
        index: usize,
        line: &ScriptLine,
        downloaded: &[&str],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = cx.entity();
        let click_app = app.clone();
        let double_click_app = app.clone();
        let menu_app = app;
        let hover = cx.theme().muted;
        let muted = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let danger = cx.theme().danger;
        let locked = self.render_active();
        let selected = self.composer.editing == Some(index);
        let failure = self
            .open_script
            .as_ref()
            .and_then(|open| open.failure(index))
            .map(|cause| SharedString::from(format!("Last render failed: {cause}")));
        let failed = failure.is_some();
        let start = line
            .start_ms
            .map(script::format_time)
            .unwrap_or_else(|| "\u{2014}".to_owned());
        let end = line
            .end_ms
            .map(script::format_time)
            .unwrap_or_else(|| "\u{2014}".to_owned());
        let voice = voice_label(line.voice.as_deref(), downloaded);
        let label = format!("Start {start}, End {end}, Voice {voice}, {}", line.text);
        let voice_cell =
            script_row_voice_cell(index, line.voice.as_deref(), &voice, downloaded, muted);
        let text: SharedString = line.text.clone().into();
        let tooltip_text = text.clone();
        let play = self.play_control(index, cx);
        let render = self.render_line_control(index, line, downloaded, cx);
        let overrun = self.overrun_warning(index, cx);
        let expand_tip = if overrun {
            "Expand \u{2014} audio is longer than its timeframe"
        } else {
            "Expand"
        };
        let expand_icon = Icon::new(IconName::Maximize2)
            .size(px(ROW_CONTROL_ICON))
            .text_color(if overrun {
                cx.theme().warning
            } else {
                cx.theme().foreground
            });
        let expand = row_control_button(
            ElementId::Name(format!("script-line-{index}-expand").into()),
            cx,
        )
        .tooltip(expand_tip)
        .accessibility_label(expand_tip)
        .child(expand_icon)
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.open_line_dialog(index, window, cx);
        }));

        div()
            .id(ElementId::Name(format!("script-line-{index}").into()))
            .on_click(move |event, window, cx| {
                if event.click_count() == 1 {
                    click_app.update(cx, |this, cx| this.edit_line(index, window, cx));
                }
            })
            .on_double_click(move |_, window, cx| {
                double_click_app.update(cx, |this, cx| {
                    // A backdrop click or closing dialog can swallow the first
                    // click, so load the line before opening its dialog.
                    this.edit_line(index, window, cx);
                    this.open_line_dialog(index, window, cx);
                });
            })
            .test_support()
            .aria_label(label)
            .aria_selected(selected)
            .w_full()
            .flex()
            .flex_col()
            .h(script_row_height(failed))
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(selected, |this| this.bg(accent))
            .when(!selected, |this| this.hover(move |style| style.bg(hover)))
            .context_menu(move |menu, _, _| {
                let app = menu_app.clone();
                menu.min_w(px(ACTION_MENU_WIDTH)).item(
                    PopupMenuItem::new("Delete")
                        .danger()
                        .disabled(locked)
                        .on_click(move |_, window, cx| {
                            app.update(cx, |this, cx| this.delete_line(index, window, cx));
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(ROW_CONTROL_SIZE))
                    .child(
                        Label::new(start)
                            .flex_none()
                            .whitespace_nowrap()
                            .text_size(px(SCRIPT_ROW_FONT_SIZE))
                            .font_family(STATUS_FONT)
                            .text_color(muted),
                    )
                    .child(
                        Label::new("\u{2192}")
                            .flex_none()
                            .whitespace_nowrap()
                            .text_size(px(SCRIPT_ROW_FONT_SIZE))
                            .text_color(muted),
                    )
                    .child(
                        Label::new(end)
                            .flex_none()
                            .whitespace_nowrap()
                            .text_size(px(SCRIPT_ROW_FONT_SIZE))
                            .font_family(STATUS_FONT)
                            .text_color(muted),
                    )
                    .child(
                        Label::new("\u{00b7}")
                            .flex_none()
                            .whitespace_nowrap()
                            .text_size(px(SCRIPT_ROW_FONT_SIZE))
                            .text_color(muted),
                    )
                    .child(voice_cell)
                    .child(
                        div().flex_1().min_w(px(0.)).flex().child(
                            div()
                                .id(ElementId::Name(format!("script-line-{index}-text").into()))
                                .test_support()
                                .min_w(px(0.))
                                .truncate()
                                .tooltip(move |window, cx| {
                                    Tooltip::new(tooltip_text.clone()).build(window, cx)
                                })
                                .child(
                                    Label::new(text)
                                        .min_w(px(0.))
                                        .truncate()
                                        .text_size(px(SCRIPT_ROW_FONT_SIZE))
                                        .font_family(SINHALA_FONT),
                                ),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(2.))
                            .child(play)
                            .child(render)
                            .child(expand),
                    ),
            )
            .when_some(failure, |this, failure| {
                let tooltip_failure = failure.clone();
                this.child(
                    div()
                        .id(ElementId::Name(
                            format!("script-line-{index}-failure").into(),
                        ))
                        .w_full()
                        .h(px(SCRIPT_ROW_FAILURE_LINE_HEIGHT))
                        .min_w(px(0.))
                        .child(
                            Label::new(failure)
                                .w_full()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(SCRIPT_ROW_FONT_SIZE))
                                .text_color(danger),
                        )
                        .tooltip(move |window, cx| {
                            Tooltip::new(tooltip_failure.clone()).build(window, cx)
                        }),
                )
            })
            .into_any_element()
    }
}

/// The Update dialog's body: versions, parsed Release notes and phase detail.
fn update_dialog_body(
    release: &update::Release,
    phase: &update::Phase,
    received: u64,
    cx: &App,
) -> Div {
    let notes = changelog::parse(&release.notes);
    let mut body = div()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .font_weight(BODY_WEIGHT)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    Label::new(format!("Bedub {} is available.", release.version))
                        .text_base()
                        .font_weight(HEADING_WEIGHT),
                )
                .child(
                    Label::new(format!("You have Bedub {}.", env!("CARGO_PKG_VERSION")))
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                ),
        );
    if !notes.is_empty() {
        body = body.child(
            div()
                .id("update-notes")
                .max_h(px(220.))
                .overflow_y_scroll()
                .pr_1()
                .child(changelog::render_blocks(&notes, cx)),
        );
    }
    if let Some(detail) = update_phase_detail(phase, received, release.setup.bytes, cx) {
        body = body.child(detail);
    }
    body
}

fn update_phase_detail(
    phase: &update::Phase,
    received: u64,
    total: u64,
    cx: &App,
) -> Option<AnyElement> {
    match phase {
        update::Phase::Downloading | update::Phase::Installing => {
            Some(update_progress_detail(phase, received, total, cx))
        }
        update::Phase::Failed(error) => Some(update_error_box(error, cx)),
        update::Phase::Ready => None,
    }
}

fn update_progress_detail(
    phase: &update::Phase,
    received: u64,
    total: u64,
    cx: &App,
) -> AnyElement {
    let received = received.min(total);
    let percent = if total == 0 {
        0.
    } else {
        (received as f64 * 100. / total as f64) as f32
    };
    let label = if matches!(phase, update::Phase::Installing) {
        "Installing update\u{2026}".to_owned()
    } else {
        format!(
            "Downloading update\u{2026} {} of {}",
            models::format_mb(received),
            models::format_mb(total)
        )
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .child(
            Label::new(label)
                .text_sm()
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            Progress::new(ElementId::Name("update-progress".into()))
                .accessibility_label("Update download progress")
                .value(percent),
        )
        .into_any_element()
}

fn update_error_box(error: &str, cx: &App) -> AnyElement {
    div()
        .id("update-error")
        .test_support()
        .flex()
        .flex_col()
        .gap_1()
        .w_full()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().muted)
        .p_3()
        .child(
            Label::new("The update could not be installed")
                .text_sm()
                .font_weight(HEADING_WEIGHT)
                .text_color(cx.theme().danger),
        )
        .child(
            Label::new(error.to_owned())
                .text_sm()
                .font_family(STATUS_FONT)
                .text_color(cx.theme().danger),
        )
        .into_any_element()
}

fn update_dialog_footer(
    app: Entity<BedubApp>,
    phase: &update::Phase,
    busy: bool,
    cx: &App,
) -> DialogFooter {
    let later = Button::new("update-later")
        .label("Later")
        .disabled(busy)
        .on_click(|_, window, cx| window.close_dialog(cx))
        .into_any_element();
    dialog_footer(cx)
        .mb(px(-DIALOG_PADDING))
        .justify_between()
        .child(later)
        .child(update_primary_button(app, phase))
}

fn update_primary_button(app: Entity<BedubApp>, phase: &update::Phase) -> AnyElement {
    let (id, label) = if matches!(phase, update::Phase::Failed(_)) {
        ("update-retry", "Retry")
    } else {
        ("update-install", "Update")
    };
    Button::new(id)
        .primary()
        .label(label)
        .disabled(phase.busy())
        .on_click(move |_, window, cx| {
            app.update(cx, |this, cx| this.start_update_download(window, cx));
        })
        .into_any_element()
}

impl Render for BedubApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = if self.logs_page.read(cx).is_open() {
            div()
                .size_full()
                .child(self.logs_page.clone())
                .into_any_element()
        } else if self.changelog_open {
            self.changelog_page(cx)
        } else if self.settings_open {
            self.settings_page(window, cx)
        } else if self.open_script.is_some() {
            let project = self
                .open_script
                .as_ref()
                .expect("the open Script")
                .project()
                .clone();
            self.editor_view(&project, cx)
        } else {
            self.browser(window, cx)
        };
        let dialog_open = window.has_active_dialog(cx);

        div()
            .flex()
            .flex_col()
            .size_full()
            .on_key_down(cx.listener(Self::on_root_key))
            // Capture so an open menu has not yet dismissed when this runs: mouse
            // navigation must not fire behind a menu or dialog.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if GlobalState::is_in_deferred_context(cx) {
                    return;
                }
                match event.button {
                    MouseButton::Navigate(NavigationDirection::Back) => {
                        this.history_back(window, cx)
                    }
                    MouseButton::Navigate(NavigationDirection::Forward) => {
                        this.history_forward(window, cx)
                    }
                    _ => {}
                }
            }))
            .child(if dialog_open {
                // Above the dialog layer (10 + stack) but below popup menus (100),
                // so the window frame stays reachable while a dialog is open.
                deferred(self.title_bar(true, cx))
                    .with_priority(gpui_kit::base::POPUP_PRIORITY - 1)
                    .into_any_element()
            } else {
                self.title_bar(false, cx).into_any_element()
            })
            .child(div().flex_1().min_h(px(0.)).child(content))
    }
}

/// The New Project dialog's content: two fields, an error, and the footer buttons.
struct NewProject {
    app: WeakEntity<BedubApp>,
    name: Entity<InputState>,
    location: Entity<InputState>,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl NewProject {
    fn new(
        app: WeakEntity<BedubApp>,
        name: String,
        location: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Project name"));
        name_input.update(cx, |state, cx| state.set_value(name, window, cx));
        let location_input = cx.new(|cx| InputState::new(window, cx).placeholder("Folder"));
        location_input.update(cx, |state, cx| state.set_value(location, window, cx));

        let mut subscriptions = Vec::new();
        for input in [&name_input, &location_input] {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ));
        }

        let focus = name_input.read(cx).focus_handle(cx);
        let select = name_input.clone();
        window.defer(cx, move |window, cx| {
            window.focus(&focus, cx);
            select.update(cx, |state, cx| state.select_all(window, cx));
        });

        Self {
            app,
            name: name_input,
            location: location_input,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().to_string();
        if name.trim().is_empty() {
            return;
        }
        let location = self.location.read(cx).value().to_string();
        let Some(app) = self.app.upgrade() else {
            return;
        };
        match app.update(cx, |app, cx| {
            let result = app.create_project(&name, &location);
            cx.notify();
            result
        }) {
            Ok(()) => window.close_dialog(cx),
            Err(e) => {
                self.error = Some(e);
                cx.notify();
            }
        }
    }

    /// Tab swaps between the name and the location, as the Browser documented.
    fn next_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).focus_handle(cx);
        let location = self.location.read(cx).focus_handle(cx);
        let next = if name.is_focused(window) {
            location
        } else {
            name
        };
        window.focus(&next, cx);
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose project folder".into()),
        });
        let location = self.location.clone();
        window
            .spawn(cx, async move |cx| {
                let Ok(Ok(Some(mut paths))) = paths.await else {
                    return;
                };
                let Some(path) = paths.pop() else {
                    return;
                };
                let text = path.display().to_string();
                let _ = cx.update(|window, cx| {
                    location.update(cx, |state, cx| state.set_value(text, window, cx));
                });
            })
            .detach();
    }
}

impl Render for NewProject {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = cx.entity();
        let this = cx.entity().downgrade();

        div()
            .key_context("new-project")
            .font_weight(BODY_WEIGHT)
            .on_action(move |_: &NextField, window, cx| {
                let _ = this.update(cx, |this, cx| this.next_field(window, cx));
            })
            .child(
                Form::new()
                    .child(
                        Field::new()
                            .label("Name")
                            .child(Input::new(&self.name).bg(cx.theme().muted)),
                    )
                    .child(
                        Field::new().label("Location").child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .child(Input::new(&self.location).bg(cx.theme().muted)),
                                )
                                .child(Button::new("browse").label("Browse\u{2026}").on_click(
                                    move |_, window, cx| {
                                        app.update(cx, |this, cx| this.browse(window, cx));
                                    },
                                )),
                        ),
                    )
                    .when_some(self.error.clone(), |form, error| {
                        form.child(
                            Field::new()
                                .label_indent(false)
                                .child(Label::new(error).text_sm().text_color(cx.theme().danger)),
                        )
                    }),
            )
            .into_any_element()
    }
}

/// The dialog footer, kept as its own view so it re-renders when the name
/// changes and Create's disabled state stays current.
struct NewProjectActions {
    view: Entity<NewProject>,
    _view_sub: Subscription,
}

impl NewProjectActions {
    fn new(view: Entity<NewProject>, cx: &mut Context<Self>) -> Self {
        let _view_sub = cx.observe(&view, |_, _, cx| cx.notify());
        Self { view, _view_sub }
    }
}

impl Render for NewProjectActions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_create = !self.view.read(cx).name.read(cx).value().trim().is_empty();
        let view = self.view.downgrade();

        dialog_footer(cx)
            // The band also bleeds past the surface's bottom padding.
            .mb(px(-DIALOG_PADDING))
            .child(
                Button::new("new-cancel")
                    .label("Cancel")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("new-create")
                    .primary()
                    .label("Create")
                    .disabled(!can_create)
                    .on_click(move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| this.submit(window, cx));
                    }),
            )
    }
}

/// A Project's editable properties. Today only the name; other fields join the
/// same form later.
struct EditProject {
    app: WeakEntity<BedubApp>,
    id: String,
    name: Entity<InputState>,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl EditProject {
    fn new(
        app: WeakEntity<BedubApp>,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        name_input.update(cx, |state, cx| state.set_value(name, window, cx));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &name_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        ));

        let focus = name_input.read(cx).focus_handle(cx);
        let select = name_input.clone();
        window.defer(cx, move |window, cx| {
            window.focus(&focus, cx);
            select.update(cx, |state, cx| state.select_all(window, cx));
        });

        Self {
            app,
            id,
            name: name_input,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let id = self.id.clone();
        match app.update(cx, |app, cx| app.rename_project(&id, &name, cx)) {
            Ok(()) => window.close_dialog(cx),
            Err(e) => {
                self.error = Some(e);
                cx.notify();
            }
        }
    }
}

impl Render for EditProject {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Form::new()
            .child(
                Field::new()
                    .label("Name")
                    .child(Input::new(&self.name).bg(cx.theme().muted)),
            )
            .when_some(self.error.clone(), |form, error| {
                form.child(
                    Field::new()
                        .label_indent(false)
                        .child(Label::new(error).text_sm().text_color(cx.theme().danger)),
                )
            })
    }
}

/// The Edit Project footer, kept as its own view so Save's disabled state
/// tracks the name.
struct EditProjectActions {
    view: Entity<EditProject>,
    _view_sub: Subscription,
}

impl EditProjectActions {
    fn new(view: Entity<EditProject>, cx: &mut Context<Self>) -> Self {
        let _view_sub = cx.observe(&view, |_, _, cx| cx.notify());
        Self { view, _view_sub }
    }
}

impl Render for EditProjectActions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_save = !self.view.read(cx).name.read(cx).value().trim().is_empty();
        let view = self.view.downgrade();

        dialog_footer(cx)
            .mb(px(-DIALOG_PADDING))
            .child(
                Button::new("edit-cancel")
                    .label("Cancel")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("edit-save")
                    .primary()
                    .label("Save")
                    .disabled(!can_save)
                    .on_click(move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| this.submit(window, cx));
                    }),
            )
    }
}

/// The dialog footer band, bled to the surface's side edges.
pub(crate) fn dialog_footer(cx: &App) -> DialogFooter {
    // shortcut: the kit fixes the surface padding at 16px, upgrade if it becomes theme-driven
    DialogFooter::new()
        .mx(px(-DIALOG_PADDING))
        .bg(cx.theme().secondary)
        .font_weight(BODY_WEIGHT)
        .px_4()
        .py_3()
}

/// Opens a dialog with an optional message, a Geist Mono cause box and one Close button.
fn open_cause_dialog(
    title: String,
    message: Option<String>,
    cause: String,
    close_id: &'static str,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let mut body = div().flex().flex_col().gap_2().font_weight(BODY_WEIGHT);
        if let Some(message) = &message {
            body = body.child(
                Label::new(message.clone())
                    .text_sm()
                    .text_color(cx.theme().foreground),
            );
        }
        dialog
            .title(title.clone())
            .bg(cx.theme().popover)
            .width(px(DIALOG_WIDTH))
            .overlay_closable(true)
            .entrance(DialogEntrance::None)
            .child(
                body.child(
                    div()
                        .w_full()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().muted)
                        .p_3()
                        .child(
                            Label::new(cause.clone())
                                .text_sm()
                                .font_family(STATUS_FONT)
                                .text_color(cx.theme().foreground),
                        ),
                ),
            )
            .footer(
                dialog_footer(cx).mb(px(-DIALOG_PADDING)).child(
                    Button::new(close_id)
                        .label("Close")
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
            )
    });
}

/// One labelled fact in a details block (Model info, Export).
pub(crate) fn info_row(label: &'static str, value: &str, cx: &App) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap_3()
        .child(
            div().flex_none().w(px(96.)).child(
                Label::new(label)
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            ),
        )
        .child(Label::new(value.to_owned()).text_sm())
        .into_any_element()
}

/// A small outline chip: gender, language, format, size or licence.
fn tag(text: impl Into<SharedString>) -> Tag {
    Tag::secondary().outline().child(Label::new(text))
}

/// How many equal-width columns fit a viewport, capped so cards keep growing.
fn grid_cols(viewport_width: f32, min_width: f32, max_cols: u16) -> u16 {
    (((viewport_width - GRID_PADDING + GRID_GAP) / (min_width + GRID_GAP)).floor() as u16)
        .clamp(1, max_cols)
}

fn ago(timestamp: u64) -> String {
    let secs = now_millis().saturating_sub(timestamp) / 1000;
    match secs {
        0..=59 => "just now".to_owned(),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86399 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86400),
    }
}

#[cfg(test)]
impl BedubApp {
    /// Keeps direct owner tests off the user's real settings file.
    pub(crate) fn test_set_settings_path(&mut self, path: PathBuf) {
        self.settings_path = path;
    }

    /// Gives the app an active Render batch, so a field can observe the render lock.
    pub(crate) fn test_set_render_active(&mut self, active: bool) {
        if !active {
            self.open_script = None;
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "bedub-render-lock-{}-{}",
            std::process::id(),
            crate::project::now_millis()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let store = crate::project::Store::at(dir.clone());
        let project = store
            .create("Render lock", &dir)
            .expect("create test project");
        let mut open = crate::open_script::OpenScript::open(&store, &project);
        open.test_set_state(
            Vec::new(),
            Vec::new(),
            Some(crate::open_script::RenderBatch {
                project_id: project.id.clone(),
                kind: crate::open_script::RenderKind::All,
                lines: vec![crate::open_script::RenderedLine {
                    index: 0,
                    job: Some(1),
                    model: None,
                    state: crate::open_script::RenderedState::Queued,
                }],
                jobs: vec![1],
            }),
        );
        self.open_script = Some(open);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        app_menus, bind_keys, can_test_voice, grid_cols, has_unfinished_downloads, queue_actions,
        queue_tone, BedubApp, Format, History, Location, MenuItem, MenuState, QueueAction,
        QueueTone, ScriptLine, SettingsSection, TextFieldSnapshot, CARD_MIN_WIDTH, GRID_MAX_COLS,
        HEADER_HEIGHT, HEADER_SIDE_WIDTH, MODEL_CARD_MIN_WIDTH, MODEL_GRID_MAX_COLS, SEARCH_WIDTH,
    };
    use crate::{
        downloads::{self, Download, DownloadState, Downloads},
        logging::{Entry as LogEntry, Level as LogLevel, Source as LogSource},
        models::{self, Model},
        open_script::{
            line_target, OpenScript, RenderBatch, RenderKind, RenderedLine, RenderedState,
        },
        project::{app_data_dir, now_millis, Project, Sort, Store},
        synthesis::{CancelToken, Finished, JobState, Outcome, Runner, Synthesis, SHARED_SENTENCE},
        update,
    };
    use gpui_kit::base::input::InputContextMenuCapabilities;
    use gpui_kit::base::test_support;
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::point;
    use gpui_kit::px;
    use gpui_kit::size;
    use gpui_kit::{
        test::{
            ClickOptions, ElementSnapshot, TestAppContextExt as _, TestEventExt as _,
            TestQueryExt as _, TestWindowExt as _,
        },
        AnyWindowHandle, AppContext as _, ElementId, Entity, InputEvent as _, MouseButton,
        MouseDownEvent, MouseUpEvent, NavigationDirection, ScrollDelta, TestAppContext,
        WindowOptions,
    };
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::{atomic::Ordering, Arc, Condvar, Mutex},
        time::Duration,
    };
    use tracing_subscriber::layer::SubscriberExt as _;

    const UI_TIMEOUT: Duration = Duration::from_secs(1);

    /// Clicks a rendered position through pointer events, with a one-pixel hand drift.
    fn pointer_click_with_drift(
        window: &mut gpui_kit::Window,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        cx: &mut gpui_kit::App,
    ) {
        let drift = point(position.x + px(1.), position.y);
        window.pointer_move(position, None, cx);
        window.pointer_down(position, MouseButton::Left, cx);
        window.pointer_move(drift, Some(MouseButton::Left), cx);
        window.pointer_up(drift, MouseButton::Left, cx);
    }

    /// Whether the last drawn frame paints this text.
    fn drawn(window: &gpui_kit::Window, text: &str) -> bool {
        test_support::texts(window)
            .iter()
            .any(|snapshot| snapshot.text() == text)
    }

    /// Clicks an Alert where its close (X) action sits: 26px in from the right edge, 20px down.
    fn click_close_affordance(
        window: &mut gpui_kit::Window,
        id: &'static str,
        cx: &mut gpui_kit::App,
    ) {
        let bounds = window.find(id).bounds();
        let offset = point(bounds.size.width - px(26.), px(20.));
        window.click_at(id, offset, cx);
    }

    /// Clicks the overrun Alert's close (X) action, which fits the draft End.
    fn close_overrun_alert(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
        click_close_affordance(window, "line-dialog-overrun", cx);
    }

    /// Whether the last drawn frame paints this text under a named element.
    fn drawn_under(window: &gpui_kit::Window, scope: &str, text: &str) -> bool {
        test_support::texts(window).iter().any(|snapshot| {
            snapshot.text() == text
                && snapshot
                    .path()
                    .iter()
                    .any(|id| format!("{id:?}").contains(scope))
        })
    }

    /// The painted origin of a text, so callers can compare reading order.
    fn text_origin(window: &gpui_kit::Window, text: &str) -> (f32, f32) {
        let bounds = text_bounds(window, text);
        (bounds.top().as_f32(), bounds.left().as_f32())
    }

    /// The painted box of a text.
    fn text_bounds(window: &gpui_kit::Window, text: &str) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        test_support::texts(window)
            .into_iter()
            .find(|snapshot| snapshot.text() == text)
            .unwrap_or_else(|| panic!("the frame paints {text:?}"))
            .bounds()
    }

    /// Asserts a registered Model dot is present at its 8px size.
    fn assert_model_dot(window: &gpui_kit::Window, id: impl Into<ElementId>) {
        let bounds = window.find(id).bounds();
        assert_eq!(
            (bounds.size.width, bounds.size.height),
            (px(8.), px(8.)),
            "a Model dot is an 8px circle"
        );
    }

    /// The lowest edge of a named element, so a band can be placed below it.
    fn bottom_of(window: &mut gpui_kit::Window, scope: &'static str) -> f32 {
        window
            .within(scope)
            .elements()
            .iter()
            .map(|element| element.bounds().bottom().as_f32())
            .fold(f32::NEG_INFINITY, f32::max)
    }

    /// Toggles a Logs source row using the combobox list's keyboard path and lets the
    /// combobox's deferred change land.
    fn toggle_source(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        cursor: &mut Option<usize>,
        row: usize,
    ) {
        cx.update_window(window, |_, window, cx| {
            match *cursor {
                None => {
                    for _ in 0..=row {
                        window.press("down", cx);
                    }
                }
                Some(current) => {
                    let key = if row > current { "down" } else { "up" };
                    for _ in 0..row.abs_diff(current) {
                        window.press(key, cx);
                    }
                }
            }
            window.press("enter", cx);
            *cursor = Some(row);
        })
        .unwrap();
        cx.run_until_parked();
    }

    /// Opens the Logs Filters popover and its Source picker.
    fn open_source_picker(cx: &mut TestAppContext, window: AnyWindowHandle) {
        cx.update_window(window, |_, window, cx| {
            window.click("logs-filters", cx);
            window.render_frame(cx);
            window.click("log-sources", cx);
            window.render_frame(cx);
        })
        .unwrap();
    }

    /// Whether the Source picker's combobox dropdown is open.
    fn source_picker_expanded(window: &mut gpui_kit::Window) -> Option<bool> {
        window
            .within("log-sources")
            .find_all_by_role(gpui_kit::Role::ComboBox)
            .first()
            .and_then(|picker| picker.expanded())
    }

    /// The filters popover's footer band, found by id inside the popover scope.
    fn logs_filters_footer(window: &mut gpui_kit::Window) -> ElementSnapshot {
        window
            .within("logs-filters-popover")
            .elements()
            .into_iter()
            .find(|element| {
                element.path().last()
                    == Some(&gpui_kit::ElementId::Name("logs-filters-footer".into()))
            })
            .expect("the filters popover paints its footer band")
    }

    /// The highest edge of a named element, so a body can be placed below a header.
    fn top_of(window: &mut gpui_kit::Window, scope: &'static str) -> f32 {
        window
            .within(scope)
            .elements()
            .iter()
            .map(|element| element.bounds().top().as_f32())
            .fold(f32::INFINITY, f32::min)
    }

    /// How tall a named element's contents are, so a page header can be proven one row.
    fn row_height(window: &mut gpui_kit::Window, scope: &'static str) -> f32 {
        bottom_of(window, scope) - top_of(window, scope)
    }

    /// A Script long enough to overflow the Editor's list.
    fn forty_line_script() -> Vec<crate::script::ScriptLine> {
        (0..40u64)
            .map(|index| crate::script::ScriptLine {
                text: format!("Line {index}"),
                start_ms: Some(index * 1_000),
                end_ms: Some(index * 1_000 + 1_000),
                voice: None,
            })
            .collect()
    }

    /// Saves `lines` into `project` and opens its Editor.
    fn open_editor_with_script(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        app: &Entity<BedubApp>,
        project: &Project,
        lines: &[ScriptLine],
    ) {
        app.update(cx, |app, _| {
            app.store.save_script(&project.id, lines).unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
    }

    /// A Script line spoken by the first catalogue Model.
    fn downloaded_line(text: &str) -> ScriptLine {
        ScriptLine {
            text: text.to_owned(),
            start_ms: Some(0),
            end_ms: Some(2_000),
            voice: Some(models::CATALOGUE[0].voice.name.to_owned()),
        }
    }

    /// Opens `project` and types an Unsaved draft into the Composer.
    fn open_project_with_draft(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        app: &Entity<BedubApp>,
        project: &Project,
        text: &str,
    ) {
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input(text, cx);
            window.render_frame(cx);
        })
        .unwrap();
    }

    /// Asserts the discard confirmation alert is open with its canonical copy and actions.
    fn assert_discard_alert(window: &mut gpui_kit::Window) {
        assert!(
            window.try_find("discard-unsaved-confirm").is_some(),
            "the discard confirmation is open"
        );
        let alert = window.find_by_label("Discard unsaved changes?");
        assert_eq!(
            alert.description(),
            Some("Leaving the Editor will discard the unsaved Script line.")
        );
        let cancel = window.find("discard-unsaved-cancel");
        let discard = window.find("discard-unsaved-confirm");
        assert_eq!(cancel.label(), Some("Cancel"));
        assert_eq!(discard.label(), Some("Discard"));
        assert_eq!(
            cancel.focused(),
            Some(true),
            "Cancel is the focused, safe action"
        );
        assert!(
            cancel.bounds().origin.x < discard.bounds().origin.x,
            "Cancel is first and Discard last"
        );
    }

    /// Opens an edited Line dialog over a downloaded line with seeded playback.
    fn open_edited_line_dialog_with_seeded_playback(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        app: &Entity<BedubApp>,
        dir: &Path,
        project: &Project,
    ) {
        open_editor_with_script(cx, window, app, project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.input("!", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let path = dir.join(&project.id).join("audio").join("0001.wav");
        cx.update_window(window, |_, _, cx| {
            app.update(cx, |app, cx| {
                app.line_player.update(cx, |player, _| {
                    player.test_seed(0, path, Duration::from_secs(2), true, Duration::ZERO);
                });
            });
        })
        .unwrap();
    }

    /// Opens Settings over the Editor, then goes Back so Forward targets Settings.
    fn open_editor_with_settings_ahead(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        app: &Entity<BedubApp>,
        project: &Project,
    ) {
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            app.update(cx, |app, cx| app.open_settings(window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(!settings_open(cx, app), "Back returns to the Editor");
    }

    /// A Synthesis runner that records the worker's calls and never touches a GPU.
    struct FakeEngine(Arc<Mutex<Vec<String>>>);

    impl Runner for FakeEngine {
        fn load(
            &mut self,
            model: &'static Model,
            _dir: &Path,
            _cancel: &CancelToken,
        ) -> Result<(), String> {
            self.0.lock().unwrap().push(format!("load {}", model.repo));
            Ok(())
        }

        fn synthesize(&mut self, text: &str, _cancel: &CancelToken) -> Result<Vec<u8>, String> {
            self.0.lock().unwrap().push(format!("synthesize {text}"));
            let mut wav = Vec::new();
            crate::wav::write_wav(&mut wav, &[0.0, 0.5, -0.5, 0.0], 24_000)
                .map_err(|error| error.to_string())?;
            Ok(wav)
        }

        fn unload(&mut self) {
            self.0.lock().unwrap().push("unload".to_owned());
        }
    }

    /// Holds a runner's `synthesize` until the test lets it continue.
    #[derive(Default)]
    struct Gate {
        paused: Mutex<bool>,
        changed: Condvar,
    }

    impl Gate {
        fn pause(&self) {
            *self.paused.lock().unwrap() = true;
        }

        fn enter(&self) {
            let mut paused = self.paused.lock().unwrap();
            while *paused {
                paused = self.changed.wait(paused).unwrap();
            }
        }

        fn resume(&self) {
            *self.paused.lock().unwrap() = false;
            self.changed.notify_all();
        }
    }

    /// Resumes the gate when a test unwinds, so a failed assertion cannot leave the
    /// worker blocked and stall the engine's Drop.
    struct ResumeOnDrop(Arc<Gate>);

    impl Drop for ResumeOnDrop {
        fn drop(&mut self) {
            self.0.resume();
        }
    }

    /// A runner that fails every Synthesis and records the submits.
    struct FailingEngine {
        cause: &'static str,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl Runner for FailingEngine {
        fn load(
            &mut self,
            _model: &'static Model,
            _dir: &Path,
            _cancel: &CancelToken,
        ) -> Result<(), String> {
            Ok(())
        }

        fn synthesize(&mut self, text: &str, _cancel: &CancelToken) -> Result<Vec<u8>, String> {
            self.calls.lock().unwrap().push(text.to_owned());
            Err(self.cause.to_owned())
        }

        fn unload(&mut self) {}
    }

    /// A runner that holds its job and then fails, keeping the success path (and the
    /// OS opener) out of the window test.
    struct GatedEngine {
        gate: Arc<Gate>,
        cause: &'static str,
    }

    impl Runner for GatedEngine {
        fn load(
            &mut self,
            _model: &'static Model,
            _dir: &Path,
            _cancel: &CancelToken,
        ) -> Result<(), String> {
            Ok(())
        }

        fn synthesize(&mut self, _text: &str, cancel: &CancelToken) -> Result<Vec<u8>, String> {
            self.gate.enter();
            match cancel.is_cancelled() {
                true => Err("cancelled".to_owned()),
                false => Err(self.cause.to_owned()),
            }
        }

        fn unload(&mut self) {}
    }

    /// A runner whose load and synthesize wait on separate gates, so a window test
    /// can observe every staged status before the job moves on.
    struct StagedEngine {
        calls: Arc<Mutex<Vec<String>>>,
        load_gate: Arc<Gate>,
        synth_gate: Arc<Gate>,
    }

    impl Runner for StagedEngine {
        fn load(
            &mut self,
            model: &'static Model,
            _dir: &Path,
            cancel: &CancelToken,
        ) -> Result<(), String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("load {}", model.repo));
            self.load_gate.enter();
            match cancel.is_cancelled() {
                true => Err("cancelled".to_owned()),
                false => Ok(()),
            }
        }

        fn synthesize(&mut self, text: &str, cancel: &CancelToken) -> Result<Vec<u8>, String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("synthesize {text}"));
            self.synth_gate.enter();
            if cancel.is_cancelled() {
                return Err("cancelled".to_owned());
            }
            let mut wav = Vec::new();
            // One second, so an inactive player is distinguishable from a ready Take by its time.
            crate::wav::write_wav(&mut wav, &vec![0.0; 24_000], 24_000)
                .map_err(|error| error.to_string())?;
            Ok(wav)
        }

        fn unload(&mut self) {
            self.calls.lock().unwrap().push("unload".to_owned());
        }
    }

    /// A runner that succeeds once so a take exists, then fails the next job.
    struct SuccessThenFailEngine {
        calls: Arc<Mutex<Vec<String>>>,
        succeeded: bool,
    }

    impl Runner for SuccessThenFailEngine {
        fn load(
            &mut self,
            _model: &'static Model,
            _dir: &Path,
            _cancel: &CancelToken,
        ) -> Result<(), String> {
            Ok(())
        }

        fn synthesize(&mut self, text: &str, _cancel: &CancelToken) -> Result<Vec<u8>, String> {
            self.calls.lock().unwrap().push(text.to_owned());
            if self.succeeded {
                return Err("Synthesis failed: injected".to_owned());
            }
            self.succeeded = true;
            let mut wav = Vec::new();
            crate::wav::write_wav(&mut wav, &[0.0, 0.5, -0.5, 0.0], 24_000)
                .map_err(|error| error.to_string())?;
            Ok(wav)
        }

        fn unload(&mut self) {}
    }

    fn open_bedub(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<BedubApp>) {
        let (window, app, _engine) = open_bedub_with_engine(cx);
        (window, app)
    }

    /// Opens the Browser with a fake Synthesis engine that records the runner's calls.
    fn open_bedub_with_engine(
        cx: &mut TestAppContext,
    ) -> (AnyWindowHandle, Entity<BedubApp>, Arc<Mutex<Vec<String>>>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            crate::theme::init(cx);
        });
        let engine = Arc::new(Mutex::new(Vec::new()));
        let (window, app) = cx
            .update(|cx| {
                gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                    cx.new(|cx| BedubApp::new(window, cx))
                })
            })
            .map(|(window, app)| {
                // Tests must never touch the real Models folder, the network or a GPU.
                let root =
                    std::env::temp_dir().join(format!("bedub-test-downloads-{}", now_millis()));
                let synthesis_dir =
                    std::env::temp_dir().join(format!("bedub-test-synthesis-{}", now_millis()));
                let fake = Arc::clone(&engine);
                app.update(cx, |app, _| {
                    app.downloads = Downloads::at(root, "http://127.0.0.1:1");
                    app.synthesis = Synthesis::with_runner(
                        PathBuf::from("synthesis"),
                        Box::new(FakeEngine(fake)),
                    );
                    app.synthesis_dir = synthesis_dir;
                    app.open_test_voice = |_| Ok(());
                });
                (window, app)
            })
            .expect("open the Bedub window");
        (window, app, engine)
    }

    fn open_bedub_with_project(
        cx: &mut TestAppContext,
        label: &str,
    ) -> (AnyWindowHandle, Entity<BedubApp>, PathBuf, Project) {
        let (window, app) = open_bedub(cx);
        let dir =
            std::env::temp_dir().join(format!("bedub-title-bar-menus-{label}-{}", now_millis()));
        fs::create_dir_all(&dir).unwrap();
        let store = Store::at(dir.clone());
        let project = store.create("Test Project", &dir).unwrap();
        app.update(cx, |app, _| {
            app.store = store;
            app.projects = vec![project.clone()];
        });
        (window, app, dir, project)
    }

    /// Opens the Browser with Alpha and Beta, newest updated first.
    fn open_browser_with_two_projects(
        cx: &mut TestAppContext,
    ) -> (AnyWindowHandle, Entity<BedubApp>, PathBuf) {
        let (window, app) = open_bedub(cx);
        let dir = std::env::temp_dir().join(format!("bedub-browser-{}", now_millis()));
        fs::create_dir_all(&dir).unwrap();
        let store = Store::at(dir.clone());
        let mut alpha = store.create("Alpha", &dir).unwrap();
        alpha.updated_at = 1;
        let mut beta = store.create("Beta", &dir).unwrap();
        beta.updated_at = 2;
        app.update(cx, |app, _| {
            app.store = store;
            app.projects = vec![alpha, beta];
        });
        (window, app, dir)
    }

    /// Opens the Logs page over three known entries in a temp folder of its own.
    async fn open_logs_page(
        cx: &mut TestAppContext,
        label: &str,
    ) -> (AnyWindowHandle, Entity<BedubApp>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("bedub-logs-page-{label}-{}", now_millis()));
        fs::create_dir_all(&dir).unwrap();
        let lines = [
            r#"{"timestamp":"2026-12-18T10:00:00.000Z","level":"INFO","message":"Bedub started","source":"app","target":"bedub"}"#,
            r#"{"timestamp":"2026-12-18T10:00:01.000Z","level":"INFO","message":"Opened project","source":"project","project":"42","target":"bedub"}"#,
            r#"{"timestamp":"2026-12-18T10:00:02.000Z","level":"ERROR","message":"Download failed","source":"download","model":"repo","target":"bedub"}"#,
        ]
        .join("\n")
            + "\n";
        fs::write(dir.join("bedub.2026-12-18.jsonl"), lines).unwrap();

        let (window, app) = open_bedub(cx);
        app.update(cx, |app, cx| {
            app.logs_page
                .update(cx, |page, _| page.set_dir(dir.clone()));
        });

        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(1usize, cx); // Changelog, Logs
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).logs_page.read(cx).is_open()
        })
        .await;
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            !app.read(cx).logs_page.read(cx).is_loading()
        })
        .await;
        (window, app, dir)
    }

    /// Opens one title-bar menu and leaves it on screen for the caller's assertions.
    fn open_menu(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App, trigger: &'static str) {
        window.render_frame(cx);
        window.click(trigger, cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("popup-menu").label(),
            Some(trigger),
            "the {trigger} panel still opens"
        );
    }

    /// Asserts every Edit item is disabled, as it is with no text field focused.
    fn assert_edit_items_disabled(window: &mut gpui_kit::Window) {
        for item in ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"] {
            assert_eq!(
                window.within("popup-menu").find_by_label(item).disabled(),
                Some(true),
                "{item} is disabled without a focused text field"
            );
        }
    }

    /// Focuses the Project Browser search field and types a query.
    fn type_search(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App, query: &str) {
        window.click("search", cx);
        window.input(query, cx);
    }

    /// Dismisses the open title-bar menu and waits for it to leave the screen.
    async fn dismiss_menu(cx: &mut TestAppContext, window: AnyWindowHandle) {
        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;
    }

    async fn open_each_menu(cx: &mut TestAppContext, window: AnyWindowHandle) {
        for trigger in ["File", "Edit", "Help"] {
            cx.update_window(window, |_, window, cx| open_menu(window, cx, trigger))
                .unwrap();
            dismiss_menu(cx, window).await;
        }
    }

    async fn open_settings_from_the_file_menu(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        app: &Entity<BedubApp>,
    ) {
        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "File");
            window.within("popup-menu").click(0usize, cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).settings_open)
            .await;
    }

    fn click_options(button: MouseButton) -> ClickOptions {
        ClickOptions::new().with_button(button)
    }

    fn settings_open(cx: &TestAppContext, app: &Entity<BedubApp>) -> bool {
        cx.read(|cx| app.read(cx).settings_open)
    }

    /// Clicks a Settings section row in the sidebar, by its index there.
    fn select_settings_section(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        section: SettingsSection,
    ) {
        let index = SettingsSection::ALL
            .iter()
            .position(|candidate| *candidate == section)
            .expect("a settings section");
        cx.update_window(window, |_, window, cx| {
            window
                .within("settings-sidebar")
                .click(format!("0-{index}"), cx);
        })
        .unwrap();
    }

    async fn close_project_disabled(cx: &mut TestAppContext, window: AnyWindowHandle) -> bool {
        let disabled = cx
            .update_window(window, |_, window, cx| {
                open_menu(window, cx, "File");
                window
                    .within("popup-menu")
                    .find_by_label("Close Project")
                    .disabled()
                    .unwrap_or(false)
            })
            .unwrap();
        dismiss_menu(cx, window).await;
        disabled
    }

    fn menu_labels(menu: &str, state: MenuState) -> Vec<String> {
        let menus = app_menus(state);
        let found = menus
            .iter()
            .find(|candidate| candidate.name == menu)
            .unwrap_or_else(|| panic!("a {menu} menu"));
        found
            .items
            .iter()
            .map(|item| match item {
                MenuItem::Action { name, .. } => name.to_string(),
                MenuItem::Separator => "-".to_owned(),
                _ => panic!("{menu} holds only actions and separators"),
            })
            .collect()
    }

    fn menu_item_disabled(menu: &str, item: &str, state: MenuState) -> bool {
        app_menus(state)
            .into_iter()
            .find(|candidate| candidate.name.as_ref() == menu)
            .and_then(|menu| {
                menu.items.into_iter().find_map(|entry| match entry {
                    MenuItem::Action { name, disabled, .. } if name.as_ref() == item => {
                        Some(disabled)
                    }
                    _ => None,
                })
            })
            .unwrap_or_else(|| panic!("a {item} item in the {menu} menu"))
    }

    /// A menu state whose focused field has these text capabilities.
    fn text_state(
        capabilities: InputContextMenuCapabilities,
        text: &str,
        all_selected: bool,
    ) -> MenuState {
        MenuState {
            has_project: false,
            text: Some(TextFieldSnapshot {
                capabilities,
                has_text: !text.is_empty(),
                all_selected,
            }),
        }
    }

    #[test]
    fn edit_offers_text_actions_in_groups() {
        assert_eq!(
            menu_labels("Edit", MenuState::default()),
            [
                "Undo",
                "Redo",
                "-",
                "Cut",
                "Copy",
                "Paste",
                "-",
                "Select All"
            ]
        );
    }

    #[test]
    fn edit_items_need_a_focused_text_field() {
        for item in ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"] {
            assert!(
                menu_item_disabled("Edit", item, MenuState::default()),
                "{item} is disabled without a text field"
            );
        }
    }

    #[test]
    fn cut_and_copy_require_a_selection() {
        let no_selection = text_state(InputContextMenuCapabilities::new(), "bedub", false);
        let selection = text_state(
            InputContextMenuCapabilities::new().selection(true),
            "bedub",
            false,
        );
        for item in ["Cut", "Copy"] {
            assert!(
                menu_item_disabled("Edit", item, no_selection),
                "{item} needs a selection"
            );
            assert!(
                !menu_item_disabled("Edit", item, selection),
                "{item} acts on a selection"
            );
        }
    }

    #[test]
    fn copy_stays_available_in_a_read_only_field_but_cut_does_not() {
        let read_only = text_state(
            InputContextMenuCapabilities::new()
                .readonly(true)
                .selection(true),
            "bedub",
            false,
        );
        assert!(!menu_item_disabled("Edit", "Copy", read_only));
        assert!(menu_item_disabled("Edit", "Cut", read_only));
    }

    #[test]
    fn undo_redo_and_paste_require_an_editable_field() {
        // An editable field with no text is an empty history; Undo and Redo stay enabled.
        let editable = text_state(InputContextMenuCapabilities::new(), "", false);
        let read_only = text_state(
            InputContextMenuCapabilities::new().readonly(true),
            "",
            false,
        );
        for item in ["Undo", "Redo", "Paste"] {
            assert!(
                !menu_item_disabled("Edit", item, editable),
                "{item} is enabled in an editable field"
            );
            assert!(
                menu_item_disabled("Edit", item, read_only),
                "{item} is disabled in a read-only field"
            );
        }
    }

    #[test]
    fn select_all_needs_text_that_is_not_already_all_selected() {
        assert!(menu_item_disabled(
            "Edit",
            "Select All",
            text_state(InputContextMenuCapabilities::new(), "", false)
        ));
        assert!(menu_item_disabled(
            "Edit",
            "Select All",
            text_state(
                InputContextMenuCapabilities::new().selection(true),
                "bedub",
                true
            )
        ));
        assert!(!menu_item_disabled(
            "Edit",
            "Select All",
            text_state(InputContextMenuCapabilities::new(), "bedub", false)
        ));
        assert!(!menu_item_disabled(
            "Edit",
            "Select All",
            text_state(
                InputContextMenuCapabilities::new().readonly(true),
                "bedub",
                false
            )
        ));
    }

    #[test]
    fn help_offers_changelog_and_logs_then_about_bedub() {
        assert_eq!(
            menu_labels("Help", MenuState::default()),
            ["Changelog", "Logs", "-", "About Bedub"]
        );
    }

    #[test]
    fn file_offers_settings_then_the_project_then_exit() {
        assert_eq!(
            menu_labels("File", MenuState::default()),
            ["Settings", "-", "Close Project", "-", "Exit"]
        );
    }

    #[test]
    fn settings_is_enabled_with_or_without_a_project() {
        for has_project in [false, true] {
            assert!(
                !menu_item_disabled(
                    "File",
                    "Settings",
                    MenuState {
                        has_project,
                        ..Default::default()
                    },
                ),
                "Settings is enabled with has_project={has_project}"
            );
        }
    }

    #[test]
    fn close_project_is_disabled_until_a_project_opens() {
        let disabled = |has_project| {
            menu_item_disabled(
                "File",
                "Close Project",
                MenuState {
                    has_project,
                    ..Default::default()
                },
            )
        };

        assert!(disabled(false));
        assert!(!disabled(true));
    }

    #[test]
    fn grid_counts_columns_to_the_cap() {
        assert_eq!(grid_cols(320., CARD_MIN_WIDTH, GRID_MAX_COLS), 1);
        assert_eq!(grid_cols(1024., CARD_MIN_WIDTH, GRID_MAX_COLS), 4);
        assert_eq!(grid_cols(1600., CARD_MIN_WIDTH, GRID_MAX_COLS), 6);
        assert_eq!(grid_cols(2560., CARD_MIN_WIDTH, GRID_MAX_COLS), 6);
    }

    #[test]
    fn model_grid_counts_wider_cards_to_its_own_cap() {
        assert_eq!(
            grid_cols(320., MODEL_CARD_MIN_WIDTH, MODEL_GRID_MAX_COLS),
            1
        );
        assert_eq!(
            grid_cols(1024., MODEL_CARD_MIN_WIDTH, MODEL_GRID_MAX_COLS),
            3
        );
        assert_eq!(
            grid_cols(1216., MODEL_CARD_MIN_WIDTH, MODEL_GRID_MAX_COLS),
            4
        );
        assert_eq!(
            grid_cols(1600., MODEL_CARD_MIN_WIDTH, MODEL_GRID_MAX_COLS),
            4
        );
    }

    #[test]
    fn the_settings_catalogue_counts_columns_beside_the_sidebar() {
        // A 1600px window leaves a 1360px content column beside the sidebar; 1024 leaves 784.
        assert_eq!(
            grid_cols(1360., MODEL_CARD_MIN_WIDTH, MODEL_GRID_MAX_COLS),
            4
        );
        assert_eq!(
            grid_cols(784., MODEL_CARD_MIN_WIDTH, MODEL_GRID_MAX_COLS),
            2,
            "a normal window keeps more than one column"
        );
    }

    #[test]
    fn history_drops_the_forward_trail_after_a_new_navigation() {
        let mut history = History::new();
        history.record(Location::Editor("a".to_owned()));
        history.record(Location::Settings {
            under: Some("a".to_owned()),
        });

        history.index = 1;
        history.record(Location::Browser);

        assert_eq!(
            history.entries,
            [
                Location::Browser,
                Location::Editor("a".to_owned()),
                Location::Browser,
            ]
        );
        assert_eq!(history.index, 2);
    }

    #[test]
    fn history_does_not_duplicate_the_current_location() {
        let mut history = History::new();
        history.record(Location::Browser);

        assert_eq!(history.entries, [Location::Browser]);
        assert_eq!(history.index, 0);
    }

    #[test]
    fn history_disables_a_direction_whose_only_entry_was_skipped() {
        use crate::settings::NavigationMode;

        let available = |location: &Location| !matches!(location, Location::Editor(_));
        let gone = || Location::Editor("gone".to_owned());

        let forward = History {
            entries: vec![Location::Browser, gone()],
            index: 0,
            forward: None,
        };
        assert!(!forward.can_go_forward(NavigationMode::History, &Location::Browser, available));

        let back = History {
            entries: vec![gone(), Location::Browser],
            index: 1,
            forward: None,
        };
        assert!(!back.can_go_back(NavigationMode::History, &Location::Browser, available));
    }

    #[test]
    fn project_browser_mode_keeps_the_trail_and_remembers_the_forward_screen() {
        use crate::settings::NavigationMode;

        let available = |_: &Location| true;
        let editor = Location::Editor("a".to_owned());
        let settings = Location::Settings {
            under: Some("a".to_owned()),
        };
        let mut history = History::new();
        history.record(editor.clone());
        history.record(settings.clone());
        let mode = NavigationMode::ProjectBrowser;

        assert!(history.can_go_back(mode, &settings, available));
        assert!(!history.can_go_forward(mode, &settings, available));

        let target = history
            .back_target_index(mode, &settings, available)
            .expect("the Project Browser");
        history.commit_back(mode, target);
        assert_eq!(
            history.entries,
            [Location::Browser, editor.clone(), settings.clone()]
        );
        assert_eq!(history.index, 0);
        assert!(!history.can_go_back(mode, &Location::Browser, available));
        assert!(history.can_go_forward(mode, &Location::Browser, available));
        assert_eq!(
            history.forward_target_index(mode, &Location::Browser, available),
            Some(2)
        );

        let target = history
            .forward_target_index(mode, &Location::Browser, available)
            .expect("the remembered screen");
        history.commit_forward(mode, target);
        assert_eq!(history.index, 2);
        assert!(!history.can_go_forward(mode, &settings, available));

        let target = history
            .back_target_index(mode, &settings, available)
            .expect("the Project Browser");
        history.commit_back(mode, target);
        history.clear_forward();
        assert_eq!(history.entries, [Location::Browser]);
        assert_eq!(history.index, 0);
        assert!(!history.can_go_forward(mode, &Location::Browser, available));
    }

    #[test]
    fn queue_tone_prefers_failure_then_running_then_paused() {
        let mut downloads = [Download::default(), Download::default()];
        downloads[0].state = DownloadState::Paused;
        assert_eq!(queue_tone(&downloads), QueueTone::Paused);

        downloads[0].state = DownloadState::Downloading;
        assert_eq!(queue_tone(&downloads), QueueTone::Downloading);

        downloads[0].state = DownloadState::Removing;
        assert_eq!(queue_tone(&downloads), QueueTone::Downloading);

        downloads[1].state = DownloadState::Failed;
        assert_eq!(queue_tone(&downloads), QueueTone::Failed);
    }

    #[test]
    fn each_download_state_decides_its_queue_controls() {
        let cases = [
            (DownloadState::NotDownloaded, &[][..]),
            (
                DownloadState::Downloading,
                &[QueueAction::Pause, QueueAction::Cancel][..],
            ),
            (
                DownloadState::Paused,
                &[QueueAction::Resume, QueueAction::Cancel][..],
            ),
            (DownloadState::Downloaded, &[][..]),
            (
                DownloadState::Failed,
                &[QueueAction::Retry, QueueAction::Cancel][..],
            ),
            (DownloadState::Removing, &[][..]),
        ];
        for (state, actions) in cases {
            assert_eq!(queue_actions(state), actions, "{state:?}");
        }
    }

    #[gpui_kit::test]
    fn the_file_menu_panel_opens(cx: &mut TestAppContext) {
        let (window, _app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("File", cx);
            window.render_frame(cx);
            assert!(window.try_find("popup-menu").is_some(), "the File panel");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn each_title_bar_menu_opens_its_own_panel(cx: &mut TestAppContext) {
        let (window, _app) = open_bedub(cx);

        for (trigger, items) in [
            ("File", &["Settings", "Close Project", "Exit"][..]),
            (
                "Edit",
                &["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"][..],
            ),
            ("Help", &["Changelog", "Logs", "About Bedub"][..]),
        ] {
            cx.update_window(window, |_, window, cx| {
                open_menu(window, cx, trigger);
                let panel = window.find("popup-menu");
                assert!(
                    panel.bounds().size.width >= px(200.),
                    "the {trigger} panel fits its labels and shortcut hints"
                );
                for item in items {
                    assert!(
                        window
                            .within("popup-menu")
                            .try_find_by_label(item)
                            .is_some(),
                        "the {trigger} panel lists {item}"
                    );
                }
            })
            .unwrap();
            dismiss_menu(cx, window).await;
        }
    }

    #[gpui_kit::test]
    async fn edit_select_all_targets_the_search_field(cx: &mut TestAppContext) {
        let (window, _app) = open_bedub(cx);
        let select_all = menu_labels("Edit", MenuState::default())
            .iter()
            .position(|label| label == "Select All")
            .expect("Select All in the Edit menu");

        // Edit must act on the search field the press captured, not on the panel.
        cx.update_window(window, |_, window, cx| {
            type_search(window, cx, "bedub");
            open_menu(window, cx, "Edit");
            window.within("popup-menu").click(select_all, cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;

        // Deleting the selection proves Select All reached the field, not the panel.
        cx.update_window(window, |_, window, cx| {
            assert!(
                window.find("search").focused().unwrap_or(false),
                "focus returns to the search field"
            );
            window.press("backspace", cx);
            assert_eq!(
                window.find("search").value().unwrap_or_default(),
                "",
                "Select All selected the search field"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn edit_items_are_disabled_with_no_text_field_focused(cx: &mut TestAppContext) {
        let (window, _app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Edit");
            assert_edit_items_disabled(window);
            window.within("popup-menu").click(0usize, cx); // Undo
            assert!(
                window.try_find("popup-menu").is_some(),
                "a disabled Edit item does not activate"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn edit_items_follow_the_search_field_text_and_selection(cx: &mut TestAppContext) {
        let (window, _app) = open_bedub(cx);
        let assert_items = |window: &mut gpui_kit::Window, expected: &[(&str, bool)]| {
            for (item, disabled) in expected {
                assert_eq!(
                    window
                        .within("popup-menu")
                        .find_by_label(item)
                        .disabled()
                        .unwrap_or(false),
                    *disabled,
                    "{item}"
                );
            }
        };

        cx.update_window(window, |_, window, cx| {
            window.click("search", cx);
            open_menu(window, cx, "Edit");
            assert_items(
                window,
                &[
                    ("Undo", false),
                    ("Redo", false),
                    ("Cut", true),
                    ("Copy", true),
                    ("Paste", false),
                    ("Select All", true),
                ],
            );
        })
        .unwrap();
        dismiss_menu(cx, window).await;

        cx.update_window(window, |_, window, cx| {
            type_search(window, cx, "bedub");
            open_menu(window, cx, "Edit");
            assert_items(
                window,
                &[
                    ("Undo", false),
                    ("Redo", false),
                    ("Cut", true),
                    ("Copy", true),
                    ("Paste", false),
                    ("Select All", false),
                ],
            );
        })
        .unwrap();
        dismiss_menu(cx, window).await;

        cx.update_window(window, |_, window, cx| {
            window.click("search", cx);
            window.press("ctrl-a", cx);
            open_menu(window, cx, "Edit");
            assert_items(
                window,
                &[
                    ("Undo", false),
                    ("Redo", false),
                    ("Cut", false),
                    ("Copy", false),
                    ("Paste", false),
                    ("Select All", true),
                ],
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn dismissing_the_edit_menu_returns_focus_to_the_search_field(cx: &mut TestAppContext) {
        let (window, _app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            type_search(window, cx, "bedub");
            open_menu(window, cx, "Edit");
        })
        .unwrap();
        dismiss_menu(cx, window).await;

        cx.update_window(window, |_, window, _cx| {
            assert!(
                window.find("search").focused().unwrap_or(false),
                "Escape returns focus to the search field"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn file_menu_opens_the_settings_page(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("popup-menu").is_none(),
                "the File panel dismisses after Settings"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn settings_lists_every_section_and_remembers_the_chosen_one(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let sidebar = window.within("settings-sidebar");
            for section in SettingsSection::ALL {
                let row = sidebar.find_by_label(section.label());
                assert_eq!(
                    row.role(),
                    Some(gpui_kit::Role::TreeItem),
                    "the sidebar lists {}",
                    section.label()
                );
                assert_eq!(
                    row.selected(),
                    Some(section == SettingsSection::General),
                    "{} is selected only when chosen",
                    section.label()
                );
            }
            assert!(
                window.try_find("settings-sort-modified").is_some(),
                "General shows its form"
            );
            assert!(
                window.try_find("download-0").is_none(),
                "General holds no catalogue"
            );
        })
        .unwrap();

        select_settings_section(cx, window, SettingsSection::Models);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window
                    .within("settings-sidebar")
                    .find_by_label("Models")
                    .selected(),
                Some(true),
                "the chosen section is highlighted"
            );
            assert!(
                drawn_under(window, "settings-header", "Models"),
                "the header names the selected section"
            );
            assert!(
                window.try_find("download-0").is_some(),
                "Models shows the catalogue"
            );
        })
        .unwrap();

        // Leaving and reopening Settings restores the last section.
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.press("escape", cx);
        })
        .unwrap();
        assert!(!settings_open(cx, &app), "Escape leaves Settings");
        open_settings_from_the_file_menu(cx, window, &app).await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window
                    .within("settings-sidebar")
                    .find_by_label("Models")
                    .selected(),
                Some(true),
                "Settings reopens on the section viewed last"
            );
            assert!(
                window.try_find("download-0").is_some(),
                "the catalogue returns with the remembered section"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn settings_forms_persist_every_change(cx: &mut TestAppContext) {
        let (window, app, projects_dir) = open_browser_with_two_projects(cx);
        let dir = std::env::temp_dir().join(format!("bedub-settings-form-{}", now_millis()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        app.update(cx, |app, _| app.settings_path = path.clone());
        open_settings_from_the_file_menu(cx, window, &app).await;

        // General: choosing a default sort writes it.
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("settings-sort-modified").is_some(),
                "the form shows the current default"
            );
            assert!(
                !drawn(window, "How the Project Browser opens."),
                "the settings card shows no section description"
            );
            let card = window.find("settings-card").bounds();
            let sort = window.find("settings-sort-name").bounds();
            assert!(
                (sort.right() - (card.right() - px(16.))).abs() <= px(1.5),
                "compact sort choices align to the card's right edge"
            );
            assert!(
                window.try_find("settings-divider-1").is_some(),
                "a divider sits between the two General rows"
            );
            assert!(
                window.try_find("settings-divider-2").is_none(),
                "no divider follows the last General row"
            );
            assert!(
                drawn(window, "Back and Forward"),
                "General offers the Back and Forward setting"
            );
            window.click("settings-sort-name", cx);
            window.click("settings-navigation-project-browser", cx);
        })
        .unwrap();
        assert_eq!(crate::settings::load(&path).sort, Sort::Name);
        assert_eq!(
            crate::settings::load(&path).navigation_mode,
            crate::settings::NavigationMode::ProjectBrowser
        );

        // Editor: the auto-save switch and drag speed slider persist.
        select_settings_section(cx, window, SettingsSection::Editor);
        cx.update_window(window, |_, window, cx| {
            window.click("settings-auto-save", cx);
            window.render_frame(cx);
            assert!(drawn(window, "Time field drag speed"));
            assert!(
                !drawn(window, "How the Script editor saves and edits."),
                "the settings card shows no section description"
            );
            let card = window.find("settings-card").bounds();
            let switch = window.find("settings-auto-save").bounds();
            assert!(
                (switch.right() - (card.right() - px(16.))).abs() <= px(1.),
                "settings controls align to the card's right edge"
            );
            let divider = window.find("settings-divider-1").bounds();
            assert!(
                (divider.left() - (card.left() + px(16.))).abs() <= px(1.5)
                    && (divider.right() - (card.right() - px(16.))).abs() <= px(1.5),
                "the divider is inset to the card's content padding"
            );
            assert!(
                window.try_find("settings-divider-3").is_none(),
                "no divider follows the last row"
            );
            assert!(
                window.try_find("settings-divider-2").is_some(),
                "a divider sits between drag speed and Subtitle import"
            );
            let auto_save = text_bounds(window, "Auto-save");
            let drag_speed = text_bounds(window, "Time field drag speed");
            assert!(
                auto_save.bottom() <= divider.top() && divider.bottom() <= drag_speed.top(),
                "a divider separates adjacent settings rows"
            );
            let slider = window.find("settings-time-drag-speed").bounds();
            assert!(
                (slider.left().as_f32() - (card.left().as_f32() + 16. + 360. + 24. + 16.)).abs()
                    <= 1.,
                "the slider sits 24px after the label column, plus its 16px inset"
            );
            assert!(
                (slider.right().as_f32() - (card.right().as_f32() - 16. - 16.)).abs() <= 1.,
                "the slider keeps the card padding and 16px inset on the right"
            );
            let mut tick_centers = Vec::new();
            for index in 0..5 {
                let tick = window
                    .find(ElementId::Name(
                        format!("settings-time-drag-speed-tick-{index}").into(),
                    ))
                    .bounds();
                assert_eq!(
                    (tick.size.width, tick.size.height),
                    (px(1.), px(4.)),
                    "tick {index} is 1x4px"
                );
                assert!(
                    tick.top() >= slider.bottom() - px(1.),
                    "tick {index} sits under the slider track"
                );
                let stop = slider.left().as_f32() + slider.size.width.as_f32() * index as f32 / 4.;
                let center = tick.left().as_f32() + tick.size.width.as_f32() / 2.;
                assert!(
                    (center - stop).abs() <= 1.,
                    "tick {index} sits at its slider stop"
                );
                tick_centers.push(center);
            }
            for (index, label) in [
                "0.25\u{00d7}",
                "0.5\u{00d7}",
                "1\u{00d7}",
                "2\u{00d7}",
                "4\u{00d7}",
            ]
            .iter()
            .enumerate()
            {
                let bounds = text_bounds(window, label);
                let center = bounds.left().as_f32() + bounds.size.width.as_f32() / 2.;
                let stop = slider.left().as_f32() + slider.size.width.as_f32() * index as f32 / 4.;
                assert!(
                    (center - stop).abs() <= 1.,
                    "{label} is centered on its slider stop"
                );
                assert!(
                    (center - tick_centers[index]).abs() <= 1.,
                    "{label} is centered under its tick"
                );
                assert!(
                    bounds.left() >= card.left() && bounds.right() <= card.right(),
                    "{label} stays fully visible inside the card"
                );
            }
            window.click_at(
                "settings-time-drag-speed",
                point(
                    px(slider.size.width.as_f32() * 0.75),
                    slider.size.height / 2.,
                ),
                cx,
            );
            assert!(
                drawn(window, "Subtitle import"),
                "Editor offers the Subtitle import setting"
            );
            window.click("settings-import-replace", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(!crate::settings::load(&path).auto_save);
        assert_eq!(crate::settings::load(&path).time_field_drag_speed, 2.0);
        assert_eq!(
            crate::settings::load(&path).subtitle_import,
            crate::settings::SubtitleImport::Replace
        );

        // Downloads: resume at startup persists.
        select_settings_section(cx, window, SettingsSection::Downloads);
        cx.update_window(window, |_, window, cx| {
            window.click("settings-resume-downloads", cx);
        })
        .unwrap();
        assert!(crate::settings::load(&path).resume_downloads);

        // Advanced: the data folder and its action.
        select_settings_section(cx, window, SettingsSection::Advanced);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, &app_data_dir().display().to_string()),
                "the form names the data folder"
            );
            assert!(
                !drawn(window, "Where Bedub keeps its data."),
                "the settings card shows no section description"
            );
            assert!(
                window.try_find("settings-open-data").is_some(),
                "the folder can be opened"
            );
            let card = window.find("settings-card").bounds();
            let open_data = window.find("settings-open-data").bounds();
            assert!(
                (open_data.right() - (card.right() - px(16.))).abs() <= px(1.5),
                "the Open folder button aligns to the card's right edge"
            );
        })
        .unwrap();

        // Back to the Browser: the chosen default reorders the open grid.
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                text_origin(window, "Alpha") < text_origin(window, "Beta"),
                "the chosen default reorders the Browser"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(projects_dir);
    }

    #[gpui_kit::test]
    async fn the_models_section_downloads_its_models(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("download-0").is_some(),
                "the catalogue replaces the placeholder"
            );
            window.click("download-0", cx);
        })
        .unwrap();

        assert_eq!(
            cx.read(|cx| app.read(cx).downloads[0].state),
            DownloadState::Downloading,
            "Download acts from the Models section"
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("pause-0", cx);
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).downloads[0].state),
            DownloadState::Paused,
            "Pause acts from the Models section"
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("resume-0", cx);
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).downloads[0].state),
            DownloadState::Downloading,
            "Resume acts from the Models section"
        );
    }

    #[gpui_kit::test]
    async fn model_cards_show_the_model_identity_dots(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            for (index, model) in models::CATALOGUE.iter().enumerate() {
                let dot = window.find(format!("model-card-{index}-dot")).bounds();
                assert_eq!(
                    (dot.size.width, dot.size.height),
                    (px(8.), px(8.)),
                    "{} card shows an 8px Model dot",
                    model.voice.name
                );
                let name = text_bounds(window, model.voice.name);
                assert!(
                    dot.right() <= name.left() && name.left() - dot.right() <= px(12.),
                    "the Model dot sits immediately before {}: {:?} vs {:?}",
                    model.voice.name,
                    dot,
                    name
                );
            }
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn cancelling_a_download_from_the_queue_asks_first_and_keep_leaves_it_paused(
        cx: &mut TestAppContext,
    ) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("download-0", cx);
            window.render_frame(cx);
            window.click("pause-0", cx);
            window.render_frame(cx);
            window.click("downloads", cx);
            window.render_frame(cx);
            window.click("queue-cancel-0", cx);
        })
        .unwrap();

        assert_eq!(
            cx.read(|cx| app.read(cx).downloads[0].state),
            DownloadState::Paused,
            "Cancel asks before it discards the files"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("cancel-download-confirm").is_some(),
                "the alert offers the destructive action"
            );
            window.click("cancel-download-keep", cx);
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).downloads[0].state),
            DownloadState::Paused,
            "Keep leaves the download paused"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("cancel-download-confirm").is_none(),
                "Keep dismisses the alert"
            );
            window.click("downloads", cx);
            window.render_frame(cx);
            window.click("queue-cancel-0", cx);
        })
        .unwrap();

        assert_eq!(
            cx.read(|cx| app.read(cx).downloads[0].state),
            DownloadState::Paused,
            "a second Cancel asks again"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("cancel-download-confirm").is_some(),
                "the alert returns after Keep"
            );
            window.click("cancel-download-confirm", cx);
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).downloads[0].state),
            DownloadState::Removing,
            "confirming starts removing the stored files"
        );
    }

    #[gpui_kit::test]
    async fn deleting_a_model_releases_its_resident_engine_session(cx: &mut TestAppContext) {
        let (window, app, engine) = open_bedub_with_engine(cx);
        app.update(cx, |app, _| app.synthesis.submit(0, "text"));
        cx.wait_for(window, UI_TIMEOUT, |_, _| {
            engine
                .lock()
                .unwrap()
                .iter()
                .any(|event| event == "synthesize text")
        })
        .await;

        app.update(cx, |app, cx| app.delete_download(0, cx));

        cx.wait_for(window, UI_TIMEOUT, |_, _| {
            engine.lock().unwrap().last().map(String::as_str) == Some("unload")
        })
        .await;
    }

    #[gpui_kit::test]
    async fn cancelling_a_download_releases_its_resident_engine_session(cx: &mut TestAppContext) {
        let (window, app, engine) = open_bedub_with_engine(cx);
        app.update(cx, |app, _| app.synthesis.submit(0, "text"));
        cx.wait_for(window, UI_TIMEOUT, |_, _| {
            engine
                .lock()
                .unwrap()
                .iter()
                .any(|event| event == "synthesize text")
        })
        .await;

        app.update(cx, |app, cx| app.cancel_download(0, cx));

        cx.wait_for(window, UI_TIMEOUT, |_, _| {
            engine.lock().unwrap().last().map(String::as_str) == Some("unload")
        })
        .await;
    }

    #[gpui_kit::test]
    async fn opening_settings_saves_the_script_and_back_returns_to_the_editor(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "settings-save");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Saved line", cx);
            window.press("enter", cx);
        })
        .unwrap();

        open_settings_from_the_file_menu(cx, window, &app).await;
        let (script, open) = cx.read(|cx| {
            let app = app.read(cx);
            let script = app
                .store
                .list()
                .into_iter()
                .find(|candidate| candidate.id == project.id)
                .expect("the project")
                .script;
            (
                script,
                app.open_script
                    .as_ref()
                    .map(|open| open.project().id.clone()),
            )
        });
        assert_eq!(script.len(), 1, "Settings saves the Script");
        assert_eq!(script[0].text, "Saved line");
        assert_eq!(
            open,
            Some(project.id.clone()),
            "Settings keeps the Project open"
        );

        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(!settings_open(cx, &app));
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Back returns to the Editor with the Project open"
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn keyboard_back_and_forward_share_the_navigation_history(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(!settings_open(cx, &app), "Alt+Left goes Back");
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Back returns to the Project Browser when no Project is open"
        );

        cx.update_window(window, |_, window, cx| window.press("alt-right", cx))
            .unwrap();
        assert!(settings_open(cx, &app), "Alt+Right goes Forward");
    }

    #[gpui_kit::test]
    async fn project_browser_mode_back_goes_to_browser_and_forward_returns_to_the_last_screen(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "browser-mode-nav");
        app.update(cx, |app, cx| {
            app.set_navigation_mode(crate::settings::NavigationMode::ProjectBrowser, cx);
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        open_settings_from_the_file_menu(cx, window, &app).await;

        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(!settings_open(cx, &app));
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Back returns all the way to the Project Browser"
        );

        cx.update_window(window, |_, window, cx| window.press("alt-right", cx))
            .unwrap();
        assert!(
            settings_open(cx, &app),
            "Forward returns to the last screen (Settings), not the Editor"
        );
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "Forward to Settings returns with its Project"
        );

        cx.update_window(window, |_, window, cx| {
            window.press("alt-right", cx);
        })
        .unwrap();
        assert!(settings_open(cx, &app), "Forward has nowhere further to go");

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("nav-back", cx);
        })
        .unwrap();
        assert!(!settings_open(cx, &app));
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "title bar Back follows the same rule"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("nav-forward", cx);
        })
        .unwrap();
        assert!(
            settings_open(cx, &app),
            "title bar Forward follows the same rule"
        );

        cx.update_window(window, |_, window, cx| {
            window.within("settings-sidebar").click_with_options(
                "0-2",
                click_options(MouseButton::Navigate(NavigationDirection::Back)),
                cx,
            );
        })
        .unwrap();
        assert!(!settings_open(cx, &app));
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "mouse Back returns all the way to the Project Browser"
        );

        cx.update_window(window, |_, window, cx| {
            window.click_with_options(
                "search",
                click_options(MouseButton::Navigate(NavigationDirection::Forward)),
                cx,
            );
        })
        .unwrap();
        assert!(
            settings_open(cx, &app),
            "mouse Forward returns to the screen left before Back"
        );
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "mouse Forward restores the Project"
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn title_bar_navigation_buttons_disable_when_there_is_no_destination(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "nav-disabled");
        let assert_buttons = |window: &mut gpui_kit::Window,
                              cx: &mut gpui_kit::App,
                              back_disabled: bool,
                              forward_disabled: bool,
                              state: &str| {
            window.render_frame(cx);
            assert_eq!(
                window.find("nav-back").disabled() == Some(true),
                back_disabled,
                "{state}: Back disabled={back_disabled}"
            );
            assert_eq!(
                window.find("nav-forward").disabled() == Some(true),
                forward_disabled,
                "{state}: Forward disabled={forward_disabled}"
            );
        };

        cx.update_window(window, |_, window, cx| {
            assert_buttons(window, cx, true, true, "History at the Project Browser");

            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            assert_buttons(window, cx, false, true, "History in the Editor");

            window.click("nav-back", cx);
            assert_buttons(
                window,
                cx,
                true,
                false,
                "History back at the Project Browser",
            );

            app.update(cx, |app, cx| {
                app.set_navigation_mode(crate::settings::NavigationMode::ProjectBrowser, cx);
            });
            assert_buttons(
                window,
                cx,
                true,
                true,
                "Project Browser mode at the Project Browser after switching",
            );

            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            assert_buttons(
                window,
                cx,
                false,
                true,
                "Project Browser mode in the Editor",
            );

            window.click("nav-back", cx);
            assert_buttons(
                window,
                cx,
                true,
                false,
                "Project Browser mode back at the Project Browser",
            );

            window.click("nav-forward", cx);
            assert_buttons(
                window,
                cx,
                false,
                true,
                "Project Browser mode forward in the Editor",
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(dir);
    }

    async fn escape_dismisses_settings_to_the_editor(
        cx: &mut TestAppContext,
        mode: crate::settings::NavigationMode,
        label: &str,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, label);
        app.update(cx, |app, cx| app.set_navigation_mode(mode, cx));
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();

        open_settings_from_the_file_menu(cx, window, &app).await;
        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(!settings_open(cx, &app), "{label}: Escape leaves Settings");
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "{label}: Escape returns from Settings to the Editor underneath"
        );
        let _ = fs::remove_dir_all(dir);
    }

    async fn escape_dismisses_logs_to_settings(
        cx: &mut TestAppContext,
        mode: crate::settings::NavigationMode,
        label: &str,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, label);
        app.update(cx, |app, cx| app.set_navigation_mode(mode, cx));
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();

        open_settings_from_the_file_menu(cx, window, &app).await;
        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(1usize, cx); // Changelog, Logs
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).logs_page.read(cx).is_open()
        })
        .await;
        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(
            !cx.read(|cx| app.read(cx).logs_page.read(cx).is_open()),
            "{label}: Escape leaves Logs"
        );
        assert!(
            settings_open(cx, &app),
            "{label}: Escape returns from Logs to Settings underneath"
        );
        let _ = fs::remove_dir_all(dir);
    }

    async fn escape_dismisses_changelog_to_settings(
        cx: &mut TestAppContext,
        mode: crate::settings::NavigationMode,
        label: &str,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, label);
        app.update(cx, |app, cx| app.set_navigation_mode(mode, cx));
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();

        open_settings_from_the_file_menu(cx, window, &app).await;
        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(0usize, cx); // Changelog
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).changelog_open)
            .await;
        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(
            !cx.read(|cx| app.read(cx).changelog_open),
            "{label}: Escape leaves the Changelog"
        );
        assert!(
            settings_open(cx, &app),
            "{label}: Escape returns from the Changelog to Settings underneath"
        );
        let _ = fs::remove_dir_all(dir);
    }

    async fn escape_dismisses_settings_to_the_changelog(
        cx: &mut TestAppContext,
        mode: crate::settings::NavigationMode,
        label: &str,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, label);
        app.update(cx, |app, cx| app.set_navigation_mode(mode, cx));
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(0usize, cx); // Changelog
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).changelog_open)
            .await;
        open_settings_from_the_file_menu(cx, window, &app).await;
        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).changelog_open),
            "{label}: Escape returns from Settings to the Changelog underneath"
        );
        assert!(!settings_open(cx, &app), "{label}: Settings closes");
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn escape_dismisses_settings_to_the_editor_in_history_mode(cx: &mut TestAppContext) {
        escape_dismisses_settings_to_the_editor(
            cx,
            crate::settings::NavigationMode::History,
            "escape-settings-history",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn escape_dismisses_settings_to_the_editor_in_project_browser_mode(
        cx: &mut TestAppContext,
    ) {
        escape_dismisses_settings_to_the_editor(
            cx,
            crate::settings::NavigationMode::ProjectBrowser,
            "escape-settings-project-browser",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn escape_dismisses_logs_to_settings_in_history_mode(cx: &mut TestAppContext) {
        escape_dismisses_logs_to_settings(
            cx,
            crate::settings::NavigationMode::History,
            "escape-logs-history",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn escape_dismisses_logs_to_settings_in_project_browser_mode(cx: &mut TestAppContext) {
        escape_dismisses_logs_to_settings(
            cx,
            crate::settings::NavigationMode::ProjectBrowser,
            "escape-logs-project-browser",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn escape_dismisses_changelog_to_settings_in_history_mode(cx: &mut TestAppContext) {
        escape_dismisses_changelog_to_settings(
            cx,
            crate::settings::NavigationMode::History,
            "escape-changelog-history",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn escape_dismisses_changelog_to_settings_in_project_browser_mode(
        cx: &mut TestAppContext,
    ) {
        escape_dismisses_changelog_to_settings(
            cx,
            crate::settings::NavigationMode::ProjectBrowser,
            "escape-changelog-project-browser",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn escape_dismisses_settings_to_the_changelog_in_history_mode(cx: &mut TestAppContext) {
        escape_dismisses_settings_to_the_changelog(
            cx,
            crate::settings::NavigationMode::History,
            "escape-over-settings-history",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn escape_dismisses_settings_to_the_changelog_in_project_browser_mode(
        cx: &mut TestAppContext,
    ) {
        escape_dismisses_settings_to_the_changelog(
            cx,
            crate::settings::NavigationMode::ProjectBrowser,
            "escape-over-settings-project-browser",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn project_browser_forward_restores_settings_and_escape_dismisses_to_editor(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "pb-forward-settings");
        app.update(cx, |app, cx| {
            app.set_navigation_mode(crate::settings::NavigationMode::ProjectBrowser, cx);
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        open_settings_from_the_file_menu(cx, window, &app).await;

        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(!settings_open(cx, &app));
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Back leaves Settings and closes the Project"
        );

        cx.update_window(window, |_, window, cx| window.press("alt-right", cx))
            .unwrap();
        assert!(settings_open(cx, &app), "Forward restores Settings");
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "Forward restores the Project behind Settings"
        );

        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(!settings_open(cx, &app), "Escape dismisses Settings");
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "Escape leaves the restored Editor underneath"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn project_browser_forward_restores_logs_and_escape_dismisses_to_settings(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "pb-forward-logs");
        app.update(cx, |app, cx| {
            app.set_navigation_mode(crate::settings::NavigationMode::ProjectBrowser, cx);
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        open_settings_from_the_file_menu(cx, window, &app).await;
        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(1usize, cx); // Changelog, Logs
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).logs_page.read(cx).is_open()
        })
        .await;

        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(
            !cx.read(|cx| app.read(cx).logs_page.read(cx).is_open()),
            "Back leaves Logs"
        );
        assert!(!settings_open(cx, &app), "Back closes Settings");
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Back closes the Project"
        );

        cx.update_window(window, |_, window, cx| window.press("alt-right", cx))
            .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).logs_page.read(cx).is_open()),
            "Forward restores Logs"
        );
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "Forward restores the Project behind Logs"
        );

        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(
            !cx.read(|cx| app.read(cx).logs_page.read(cx).is_open()),
            "Escape dismisses Logs"
        );
        assert!(
            settings_open(cx, &app),
            "Escape dismisses Logs to Settings underneath"
        );
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "Settings underneath keeps the Project open"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn project_browser_forward_restores_changelog_and_escape_dismisses_to_editor(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "pb-forward-changelog");
        app.update(cx, |app, cx| {
            app.set_navigation_mode(crate::settings::NavigationMode::ProjectBrowser, cx);
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(0usize, cx); // Changelog
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).changelog_open)
            .await;

        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(
            !cx.read(|cx| app.read(cx).changelog_open),
            "Back leaves Changelog"
        );
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Back closes the Project"
        );

        cx.update_window(window, |_, window, cx| window.press("alt-right", cx))
            .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).changelog_open),
            "Forward restores the Changelog"
        );
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "Forward restores the Project behind the Changelog"
        );

        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(
            !cx.read(|cx| app.read(cx).changelog_open),
            "Escape dismisses the Changelog"
        );
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "Escape leaves the restored Editor underneath"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn forward_and_escape_skip_a_deleted_project(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "deleted-project-trail");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        open_settings_from_the_file_menu(cx, window, &app).await;

        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(cx.read(|cx| app.read(cx).open_script.is_none()));
        assert!(!settings_open(cx, &app));

        app.update(cx, |app, cx| app.delete_project(&project.id, cx));
        assert!(cx.read(|cx| app.read(cx).projects.is_empty()));

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_ne!(
                window.find("nav-forward").disabled(),
                Some(true),
                "Forward stays available past the deleted Project"
            );
            window.press("alt-right", cx);
        })
        .unwrap();
        assert!(
            settings_open(cx, &app),
            "Forward skips the deleted Project and opens Settings"
        );
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Forward never reopens the deleted Project"
        );

        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(!settings_open(cx, &app), "Escape leaves Settings");
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Escape skips the deleted Project back to the Project Browser"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn project_browser_mode_disables_forward_to_a_deleted_project(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "browser-forward-deleted");
        app.update(cx, |app, cx| {
            app.set_navigation_mode(crate::settings::NavigationMode::ProjectBrowser, cx);
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(cx.read(|cx| app.read(cx).open_script.is_none()));
        app.update(cx, |app, cx| app.delete_project(&project.id, cx));

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("nav-forward").disabled(),
                Some(true),
                "Forward to a deleted Project is disabled"
            );
            window.press("alt-right", cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Forward never opens a deleted Project"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn closing_a_project_clears_the_forward_trail(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "close-clears-forward");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        open_settings_from_the_file_menu(cx, window, &app).await;
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(cx.read(|cx| app.read(cx).open_script.is_some()));
        assert!(!settings_open(cx, &app));

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
            window.render_frame(cx);
            assert_eq!(
                window.find("nav-forward").disabled(),
                Some(true),
                "closing the Project clears the Forward trail"
            );
        })
        .unwrap();
        assert!(cx.read(|cx| app.read(cx).open_script.is_none()));
        cx.update_window(window, |_, window, cx| window.press("alt-right", cx))
            .unwrap();
        assert!(
            !settings_open(cx, &app),
            "Alt+Right cannot reopen Settings after closing"
        );
        assert!(cx.read(|cx| app.read(cx).open_script.is_none()));
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn closing_a_project_with_an_unsaved_draft_shows_the_discard_alert(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "close-alert");
        open_project_with_draft(cx, window, &app, &project, "Draft line");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
        })
        .unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn cancelling_closing_a_project_keeps_the_unsaved_draft(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "close-cancel");
        open_project_with_draft(cx, window, &app, &project, "Draft line");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-cancel", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "Cancel dismisses the alert"
            );
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Cancel keeps the Editor open"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx)),
            "Draft line",
            "Cancel keeps the draft unchanged"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn discarding_on_close_project_saves_committed_lines_without_the_draft(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "close-discard");
        app.update(cx, |app, _| app.settings.auto_save = false);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Committed line", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("Draft line", cx);
            window.render_frame(cx);
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-confirm", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Discard closes the Project"
        );
        let stored = cx.read(|cx| app.read(cx).store.list()[0].script.clone());
        assert_eq!(stored.len(), 1, "Discard saves committed Script lines");
        assert_eq!(stored[0].text, "Committed line");
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn discarding_on_close_project_keeps_the_draft_when_saving_fails(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "close-save-fails");
        open_project_with_draft(cx, window, &app, &project, "Draft line");
        fs::remove_dir_all(dir.join(&project.id)).unwrap();
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
            window.render_frame(cx);
            window.click("discard-unsaved-confirm", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "a failed save keeps the Editor open"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx)),
            "Draft line",
            "a failed save keeps the draft intact"
        );
        assert!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).edited(cx)),
            "the kept draft is still an Unsaved draft"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn escape_dismisses_the_history_discard_alert_without_discarding_the_draft(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "history-escape");
        open_project_with_draft(cx, window, &app, &project, "Draft line");
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "Escape dismisses the alert without discarding"
            );
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Escape keeps the Editor open"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx)),
            "Draft line",
            "Escape keeps the draft unchanged"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn cancelling_history_back_keeps_the_editor_and_unsaved_draft(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "history-back-cancel");
        open_project_with_draft(cx, window, &app, &project, "Draft line");
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-cancel", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "Cancel dismisses the alert"
            );
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Cancel keeps the Editor open"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx)),
            "Draft line",
            "Cancel keeps the draft unchanged"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn discarding_on_history_back_returns_to_the_browser_without_the_draft(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "history-back-discard");
        open_project_with_draft(cx, window, &app, &project, "Draft line");
        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-confirm", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Discard completes Back to the Project Browser"
        );
        assert!(
            cx.read(|cx| !app.read(cx).composer.draft.read(cx).edited(cx)),
            "Discard clears the Composer draft"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn cancelling_history_forward_keeps_the_editor_and_unsaved_draft(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "history-forward-cancel");
        open_editor_with_settings_ahead(cx, window, &app, &project);
        cx.update_window(window, |_, window, cx| {
            window.input("Draft line", cx);
            window.render_frame(cx);
            window.press("alt-right", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-cancel", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "Cancel dismisses the alert"
            );
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some() && !app.read(cx).settings_open),
            "Cancel keeps the Editor open"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx)),
            "Draft line",
            "Cancel keeps the draft unchanged"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn discarding_on_history_forward_opens_settings_without_the_draft(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "history-forward-discard");
        open_editor_with_settings_ahead(cx, window, &app, &project);
        cx.update_window(window, |_, window, cx| {
            window.input("Draft line", cx);
            window.render_frame(cx);
            window.press("alt-right", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-confirm", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            settings_open(cx, &app),
            "Discard completes Forward to Settings"
        );
        assert!(
            cx.read(|cx| !app.read(cx).composer.draft.read(cx).edited(cx)),
            "Discard clears the Composer draft"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn exit_with_an_unsaved_draft_asks_first_and_cancel_keeps_the_app_and_draft(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "exit-cancel");
        app.update(cx, |app, _| app.settings.auto_save = false);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Committed line", cx);
            window.press("enter", cx);
            window.render_frame(cx);
            assert_eq!(
                app.read(cx).store.list()[0].script.len(),
                0,
                "Auto-save off leaves the committed line unsaved on disk"
            );
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.input("Draft line", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).composer.draft.read(cx).edited(cx),
                "typing a second line leaves an Unsaved draft"
            );
            open_menu(window, cx, "File");
            window.within("popup-menu").click(4usize, cx); // Settings, -, Close Project, -, Exit
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("discard-unsaved-confirm").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-cancel", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "Cancel dismisses the alert"
            );
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Cancel keeps the app and Editor open"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx)),
            "Draft line",
            "Cancel keeps the draft unchanged"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).store.list()[0].script.len()),
            0,
            "Cancel does not save or exit"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn discarding_on_exit_clears_the_draft_and_saves_committed_lines(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "exit-discard");
        app.update(cx, |app, _| app.settings.auto_save = false);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Committed line", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("Draft line", cx);
            window.render_frame(cx);
            open_menu(window, cx, "File");
            window.within("popup-menu").click(4usize, cx); // Settings, -, Close Project, -, Exit
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("discard-unsaved-confirm").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("discard-unsaved-confirm", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| !app.read(cx).composer.draft.read(cx).edited(cx)),
            "Discard clears the Composer draft"
        );
        let saved = cx.read(|cx| app.read(cx).store.list()[0].script.clone());
        assert_eq!(saved.len(), 1, "Discard saves committed Script lines");
        assert_eq!(saved[0].text, "Committed line");
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn exit_with_a_clean_draft_does_not_ask(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "exit-clean");
        app.update(cx, |app, _| app.settings.auto_save = false);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Committed line", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                !app.read(cx).composer.draft.read(cx).edited(cx),
                "committing the line leaves a clean draft"
            );
            open_menu(window, cx, "File");
            window.within("popup-menu").click(4usize, cx); // Settings, -, Close Project, -, Exit
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).store.list()[0].script.len() == 1
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "a clean draft exits without a prompt"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn opening_settings_with_an_unsaved_draft_asks_before_discarding_it(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "settings-dirty");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Draft line", cx);
            window.render_frame(cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_settings(window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_some(),
                "leaving the Editor for Settings asks first"
            );
            window.click("discard-unsaved-confirm", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(settings_open(cx, &app), "Discard opens Settings");
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "the Project stays open underneath Settings"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn closing_a_project_with_an_edited_line_dialog_asks_and_cancel_keeps_it_open(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-close-cancel");
        open_edited_line_dialog_with_seeded_playback(cx, window, &app, &dir, &project);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-cancel", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "Cancel dismisses the alert"
            );
            assert!(window.try_find("line-dialog-body").is_some());
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).line_dialog.is_some()),
            "Cancel keeps the Line dialog open"
        );
        assert!(
            cx.read(|cx| app
                .read(cx)
                .line_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.read(cx).draft_edited(cx))),
            "Cancel keeps the Line dialog edits intact"
        );
        assert!(
            cx.read(|cx| app.read(cx).line_player.read(cx).is_playing()),
            "Cancel leaves playback unchanged"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn discarding_on_close_project_closes_the_edited_line_dialog_and_stops_playback(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-close-discard");
        open_edited_line_dialog_with_seeded_playback(cx, window, &app, &dir, &project);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
            window.render_frame(cx);
            window.click("discard-unsaved-confirm", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Discard closes the Project"
        );
        assert!(
            cx.read(|cx| app.read(cx).line_dialog.is_none()),
            "Discard also closes the Line dialog"
        );
        assert!(
            cx.read(|cx| !app.read(cx).line_player.read(cx).is_playing()
                && app.read(cx).line_player.read(cx).active_line().is_none()),
            "Discard stops the seeded line playback"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn closing_a_project_with_an_untouched_line_dialog_does_not_ask(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-close-clean");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "an untouched Line dialog does not ask first"
            );
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "closing a Project with an untouched Line dialog proceeds"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn changing_navigation_mode_clears_the_forward_trail_and_stays_on_the_screen(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "nav-mode-switch");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        open_settings_from_the_file_menu(cx, window, &app).await;

        cx.update_window(window, |_, window, cx| window.press("alt-left", cx))
            .unwrap();
        assert!(!settings_open(cx, &app));
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Back in History mode leaves the Editor open"
        );

        app.update(cx, |app, cx| {
            app.set_navigation_mode(crate::settings::NavigationMode::ProjectBrowser, cx);
        });
        assert!(!settings_open(cx, &app));
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "switching mode stays on the current screen"
        );
        let (index, entries) = cx.read(|cx| {
            let app = app.read(cx);
            (app.history.index, app.history.entries.len())
        });
        assert_eq!(entries, index + 1, "no Forward trail remains");

        app.update(cx, |app, cx| {
            app.set_navigation_mode(crate::settings::NavigationMode::History, cx);
        });
        cx.update_window(window, |_, window, cx| {
            window.press("alt-right", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id)),
            "Forward cannot revisit the screen from before the mode change"
        );
        assert!(
            !settings_open(cx, &app),
            "the cleared Forward destination does not reopen Settings"
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn forward_with_nothing_ahead_does_not_save_the_project(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "forward-end");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        app.update(cx, |app, _| {
            app.open_script
                .as_mut()
                .unwrap()
                .test_project_mut()
                .updated_at = 0;
        });

        cx.update_window(window, |_, window, cx| window.press("alt-right", cx))
            .unwrap();

        assert_eq!(
            cx.read(|cx| {
                app.read(cx)
                    .open_script
                    .as_ref()
                    .unwrap()
                    .project()
                    .updated_at
            }),
            0,
            "Forward with nowhere to go leaves the Project untouched"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn mouse_navigation_buttons_share_the_navigation_history(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;

        cx.update_window(window, |_, window, cx| {
            window.within("settings-sidebar").click_with_options(
                "0-2",
                click_options(MouseButton::Navigate(NavigationDirection::Back)),
                cx,
            );
        })
        .unwrap();
        assert!(!settings_open(cx, &app), "mouse Back goes Back");

        cx.update_window(window, |_, window, cx| {
            window.click_with_options(
                "search",
                click_options(MouseButton::Navigate(NavigationDirection::Forward)),
                cx,
            );
        })
        .unwrap();
        assert!(settings_open(cx, &app), "mouse Forward goes Forward");
    }

    #[gpui_kit::test]
    async fn an_open_menu_suppresses_mouse_navigation(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;

        cx.update_window(window, |_, window, cx| {
            window.within("settings-sidebar").click_with_options(
                "0-2",
                click_options(MouseButton::Navigate(NavigationDirection::Back)),
                cx,
            );
        })
        .unwrap();
        assert!(!settings_open(cx, &app));

        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "File");
            window.click_with_options(
                "search",
                click_options(MouseButton::Navigate(NavigationDirection::Forward)),
                cx,
            );
        })
        .unwrap();
        assert!(
            !settings_open(cx, &app),
            "an open menu suppresses mouse navigation"
        );
        dismiss_menu(cx, window).await;

        cx.update_window(window, |_, window, cx| {
            window.click_with_options(
                "search",
                click_options(MouseButton::Navigate(NavigationDirection::Forward)),
                cx,
            );
        })
        .unwrap();
        assert!(
            settings_open(cx, &app),
            "Forward works once the menu is gone"
        );
    }

    #[gpui_kit::test]
    async fn help_menu_opens_about_bedub(cx: &mut TestAppContext) {
        let (window, _app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            type_search(window, cx, "bedub");
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(3usize, cx); // Changelog, Logs, separator, About
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("about-close").is_some()
        })
        .await;
        cx.update_window(window, |_, window, _| {
            assert!(
                !window.find("search").focused().unwrap_or(false),
                "the About dialog keeps focus instead of the field the menu came from"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn about_dialog_presents_the_logo_as_a_named_image(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_about(window, cx));
            window.render_frame(cx);
            let logo = window
                .try_find("about-logo")
                .expect("the About dialog embeds the Bedub logo");
            assert_eq!(logo.role(), Some(gpui_kit::Role::Image));
            assert_eq!(logo.label(), Some("Bedub logo"));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn help_changelog_opens_the_bundled_page_and_back_forward_and_escape_navigate(
        cx: &mut TestAppContext,
    ) {
        let (window, app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(0usize, cx); // Changelog
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).changelog_open)
            .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn_under(window, "changelog-header", "Changelog"),
                "the Page header names the Changelog"
            );
            assert!(
                drawn(window, "0.1.0 - 2026-12-19"),
                "the bundled Changelog lists the first release"
            );
            assert!(
                window.try_find("changelog-content").is_some(),
                "the page body is present"
            );
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| window.click("nav-back", cx))
            .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).changelog_open)
            .await;

        cx.update_window(window, |_, window, cx| window.click("nav-forward", cx))
            .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).changelog_open)
            .await;

        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).changelog_open)
            .await;
    }

    fn test_update_release() -> update::Release {
        update::Release {
            version: update::Version::parse("9.9.9").unwrap(),
            notes: "A newer thing.".into(),
            setup: update::Asset {
                name: "bedub-9.9.9-windows-x64-setup.exe".into(),
                url: "https://example.test/setup.exe".into(),
                bytes: 10 * 1024 * 1024,
            },
            checksums_url: "https://example.test/SHA256SUMS.txt".into(),
        }
    }

    fn failing_update_download(
        _: &update::Release,
        _: &Path,
        _: &std::sync::atomic::AtomicU64,
    ) -> Result<PathBuf, String> {
        Err("The connection failed.".to_owned())
    }

    static UPDATE_INSTALLER_CALLED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    static UPDATE_QUIT_CALLED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    fn successful_update_download(
        _: &update::Release,
        dir: &Path,
        _: &std::sync::atomic::AtomicU64,
    ) -> Result<PathBuf, String> {
        Ok(dir.join("bedub-test-update-setup.exe"))
    }

    fn successful_update_installer(_: &Path) -> Result<(), String> {
        UPDATE_INSTALLER_CALLED.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn record_update_quit(_: &mut gpui_kit::App) {
        UPDATE_QUIT_CALLED.store(true, Ordering::SeqCst);
    }

    #[gpui_kit::test]
    async fn update_trigger_shows_only_when_available_and_opens_the_dialog(
        cx: &mut TestAppContext,
    ) {
        let (window, app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("update-available").is_none(),
                "no update trigger before a newer Release is found"
            );
            app.update(cx, |app, _| {
                app.update_available = Some(test_update_release());
            });
            window.render_frame(cx);
            assert!(
                window.try_find("update-available").is_some(),
                "the title bar shows the update trigger for a newer Release"
            );
            window.click("update-available", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("update-install").is_some(),
                "clicking the trigger opens the Update dialog"
            );
            assert_eq!(
                window.find("update-install").label(),
                Some("Update"),
                "Ready offers Update as the primary action"
            );
            assert_ne!(
                window.find("update-install").disabled(),
                Some(true),
                "Ready leaves Update enabled"
            );
            assert!(
                drawn(window, "Bedub 9.9.9 is available."),
                "the dialog names the available version"
            );
            assert!(
                drawn(window, "A newer thing."),
                "the dialog shows the Release notes"
            );
            window.click("update-later", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("update-install").is_none()
        })
        .await;
    }

    #[gpui_kit::test]
    async fn failed_update_download_stays_in_the_dialog_with_retry(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, _| {
                app.update_available = Some(test_update_release());
                app.update_download = failing_update_download;
            });
            window.render_frame(cx);
            window.click("update-available", cx);
            window.render_frame(cx);
            window.click("update-install", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("update-retry").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "The connection failed."),
                "the failure stays inline in the Update dialog"
            );
            assert_eq!(
                window.find("update-retry").label(),
                Some("Retry"),
                "a failed download replaces Update with Retry"
            );
            assert_ne!(
                window.find("update-retry").disabled(),
                Some(true),
                "Retry is enabled after a failed download"
            );
            assert_ne!(
                window.find("update-later").disabled(),
                Some(true),
                "Later unlocks after a failed download"
            );
            assert!(
                window.try_find("update-install").is_none(),
                "Update is replaced by Retry"
            );
            let _ = cx;
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn updating_with_an_unsaved_draft_asks_before_discarding_it(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "update-dirty");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Draft line", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, _| {
                app.update_available = Some(test_update_release());
                app.update_download = failing_update_download;
            });
            window.render_frame(cx);
            window.click("update-available", cx);
            window.render_frame(cx);
            window.click("update-install", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_some(),
                "updating with an Unsaved draft asks first"
            );
            window.click("discard-unsaved-cancel", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| matches!(app.read(cx).update_phase, update::Phase::Ready)),
            "Cancel does not start the update"
        );
        assert!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).edited(cx)),
            "Cancel keeps the draft"
        );

        cx.update_window(window, |_, window, cx| {
            window.click("update-install", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("discard-unsaved-confirm", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            matches!(app.read(cx).update_phase, update::Phase::Failed(_))
        })
        .await;
        assert!(
            cx.read(|cx| !app.read(cx).composer.draft.read(cx).edited(cx)),
            "Discard clears the draft before the update starts"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn successful_update_download_and_installer_quits(cx: &mut TestAppContext) {
        UPDATE_INSTALLER_CALLED.store(false, Ordering::SeqCst);
        UPDATE_QUIT_CALLED.store(false, Ordering::SeqCst);
        let (window, app, dir, project) = open_bedub_with_project(cx, "update-success");

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Saved before update", cx);
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, _| {
                app.update_available = Some(test_update_release());
                app.update_download = successful_update_download;
                app.update_installer = successful_update_installer;
                app.update_quit = record_update_quit;
            });
            window.render_frame(cx);
            window.click("update-available", cx);
            window.render_frame(cx);
            window.click("update-install", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, _| {
            UPDATE_QUIT_CALLED.load(Ordering::SeqCst)
        })
        .await;
        assert!(
            UPDATE_INSTALLER_CALLED.load(Ordering::SeqCst),
            "the injected installer runs before Bedub quits"
        );
        let saved = cx.read(|cx| {
            app.read(cx)
                .store
                .list()
                .into_iter()
                .find(|candidate| candidate.id == project.id)
                .expect("the project")
                .script
        });
        assert_eq!(saved.len(), 1, "the Script is saved before updating");
        assert_eq!(saved[0].text, "Saved before update");
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn ready_update_dialog_shows_running_version_and_dismisses_on_escape_and_backdrop(
        cx: &mut TestAppContext,
    ) {
        let (window, app) = open_bedub(cx);
        app.update(cx, |app, _| {
            app.update_available = Some(test_update_release());
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("update-available", cx);
            window.render_frame(cx);
            assert!(
                drawn(
                    window,
                    &format!("You have Bedub {}.", env!("CARGO_PKG_VERSION"))
                ),
                "the dialog names the running version"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("update-install").is_none()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.click("update-available", cx);
            window.render_frame(cx);
            assert!(window.try_find("update-install").is_some());
            window.click_at("dialog", point(px(8.), px(100.)), cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("update-install").is_none()
        })
        .await;
    }

    #[gpui_kit::test]
    async fn update_dialog_busy_phases_lock_later_escape_and_backdrop(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        app.update(cx, |app, _| {
            app.update_available = Some(test_update_release());
        });
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("update-available", cx);
            window.render_frame(cx);
        })
        .unwrap();

        for phase in [update::Phase::Downloading, update::Phase::Installing] {
            let status = if matches!(phase, update::Phase::Installing) {
                "Installing update\u{2026}"
            } else {
                "Downloading update\u{2026} 5 MB of 10 MB"
            };
            // The locked state holds across the initial render, Escape and backdrop attempts.
            let assert_busy = |window: &gpui_kit::Window, when: &str| {
                assert_eq!(
                    window.find("update-later").disabled(),
                    Some(true),
                    "{phase:?} keeps Later disabled {when}"
                );
                assert_eq!(
                    window.find("update-install").label(),
                    Some("Update"),
                    "{phase:?} keeps Update as the primary action {when}"
                );
                assert_eq!(
                    window.find("update-install").disabled(),
                    Some(true),
                    "{phase:?} keeps Update disabled {when}"
                );
                assert!(
                    drawn(window, status),
                    "{phase:?} reports its status in the dialog body {when}"
                );
            };
            cx.update_window(window, |_, window, cx| {
                app.update(cx, |app, cx| {
                    app.update_phase = phase.clone();
                    app.update_progress
                        .store(5 * 1024 * 1024, Ordering::Relaxed);
                    cx.notify();
                });
                window.render_frame(cx);
                assert_busy(window, "while busy");
                assert!(
                    window.try_find("update-working").is_none(),
                    "{phase:?} has no separate working button or spinner"
                );
                assert!(
                    !drawn(window, "Downloading\u{2026}") && !drawn(window, "Installing\u{2026}"),
                    "{phase:?} has no swapped busy label on the primary action"
                );
                if matches!(phase, update::Phase::Downloading) {
                    assert!(
                        window.try_find("update-progress").is_some(),
                        "downloading shows its progress bar in the dialog body"
                    );
                }
                window.press("escape", cx);
                window.render_frame(cx);
                assert_busy(window, "after Escape");
                window.click_at("dialog", point(px(8.), px(100.)), cx);
                window.render_frame(cx);
                assert_busy(window, "after the backdrop");
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    async fn update_trigger_sits_immediately_before_the_downloads_trigger(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        let root = std::env::temp_dir().join(format!("bedub-update-placement-{}", now_millis()));
        let model = &models::CATALOGUE[0];
        let model_dir = root.join(model.repo);
        fs::create_dir_all(&model_dir).unwrap();
        fs::write(
            model_dir.join(format!("{}.part", model.files[0].name)),
            b"x",
        )
        .unwrap();
        app.update(cx, |app, _| {
            app.downloads = Downloads::at(root.clone(), "http://127.0.0.1:1");
            app.update_available = Some(test_update_release());
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let update = window.find("update-available").bounds();
            let downloads = window.find("downloads").bounds();
            let gap = downloads.left() - update.right();
            assert!(
                gap >= px(0.) && gap <= px(1.),
                "the Update trigger sits immediately before the downloads trigger: {gap:?}"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[gpui_kit::test]
    async fn pointer_click_on_the_rendered_update_trigger_opens_the_update_dialog(
        cx: &mut TestAppContext,
    ) {
        let (window, app) = open_bedub(cx);
        app.update(cx, |app, _| {
            app.update_available = Some(test_update_release());
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let trigger = window.find("update-available");
            assert_eq!(trigger.label(), Some("Update available"));
            assert_eq!(
                trigger.description(),
                Some("Update available"),
                "the Update trigger keeps its tooltip"
            );
            let at = trigger.bounds().center();
            pointer_click_with_drift(window, at, cx);
            window.render_frame(cx);
            assert!(
                window.try_find("update-install").is_some(),
                "a pointer click on the rendered Update trigger opens the Update dialog"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn pointer_click_on_the_rendered_downloads_trigger_opens_the_download_queue(
        cx: &mut TestAppContext,
    ) {
        let (window, app) = open_bedub(cx);
        let root =
            std::env::temp_dir().join(format!("bedub-downloads-trigger-click-{}", now_millis()));
        let model = &models::CATALOGUE[0];
        let model_dir = root.join(model.repo);
        fs::create_dir_all(&model_dir).unwrap();
        fs::write(
            model_dir.join(format!("{}.part", model.files[0].name)),
            b"x",
        )
        .unwrap();
        app.update(cx, |app, _| {
            app.downloads = Downloads::at(root.clone(), "http://127.0.0.1:1");
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let trigger = window.find("downloads");
            assert_eq!(trigger.label(), Some("Downloads"));
            assert_eq!(trigger.description(), Some("Downloads"));
            let at = trigger.bounds().center();
            pointer_click_with_drift(window, at, cx);
            window.render_frame(cx);
            assert!(
                window.try_find("queue-resume-0").is_some(),
                "a pointer click on the rendered Downloads trigger opens the Download queue"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[gpui_kit::test]
    fn browser_page_header_shows_its_title_count_search_sort_and_primary_action(
        cx: &mut TestAppContext,
    ) {
        let (window, _app, dir) = open_browser_with_two_projects(cx);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn_under(window, "browser-header", "Projects"),
                "the Page header names the screen"
            );
            assert!(
                drawn_under(window, "browser-header", "2"),
                "the Page header counts the projects"
            );
            assert!(
                window.within("browser-header").try_find("search").is_some(),
                "search sits in the Page header"
            );
            assert!(
                window
                    .within("browser-header")
                    .try_find_by_label("Last modified")
                    .is_some(),
                "sort sits in the Page header"
            );
            assert!(
                window.within("browser-header").try_find("create").is_some(),
                "the primary action sits in the Page header"
            );
            assert!(
                row_height(window, "browser-header") <= HEADER_HEIGHT,
                "the Page header keeps its controls on one row"
            );
            assert!(
                window.find("search").bounds().size.width <= px(SEARCH_WIDTH),
                "the search field stays capped"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn page_header_centres_search_between_equal_fixed_sides(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_browser_with_two_projects(cx);

        for width in [1024., 1280., 1600.] {
            cx.simulate_window_resize(window, size(px(width), px(700.)));
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                let centre = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| {
                    bounds.origin.x.as_f32() + bounds.size.width.as_f32() / 2.
                };
                let search = window.within("browser-header").find("search").bounds();
                assert!(
                    (centre(search) - window.viewport_size().width.as_f32() / 2.).abs() < 1.,
                    "search sits at the centre of the Page header at {width}px"
                );
                let sort = window
                    .within("browser-header")
                    .find_by_label("Last modified")
                    .bounds();
                let create = window.within("browser-header").find("create").bounds();
                assert!(
                    sort.left() >= search.right(),
                    "sort sits in the controls zone without overlapping search"
                );
                assert!(
                    (create.right().as_f32() - (window.viewport_size().width - px(16.)).as_f32())
                        .abs()
                        <= 1.,
                    "the primary action is flush to the end edge"
                );
                assert!(
                    row_height(window, "browser-header") <= HEADER_HEIGHT,
                    "the Page header keeps its controls on one row"
                );
            })
            .unwrap();
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn browser_sort_reorders_the_grid(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_browser_with_two_projects(cx);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                text_origin(window, "Beta") < text_origin(window, "Alpha"),
                "Last modified puts the newest card first"
            );
            window.click("Name A\u{2013}Z", cx);
            window.render_frame(cx);
            assert!(
                text_origin(window, "Alpha") < text_origin(window, "Beta"),
                "Name A-Z reorders the grid"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn browser_search_filters_the_grid(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_browser_with_two_projects(cx);

        cx.update_window(window, |_, window, cx| {
            window.click("search", cx);
            window.input("alp", cx);
            window.render_frame(cx);
            assert!(drawn(window, "Alpha"), "search keeps the match");
            assert!(!drawn(window, "Beta"), "search hides the rest of the grid");
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn browser_error_sits_between_the_page_header_and_the_grid(cx: &mut TestAppContext) {
        let (window, app, dir) = open_browser_with_two_projects(cx);
        app.update(cx, |app, _| {
            app.error = Some("Could not delete the project.".to_owned());
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let band = text_bounds(window, "Could not delete the project.");
            assert!(
                band.top().as_f32() >= bottom_of(window, "browser-header"),
                "the error band sits below the Page header"
            );
            assert!(
                band.bottom().as_f32() <= text_bounds(window, "Alpha").top().as_f32(),
                "the error band sits above the card grid"
            );
            assert!(
                !drawn_under(window, "browser-header", "Could not delete the project."),
                "the error stays out of the Page header"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_page_header_shows_the_project_name_above_the_script_editor(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "editor-header");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let header_texts: Vec<String> = test_support::texts(window)
                .into_iter()
                .filter(|snapshot| {
                    snapshot
                        .path()
                        .iter()
                        .any(|id| format!("{id:?}").contains("editor-header"))
                })
                .map(|snapshot| snapshot.text().to_string())
                .collect();
            assert_eq!(
                header_texts,
                ["Test Project", "0 lines \u{00b7} 0 rendered"],
                "the Editor Page header names the Project and its Script status"
            );
            assert!(
                window.within("editor-header").try_find("render").is_some(),
                "the Render action sits in the Page header"
            );
            assert_eq!(
                window.within("editor-header").find("render").disabled(),
                Some(true),
                "Render is disabled while the Script has no lines"
            );
            assert_eq!(
                window
                    .within("editor-header")
                    .find("export-open")
                    .disabled(),
                Some(true),
                "Export is disabled until a line is rendered"
            );
            assert!(
                top_of(window, "editor-body") >= bottom_of(window, "editor-header"),
                "the Script editor sits below the Page header"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_needs_its_voice_downloaded_to_render() {
        let line = |voice: Option<&str>| ScriptLine {
            voice: voice.map(str::to_owned),
            ..ScriptLine::default()
        };

        assert_eq!(
            line_target(&line(Some("Sanjaya")), &["Sanjaya"]),
            Ok(0),
            "a downloaded Voice names its catalogue Model"
        );
        assert_eq!(
            line_target(&line(Some("Sanjaya")), &["Roshan"]),
            Err("Voice not downloaded")
        );
        assert_eq!(
            line_target(&line(Some("Unknown")), &["Sanjaya"]),
            Err("Voice not downloaded")
        );
        assert_eq!(line_target(&line(None), &["Sanjaya"]), Err("No Voice"));
    }

    #[gpui_kit::test]
    fn a_finished_render_line_writes_its_wav_under_the_project(cx: &mut TestAppContext) {
        let (_window, app, dir, project) = open_bedub_with_project(cx, "render-write");
        let mut wav = Vec::new();
        crate::wav::write_wav(&mut wav, &[0.0, 0.5, -0.5, 0.0], 24_000).unwrap();
        let written = wav.clone();
        app.update(cx, |app, cx| {
            app.open_script = Some(OpenScript::open(&app.store, &project));
            app.open_script.as_mut().unwrap().test_set_state(
                vec![None],
                vec![None],
                Some(RenderBatch {
                    project_id: project.id.clone(),
                    kind: RenderKind::All,
                    lines: vec![RenderedLine {
                        index: 0,
                        job: Some(7),
                        model: Some(0),
                        state: RenderedState::Queued,
                    }],
                    jobs: vec![7],
                }),
            );
            app.finish_render(
                Finished {
                    id: 7,
                    model: 0,
                    outcome: Outcome::Audio(wav),
                },
                cx,
            );
        });

        let audio = dir.join(&project.id).join("audio").join("0001.wav");
        assert_eq!(
            fs::read(&audio).unwrap(),
            written,
            "the line's audio lands in the Project's audio folder"
        );
        assert!(
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().is_rendered(0)),
            "the rendered line is tracked in the Project"
        );
        cx.read(|cx| {
            let open = app.read(cx).open_script.as_ref().unwrap();
            let render = open.test_render().unwrap();
            assert_eq!(render.lines[0].state, RenderedState::Done);
            assert!(render.jobs.is_empty(), "the job no longer pends");
        });
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn opening_another_project_drops_the_batch_before_it_can_be_exported(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-switch");
        let other = app.update(cx, |app, _| app.store.create("Other", &dir).unwrap());

        app.update(cx, |app, _| {
            app.open_script = Some(OpenScript::open(&app.store, &project));
            app.open_script.as_mut().unwrap().test_set_state(
                Vec::new(),
                Vec::new(),
                Some(RenderBatch {
                    project_id: project.id.clone(),
                    kind: RenderKind::All,
                    lines: Vec::new(),
                    jobs: Vec::new(),
                }),
            );
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.show_editor(&other, window, cx);
            });
        })
        .unwrap();

        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.test_render().is_none())),
            "a batch for another Project never reaches this Editor's dialog"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn render_skips_lines_whose_voice_is_not_downloaded(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-skip");
        app.update(cx, |app, _| {
            app.store
                .save_script(
                    &project.id,
                    &[ScriptLine {
                        text: "Hello".to_owned(),
                        start_ms: Some(0),
                        end_ms: Some(2_000),
                        voice: Some("Sanjaya".to_owned()),
                    }],
                )
                .unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.within("editor-header").find("render").disabled(),
                Some(true),
                "a Script with no usable Voice cannot start Render"
            );
            assert_eq!(
                window
                    .within("editor-header")
                    .find("export-open")
                    .disabled(),
                Some(true),
                "nothing rendered means Export is disabled"
            );
            assert_eq!(
                window.find("script-line-0-render").disabled(),
                Some(true),
                "the line's Render line is disabled for an undownloaded Voice"
            );
            assert_eq!(
                window.find("script-line-0-render").label(),
                Some("Voice not downloaded"),
                "Render line names why it is disabled"
            );
            assert_eq!(
                window.find("script-line-0-play").disabled(),
                Some(true),
                "Play is disabled until the line has audio"
            );
            assert!(
                window.try_find("script-line-0-play-progress").is_none(),
                "Play shows no progress ring until playback starts"
            );
            assert!(
                window
                    .within("editor-header")
                    .try_find("render-cancel")
                    .is_none(),
                "no render was started"
            );
            window.click("script-line-0-expand", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "Sanjaya (not downloaded)"));
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    /// Renders one downloaded line, then opens the Export dialog for it.
    async fn open_export_dialog_with_rendered_line(
        cx: &mut TestAppContext,
        label: &str,
    ) -> (AnyWindowHandle, Entity<BedubApp>, PathBuf, Project, PathBuf) {
        let (window, app, dir, project) = open_bedub_with_project(cx, label);
        let root = std::env::temp_dir().join(format!("bedub-export-{label}-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("export-open", cx);
            window.render_frame(cx);
        })
        .unwrap();
        (window, app, dir, project, root)
    }

    #[gpui_kit::test]
    async fn exporting_shows_busy_state_and_survives_cancelling_the_prompt(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project, root) =
            open_export_dialog_with_rendered_line(cx, "export-cancel").await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render-export", cx);
        })
        .unwrap();
        assert!(
            cx.did_prompt_for_new_path(),
            "Export asks where to save the file"
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("render-export").label(),
                Some("Exporting\u{2026}"),
                "Export reads Exporting while the prompt is open"
            );
            assert_eq!(
                window.find("render-close").disabled(),
                Some(true),
                "Close is disabled while the prompt is open"
            );
            assert_eq!(
                window.find("render-export").disabled(),
                Some(true),
                "Export is disabled while the prompt is open"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("render-progress").is_some(),
                "Escape does not dismiss the dialog while the prompt is open"
            );
        })
        .unwrap();

        let folder = cx.read(|cx| app.read(cx).store.folder(&project.id).unwrap());
        cx.simulate_new_path_selection(|directory| {
            assert_eq!(
                directory,
                folder.as_path(),
                "the prompt opens in the Project's folder"
            );
            None
        });
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            !app.read(cx).render_export.asking
        })
        .await;
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "cancelling the prompt writes no file"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("render-progress").is_some(),
                "cancelling the prompt leaves the dialog open"
            );
            assert_ne!(
                window.find("render-export").disabled(),
                Some(true),
                "Export is ready to try again"
            );
            assert_eq!(
                window.find("render-export").label(),
                Some("Export"),
                "Export stops reading Exporting once the prompt closes"
            );
            window.click("render-export", cx);
        })
        .unwrap();
        assert!(
            cx.did_prompt_for_new_path(),
            "Export asks again after cancelling"
        );

        let exported = dir.join("My Export.wav");
        cx.simulate_new_path_selection(|directory| {
            assert_eq!(
                directory,
                folder.as_path(),
                "the second prompt opens in the Project's folder"
            );
            Some(exported.clone())
        });
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).render_export.result.is_some()
        })
        .await;
        assert!(
            fs::read(&exported).is_ok_and(|bytes| bytes.starts_with(b"RIFF")),
            "the second choice writes the WAV"
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn export_format_follows_the_choice_and_the_chosen_extension(cx: &mut TestAppContext) {
        let (window, app, dir, project, root) =
            open_export_dialog_with_rendered_line(cx, "export-format").await;
        let folder = cx.read(|cx| app.read(cx).store.folder(&project.id).unwrap());

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("MP3", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).render_export.format),
            Format::Mp3,
            "clicking MP3 stores the chosen format"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("MP3").checked(), Some(true));
            assert_eq!(window.find("WAV").checked(), Some(false));
            window.click("render-export", cx);
        })
        .unwrap();
        assert!(
            cx.did_prompt_for_new_path(),
            "Export asks where to save the MP3"
        );

        let without_extension = dir.join("My Export");
        cx.simulate_new_path_selection(|directory| {
            assert_eq!(directory, folder.as_path());
            Some(without_extension.clone())
        });
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).render_export.result.is_some()
        })
        .await;
        let mp3 = dir.join("My Export.mp3");
        assert!(
            fs::read(&mp3).is_ok_and(|bytes| !bytes.is_empty() && bytes[0] == 0xFF),
            "an extensionless name gets .mp3 appended and an MP3 is written"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).render_export.format),
            Format::Mp3,
            "the stored format stays MP3"
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render-export", cx);
        })
        .unwrap();
        let override_path = dir.join("Override.wav");
        cx.simulate_new_path_selection(|directory| {
            assert_eq!(directory, folder.as_path());
            Some(override_path.clone())
        });
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).render_export.result.is_some()
        })
        .await;
        assert!(
            fs::read(&override_path).is_ok_and(|bytes| bytes.starts_with(b"RIFF")),
            "a .wav choice overrides the MP3 selection and writes a WAV"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).render_export.format),
            Format::Wav,
            "the override updates the stored format"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("WAV").checked(), Some(true));
            assert_eq!(window.find("MP3").checked(), Some(false));
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn a_late_save_prompt_result_after_switching_projects_writes_nothing(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project, root) =
            open_export_dialog_with_rendered_line(cx, "export-late").await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render-export", cx);
        })
        .unwrap();
        assert!(cx.did_prompt_for_new_path());
        let other = app.update(cx, |app, _| app.store.create("Other", &dir).unwrap());
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&other.id, window, cx));
        })
        .unwrap();
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.test_render().is_none())),
            "switching projects drops the batch"
        );

        let late = dir.join(&project.id).join("Late.wav");
        cx.simulate_new_path_selection(|_| Some(late.clone()));
        cx.run_until_parked();

        assert!(
            !late.exists(),
            "the old Project gets no file from a late prompt choice"
        );
        assert!(
            !dir.join(&other.id).join("Late.wav").exists(),
            "the new Project gets no file from the old prompt"
        );
        assert!(
            cx.read(|cx| app.read(cx).render_export.result.is_none()),
            "the late choice records no result"
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn rendering_a_downloaded_line_writes_its_wav_and_exports_it(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-done");
        let root = std::env::temp_dir().join(format!("bedub-render-done-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;

        let audio = dir.join(&project.id).join("audio").join("0001.wav");
        assert!(
            fs::read(&audio).is_ok_and(|bytes| !bytes.is_empty()),
            "the rendered line is written to {}",
            audio.display()
        );
        let exported = dir.join("My Export.wav");
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.within("editor-header").find("render").label(),
                Some("Render"),
                "a fully rendered Script keeps the Render label"
            );
            assert_eq!(
                window.within("editor-header").find("render").disabled(),
                Some(true),
                "Render is disabled once every renderable line has audio"
            );
            assert_ne!(
                window.find("export-open").disabled(),
                Some(true),
                "a rendered line can be exported"
            );
            window.click("export-open", cx);
            window.render_frame(cx);
            assert!(
                drawn_under(window, "surface", "Test Project")
                    && ["Project", "Lines", "Rendered", "Not rendered"]
                        .iter()
                        .all(|label| drawn(window, label)),
                "the Export dialog names the Project and its rendered counts"
            );
            assert!(
                window.try_find("render-progress").is_some(),
                "the Export dialog shows the rendered share"
            );
            assert_ne!(
                window.find("render-export").disabled(),
                Some(true),
                "a rendered line can be exported"
            );
            let close = window.find("render-close").bounds();
            let export = window.find("render-export").bounds();
            assert!(
                close.right() < export.left(),
                "Close sits flush left and Export flush right"
            );
            window.click("render-export", cx);
        })
        .unwrap();
        assert!(
            cx.did_prompt_for_new_path(),
            "Export asks where to save the file"
        );
        cx.simulate_new_path_selection(|_| Some(exported.clone()));
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).render_export.result.is_some()
        })
        .await;

        let bytes = fs::read(&exported).unwrap_or_default();
        assert!(
            bytes.starts_with(b"RIFF"),
            "the export is one WAV at {}",
            exported.display()
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn the_progress_bar_loads_while_the_model_does(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-loading");
        let root = std::env::temp_dir().join(format!("bedub-render-loading-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let load_gate = Arc::new(Gate::default());
        let synth_gate = Arc::new(Gate::default());
        let _resume_load = ResumeOnDrop(Arc::clone(&load_gate));
        let _resume_synth = ResumeOnDrop(Arc::clone(&synth_gate));
        load_gate.pause();
        synth_gate.pause();
        {
            let calls = Arc::clone(&calls);
            let load_gate = Arc::clone(&load_gate);
            let synth_gate = Arc::clone(&synth_gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(StagedEngine {
                        calls,
                        load_gate,
                        synth_gate,
                    }),
                );
            });
        }
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Loading
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "Rendering 0 of 1\u{2026}"),
                "the Page header reports progress while the Model loads"
            );
            assert!(
                window
                    .within("editor-header")
                    .try_find("render-cancel")
                    .is_some(),
                "Render is replaced by Cancel while active"
            );
        })
        .unwrap();

        load_gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "Rendering 0 of 1\u{2026}"),
                "the header keeps reporting progress once synthesis starts"
            );
            assert!(
                window.find("script-line-0-render").disabled() == Some(true),
                "the running line's Render line control is disabled"
            );
        })
        .unwrap();

        synth_gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn render_progress_counts_only_the_lines_in_the_started_run(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-run-count");
        let root = std::env::temp_dir().join(format!("bedub-run-count-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        app.update(cx, |app, _| {
            app.store
                .save_script(
                    &project.id,
                    &[downloaded_line("One"), downloaded_line("Two")],
                )
                .unwrap();
            app.store
                .write_line_audio(&project.id, 0, &test_second_wav())
                .unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        let gate = Arc::new(Gate::default());
        let _resume_on_drop = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "Rendering 0 of 1\u{2026}"),
                "plain Render counts only the line it started"
            );
            window.click("render-cancel", cx);
            window.render_frame(cx);
        })
        .unwrap();
        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).render_active())
            .await;

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn cancelling_a_batch_settles_its_lines_and_writes_no_late_wav(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-cancel");
        let root = std::env::temp_dir().join(format!("bedub-render-cancel-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        let _resume_on_drop = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[downloaded_line("First"), downloaded_line("Second")],
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render-cancel", cx);
            window.render_frame(cx);
        })
        .unwrap();

        cx.read(|cx| {
            let open = app.read(cx).open_script.as_ref().expect("the open Script");
            let render = open.test_render().expect("the batch stays");
            assert!(render.jobs.is_empty(), "Cancel drops every pending job");
            assert!(
                render
                    .lines
                    .iter()
                    .all(|line| line.state == RenderedState::Cancelled),
                "a stopped batch settles every line as Cancelled"
            );
            assert!(
                open.test_rendered().iter().all(Option::is_none),
                "a cancelled batch leaves no line rendered"
            );
        });

        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).synthesis_ticking)
            .await;
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();

        let audio = dir.join(&project.id).join("audio");
        assert!(
            !audio.exists()
                || fs::read_dir(&audio).is_ok_and(|mut entries| entries.next().is_none()),
            "a cancelled batch writes no WAV, even from a late result"
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn settings_keeps_the_batch_and_the_browser_clears_it(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-lifecycle");
        let root = std::env::temp_dir().join(format!("bedub-render-lifecycle-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).open_script.as_ref().is_some_and(|open| {
                open.test_render()
                    .is_some_and(|render| render.jobs.is_empty())
            })
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 line \u{00b7} 1 rendered"),
                "the settled Script reports its rendered line"
            );
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_settings(window, cx));
        })
        .unwrap();
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.test_render().is_some())),
            "navigating to Settings keeps the batch"
        );

        cx.update_window(window, |_, window, cx| window.click("nav-back", cx))
            .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).settings_open)
            .await;
        assert!(
            cx.read(|cx| {
                let app = app.read(cx);
                app.open_script
                    .as_ref()
                    .is_some_and(|open| open.test_render().is_some() && open.is_rendered(0))
            }),
            "returning to the Editor still has the batch and rendered audio"
        );

        cx.update_window(window, |_, window, cx| window.click("nav-back", cx))
            .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).open_script.is_none()
        })
        .await;
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "entering the Browser clears the batch and rendered state"
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn returning_to_the_browser_cancels_an_active_batch(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-active-browser");
        let root = std::env::temp_dir().join(format!("bedub-render-active-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        let _resume_on_drop = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_settings(window, cx));
        })
        .unwrap();
        assert!(
            cx.read(|cx| app
                .read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.test_render().is_some())),
            "navigating to Settings keeps the active batch"
        );

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.history_back(window, cx));
        })
        .unwrap();
        assert!(
            cx.read(|cx| {
                let app = app.read(cx);
                !app.settings_open
                    && app
                        .open_script
                        .as_ref()
                        .is_some_and(|open| open.test_render().is_some())
            }),
            "returning to the Editor keeps the active batch"
        );

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.history_back(window, cx));
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                app.read(cx).open_script.is_none(),
                "history returns to the Browser and clears the active batch"
            );
            assert_eq!(
                app.read(cx).synthesis.snapshots()[0].state,
                JobState::Cancelling,
                "the Browser cancels the batch's running job"
            );
        });

        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .synthesis
                .snapshots()
                .iter()
                .all(|snapshot| snapshot.state == JobState::Idle)
        })
        .await;

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn removing_a_model_mid_batch_fails_its_lines_and_drops_their_jobs(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-model-removed");
        let root = std::env::temp_dir().join(format!("bedub-render-removed-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        let _resume_on_drop = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[downloaded_line("First"), downloaded_line("Second")],
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;

        app.update(cx, |app, cx| app.delete_download(0, cx));

        cx.read(|cx| {
            let open = app.read(cx).open_script.as_ref().expect("the open Script");
            let render = open.test_render().expect("the batch stays");
            assert!(render.jobs.is_empty(), "a removed Model's jobs are dropped");
            assert!(
                render
                    .lines
                    .iter()
                    .all(|line| line.state
                        == RenderedState::Failed("The Model was removed.".to_owned())),
                "the Model's pending lines settle as Failed"
            );
        });
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "Last render failed: The Model was removed."),
                "the rows keep the failed attempt's cause"
            );
        })
        .unwrap();

        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).synthesis_ticking)
            .await;

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn render_all_disables_and_explains_lines_that_cannot_render(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-all-skipped");
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[
                ScriptLine {
                    text: "No voice".to_owned(),
                    voice: None,
                    ..ScriptLine::default()
                },
                ScriptLine {
                    text: "Not downloaded".to_owned(),
                    voice: Some("Roshan".to_owned()),
                    ..ScriptLine::default()
                },
            ],
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.within("editor-header").find("render").disabled(),
                Some(true),
                "Render is disabled when no line has a usable Voice"
            );
            assert_eq!(
                window.find("script-line-0-render").label(),
                Some("No Voice"),
                "Render line names the missing Voice"
            );
            assert_eq!(
                window.find("script-line-1-render").label(),
                Some("Voice not downloaded"),
                "Render line names an undownloaded Voice"
            );
            window.click("script-line-0-expand", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("No Voice"),
                "the dialog Render line names the missing Voice"
            );
            assert_eq!(window.find("line-dialog-render").disabled(), Some(true));
            window.press("escape", cx);
            window.render_frame(cx);
            window.click("script-line-1-expand", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Voice not downloaded"),
                "the dialog Render line names the undownloaded Voice"
            );
            assert_eq!(window.find("line-dialog-render").disabled(), Some(true));
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    fn wav_bytes(samples: &[f32]) -> Vec<u8> {
        let mut wav = Vec::new();
        crate::wav::write_wav(&mut wav, samples, 24_000).unwrap();
        wav
    }

    fn test_line_wav() -> Vec<u8> {
        wav_bytes(&[0.0, 0.5, -0.5, 0.0])
    }

    /// A one-second WAV, so a line's duration is visible in the player's times.
    fn test_second_wav() -> Vec<u8> {
        wav_bytes(&[0.0; 24_000])
    }

    fn test_long_wav(seconds: usize) -> Vec<u8> {
        wav_bytes(&vec![0.0; seconds * 24_000])
    }

    /// Opens a Project whose Script and rendered WAVs are already on disk.
    fn open_rendered_project(
        cx: &mut TestAppContext,
        label: &str,
        lines: &[ScriptLine],
        wavs: &[Vec<u8>],
    ) -> (AnyWindowHandle, Entity<BedubApp>, PathBuf, Project) {
        let (window, app, dir, project) = open_bedub_with_project(cx, label);
        app.update(cx, |app, _| {
            app.store.save_script(&project.id, lines).unwrap();
            for (index, wav) in wavs.iter().enumerate() {
                app.store.write_line_audio(&project.id, index, wav).unwrap();
            }
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        (window, app, dir, project)
    }

    /// Opens the Editor header's Render options menu and chooses Force re-render.
    fn click_force_re_render(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
        window.within("render-actions").click("popup", cx);
        window.render_frame(cx);
        window.within("popup-menu").click(0usize, cx);
        window.render_frame(cx);
    }

    /// The playback failure drawn in the Editor or the open Line dialog.
    fn playback_error(window: &gpui_kit::Window) -> Option<String> {
        test_support::texts(window)
            .into_iter()
            .find(|snapshot| snapshot.text().starts_with("Could not "))
            .map(|snapshot| snapshot.text().to_owned())
    }

    /// The Voice menu's spec width: the selector width, at least 160px.
    fn voice_menu_width(selector_width: gpui_kit::Pixels) -> gpui_kit::Pixels {
        px(selector_width.as_f32().max(160.))
    }

    /// Opens a Script line's Line dialog and lets its deferred focus settle.
    fn open_line_dialog(cx: &mut TestAppContext, window: AnyWindowHandle, index: usize) {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click(
                ElementId::Name(format!("script-line-{index}-expand").into()),
                cx,
            );
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    async fn rendering_one_line_writes_only_that_lines_audio(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "single-render");
        let root = std::env::temp_dir().join(format!("bedub-single-render-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[downloaded_line("First"), downloaded_line("Second")],
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0-render", cx);
            assert!(
                app.read(cx).composer.editing.is_none(),
                "Render line does not load the line into the Composer"
            );
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "2 lines \u{00b7} 1 rendered")
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let audio = dir.join(&project.id).join("audio");
            assert!(audio.join("0001.wav").exists());
            assert!(
                !audio.join("0002.wav").exists(),
                "rendering one line leaves the other line untouched"
            );
            assert_eq!(
                window.within("editor-header").find("render").label(),
                Some("Render"),
                "the header renders missing lines under the Render label"
            );
            assert_ne!(
                window.find("export-open").disabled(),
                Some(true),
                "one rendered line is enough to export"
            );
            assert_ne!(
                window.find("script-line-0-play").disabled(),
                Some(true),
                "a rendered line is playable"
            );
            assert!(
                window.try_find("script-line-0-play-progress").is_none(),
                "Play shows no progress ring at rest"
            );
            assert_ne!(
                window.find("script-line-1-render").disabled(),
                Some(true),
                "the other line can still be rendered"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn cancelling_a_line_render_locks_the_script_and_writes_nothing(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-line-cancel");
        let root = std::env::temp_dir().join(format!("bedub-line-cancel-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        let _resume_on_drop = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[downloaded_line("First"), downloaded_line("Second")],
        );

        let controls = [
            "script-line-0-play",
            "script-line-0-render",
            "script-line-0-expand",
        ];
        let mut idle_bounds: Vec<(f32, f32, f32, f32)> = Vec::new();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            idle_bounds = controls
                .iter()
                .map(|id| {
                    let bounds = window.find(*id).bounds();
                    (
                        bounds.origin.x.as_f32(),
                        bounds.origin.y.as_f32(),
                        bounds.size.width.as_f32(),
                        bounds.size.height.as_f32(),
                    )
                })
                .collect();
            for &(_, _, width, height) in &idle_bounds {
                assert_eq!(
                    (width, height),
                    (28., 28.),
                    "row controls share the 28px base size"
                );
            }
            assert!(
                window.try_find("script-line-0-render-progress").is_none(),
                "idle Render line shows no progress ring"
            );
            window.click("script-line-0-render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let active_bounds: Vec<_> = controls
                .iter()
                .map(|id| {
                    let bounds = window.find(*id).bounds();
                    (
                        bounds.origin.x.as_f32(),
                        bounds.origin.y.as_f32(),
                        bounds.size.width.as_f32(),
                        bounds.size.height.as_f32(),
                    )
                })
                .collect();
            assert_eq!(
                active_bounds, idle_bounds,
                "row controls keep their bounds while rendering"
            );
            assert!(
                window.try_find("script-line-0-render-progress").is_some(),
                "the active row render shows its button-edge ring"
            );
            assert!(
                window
                    .within("editor-header")
                    .try_find("render-cancel")
                    .is_some(),
                "the active single-line render offers Cancel in the header"
            );
            assert_eq!(
                window.find("composer-submit").disabled(),
                Some(true),
                "the Composer is locked while rendering"
            );
            assert_eq!(
                window.find("composer-start").disabled(),
                Some(true),
                "a disabled time field reports disabled to accessibility"
            );
            assert_eq!(
                window.find("composer-end").disabled(),
                Some(true),
                "the locked End field reports disabled to accessibility"
            );
            assert_eq!(
                window.find("script-line-1-render").disabled(),
                Some(true),
                "other Render lines are disabled while rendering"
            );
            assert_eq!(
                window.find("script-line-0-play").disabled(),
                Some(true),
                "the pending line's audio cannot be played"
            );
            assert_eq!(
                window.find("export-open").disabled(),
                Some(true),
                "Export is disabled while a render is active"
            );
            assert_eq!(
                window.find("import-subtitle").disabled(),
                Some(true),
                "Import is disabled while a render is active"
            );
            window.click("script-line-1", cx);
            assert!(
                app.read(cx).composer.editing.is_none(),
                "clicking a row during a render does not load it into the locked Composer"
            );
            window.click("script-line-0-expand", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-update").disabled(),
                Some(true),
                "the Line dialog editor is read-only while rendering"
            );
            assert_eq!(
                window.find("line-dialog-start").disabled(),
                Some(true),
                "the read-only Line dialog reports its Start field disabled"
            );
            assert_eq!(
                window.find("line-dialog-end").disabled(),
                Some(true),
                "the read-only Line dialog reports its End field disabled"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(app.read(cx).line_dialog.is_none());
            window.click("script-line-0-render", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window
                    .within("editor-header")
                    .try_find("render-cancel")
                    .is_none(),
                "the cancelled line render returns the header to its idle controls"
            );
            assert!(
                drawn(window, "2 lines \u{00b7} 0 rendered"),
                "a cancelled line render renders nothing"
            );
            assert_eq!(
                window.find("script-line-0-play").disabled(),
                Some(true),
                "a cancelled line is not playable"
            );
            assert!(
                window.try_find("script-line-0-render-progress").is_none(),
                "a cancelled line hides its Render line ring"
            );
        })
        .unwrap();
        let audio = dir.join(&project.id).join("audio");
        assert!(
            !audio.exists()
                || fs::read_dir(&audio).is_ok_and(|mut entries| entries.next().is_none()),
            "a cancelled line render writes no WAV"
        );
        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots().iter().all(|snapshot| {
                !matches!(
                    snapshot.state,
                    JobState::Queued | JobState::Loading | JobState::Running | JobState::Cancelling
                )
            })
        })
        .await;
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn render_skips_rendered_lines_and_force_re_render_runs_every_line_again(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-again-all");
        let root = std::env::temp_dir().join(format!("bedub-render-again-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let calls = Arc::new(Mutex::new(Vec::new()));
        {
            let calls = Arc::clone(&calls);
            app.update(cx, move |app, _| {
                app.synthesis =
                    Synthesis::with_runner(PathBuf::from("synthesis"), Box::new(FakeEngine(calls)));
            });
        }
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[downloaded_line("One"), downloaded_line("Two")],
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0-render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, cx| {
            drawn(window, "2 lines \u{00b7} 1 rendered") && !app.read(cx).render_active()
        })
        .await;
        calls.lock().unwrap().clear();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, cx| {
            drawn(window, "2 lines \u{00b7} 2 rendered") && !app.read(cx).render_active()
        })
        .await;
        let synthesized = |calls: &Arc<Mutex<Vec<String>>>| {
            calls
                .lock()
                .unwrap()
                .iter()
                .filter(|event| event.starts_with("synthesize"))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            synthesized(&calls),
            vec!["synthesize Two"],
            "Render only runs lines that do not have audio"
        );

        calls.lock().unwrap().clear();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.within("editor-header").find("render").label(),
                Some("Render"),
                "a fully rendered Script keeps the Render label"
            );
            assert_eq!(
                window.within("editor-header").find("render").disabled(),
                Some(true),
                "Render is disabled once every renderable line has audio"
            );
            click_force_re_render(window, cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, cx| {
            synthesized(&calls).len() == 2
                && drawn(window, "2 lines \u{00b7} 2 rendered")
                && !app.read(cx).render_active()
        })
        .await;
        let mut calls = synthesized(&calls);
        calls.sort();
        assert_eq!(
            calls,
            vec!["synthesize One", "synthesize Two"],
            "Force re-render runs every renderable line again"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn rendered_audio_is_detected_from_disk_on_reopen(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "disk-rendered");
        let wav = test_line_wav();
        app.update(cx, |app, _| {
            app.store
                .save_script(&project.id, &[downloaded_line("Hello")])
                .unwrap();
            app.store.write_line_audio(&project.id, 0, &wav).unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "1 line \u{00b7} 1 rendered"));
            assert_ne!(window.find("export-open").disabled(), Some(true));
            assert_ne!(window.find("script-line-0-play").disabled(), Some(true));
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 line \u{00b7} 1 rendered"),
                "reopening the Project reloads its rendered line"
            );
            assert_ne!(window.find("script-line-0-play").disabled(), Some(true));
        })
        .unwrap();

        // A file that is not a readable WAV is not rendered audio.
        fs::write(
            dir.join(&project.id).join("audio").join("0001.wav"),
            b"corrupt",
        )
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "1 line \u{00b7} 0 rendered"));
            assert_eq!(window.find("export-open").disabled(), Some(true));
            assert_eq!(window.find("script-line-0-play").disabled(), Some(true));
            assert!(window.try_find("script-line-0-play-progress").is_none());
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_time_only_edit_keeps_the_lines_audio_and_a_text_edit_removes_it(cx: &mut TestAppContext) {
        let wav = test_line_wav();
        let (window, app, dir, project) = open_rendered_project(
            cx,
            "line-audio-edit",
            &[downloaded_line("One"), downloaded_line("Two")],
            &[wav.clone(), wav],
        );
        let audio = dir.join(&project.id).join("audio");

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "2 lines \u{00b7} 2 rendered"));
            window.click("script-line-0-expand", cx);
            window.render_frame(cx);
            window.click("line-dialog-end-seconds", cx);
            window.press("up", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            audio.join("0001.wav").exists(),
            "a time-only edit keeps the line's WAV"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "2 lines \u{00b7} 2 rendered"));
            assert!(window.try_find("line-dialog-update").is_none());
        })
        .unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.input("!", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let edited = cx.read(|cx| {
            app.read(cx).open_script.as_ref().unwrap().project().script[0]
                .text
                .clone()
        });
        assert_ne!(edited, "One");
        assert!(edited.contains('!'));
        assert!(
            !audio.join("0001.wav").exists(),
            "a text edit removes that line's WAV"
        );
        assert!(
            audio.join("0002.wav").exists(),
            "the other line keeps its WAV"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "2 lines \u{00b7} 1 rendered"));
            assert_eq!(
                window.find("script-line-0-play").disabled(),
                Some(true),
                "the edited line is not playable"
            );
            assert_ne!(
                window.find("script-line-1-play").disabled(),
                Some(true),
                "the untouched line stays playable"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn deleting_a_line_removes_its_audio_and_shifts_later_audio(cx: &mut TestAppContext) {
        let first = test_line_wav();
        let second = test_second_wav();
        let (window, app, dir, project) = open_rendered_project(
            cx,
            "line-audio-delete",
            &[downloaded_line("One"), downloaded_line("Two")],
            &[first, second.clone()],
        );
        let audio = dir.join(&project.id).join("audio");

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "2 lines \u{00b7} 2 rendered"));
            app.update(cx, |app, cx| app.delete_line(0, window, cx));
            window.render_frame(cx);
            assert!(drawn(window, "Two"));
            assert!(drawn(window, "1 line \u{00b7} 1 rendered"));
            assert_ne!(
                window.find("script-line-0-play").disabled(),
                Some(true),
                "the shifted line keeps its rendered audio"
            );
            window.click("script-line-0-expand", cx);
            window.render_frame(cx);
            assert_ne!(
                window.find("line-dialog-play").disabled(),
                Some(true),
                "the Line dialog plays the shifted line's audio"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert_eq!(
            fs::read(audio.join("0001.wav")).unwrap(),
            second,
            "the second line's WAV moves down to the first slot"
        );
        assert!(!audio.join("0002.wav").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn a_failed_re_render_keeps_the_audio_and_shows_the_cause(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "render-keep-old");
        let root = std::env::temp_dir().join(format!("bedub-render-keep-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;
        let cause = "Synthesis failed: injected";
        app.update(cx, move |app, _| {
            app.synthesis = Synthesis::with_runner(
                PathBuf::from("synthesis"),
                Box::new(FailingEngine {
                    cause,
                    calls: Arc::new(Mutex::new(Vec::new())),
                }),
            );
        });
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            click_force_re_render(window, cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Last render failed: Synthesis failed: injected")
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "1 line \u{00b7} 1 rendered"));
            assert!(dir
                .join(&project.id)
                .join("audio")
                .join("0001.wav")
                .exists());
            assert!(
                drawn(window, "Last render failed: Synthesis failed: injected"),
                "the row names the failed attempt"
            );
            assert_ne!(
                window.find("export-open").disabled(),
                Some(true),
                "the valid old audio stays exportable"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn the_line_dialog_shares_the_player(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog");
        let root = std::env::temp_dir().join(format!("bedub-line-dialog-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0-expand", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).line_dialog.is_some(),
                "Expand opens the Line dialog"
            );
            assert!(
                app.read(cx).composer.editing.is_none(),
                "Expand does not load the line into the Composer"
            );
            assert_ne!(
                window.find("line-dialog-play").disabled(),
                Some(true),
                "the rendered line's player is active"
            );
            assert!(window.try_find("line-dialog-details").is_none());
            assert!(window.try_find("line-dialog-start").is_some());
            assert!(window.try_find("line-dialog-voice").is_some());
            assert!(window.try_find("line-dialog-update").is_some());
            for label in ["Text", "Start", "End", "Voice"] {
                assert!(
                    !drawn_under(window, "line-dialog-editor", label),
                    "the Line dialog form omits the {label:?} label"
                );
            }
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Render line"),
                "the player carries the row's Render line control"
            );
            let render_bounds = window.find("line-dialog-render").bounds();
            let play_bounds = window.find("line-dialog-play").bounds();
            assert!(
                render_bounds.right() <= play_bounds.left(),
                "Render line leads Play/Pause in the dialog player"
            );
            assert_eq!(
                (render_bounds.size.width, render_bounds.size.height),
                (px(28.), px(28.)),
                "Render line is a 28px circular control"
            );
            assert_eq!(
                (play_bounds.size.width, play_bounds.size.height),
                (px(28.), px(28.)),
                "Play/Pause is a 28px circular control"
            );
            let start_bounds = window.find("line-dialog-start").bounds();
            let end_bounds = window.find("line-dialog-end").bounds();
            let selector = window.find("line-dialog-voice").bounds();
            let mode_bounds = window.find("line-dialog-input-mode").bounds();
            assert!(
                start_bounds.right() <= end_bounds.left(),
                "Start and End sit side by side"
            );
            assert!(
                end_bounds.right() <= selector.left() && selector.right() <= mode_bounds.left(),
                "Start, End, Voice and Input mode sit in one row in order"
            );
            for (name, bounds) in [
                ("End", end_bounds),
                ("Voice", selector),
                ("Input mode", mode_bounds),
            ] {
                assert!(
                    (bounds.top() - start_bounds.top()).abs() <= px(0.5),
                    "Start and {name} share a row"
                );
            }
            let mode_width = mode_bounds.size.width;
            let voice_width = selector.size.width;
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            let menu = window.find("popup-menu").bounds();
            let menu_width = voice_menu_width(selector.size.width);
            assert!(
                (menu.size.width - menu_width).abs() <= px(0.5),
                "the Voice menu matches the selector's width with a minimum tray width: {:?} vs {:?}",
                menu.size.width,
                menu_width
            );
            assert!(
                menu.top() >= selector.bottom(),
                "the Voice menu opens below the selector"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).line_dialog.is_some(),
                "Escape closes the Voice menu before the dialog"
            );
            window.click("line-dialog-input-mode", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-input-mode").bounds().size.width,
                mode_width,
                "switching labels does not change the Line dialog Input mode toggle's width"
            );
            assert_eq!(
                window.find("line-dialog-voice").bounds().size.width,
                voice_width,
                "the Voice selector does not shift with the Input mode label"
            );
            window.click("line-dialog-input-mode", cx);
            window.render_frame(cx);
            assert!(
                window.find("line-dialog-end").bounds().right()
                    <= window.find("line-dialog-body").bounds().right(),
                "the dialog fields fit inside its body"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).line_dialog.is_none(),
                "Escape closes the Line dialog"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn the_line_dialog_voice_menu_tracks_the_selector_with_a_minimum_width(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-menu-width");
        let root = std::env::temp_dir().join(format!("bedub-dialog-width-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            let selector = window.find("line-dialog-voice").bounds();
            let menu = window.find("popup-menu").bounds();
            let expected = voice_menu_width(selector.size.width);
            assert!(
                (menu.size.width - expected).abs() <= px(0.5),
                "the Voice menu matches the selector's width with a minimum tray width"
            );
            assert!(menu.top() >= selector.bottom());
        })
        .unwrap();
        dismiss_menu(cx, window).await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.hover("line-dialog-voice", cx);
            window.render_frame(cx);
            let selector = window.find("line-dialog-voice").bounds();
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            let menu = window.find("popup-menu").bounds();
            let expected = voice_menu_width(selector.size.width);
            assert!(
                (menu.size.width - expected).abs() <= px(0.5),
                "the Voice menu still matches the selector after a hover re-render"
            );
            assert!(
                menu.top() >= selector.bottom(),
                "the hovered Voice menu still opens below the selector"
            );
        })
        .unwrap();
        dismiss_menu(cx, window).await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let before = window.find("line-dialog-voice").bounds().size.width;
            window.click("line-dialog-input-mode", cx);
            window.render_frame(cx);
            let selector = window.find("line-dialog-voice").bounds();
            assert_eq!(
                selector.size.width, before,
                "the Voice selector does not shift with the Input mode label"
            );
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            let menu = window.find("popup-menu").bounds();
            let expected = voice_menu_width(selector.size.width);
            assert!(
                (menu.size.width - expected).abs() <= px(0.5),
                "the Voice menu still matches the selector after the Input mode label changes"
            );
            assert!(
                menu.top() >= selector.bottom(),
                "the Voice menu stays below the selector after the Input mode label changes"
            );
        })
        .unwrap();
        dismiss_menu(cx, window).await;
        cx.update_window(window, |_, window, cx| {
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn the_line_dialog_voice_selector_clips_a_long_name(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-long-voice");
        let long_name =
            "A Voice With A Really Long Name That Cannot Fit In The Selector (not downloaded)";
        let line = ScriptLine {
            text: "Hello".to_owned(),
            start_ms: Some(0),
            end_ms: Some(2_000),
            voice: Some(long_name.trim_end_matches(" (not downloaded)").to_owned()),
        };
        open_editor_with_script(cx, window, &app, &project, &[line]);
        open_line_dialog(cx, window, 0);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let selector = window.find("line-dialog-voice").bounds();
            let mode = window.find("line-dialog-input-mode").bounds();
            let body = window.find("line-dialog-body").bounds();
            let label = text_bounds(window, long_name);
            assert!(
                mode.right() <= body.right(),
                "a long Voice name does not push the Input mode toggle out of the dialog"
            );
            assert!(
                label.right() <= selector.right(),
                "the long Voice label is clipped inside the selector: {:?} vs {:?}",
                label,
                selector
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_textarea_resizes_and_the_body_scrolls(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-resize");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        cx.simulate_window_resize(window, size(px(1024.), px(600.)));
        open_line_dialog(cx, window, 0);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let initial = window.find("line-dialog-text-field").bounds();
            assert_eq!(
                initial.size.height,
                px(96.),
                "the text field opens at its 3-row height"
            );

            let handle = window.find("line-dialog-text-resize").bounds();
            let from = handle.center();
            window.drag(from, point(from.x, from.y + px(100.)), cx);
            window.render_frame(cx);
            let resized = window.find("line-dialog-text-field").bounds();
            assert!(
                (resized.size.height - px(196.)).abs() <= px(1.),
                "dragging the bottom edge grows the text field by the pointer delta: {:?}",
                resized.size
            );

            let handle = window.find("line-dialog-text-resize").bounds();
            let from = handle.center();
            window.drag(from, point(from.x, from.y + px(300.)), cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-text-field").bounds().size.height,
                px(400.),
                "the text field height clamps at its maximum"
            );

            let frame_before = window.find("surface").bounds();
            let save_before = window.find("line-dialog-update").bounds();
            let cancel_before = window.find("line-dialog-cancel").bounds();
            let editor_before = top_of(window, "line-dialog-editor");
            window.scroll(
                "line-dialog-text-resize",
                ScrollDelta::Pixels(point(px(0.), px(-120.))),
                cx,
            );
            let editor_after = top_of(window, "line-dialog-editor");
            assert!(
                editor_after < editor_before,
                "the resized dialog body scrolls: {editor_before} -> {editor_after}"
            );
            let frame_after = window.find("surface").bounds();
            let save_after = window.find("line-dialog-update").bounds();
            let cancel_after = window.find("line-dialog-cancel").bounds();
            assert_eq!(
                (frame_after.left(), frame_after.top()),
                (frame_before.left(), frame_before.top()),
                "the Line dialog frame holding the title stays fixed while the body scrolls"
            );
            assert_eq!(
                (save_after.left(), save_after.top()),
                (save_before.left(), save_before.top()),
                "Save Changes stays fixed while the body scrolls"
            );
            assert_eq!(
                (cancel_after.left(), cancel_after.top()),
                (cancel_before.left(), cancel_before.top()),
                "Cancel stays fixed while the body scrolls"
            );

            let handle = window.find("line-dialog-text-resize").bounds();
            let from = handle.center();
            window.drag(from, point(from.x, from.y - px(330.)), cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-text-field").bounds().size.height,
                px(96.),
                "the text field height clamps at its minimum"
            );

            let handle = window.find("line-dialog-text-resize").bounds();
            let from = handle.center();
            window.drag(from, point(from.x, from.y + px(50.)), cx);
            window.render_frame(cx);
            assert!(
                (window.find("line-dialog-text-field").bounds().size.height - px(146.)).abs()
                    <= px(1.),
                "the text field can grow again after clamping to its minimum"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-text-field").bounds().size.height,
                px(96.),
                "the text field resets to its default height each time the dialog opens"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_playback_error_is_scoped_to_the_line_that_failed(cx: &mut TestAppContext) {
        let wav = test_second_wav();
        let (window, app, dir, project) = open_rendered_project(
            cx,
            "playback-error-scope",
            &[downloaded_line("One"), downloaded_line("Two")],
            &[wav.clone(), wav],
        );
        let audio = dir.join(&project.id).join("audio");
        fs::write(audio.join("0001.wav"), b"corrupt").unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0-play", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).composer.editing.is_none(),
                "Play does not load the line into the Composer"
            );
            let error =
                playback_error(window).expect("a failed Play shows in the Editor danger band");
            assert!(drawn(window, &error));

            window.click("script-line-1-expand", cx);
            window.render_frame(cx);
            assert!(
                playback_error(window).is_none(),
                "line 2's Line dialog does not show line 1's playback error"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                playback_error(window).is_none(),
                "closing the dialog stops playback and clears the error"
            );

            window.click("script-line-0-play", cx);
            window.render_frame(cx);
            window.click("script-line-0-expand", cx);
            window.render_frame(cx);
            assert!(
                drawn(window, &error),
                "line 1's Line dialog shows its own playback error inline"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_shows_the_shared_player_position_and_stops_on_close(
        cx: &mut TestAppContext,
    ) {
        let mut line = downloaded_line("Hello");
        line.end_ms = Some(5_000);
        let (window, app, dir, project) =
            open_rendered_project(cx, "line-dialog-seek", &[line], &[test_long_wav(5)]);
        let audio = dir.join(&project.id).join("audio");
        fs::write(audio.join("0001.wav"), b"corrupt").unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("script-line-0-play-progress").is_none());
            window.click("script-line-0-play", cx);
            window.render_frame(cx);
            assert!(playback_error(window).is_some());
        })
        .unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "0:00 / 0:05"));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(playback_error(window).is_none());
            assert!(
                window.try_find("script-line-0-play-progress").is_none(),
                "closing the dialog stops playback and hides the row ring"
            );
        })
        .unwrap();

        let path = audio.join("0001.wav");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.line_player.update(cx, |player, cx| {
                    player.toggle_play_pause(
                        Some(0),
                        path,
                        Duration::from_secs(5),
                        Duration::from_secs(4),
                        cx,
                    );
                });
            });
            window.render_frame(cx);
        })
        .unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "0:04 / 0:05"),
                "the Line dialog shows the shared player's playhead"
            );
            assert!(
                playback_error(window).is_some(),
                "the Line dialog shows the shared player's error inline"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "0:00 / 0:05"),
                "closing the dialog resets the shared playhead to the start"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_commits_on_enter_and_saves(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-enter");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.input("!", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let stored = cx.read(|cx| app.read(cx).store.list()[0].script[0].text.clone());
        assert_ne!(stored, "Hello", "Enter commits the edit");
        assert!(stored.contains('!'));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-update").is_none());
            assert!(drawn(window, &stored));
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_cancel_and_escape_discard_edits(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-discard");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.input("!", cx);
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-update").is_none());
            assert!(drawn(window, "Hello"));
        })
        .unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.input("?", cx);
            window.click("line-dialog-cancel", cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-update").is_none());
            assert!(drawn(window, "Hello"));
        })
        .unwrap();
        let stored = cx.read(|cx| app.read(cx).store.list()[0].script[0].text.clone());
        assert_eq!(stored, "Hello", "Escape and Cancel change nothing");
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn the_line_dialog_render_line_commits_an_edited_draft_and_stays_open(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-render-edit");
        let root = std::env::temp_dir().join(format!("bedub-dialog-render-edit-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("!", cx);
            window.click("line-dialog-render", cx);
            window.render_frame(cx);
            assert!(app.read(cx).render_active(), "the dialog starts rendering");
            assert!(
                app.read(cx).line_dialog.is_some(),
                "rendering keeps the dialog open"
            );
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;
        let stored = cx.read(|cx| {
            app.read(cx).open_script.as_ref().unwrap().project().script[0]
                .text
                .clone()
        });
        assert!(
            stored.contains('!'),
            "Render line commits the edited draft first"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                app.read(cx).line_dialog.is_some(),
                "the dialog stays open when the render finishes"
            );
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Render line")
            );
            assert_ne!(window.find("line-dialog-update").disabled(), Some(true));
            assert!(window.try_find("line-dialog-render-progress").is_none());
            assert_ne!(
                window.find("line-dialog-play").disabled(),
                Some(true),
                "the finished render's audio is playable"
            );
            assert!(
                !app.read(cx).line_player.read(cx).is_playing(),
                "a finished render does not auto-play"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn the_line_dialog_render_line_locks_the_dialog_and_becomes_cancel(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-render-cancel");
        let root =
            std::env::temp_dir().join(format!("bedub-dialog-render-cancel-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        let _resume = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("line-dialog-render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Cancel render line"),
                "the dialog render control becomes Cancel while this line renders"
            );
            assert!(
                window.try_find("line-dialog-render-progress").is_some(),
                "cancelling shows the foreground loading ring"
            );
            assert_eq!(
                window.find("line-dialog-update").disabled(),
                Some(true),
                "Save Changes is locked while rendering"
            );
            assert_eq!(
                window.find("line-dialog-start").disabled(),
                Some(true),
                "the dialog form is read-only while rendering"
            );
            assert_eq!(
                window.find("line-dialog-end").disabled(),
                Some(true),
                "the dialog's End field is read-only while rendering"
            );
            window.click("line-dialog-render", cx);
            window.render_frame(cx);
            assert!(
                !app.read(cx).render_active(),
                "Cancel stops this line's render"
            );
            assert!(
                app.read(cx).line_dialog.is_some(),
                "cancelling keeps the dialog open"
            );
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Render line")
            );
            assert!(window.try_find("line-dialog-render-progress").is_none());
            assert_ne!(window.find("line-dialog-update").disabled(), Some(true));
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).render_active())
            .await;
        assert!(
            !dir.join(&project.id)
                .join("audio")
                .join("0001.wav")
                .exists(),
            "a cancelled dialog render writes no WAV"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn the_line_dialog_render_line_refuses_an_invalid_draft_in_the_alert_area(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-render-invalid");
        let root =
            std::env::temp_dir().join(format!("bedub-dialog-render-invalid-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("line-dialog-end-seconds", cx);
            window.press("down", cx);
            window.press("down", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "sitting at the End floor shows no refusal before an action"
            );
            window.click("line-dialog-render", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end-error").description(),
                Some("The end time must come after the start time."),
                "an invalid draft refuses to render in the alert area"
            );
            assert!(
                !drawn_under(
                    window,
                    "line-dialog-editor",
                    "The end time must come after the start time."
                ),
                "the refusal is not also drawn inline under the fields"
            );
            assert!(
                window.find("line-dialog-end-error").bounds().top()
                    >= window.find("line-dialog-play-box").bounds().bottom(),
                "the End refusal sits in the alert area beneath the player"
            );
            click_close_affordance(window, "line-dialog-end-error", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end-error").description(),
                Some("The end time must come after the start time."),
                "the End refusal alert has no close action"
            );
            assert!(
                !app.read(cx).render_active(),
                "an invalid draft starts no render"
            );
            assert!(app.read(cx).line_dialog.is_some());
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "reopening the Line dialog starts without a stale refusal"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(stored.end_ms, Some(2_000), "the refused edit is not saved");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn the_line_dialog_render_line_with_no_edits_keeps_the_saved_line(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-render-unchanged");
        let root =
            std::env::temp_dir().join(format!("bedub-dialog-render-unchanged-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let saved = ScriptLine {
            text: "  Hello   world  ".to_owned(),
            start_ms: None,
            end_ms: None,
            voice: Some(models::CATALOGUE[0].voice.name.to_owned()),
        };
        open_editor_with_script(cx, window, &app, &project, std::slice::from_ref(&saved));
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_ne!(window.find("line-dialog-render").disabled(), Some(true));
            window.click("line-dialog-render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(
            stored, saved,
            "an untouched legacy line is rendered as saved, not rewritten"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn the_line_dialog_render_action_follows_the_draft_voice(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-render-voice");
        let root = std::env::temp_dir().join(format!("bedub-dialog-render-voice-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[ScriptLine {
                text: "Hello".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: None,
            }],
        );
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("line-dialog-render").label(), Some("No Voice"));
            assert_eq!(window.find("line-dialog-render").disabled(), Some(true));
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            window.within("popup-menu").click(0usize, cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Render line"),
                "choosing a downloaded Voice enables Render line before Save Changes"
            );
            assert_ne!(window.find("line-dialog-render").disabled(), Some(true));
            window.click("line-dialog-render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(
            stored.voice.as_deref(),
            Some(models::CATALOGUE[0].voice.name),
            "rendering from the dialog commits the draft Voice"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn line_dialog_voice_selectors_and_menus_show_model_dots(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-voice-dots");
        let root = std::env::temp_dir().join(format!("bedub-dialog-dots-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        downloads::store_complete_model(&root, &models::CATALOGUE[1]);
        let downloads_root = root.clone();
        app.update(cx, move |app, _| {
            app.downloads = Downloads::at(downloads_root, "http://127.0.0.1:1");
        });
        let lines = [
            ScriptLine {
                text: "Downloaded".to_owned(),
                start_ms: Some(0),
                end_ms: Some(1_000),
                voice: Some("Sanjaya".to_owned()),
            },
            ScriptLine {
                text: "Not downloaded".to_owned(),
                start_ms: Some(0),
                end_ms: Some(1_000),
                voice: Some("Nipunika".to_owned()),
            },
            ScriptLine {
                text: "Unknown".to_owned(),
                start_ms: Some(0),
                end_ms: Some(1_000),
                voice: Some("Ghost".to_owned()),
            },
            ScriptLine {
                text: "Missing".to_owned(),
                start_ms: Some(0),
                end_ms: Some(1_000),
                voice: None,
            },
        ];
        open_editor_with_script(cx, window, &app, &project, &lines);

        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_model_dot(window, "line-dialog-voice-dot");
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            {
                let menu = window.within("popup-menu");
                for model in &models::CATALOGUE[..2] {
                    assert_eq!(
                        menu.find_by_label(model.voice.name).label(),
                        Some(model.voice.name),
                        "each Voice menu option keeps its accessible name"
                    );
                    let dot = menu
                        .find(format!("voice-option-{}-dot", model.voice.name))
                        .bounds();
                    assert_eq!(
                        (dot.size.width, dot.size.height),
                        (px(8.), px(8.)),
                        "{} Voice menu option shows an 8px Model dot",
                        model.voice.name
                    );
                }
            }
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("line-dialog-body").is_none()
        })
        .await;

        open_line_dialog(cx, window, 1);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_model_dot(window, "line-dialog-voice-dot");
            assert!(
                drawn_under(window, "line-dialog-editor", "Nipunika (not downloaded)"),
                "a known undownloaded Model keeps its closed-selector dot and label"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("line-dialog-body").is_none()
        })
        .await;

        open_line_dialog(cx, window, 2);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-voice-dot").is_none(),
                "an unknown Voice renders without a dot"
            );
            assert!(drawn_under(
                window,
                "line-dialog-editor",
                "Ghost (not downloaded)"
            ));
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("line-dialog-body").is_none()
        })
        .await;

        open_line_dialog(cx, window, 3);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-voice-dot").is_none(),
                "None renders without a dot"
            );
            assert!(drawn_under(window, "line-dialog-editor", "None"));
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn choosing_a_line_dialog_voice_updates_the_draft_and_clears_the_error(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-voice-draft");
        let root = std::env::temp_dir().join(format!("bedub-dialog-draft-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[ScriptLine {
                text: String::new(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: None,
            }],
        );
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("line-dialog-render").label(), Some("No Voice"));
            assert_eq!(window.find("line-dialog-render").disabled(), Some(true));
            window.click("line-dialog-update", cx);
            window.render_frame(cx);
            assert!(
                drawn_under(window, "line-dialog-editor", "Type the line's text."),
                "missing text stays inline under the fields"
            );
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "missing text does not move to the alert area"
            );
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            {
                let menu = window.within("popup-menu");
                assert_eq!(menu.find_by_label("Sanjaya").label(), Some("Sanjaya"));
                assert_model_dot(window, "voice-option-Sanjaya-dot");
            }
            window.within("popup-menu").click(0usize, cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                !drawn(window, "Type the line's text."),
                "choosing a Voice clears the inline error"
            );
            assert!(app.read(cx).line_dialog.is_some());
            assert!(
                drawn_under(window, "line-dialog-editor", "Sanjaya"),
                "the closed selector shows the new draft Voice"
            );
            assert_model_dot(window, "line-dialog-voice-dot");
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Render line"),
                "Render line follows the draft Voice"
            );
            assert_ne!(window.find("line-dialog-render").disabled(), Some(true));
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn the_line_dialog_render_line_shows_pending_in_a_batch(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-render-pending");
        let root =
            std::env::temp_dir().join(format!("bedub-dialog-render-pending-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let load_gate = Arc::new(Gate::default());
        let synth_gate = Arc::new(Gate::default());
        let _resume_load = ResumeOnDrop(Arc::clone(&load_gate));
        let _resume_synth = ResumeOnDrop(Arc::clone(&synth_gate));
        load_gate.pause();
        synth_gate.pause();
        {
            let calls = Arc::clone(&calls);
            let load_gate = Arc::clone(&load_gate);
            let synth_gate = Arc::clone(&synth_gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(StagedEngine {
                        calls,
                        load_gate,
                        synth_gate,
                    }),
                );
            });
        }
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[downloaded_line("First"), downloaded_line("Second")],
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Loading
        })
        .await;
        open_line_dialog(cx, window, 1);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Waiting"),
                "a line waiting in a batch shows its pending status"
            );
            assert_eq!(window.find("line-dialog-render").disabled(), Some(true));
            assert!(
                window.try_find("line-dialog-render-progress").is_some(),
                "the pending dialog render control shows its loading ring"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        load_gate.resume();
        synth_gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).render_active())
            .await;
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn the_line_dialog_render_line_waits_for_another_render(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-render-wait");
        let root = std::env::temp_dir().join(format!("bedub-dialog-render-wait-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        let _resume = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[downloaded_line("First"), downloaded_line("Second")],
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            app.update(cx, |app, cx| app.start_render_line(0, cx));
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;
        open_line_dialog(cx, window, 1);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-render").label(),
                Some("Wait for the render to finish"),
                "another active render disables the dialog's Render line with the wait reason"
            );
            assert_eq!(window.find("line-dialog-render").disabled(), Some(true));
            assert!(window.try_find("line-dialog-render-progress").is_none());
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let result = app.update(cx, |app, cx| app.render_line_from_dialog(1, None, cx));
        assert_eq!(
            result,
            Err("Wait for the render to finish".to_owned()),
            "the model rule refuses a dialog render while another render is active"
        );
        let edit = app.update(cx, |app, cx| {
            app.update_line_from_dialog(1, downloaded_line("Changed"), cx)
        });
        assert_eq!(
            edit,
            Err("Wait for the render to finish before editing.".to_owned()),
            "the model's render lock refusal reaches the Line dialog edit path"
        );
        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).render_active())
            .await;
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn the_line_dialog_player_shortcuts_keep_text_and_time_field_keys(cx: &mut TestAppContext) {
        let mut line = downloaded_line("Hello");
        line.end_ms = Some(12_000);
        let (window, app, dir, project) =
            open_rendered_project(cx, "player-keys-typing", &[line], &[test_long_wav(12)]);
        let path = dir.join(&project.id).join("audio").join("0001.wav");
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.line_player.update(cx, |player, _| {
                    player.test_seed(
                        0,
                        path.clone(),
                        Duration::from_secs(12),
                        true,
                        Duration::from_secs(2),
                    );
                });
            });
            window.render_frame(cx);
            assert!(drawn(window, "0:02 / 0:12"));
            window.press("space", cx);
            window.press("right", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).line_player.read(cx).is_playing(),
                "typing Space in the Text field does not pause playback"
            );
            assert!(
                drawn(window, "0:02 / 0:12"),
                "typing arrows in the Text field does not seek"
            );
            window.click("line-dialog-start-seconds", cx);
            window.render_frame(cx);
            window.press("space", cx);
            window.press("right", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).line_player.read(cx).is_playing(),
                "the Start field keeps Space"
            );
            assert!(drawn(window, "0:02 / 0:12"), "the Start field keeps arrows");
            window.click("line-dialog-end-seconds", cx);
            window.render_frame(cx);
            window.press("space", cx);
            window.press("right", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).line_player.read(cx).is_playing(),
                "the End field keeps Space"
            );
            assert!(drawn(window, "0:02 / 0:12"), "the End field keeps arrows");
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_player_shortcuts_seek_before_play_and_show_the_focused_waveform(
        cx: &mut TestAppContext,
    ) {
        let mut line = downloaded_line("Hello");
        line.end_ms = Some(12_000);
        let (window, _app, dir, _project) =
            open_rendered_project(cx, "player-keys-before", &[line], &[test_long_wav(12)]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "0:00 / 0:12"));
            let waveform = window.find("line-dialog-play-waveform").bounds();
            assert!(
                window
                    .try_find("line-dialog-play-waveform-progress")
                    .is_none(),
                "no played prefix shows at the start"
            );
            window.click_at(
                ElementId::Name("line-dialog-play-box".into()),
                point(px(6.), px(6.)),
                cx,
            );
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-play-box").focused(),
                Some(true),
                "the player panel takes keyboard focus"
            );
            window.press("right", cx);
            window.render_frame(cx);
            assert!(
                drawn(window, "0:05 / 0:12"),
                "Right seeks before Play from the focused player"
            );
            assert_eq!(
                window.find("line-dialog-play-waveform-progress").bounds(),
                waveform,
                "the played prefix keeps the full waveform geometry"
            );
            window.press("right", cx);
            window.press("right", cx);
            window.render_frame(cx);
            assert!(drawn(window, "0:12 / 0:12"), "seeking clamps to the end");
            window.press("left", cx);
            window.render_frame(cx);
            assert!(drawn(window, "0:07 / 0:12"), "Left seeks back 5 seconds");
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_player_shortcuts_toggle_and_seek_while_playing(cx: &mut TestAppContext) {
        let mut line = downloaded_line("Hello");
        line.end_ms = Some(12_000);
        let (window, app, dir, project) =
            open_rendered_project(cx, "player-keys-playing", &[line], &[test_long_wav(12)]);
        let path = dir.join(&project.id).join("audio").join("0001.wav");
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.line_player.update(cx, |player, _| {
                    player.test_seed(
                        0,
                        path.clone(),
                        Duration::from_secs(12),
                        true,
                        Duration::from_secs(2),
                    );
                });
            });
            window.render_frame(cx);
            assert!(drawn(window, "0:02 / 0:12"));
            assert_eq!(
                window.find("line-dialog-play").label(),
                Some("Pause (Space)")
            );
            window.click_at(
                ElementId::Name("line-dialog-play-box".into()),
                point(px(6.), px(6.)),
                cx,
            );
            window.render_frame(cx);
            window.press("right", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).line_player.read(cx).is_playing(),
                "seeking while playing keeps playing"
            );
            assert!(drawn(window, "0:07 / 0:12"));
            window.press("space", cx);
            window.render_frame(cx);
            assert!(
                !app.read(cx).line_player.read(cx).is_playing(),
                "Space toggles the focused player"
            );
            assert_eq!(
                window.find("line-dialog-play").label(),
                Some("Play (Space)")
            );
            window.press("right", cx);
            window.render_frame(cx);
            assert!(
                !app.read(cx).line_player.read(cx).is_playing(),
                "seeking while paused stays paused"
            );
            assert!(drawn(window, "0:12 / 0:12"));
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_player_shortcuts_work_from_a_footer_button(cx: &mut TestAppContext) {
        let mut line = downloaded_line("Hello");
        line.end_ms = Some(12_000);
        let (window, app, dir, project) =
            open_rendered_project(cx, "player-keys-footer", &[line], &[test_long_wav(12)]);
        let path = dir.join(&project.id).join("audio").join("0001.wav");
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.line_player.update(cx, |player, _| {
                    player.test_seed(
                        0,
                        path.clone(),
                        Duration::from_secs(12),
                        true,
                        Duration::from_secs(2),
                    );
                });
            });
            window.render_frame(cx);
            let footer_focus = app
                .read(cx)
                .line_dialog
                .as_ref()
                .expect("the dialog is open")
                .read(cx)
                .footer_focus();
            window.focus(&footer_focus, cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-update").focused(),
                Some(true),
                "the footer Save Changes button holds focus"
            );
            assert!(app.read(cx).line_player.read(cx).is_playing());
            window.press("space", cx);
            window.render_frame(cx);
            assert!(
                !app.read(cx).line_player.read(cx).is_playing(),
                "Space works while a footer button has focus and audio is playing"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_refuses_invalid_edits_without_a_pre_render_estimate(
        cx: &mut TestAppContext,
    ) {
        let long = "a".repeat(100);
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-validation");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line(&long)]);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0-expand", cx);
            window.render_frame(cx);
            assert!(
                !test_support::texts(window)
                    .iter()
                    .any(|snapshot| snapshot.text().starts_with("Needs about")),
                "the Line dialog shows no estimated-duration advisory"
            );
            window.click("line-dialog-end-seconds", cx);
            window.press("down", cx);
            window.press("down", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "sitting at the End floor shows no refusal before Save Changes"
            );
            window.click("line-dialog-update", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end-error").description(),
                Some("The end time must come after the start time."),
                "the End refusal is announced from the alert area"
            );
            assert!(
                !drawn_under(
                    window,
                    "line-dialog-editor",
                    "The end time must come after the start time."
                ),
                "the End refusal is not also drawn inline under the fields"
            );
            click_close_affordance(window, "line-dialog-end-error", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end-error").description(),
                Some("The end time must come after the start time."),
                "clicking where a close action would sit leaves the refusal visible"
            );
            assert!(
                window.try_find("line-dialog-update").is_some(),
                "an invalid edit keeps the Line dialog open"
            );
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.click("line-dialog-end-seconds", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.press("up", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "raising End off the floor clears the alert before saving"
            );
        })
        .unwrap();
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(stored.end_ms, Some(2_000), "the refused edit is not saved");
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editing_start_clears_the_end_refusal(cx: &mut TestAppContext) {
        let (window, app, dir, project) =
            open_bedub_with_project(cx, "line-dialog-start-clears-end");
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[ScriptLine {
                text: "Hello".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: None,
            }],
        );
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("line-dialog-end-seconds", cx);
            window.press("down", cx);
            window.press("down", cx);
            window.click("line-dialog-update", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end-error").description(),
                Some("The end time must come after the start time.")
            );
        })
        .unwrap();

        // Raising Start pushes End up and clears the alert immediately.
        cx.update_window(window, |_, window, cx| {
            window.click("line-dialog-start-seconds", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.press("up", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "editing Start clears the End refusal before saving"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(stored.end_ms, Some(2_000), "the refused edit is not saved");
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn choosing_a_voice_clears_the_end_refusal(cx: &mut TestAppContext) {
        let (window, app, dir, project) =
            open_bedub_with_project(cx, "line-dialog-voice-clears-end");
        let root =
            std::env::temp_dir().join(format!("bedub-dialog-voice-end-clear-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[ScriptLine {
                text: "Hello".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: None,
            }],
        );
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("line-dialog-end-seconds", cx);
            window.press("down", cx);
            window.press("down", cx);
            window.click("line-dialog-update", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end-error").description(),
                Some("The end time must come after the start time.")
            );
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            window.within("popup-menu").click(0usize, cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "choosing a Voice clears the End refusal"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(stored.end_ms, Some(2_000), "the refused edit is not saved");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    async fn rechoosing_the_current_voice_clears_the_end_refusal(cx: &mut TestAppContext) {
        let (window, app, dir, project) =
            open_bedub_with_project(cx, "line-dialog-same-voice-clears-end");
        let root =
            std::env::temp_dir().join(format!("bedub-dialog-same-voice-end-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[ScriptLine {
                text: "Hello".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: Some("Sanjaya".to_owned()),
            }],
        );
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("line-dialog-end-seconds", cx);
            window.press("down", cx);
            window.press("down", cx);
            window.click("line-dialog-update", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end-error").description(),
                Some("The end time must come after the start time.")
            );
            window.click("line-dialog-voice", cx);
            window.render_frame(cx);
            window.within("popup-menu").click(0usize, cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "re-choosing the current Voice clears the End refusal"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(stored.end_ms, Some(2_000), "the refused edit is not saved");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn a_line_dialog_save_failure_stays_inline_under_the_fields(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "line-dialog-save-failure");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        let audio = dir.join(&project.id).join("audio");
        fs::create_dir_all(&audio).unwrap();
        fs::create_dir(audio.join("0001.wav")).unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("!", cx);
            window.click("line-dialog-update", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "a save failure is not an End refusal alert"
            );
            assert!(
                test_support::texts(window).iter().any(|snapshot| {
                    snapshot
                        .text()
                        .starts_with("Could not remove the line's audio:")
                        && snapshot
                            .path()
                            .iter()
                            .any(|id| format!("{id:?}").contains("line-dialog-editor"))
                }),
                "a save failure stays inline under the fields"
            );
            assert!(
                window.try_find("line-dialog-update").is_some(),
                "the failed save keeps the Line dialog open"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn overrun_audio_marks_expand_trims_playback_and_fits_the_timeframe(cx: &mut TestAppContext) {
        const TIP: &str = "Expand \u{2014} audio is longer than its timeframe";
        let (window, app, dir, project) = open_rendered_project(
            cx,
            "line-overrun",
            &[downloaded_line("Hello")],
            &[test_long_wav(5)],
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("script-line-0-expand").label(), Some(TIP));
            assert_eq!(window.find("script-line-0-expand").description(), Some(TIP));
            window.click("script-line-0-expand", cx);
            window.render_frame(cx);
            assert!(
                window.find("line-dialog-overrun").bounds().top()
                    >= window.find("line-dialog-play-box").bounds().bottom(),
                "the overrun alert sits beneath the player"
            );
            assert!(
                window.try_find("line-dialog-overrun-fit").is_none(),
                "the alert uses its close action instead of a separate button"
            );
            let alert_message = window
                .find("line-dialog-overrun")
                .description()
                .unwrap_or_default()
                .to_owned();
            assert!(
                alert_message.contains("Audio is 00:00:05.000 \u{2014} the line has 00:00:02.000."),
                "the alert names the audio duration and timeframe: {alert_message}"
            );
            assert!(
                alert_message.contains("Close this warning to set End to 00:00:05.000."),
                "the alert names the target End and explains its close action: {alert_message}"
            );
            assert!(
                drawn(window, "0:00 / 0:02"),
                "the player shows the timeframe"
            );
            close_overrun_alert(window, cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-overrun").is_none());
            assert!(
                drawn(window, "0:00 / 0:05"),
                "fitting the timeframe exposes the full audio"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("script-line-0-expand").label(),
                Some(TIP),
                "an unsaved fit leaves the saved timeframe overrunning"
            );
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.click("script-line-0-expand", cx);
            window.render_frame(cx);
            close_overrun_alert(window, cx);
            window.render_frame(cx);
            window.click("line-dialog-update", cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-update").is_none());
            assert_eq!(window.find("script-line-0-expand").label(), Some("Expand"));
        })
        .unwrap();
        let script =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(script.end_ms, Some(5_000));

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("script-line-0-expand").label(),
                Some("Expand"),
                "the fitted timeframe survives reopening the Project"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editing_end_to_fit_clears_the_overrun_without_rerendering(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_rendered_project(
            cx,
            "line-overrun-edit",
            &[downloaded_line("Hello")],
            &[test_long_wav(5)],
        );
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-overrun").is_some());
            assert!(drawn(window, "0:00 / 0:02"));
            window.click("line-dialog-end-seconds", cx);
            for _ in 0..4 {
                window.press("up", cx);
            }
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-overrun").is_none(),
                "extending the draft End clears the alert before saving"
            );
            assert_eq!(
                window.find("script-line-0-expand").label(),
                Some("Expand"),
                "extending the draft End clears the yellow Expand before saving"
            );
            assert_eq!(
                window.find("script-line-0-expand").description(),
                Some("Expand"),
                "the row's overrun accessibility label clears before saving"
            );
            assert!(
                drawn(window, "0:00 / 0:05"),
                "the draft timeframe exposes the full audio"
            );
            window.press("enter", cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-update").is_none());
            assert_eq!(window.find("script-line-0-expand").label(), Some("Expand"));
        })
        .unwrap();
        let script =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(script.end_ms, Some(6_000));
        assert!(
            dir.join(&project.id)
                .join("audio")
                .join("0001.wav")
                .exists(),
            "a time-only edit keeps the WAV"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_dialog_alert_area_shows_only_one_alert_at_a_time(cx: &mut TestAppContext) {
        let (window, _app, dir, _project) = open_rendered_project(
            cx,
            "line-overrun-shared-slot",
            &[downloaded_line("Hello")],
            &[test_long_wav(5)],
        );
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-overrun").is_some());
            assert!(window.try_find("line-dialog-end-error").is_none());

            window.click("line-dialog-end-seconds", cx);
            window.press("down", cx);
            window.press("down", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-overrun").is_none(),
                "an invalid draft timeframe clears the overrun warning"
            );
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "sitting at the End floor shows no refusal until an action"
            );

            window.click("line-dialog-update", cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-overrun").is_none());
            assert_eq!(
                window.find("line-dialog-end-error").description(),
                Some("The end time must come after the start time.")
            );
            assert!(
                window.find("line-dialog-end-error").bounds().top()
                    >= window.find("line-dialog-play-box").bounds().bottom(),
                "the End refusal shares the slot beneath the player"
            );

            window.click("line-dialog-end-seconds", cx);
            window.press("up", cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-end-error").is_none());
            assert!(
                window.try_find("line-dialog-overrun").is_some(),
                "extending End returns the overrun warning to the slot"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn a_read_only_overrun_alert_has_no_close_action_and_explains_trimming(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, _project) = open_rendered_project(
            cx,
            "line-overrun-read-only",
            &[downloaded_line("Hello")],
            &[test_long_wav(5)],
        );
        let root = std::env::temp_dir().join(format!("bedub-overrun-readonly-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        let _resume = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-overrun").is_some());
            window.click("line-dialog-render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let alert_message = window
                .find("line-dialog-overrun")
                .description()
                .unwrap_or_default()
                .to_owned();
            assert!(
                alert_message.contains(
                    "Audio is 00:00:05.000 \u{2014} the line has 00:00:02.000. Playback and Export trim the end to fit."
                ),
                "the read-only alert explains the trim: {alert_message}"
            );
            assert!(
                !alert_message.contains("Close this warning"),
                "the read-only alert offers no fit action: {alert_message}"
            );
            assert!(drawn(window, "0:00 / 0:02"));
            let end_before = window.find("line-dialog-end").value().map(str::to_owned);
            close_overrun_alert(window, cx);
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-overrun").is_some(),
                "clicking where the close action would be leaves the read-only alert"
            );
            assert_eq!(
                window.find("line-dialog-end").value().map(str::to_owned),
                end_before,
                "the read-only alert does not change the draft End"
            );
            assert_eq!(window.find("line-dialog-start").disabled(), Some(true));
            assert_eq!(window.find("line-dialog-end").disabled(), Some(true));
        })
        .unwrap();

        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).render_active())
            .await;
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    /// Opens a dialog with motion enabled and asserts it is at rest on its first frame.
    fn assert_opens_without_entrance_animation(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        open: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App),
        surface: impl Fn(&mut gpui_kit::Window) -> gpui_kit::Bounds<gpui_kit::Pixels>,
    ) {
        cx.update(|cx| cx.set_reduce_motion(false));
        let first = cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                open(window, cx);
                window.render_frame(cx);
                surface(window)
            })
            .unwrap();
        cx.executor().advance_clock(Duration::from_secs(1));
        let settled = cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                surface(window)
            })
            .unwrap();
        assert_eq!(
            first, settled,
            "the dialog opens at its resting position without sliding in"
        );
        assert!(
            first.top() > px(0.),
            "the dialog is at its resting position, not the window top"
        );
    }

    #[gpui_kit::test]
    fn the_line_dialog_opens_without_an_entrance_animation(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-entrance-line");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("One")]);
        assert_opens_without_entrance_animation(
            cx,
            window,
            |window, cx| window.click("script-line-0-expand", cx),
            |window| window.find("line-dialog-body").bounds(),
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn alert_dialogs_open_without_an_entrance_animation(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-entrance-alert");
        assert_opens_without_entrance_animation(
            cx,
            window,
            |window, cx| {
                app.update(cx, |app, cx| {
                    app.open_delete_dialog(&project.id, window, cx);
                });
            },
            |window| window.find("surface").bounds(),
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn untimed_audio_plays_in_full_without_an_overrun_warning(cx: &mut TestAppContext) {
        let untimed = ScriptLine {
            text: "Hello".to_owned(),
            voice: Some(models::CATALOGUE[0].voice.name.to_owned()),
            ..ScriptLine::default()
        };
        let (window, _app, dir, _project) =
            open_rendered_project(cx, "line-overrun-untimed", &[untimed], &[test_long_wav(5)]);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("script-line-0-expand").label(), Some("Expand"));
            window.click("script-line-0-expand", cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-overrun").is_none());
            assert!(drawn(window, "0:00 / 0:05"));
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_composer_text_edit_removes_the_lines_wav(cx: &mut TestAppContext) {
        let wav = test_line_wav();
        let (window, app, dir, project) = open_rendered_project(
            cx,
            "composer-text-invalidate",
            &[downloaded_line("One")],
            &[wav],
        );
        let audio = dir.join(&project.id).join("audio");
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.input("!", cx);
            window.render_frame(cx);
            window.click("composer-submit", cx);
            window.render_frame(cx);
            assert!(drawn(window, "1 line \u{00b7} 0 rendered"));
            assert_eq!(window.find("script-line-0-play").disabled(), Some(true));
        })
        .unwrap();
        assert!(!audio.join("0001.wav").exists());
        let stored = cx.read(|cx| {
            app.read(cx).open_script.as_ref().unwrap().project().script[0]
                .text
                .clone()
        });
        assert_ne!(stored, "One");
        assert!(stored.contains('!'));
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_composer_voice_change_removes_the_lines_wav(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-voice-invalidate");
        let root = std::env::temp_dir().join(format!("bedub-voice-change-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        downloads::store_complete_model(&root, &models::CATALOGUE[1]);
        let downloads_root = root.clone();
        app.update(cx, move |app, _| {
            app.downloads = Downloads::at(downloads_root, "http://127.0.0.1:1");
        });
        let wav = test_line_wav();
        app.update(cx, |app, _| {
            app.store
                .save_script(&project.id, &[downloaded_line("One")])
                .unwrap();
            app.store.write_line_audio(&project.id, 0, &wav).unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0", cx);
            window.render_frame(cx);
            window.click("composer-voice", cx);
            window.render_frame(cx);
            window.within("popup-menu").click(1usize, cx);
            window.render_frame(cx);
            window.click("composer-submit", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let audio = dir.join(&project.id).join("audio");
        assert!(!audio.join("0001.wav").exists());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "1 line \u{00b7} 0 rendered"));
            assert_eq!(window.find("script-line-0-play").disabled(), Some(true));
        })
        .unwrap();
        let stored = cx.read(|cx| {
            app.read(cx).open_script.as_ref().unwrap().project().script[0]
                .voice
                .clone()
        });
        assert_eq!(
            stored.as_deref(),
            Some(models::CATALOGUE[1].voice.name),
            "the Voice change commits"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn adding_a_line_removes_a_stale_wav_at_its_position(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "stale-line-audio");
        let root = std::env::temp_dir().join(format!("bedub-stale-add-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let wav = test_line_wav();
        app.update(cx, |app, _| {
            app.store
                .save_script(&project.id, &[downloaded_line("One")])
                .unwrap();
            app.store.write_line_audio(&project.id, 0, &wav).unwrap();
            app.store.write_line_audio(&project.id, 1, &wav).unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "1 line \u{00b7} 1 rendered"));
            window.input("x", cx);
            window.render_frame(cx);
            window.click("composer-submit", cx);
            window.render_frame(cx);
            assert!(drawn(window, "2 lines \u{00b7} 1 rendered"));
            assert_eq!(
                window.find("script-line-1-play").disabled(),
                Some(true),
                "a new line never inherits stale audio"
            );
            assert!(
                window.try_find("script-line-1-play-progress").is_none(),
                "a new line shows no Play ring"
            );
            window.click("script-line-1-expand", cx);
            window.render_frame(cx);
            assert!(window.try_find("line-dialog-details").is_none());
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let audio = dir.join(&project.id).join("audio");
        assert!(audio.join("0001.wav").exists());
        assert!(
            !audio.join("0002.wav").exists(),
            "adding a line removes the stale WAV at its position"
        );
        let lines = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .len()
        });
        assert_eq!(lines, 2);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn editor_page_header_truncates_a_long_project_name_on_one_row(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        let dir = std::env::temp_dir().join(format!("bedub-editor-long-name-{}", now_millis()));
        fs::create_dir_all(&dir).unwrap();
        let store = Store::at(dir.clone());
        let name = "A Project name far too long to fit inside the Page header identity zone";
        let project = store.create(name, &dir).unwrap();
        app.update(cx, |app, _| {
            app.store = store;
            app.projects = vec![project.clone()];
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        cx.simulate_window_resize(window, size(px(1024.), px(700.)));

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let title = text_bounds(window, name);
            assert!(
                (title.left().as_f32() - 16.).abs() <= 2.,
                "the title starts at the identity zone's edge, not after other controls"
            );
            assert!(
                title.size.width.as_f32() <= HEADER_SIDE_WIDTH,
                "a long title truncates inside the identity zone"
            );
            assert!(
                row_height(window, "editor-header") <= HEADER_HEIGHT,
                "the Page header never wraps onto a second row"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_error_sits_below_the_page_header(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "editor-error");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        app.update(cx, |app, _| {
            app.error = Some("Could not save the project.".to_owned());
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let band = text_bounds(window, "Could not save the project.");
            assert!(
                band.top().as_f32() >= bottom_of(window, "editor-header"),
                "the error band sits below the Page header"
            );
            assert!(
                !drawn_under(window, "editor-header", "Could not save the project."),
                "the error stays out of the Page header"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_pins_the_composer_below_the_script_lines(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-pinned");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("First line", cx);
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                top_of(window, "editor-composer") >= bottom_of(window, "editor-script"),
                "the composer sits below the Script list"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_paints_no_script_column_header(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-headerless");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("First line", cx);
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            for header in ["Start", "End", "Voice", "Text"] {
                assert!(
                    !drawn_under(window, "editor-script", header),
                    "the Script list has no column header, but {header:?} is painted"
                );
            }
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn script_rows_keep_a_fixed_compact_height_with_an_optional_failure_line(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "compact-rows");
        let root = std::env::temp_dir().join(format!("bedub-compact-rows-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        app.update(cx, |app, _| {
            app.synthesis = Synthesis::with_runner(
                PathBuf::from("synthesis"),
                Box::new(FailingEngine {
                    cause: "boom",
                    calls: Arc::new(Mutex::new(Vec::new())),
                }),
            );
        });
        let long_text = "A very long Script line that must not make its row taller ".repeat(3);
        let lines = [
            ScriptLine {
                text: long_text.clone(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: None,
            },
            downloaded_line("Second"),
        ];
        app.update(cx, |app, _| {
            app.store.save_script(&project.id, &lines).unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let row_bounds = window.find("script-line-0").bounds();
            let viewport_width = window.viewport_size().width;
            assert!(
                (row_bounds.size.width - viewport_width).abs() <= px(0.5),
                "the row stretches across the viewport: {:?} vs {viewport_width:?}",
                row_bounds.size.width
            );
            let first = row_bounds.size.height.as_f32();
            let second = window.find("script-line-1").bounds().size.height.as_f32();
            assert!((first - 44.).abs() <= 0.5, "base row height: {first}");
            assert_eq!(
                window.find("script-line-0-voice").bounds().size.width,
                px(72.),
                "the Voice badge slot is compact"
            );
            assert!(
                (second - 44.).abs() <= 0.5,
                "wrapped text must not grow the row"
            );
            assert!(
                window
                    .find("script-line-0")
                    .label()
                    .is_some_and(|label| label.contains(&long_text)),
                "the full line text stays in the row's accessible label"
            );
            window.click("script-line-1-render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Last render failed: boom")
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let failed = window.find("script-line-1").bounds().size.height.as_f32();
            assert!(
                (failed - 64.).abs() <= 0.5,
                "a failed row adds one fixed danger line: {failed}"
            );
            window.click("script-line-1", cx);
            window.click("composer-submit", cx);
            window.render_frame(cx);
            let cleared = window.find("script-line-1").bounds().size.height.as_f32();
            assert!(
                (cleared - 44.).abs() <= 0.5,
                "saving the line clears the failure and collapses it: {cleared}"
            );
            assert!(!drawn(window, "Last render failed: boom"));
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn script_rows_show_each_voice_badge_state(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "script-row-badges");
        let root = std::env::temp_dir().join(format!("bedub-row-badges-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let lines = [
            ScriptLine {
                text: "Downloaded".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: Some("Sanjaya".to_owned()),
            },
            ScriptLine {
                text: "Missing".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: Some("Roshan".to_owned()),
            },
            ScriptLine {
                text: "Unknown".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: Some("Ghost".to_owned()),
            },
            ScriptLine {
                text: "No Voice".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: None,
            },
        ];
        open_editor_with_script(cx, window, &app, &project, &lines);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let badge = window.find("script-line-0-badge").bounds();
            assert_eq!(
                badge.size.height,
                px(20.),
                "a downloaded Model shows its compact 20px badge"
            );
            assert!(badge.size.width <= px(72.));
            let row = window.find("script-line-0").label().unwrap().to_owned();
            assert!(
                row.contains("Voice Sanjaya, "),
                "the row accessible label names the downloaded Voice: {row}"
            );
            assert!(drawn_under(window, "script-line-0-voice", "Sanjaya"));
            assert_eq!(
                window.find("script-line-0-voice").description(),
                None,
                "a downloaded badge has no not-downloaded tooltip"
            );

            let missing = window.find("script-line-1-badge").bounds();
            assert_eq!(
                missing.size.height,
                px(20.),
                "a known undownloaded Model keeps the same badge"
            );
            assert!(missing.size.width <= px(72.));
            let row = window.find("script-line-1").label().unwrap().to_owned();
            assert!(
                row.contains("Voice Roshan (not downloaded), "),
                "the row accessible label keeps the not-downloaded wording: {row}"
            );
            assert_eq!(
                window.find("script-line-1-voice").description(),
                Some("Roshan (not downloaded)"),
                "the badge tooltip explains the missing download"
            );
            assert!(drawn_under(window, "script-line-1-voice", "Roshan"));

            assert!(window.try_find("script-line-2-badge").is_none());
            let row = window.find("script-line-2").label().unwrap().to_owned();
            assert!(
                row.contains("Voice Ghost (not downloaded), "),
                "an unknown Voice stays in the accessible label: {row}"
            );
            assert!(drawn_under(
                window,
                "script-line-2-voice",
                "Ghost (not downloaded)"
            ));
            assert_eq!(
                window.find("script-line-2-voice").description(),
                None,
                "an unknown Voice has no tooltip"
            );

            assert!(window.try_find("script-line-3-badge").is_none());
            let row = window.find("script-line-3").label().unwrap().to_owned();
            assert!(
                row.contains("Voice None, "),
                "a missing Voice is named None in the accessible label: {row}"
            );
            assert!(drawn_under(window, "script-line-3-voice", "None"));
            assert_eq!(
                window.find("script-line-3-voice").description(),
                None,
                "a missing Voice has no tooltip"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn script_text_tooltip_covers_only_the_rendered_text(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "script-text-tooltip");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hi")]);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let text = window.find("script-line-0-text").bounds();
            let play = window.find("script-line-0-play").bounds();
            assert!(
                text.size.width < px(60.),
                "a short line's tooltip trigger is only as wide as its text: {:?}",
                text
            );
            assert!(
                text.right() + px(60.) < play.left(),
                "the tooltip trigger does not span the row's empty space after the text: {:?} vs {:?}",
                text,
                play
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn reopening_a_script_keeps_failed_rows_aligned_and_clearing_collapses_them(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "failed-row-reopen");
        let root = std::env::temp_dir().join(format!("bedub-failed-row-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        app.update(cx, |app, _| {
            app.synthesis = Synthesis::with_runner(
                PathBuf::from("synthesis"),
                Box::new(FailingEngine {
                    cause: "boom",
                    calls: Arc::new(Mutex::new(Vec::new())),
                }),
            );
        });
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[
                downloaded_line("First"),
                downloaded_line("Second"),
                downloaded_line("Third"),
            ],
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-1-render", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Last render failed: boom")
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            assert!(drawn(window, "Last render failed: boom"));
            let first = window.find("script-line-0").bounds();
            let failed = window.find("script-line-1").bounds();
            let next = window.find("script-line-2").bounds();
            assert_eq!(first.size.height, px(44.));
            assert_eq!(failed.size.height, px(64.));
            assert_eq!(next.size.height, px(44.));
            assert!(
                (failed.top() - first.bottom()).abs() <= px(0.5),
                "rows stay stacked above the failed row"
            );
            assert!(
                (next.top() - failed.bottom()).abs() <= px(0.5),
                "the taller failed row stays aligned with its neighbours"
            );

            window.click("script-line-1", cx);
            window.click("composer-submit", cx);
            window.render_frame(cx);
            let cleared = window.find("script-line-1").bounds();
            let next = window.find("script-line-2").bounds();
            assert_eq!(cleared.size.height, px(44.));
            assert!(
                (next.top() - cleared.bottom()).abs() <= px(0.5),
                "clearing the failure collapses and realigns the row"
            );
            assert!(!drawn(window, "Last render failed: boom"));
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn script_list_renders_only_its_visible_rows(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "virtual-script");
        cx.update(|cx| {
            gpui_kit::component::theme::Theme::set_scrollbar_mode(
                gpui_kit::component::scroll::ScrollbarMode::Always,
                cx,
            );
        });
        app.update(cx, |app, _| {
            app.store
                .save_script(&project.id, &forty_line_script())
                .unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("script-line-0").is_some());
            assert!(
                window.try_find("script-line-39").is_none(),
                "rows far below the viewport are not built"
            );
            app.update(cx, |app, cx| {
                app.editor_scroll.scroll_to_bottom();
                cx.notify();
            });
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("script-line-39").is_some());
            assert!(
                window.try_find("script-line-0").is_none(),
                "rows scrolled out of view leave the element tree"
            );

            let bottom = app.read(cx).editor_scroll.offset();
            let header_bottom = bottom_of(window, "editor-header");
            let composer_top = top_of(window, "editor-composer");
            let track = point(
                px(window.viewport_size().width.as_f32() - 8.),
                px(header_bottom + (composer_top - header_bottom) * 0.25),
            );
            window.pointer_move(track, None, cx);
            window.pointer_down(track, MouseButton::Left, cx);
            window.pointer_up(track, MouseButton::Left, cx);
            window.render_frame(cx);
            let jumped = app.read(cx).editor_scroll.offset();
            assert!(
                jumped.y > bottom.y,
                "clicking the vertical scrollbar track moves the list: {:?} -> {:?}",
                bottom,
                jumped
            );
            assert!(
                app.read(cx).composer.editing.is_none(),
                "the scrollbar consumes its track click"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_line_loaded_into_the_composer_is_marked_selected(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "selected-line");
        app.update(cx, |app, _| {
            app.store
                .save_script(&project.id, &forty_line_script()[..2])
                .unwrap();
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            assert_eq!(window.find("script-line-0").selected(), Some(false));
            window.click("script-line-0", cx);
            window.render_frame(cx);
            assert_eq!(window.find("script-line-0").selected(), Some(true));
            assert_eq!(window.find("script-line-1").selected(), Some(false));
            window.click("script-line-1", cx);
            window.render_frame(cx);
            assert_eq!(window.find("script-line-0").selected(), Some(false));
            assert_eq!(window.find("script-line-1").selected(), Some(true));
            window.press("escape", cx);
            window.render_frame(cx);
            assert_eq!(window.find("script-line-1").selected(), Some(false));
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_scrolls_to_the_newest_line_after_adding(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-scroll");
        let lines = forty_line_script();
        app.update(cx, |app, _| {
            app.store.save_script(&project.id, &lines).unwrap()
        });

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            window.input("Newest line", cx);
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "Newest line"),
                "the newest line is painted at the bottom"
            );
        })
        .unwrap();

        let offset = cx.read(|cx| app.read(cx).editor_scroll.offset());
        assert!(
            offset.y < px(0.),
            "adding a line scrolls the list to it instead of leaving it at the top: {offset:?}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_composer_stays_pinned_while_the_list_scrolls(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-pinned-scroll");
        let lines = forty_line_script();
        app.update(cx, |app, _| {
            app.store.save_script(&project.id, &lines).unwrap()
        });

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let before = top_of(window, "editor-composer");
            window.scroll(
                "script-line-0",
                ScrollDelta::Pixels(point(px(0.), px(-200.))),
                cx,
            );
            assert!(
                app.read(cx).editor_scroll.offset().y < px(0.),
                "the Script list scrolls on its own"
            );
            assert_eq!(
                top_of(window, "editor-composer"),
                before,
                "the composer stays put while the list scrolls"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_keeps_the_scroll_position_when_updating_a_line(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-scroll-update");
        let lines = forty_line_script();
        app.update(cx, |app, _| {
            app.store.save_script(&project.id, &lines).unwrap()
        });

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            window.click("script-line-0", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        })
        .unwrap();

        let offset = cx.read(|cx| app.read(cx).editor_scroll.offset());
        assert_eq!(
            offset.y,
            px(0.),
            "updating a loaded line leaves the list where it was"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_saves_shift_enter_text_as_one_line(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-newline");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("First", cx);
            window.press("shift-enter", cx);
            window.input("Second", cx);
            window.press("enter", cx);
        })
        .unwrap();

        let script = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .clone()
        });
        assert_eq!(script.len(), 1);
        assert_eq!(
            script[0].text, "First Second",
            "Shift+Enter's break is collapsed out of the committed line"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_add_button_submits_the_draft(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-button");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("By button", cx);
            window.click("composer-submit", cx);
            window.render_frame(cx);
        })
        .unwrap();

        let script = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .clone()
        });
        assert_eq!(script.len(), 1);
        assert_eq!(script[0].text, "By button");

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_submit_button_reads_add_until_a_line_is_loaded(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-label");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("First line", cx);
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let composer = window.within("editor-composer");
            assert!(
                composer.try_find_by_label("Add line").is_some(),
                "the button adds while no line is loaded"
            );
            assert!(composer.try_find_by_label("Save Changes").is_none());
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.click("script-line-0", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let composer = window.within("editor-composer");
            assert!(
                composer.try_find_by_label("Save Changes").is_some(),
                "the button saves changes while a line is loaded"
            );
            assert!(composer.try_find_by_label("Add line").is_none());
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn double_clicking_a_script_line_opens_the_line_dialog(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "row-double-click");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("One")]);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.double_click("script-line-0", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).line_dialog.is_some(),
                "double click opens the Line dialog"
            );
            assert_eq!(
                app.read(cx).composer.editing,
                Some(0),
                "the first click still loads the line into the Composer"
            );
            assert_eq!(
                window.find("line-dialog-update").label(),
                Some("Save Changes"),
                "the Line dialog footer saves changes"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(app.read(cx).line_dialog.is_none());
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_double_click_loads_its_row_even_when_the_first_click_was_swallowed(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "row-double-click-swallowed");
        open_editor_with_script(
            cx,
            window,
            &app,
            &project,
            &[downloaded_line("One"), downloaded_line("Two")],
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let position = window.find("script-line-1").bounds().center();
            window.pointer_move(position, None, cx);
            window.dispatch_event(
                MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Default::default(),
                    click_count: 2,
                    first_mouse: false,
                }
                .to_platform_input(),
                cx,
            );
            window.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Default::default(),
                    click_count: 2,
                }
                .to_platform_input(),
                cx,
            );
            window.render_frame(cx);
            assert!(
                app.read(cx).line_dialog.is_some(),
                "the double-click opens the Line dialog"
            );
            assert_eq!(
                app.read(cx).composer.editing,
                Some(1),
                "the double-clicked row is loaded even when the first click was swallowed"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_submit_button_is_disabled_until_the_draft_has_text(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-disabled");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            let composer = window.within("editor-composer");
            assert_eq!(
                composer.find_by_label("Add line").disabled(),
                Some(true),
                "the button is disabled while the draft is empty"
            );

            window.input("By button", cx);
            window.render_frame(cx);
            let composer = window.within("editor-composer");
            // A disabled element reports Some(true); an enabled one reports no flag.
            assert_ne!(
                composer.find_by_label("Add line").disabled(),
                Some(true),
                "typing enables the button"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_composer_adds_lines_at_the_bottom_with_the_next_defaults(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-add");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            // Programmatic text skips transliteration; typing Latin is covered by
            // `typing_singlish_into_the_composer_writes_sinhala`.
            let text = app.read(cx).composer.draft.clone();
            text.update(cx, |draft, cx| draft.set_text("First line", window, cx));
            window.press("enter", cx);
        })
        .unwrap();

        let (script, start, end) = cx.read(|cx| {
            let app = app.read(cx);
            (
                app.open_script
                    .as_ref()
                    .expect("the Project")
                    .project()
                    .script
                    .clone(),
                app.composer.draft.read(cx).start_ms(cx),
                app.composer.draft.read(cx).end_ms(cx),
            )
        });
        assert_eq!(script.len(), 1);
        assert_eq!(script[0].text, "First line");
        assert_eq!(script[0].start_ms, Some(0), "the first line starts at 0");
        assert_eq!(script[0].end_ms, Some(2_000));
        assert_eq!(
            (start, end),
            (2_000, 4_000),
            "the form follows the last line's end"
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "First line"),
                "the new line appears in the Script list"
            );
            let text = app.read(cx).composer.draft.clone();
            text.update(cx, |draft, cx| draft.set_text("Second line", window, cx));
            window.press("enter", cx);
        })
        .unwrap();

        let script = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .clone()
        });
        assert_eq!(script.len(), 2);
        assert_eq!(script[1].text, "Second line");
        assert_eq!(script[1].start_ms, Some(2_000));
        assert_eq!(script[1].end_ms, Some(4_000));

        let stored = cx.read(|cx| {
            app.read(cx)
                .store
                .list()
                .into_iter()
                .find(|candidate| candidate.id == project.id)
                .expect("the project")
                .script
        });
        assert_eq!(stored.len(), 2, "Auto-save writes every committed line");

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_loading_a_line_and_enter_updates_it_in_place(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-edit");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("First line", cx);
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0", cx);
            assert_eq!(
                app.read(cx).composer.editing,
                Some(0),
                "the line loads into the form"
            );
            app.update(cx, |app, cx| {
                app.composer
                    .draft
                    .update(cx, |draft, cx| draft.set_text("Updated line", window, cx));
            });
            window.press("enter", cx);
        })
        .unwrap();

        let script = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .clone()
        });
        assert_eq!(script.len(), 1, "updating does not append a second line");
        assert_eq!(script[0].text, "Updated line");
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.editing),
            None,
            "the form returns to add mode"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_update_button_updates_the_loaded_line(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-update-button");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("First line", cx);
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0", cx);
            app.update(cx, |app, cx| {
                app.composer
                    .draft
                    .update(cx, |draft, cx| draft.set_text("Updated line", window, cx));
            });
            window.click("composer-submit", cx);
        })
        .unwrap();

        let script = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .clone()
        });
        assert_eq!(script.len(), 1, "updating does not append a second line");
        assert_eq!(script[0].text, "Updated line");

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn composer_does_not_guess_duration_before_the_line_is_rendered(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-estimate");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("මම හෙට උදේ පිටත් වෙලා ගමට යනවා.", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                !test_support::texts(window)
                    .iter()
                    .any(|snapshot| snapshot.text().starts_with("Needs about")),
                "the Composer shows no estimated-duration advisory"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_refuses_an_invalid_line_and_says_why(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-error");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.input("Too early", cx);
            app.update(cx, |app, cx| {
                app.composer
                    .draft
                    .update(cx, |draft, cx| draft.set_end_ms(0, cx));
            });
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "The end time must come after the start time."),
                "a refused draft says why under the form"
            );
        })
        .unwrap();

        let script = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .clone()
        });
        assert!(script.is_empty(), "an invalid line is not added");

        // A time edit clears the refusal: Up on the end's seconds makes the line valid.
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("composer-end-seconds", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.press("up", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                !drawn(window, "The end time must come after the start time."),
                "a time edit clears the message"
            );
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| window.press("enter", cx))
            .unwrap();

        let script = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .clone()
        });
        assert_eq!(script.len(), 1, "the fixed draft is added");
        assert_eq!(script[0].end_ms, Some(1_000));

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn end_field_clamps_to_start_and_follows_start(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "end-floor");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            window.click("composer-start-seconds", cx);
            window.press("up", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("composer-end-seconds", cx);
            window.press("down", cx);
            window.press("down", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("composer-end").value(),
                Some("00:00:01.000"),
                "End edits clamp at Start in the Composer"
            );
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.click("composer-start-seconds", cx);
            window.press("up", cx);
            window.press("up", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("composer-end").value(),
                Some("00:00:03.000"),
                "raising Start past End pushes End up in the Composer"
            );
        })
        .unwrap();

        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("line-dialog-start-seconds", cx);
            window.press("up", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("line-dialog-end-seconds", cx);
            window.press("down", cx);
            window.press("down", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end").value(),
                Some("00:00:01.000"),
                "End edits clamp at Start in the Line dialog"
            );
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.click("line-dialog-start-seconds", cx);
            window.press("up", cx);
            window.press("up", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end").value(),
                Some("00:00:03.000"),
                "raising Start past End pushes End up in the Line dialog"
            );
            window.press("escape", cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn time_fields_step_and_type_one_segment_at_a_time(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-segments");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            let start_width = window.find("composer-start").bounds().size.width;
            let end_width = window.find("composer-end").bounds().size.width;
            assert_eq!(
                start_width, end_width,
                "the Start and End fields keep equal natural widths"
            );
            assert!(
                start_width < px(150.),
                "the time fields size to their mono value instead of a fixed 150px: {start_width:?}"
            );
            window.click("composer-start-seconds", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.press("up", cx))
            .unwrap();

        let start = cx.read(|cx| app.read(cx).composer.draft.read(cx).start_ms(cx));
        assert_eq!(start, 1_000, "Up steps the selected seconds segment");

        cx.update_window(window, |_, window, cx| window.input("30", cx))
            .unwrap();
        let start = cx.read(|cx| app.read(cx).composer.draft.read(cx).start_ms(cx));
        assert_eq!(start, 30_000, "typing fills the selected segment");

        // The typed value completed the segment, so the selection advanced to millis.
        cx.update_window(window, |_, window, cx| window.press("left", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| window.press("backspace", cx))
            .unwrap();
        let start = cx.read(|cx| app.read(cx).composer.draft.read(cx).start_ms(cx));
        assert_eq!(start, 0, "Backspace resets one segment, not the field");

        cx.update_window(window, |_, window, cx| {
            let text = app.read(cx).composer.draft.clone();
            text.update(cx, |draft, cx| draft.set_text("Timed line", window, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.press("enter", cx))
            .unwrap();

        let script = cx.read(|cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .unwrap()
                .project()
                .script
                .clone()
        });
        assert_eq!(script.len(), 1, "Enter in a time field submits the draft");
        assert_eq!(script[0].start_ms, Some(0));
        assert_eq!(
            script[0].end_ms,
            Some(30_000),
            "raising Start past the default End pushed End up to Start"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_malformed_saved_line_opens_with_end_clamped_without_rewriting_storage(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "malformed-end-floor");
        let malformed = ScriptLine {
            text: "Backwards".to_owned(),
            start_ms: Some(2_000),
            end_ms: Some(1_000),
            voice: None,
        };
        open_editor_with_script(cx, window, &app, &project, std::slice::from_ref(&malformed));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("script-line-0", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("composer-start").value(), Some("00:00:02.000"));
            assert_eq!(
                window.find("composer-end").value(),
                Some("00:00:02.000"),
                "the Composer opens with End clamped to Start"
            );
        })
        .unwrap();
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end").value(),
                Some("00:00:02.000"),
                "the Line dialog opens with End clamped to Start"
            );
        })
        .unwrap();
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(
            stored, malformed,
            "opening the line does not rewrite storage"
        );
        cx.update_window(window, |_, window, cx| {
            window.click("line-dialog-end-seconds", cx);
            window.press("up", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(stored.start_ms, Some(2_000));
        assert_eq!(stored.end_ms, Some(3_000), "committing saves the edit");
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn a_malformed_saved_line_renders_without_edits_without_rewriting_storage(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "malformed-render-no-edits");
        let root = std::env::temp_dir().join(format!("bedub-malformed-render-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let malformed = ScriptLine {
            text: "Backwards".to_owned(),
            start_ms: Some(2_000),
            end_ms: Some(1_000),
            voice: Some(models::CATALOGUE[0].voice.name.to_owned()),
        };
        open_editor_with_script(cx, window, &app, &project, std::slice::from_ref(&malformed));
        open_line_dialog(cx, window, 0);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("line-dialog-end").value(), Some("00:00:02.000"));
            assert_ne!(window.find("line-dialog-render").disabled(), Some(true));
            window.click("line-dialog-render", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "opening a clamped malformed line is not an edit"
            );
            assert!(
                !drawn_under(
                    window,
                    "line-dialog-editor",
                    "The end time must come after the start time."
                ),
                "the clamped malformed line shows no inline refusal"
            );
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "1 line \u{00b7} 1 rendered")
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("line-dialog-end-error").is_none(),
                "rendering without edits shows no End refusal alert"
            );
        })
        .unwrap();
        let stored =
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().project().script[0].clone());
        assert_eq!(
            stored, malformed,
            "rendering without edits keeps the saved line"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn dragging_a_time_segment_steps_it_one_unit_per_pixel(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-scrub");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
        })
        .unwrap();

        let from = cx
            .update_window(window, |_, window, _| {
                window.find("composer-start-seconds").bounds().center()
            })
            .unwrap();
        let to = point(from.x + px(30.), from.y);
        cx.update_window(window, |_, window, cx| window.drag(from, to, cx))
            .unwrap();

        let start = cx.read(|cx| app.read(cx).composer.draft.read(cx).start_ms(cx));
        assert_eq!(start, 30_000, "a 30px drag adds 30 seconds");

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn drag_speed_setting_scales_time_segment_scrubs(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "drag-speed");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Hello")]);
        app.update(cx, |app, cx| {
            app.set_time_field_drag_speed(0.5, cx);
            app.composer
                .draft
                .update(cx, |draft, cx| draft.set_start_ms(0, cx));
        });

        let drag_composer_start = |cx: &mut TestAppContext| {
            let from = cx
                .update_window(window, |_, window, cx| {
                    window.render_frame(cx);
                    window.find("composer-start-seconds").bounds().center()
                })
                .unwrap();
            let to = point(from.x + px(30.), from.y);
            cx.update_window(window, |_, window, cx| window.drag(from, to, cx))
                .unwrap();
            cx.read(|cx| app.read(cx).composer.draft.read(cx).start_ms(cx))
        };

        assert_eq!(
            drag_composer_start(cx),
            15_000,
            "half speed halves the dragged seconds"
        );
        app.update(cx, |app, cx| {
            app.set_time_field_drag_speed(2.0, cx);
            app.composer
                .draft
                .update(cx, |draft, cx| draft.set_start_ms(0, cx));
        });
        assert_eq!(
            drag_composer_start(cx),
            60_000,
            "double speed doubles the dragged seconds live"
        );

        app.update(cx, |app, cx| app.set_time_field_drag_speed(0.5, cx));
        open_line_dialog(cx, window, 0);
        let from = cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.find("line-dialog-end-seconds").bounds().center()
            })
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.drag(from, point(from.x + px(20.), from.y), cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("line-dialog-end").value(),
                Some("00:00:12.000"),
                "the Line dialog uses the same drag speed"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_voice_menu_opens_above_the_composer(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-voice-menu");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            window.click("composer-voice", cx);
            window.render_frame(cx);
            let menu = window.find("popup-menu").bounds();
            let button = window.find("composer-voice").bounds();
            assert!(
                menu.bottom() <= button.top(),
                "the Voice menu grows upwards from the bottom edge"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn composer_voice_selector_and_menu_show_model_dots(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-voice-dots");
        let root = std::env::temp_dir().join(format!("bedub-composer-dots-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        downloads::store_complete_model(&root, &models::CATALOGUE[1]);
        let downloads_root = root.clone();
        app.update(cx, move |app, _| {
            app.downloads = Downloads::at(downloads_root, "http://127.0.0.1:1");
        });
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            assert_model_dot(window, "composer-voice-dot");
            let dot = window.find("composer-voice-dot").bounds();
            let name = text_bounds(window, models::CATALOGUE[0].voice.name);
            assert!(
                dot.right() <= name.left(),
                "the dot sits before the selected Voice name"
            );
            window.click("composer-voice", cx);
            window.render_frame(cx);
            {
                let menu = window.within("popup-menu");
                for model in &models::CATALOGUE[..2] {
                    assert_eq!(
                        menu.find_by_label(model.voice.name).label(),
                        Some(model.voice.name),
                        "each Voice menu option keeps its accessible name"
                    );
                    let dot = menu
                        .find(format!("voice-option-{}-dot", model.voice.name))
                        .bounds();
                    assert_eq!(
                        (dot.size.width, dot.size.height),
                        (px(8.), px(8.)),
                        "{} Voice menu option shows an 8px Model dot",
                        model.voice.name
                    );
                }
            }
            window.press("escape", cx);
            window.render_frame(cx);
            app.update(cx, |app, cx| {
                app.composer
                    .draft
                    .update(cx, |draft, cx| draft.set_voice(None, cx));
                cx.notify();
            });
            window.render_frame(cx);
            assert!(
                window.try_find("composer-voice-dot").is_none(),
                "None shows no Model dot"
            );
            assert!(drawn_under(window, "composer-voice", "None"));
            app.update(cx, |app, cx| {
                app.composer.draft.update(cx, |draft, cx| {
                    draft.set_voice(Some("Ghost".to_owned()), cx)
                });
                cx.notify();
            });
            window.render_frame(cx);
            assert!(
                window.try_find("composer-voice-dot").is_none(),
                "an unknown Voice shows no Model dot"
            );
            assert!(drawn_under(
                window,
                "composer-voice",
                "Ghost (not downloaded)"
            ));
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn editor_escape_clears_the_draft_and_deleting_a_line_saves(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-clear");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            let text = app.read(cx).composer.draft.clone();
            text.update(cx, |draft, cx| draft.set_text("Draft text", window, cx));
            window.press("escape", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-confirm", cx);
            window.render_frame(cx);
            assert!(
                app.read(cx).composer.draft.read(cx).text(cx).is_empty(),
                "Discard on Escape clears the draft"
            );
            let text = app.read(cx).composer.draft.clone();
            text.update(cx, |draft, cx| draft.set_text("Kept line", window, cx));
            window.press("enter", cx);
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "Kept line"),
                "the committed line is in the list"
            );
            app.update(cx, |app, cx| app.delete_line(0, window, cx));
            window.render_frame(cx);
            assert!(
                !drawn(window, "Kept line"),
                "the deleted line leaves the list"
            );
        })
        .unwrap();

        let stored = cx.read(|cx| {
            app.read(cx)
                .store
                .list()
                .into_iter()
                .find(|candidate| candidate.id == project.id)
                .expect("the project")
                .script
        });
        assert!(stored.is_empty(), "the deletion is saved");

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn escaping_with_an_unsaved_draft_asks_and_cancel_keeps_it(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-escape-cancel");
        open_project_with_draft(cx, window, &app, &project, "Draft line");
        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-cancel", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "Cancel dismisses the alert"
            );
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Cancel keeps the Editor open"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx)),
            "Draft line",
            "Cancel keeps the draft unchanged"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn discarding_on_escape_clears_the_draft_and_keeps_the_editor_focused(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-escape-discard");
        open_project_with_draft(cx, window, &app, &project, "Draft line");
        cx.update_window(window, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-confirm", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("discard-unsaved-confirm").is_none(),
                "Discard dismisses the alert"
            );
            assert!(
                app.read(cx).composer.draft.read(cx).is_typing(window, cx),
                "Discard keeps focus in the Composer"
            );
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Discard keeps the Editor open"
        );
        assert!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx).is_empty()),
            "Discard clears the Composer draft"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn typing_singlish_into_the_composer_writes_sinhala(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-transliteration");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            let text = app.read(cx).composer.draft.clone();
            window.focus(&text.read(cx).focus_handle(cx), cx);
        })
        .unwrap();
        for letter in ["a", "m", "m", "a", "a"] {
            cx.update_window(window, |_, window, cx| window.input(letter, cx))
                .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                app.read(cx).composer.draft.read(cx).text(cx),
                "අම්මා",
                "typing Latin turns the word into Sinhala as it grows"
            );
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| window.press("backspace", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                app.read(cx).composer.draft.read(cx).text(cx),
                "අම්ම",
                "backspace rewinds the Latin word, not a Sinhala cluster"
            );
            app.update(cx, |app, cx| app.set_sinhala_input(false, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.input("x", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                app.read(cx).composer.draft.read(cx).text(cx),
                "අම්මx",
                "English mode leaves Latin as typed"
            );
        })
        .unwrap();

        let path = cx.read(|cx| app.read(cx).settings_path.clone());
        assert!(
            !crate::settings::load(&path).sinhala_input,
            "the input mode is remembered"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn clicking_the_input_mode_toggle_keeps_the_composer_focused(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-input-mode");
        let mut mode_width = None;
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            let text = app.read(cx).composer.draft.clone();
            window.focus(&text.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
            mode_width = Some(window.find("composer-input-mode").bounds().size.width);
            window.click("composer-input-mode", cx);
        })
        .unwrap();

        assert!(
            !cx.read(|cx| app.read(cx).sinhala_input()),
            "the toggle switches to English"
        );
        let path = cx.read(|cx| app.read(cx).settings_path.clone());
        assert!(
            !crate::settings::load(&path).sinhala_input,
            "the choice is written to disk"
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("composer-input-mode").bounds().size.width,
                mode_width.unwrap(),
                "switching labels does not change the Input mode toggle's width"
            );
            let text = app.read(cx).composer.draft.clone();
            assert!(
                text.read(cx).focus_handle(cx).is_focused(window),
                "the click leaves the caret in the text field"
            );
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.input("x", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                app.read(cx).composer.draft.read(cx).text(cx),
                "x",
                "typing stays Latin in English mode"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn typing_singlish_into_the_test_voice_writes_sinhala(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-typing-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        let view = cx.read(|cx| {
            app.read(cx)
                .test_voice
                .as_ref()
                .expect("the dialog is open")
                .1
                .clone()
        });
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| view.set_text("", window, cx));
            window.focus(&view.read(cx).focus_handle(cx), cx);
        })
        .unwrap();

        for letter in ["a", "m", "m", "a", "a"] {
            cx.update_window(window, |_, window, cx| window.input(letter, cx))
                .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                view.read(cx).text_value(cx),
                "අම්මා",
                "typing Latin turns the word into Sinhala as it grows"
            );
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| window.press("backspace", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                view.read(cx).text_value(cx),
                "අම්ම",
                "backspace rewinds the Latin word, not a Sinhala cluster"
            );
            app.update(cx, |app, cx| app.set_sinhala_input(false, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.input("x", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                view.read(cx).text_value(cx),
                "අම්මx",
                "English mode leaves Latin as typed"
            );
        })
        .unwrap();

        let path = cx.read(|cx| app.read(cx).settings_path.clone());
        assert!(
            !crate::settings::load(&path).sinhala_input,
            "the input mode is remembered"
        );

        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn clicking_the_input_mode_toggle_keeps_the_test_voice_focused(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-mode-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        let view = cx.read(|cx| {
            app.read(cx)
                .test_voice
                .as_ref()
                .expect("the dialog is open")
                .1
                .clone()
        });
        let mut mode_width = None;
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| view.set_text("", window, cx));
            window.focus(&view.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
            mode_width = Some(window.find("test-voice-input-mode").bounds().size.width);
            window.click("test-voice-input-mode", cx);
        })
        .unwrap();

        assert!(
            !cx.read(|cx| app.read(cx).sinhala_input()),
            "the toggle switches to English"
        );
        let path = cx.read(|cx| app.read(cx).settings_path.clone());
        assert!(
            !crate::settings::load(&path).sinhala_input,
            "the choice is written to disk"
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("test-voice-input-mode").bounds().size.width,
                mode_width.unwrap(),
                "switching labels does not change the Test voice Input mode toggle's width"
            );
            assert!(
                view.read(cx).focus_handle(cx).is_focused(window),
                "the click leaves the caret in the text field"
            );
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| window.input("x", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                view.read(cx).text_value(cx),
                "x",
                "typing stays Latin in English mode"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    fn undo_and_redo_leave_the_composer_uncorrupted(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-undo");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        for letter in ["a", "m", "m", "a", "a"] {
            cx.update_window(window, |_, window, cx| {
                let text = app.read(cx).composer.draft.clone();
                text.update(cx, |draft, cx| {
                    draft.replace_text_in_range(None, letter, window, cx);
                });
            })
            .unwrap();
            cx.run_until_parked();
        }
        let value =
            |cx: &mut TestAppContext| cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx));
        assert_eq!(value(cx), "අම්මා");

        // The kit records each programmatic rewrite as its own atomic undo entry,
        // so one undo reverts the last rewrite to the Latin the user typed.
        cx.update_window(window, |_, window, cx| window.press("ctrl-z", cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(
            value(cx),
            "අම්මa",
            "undo leaves the field's own history instead of rewriting it"
        );

        cx.update_window(window, |_, window, cx| window.press("ctrl-y", cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(
            value(cx),
            "අම්මා",
            "redo restores the composed word without re-transliterating it"
        );

        // The undo stopped composing. It also leaves the reverted word selected,
        // so the next letter replaces it as a fresh word rather than appending
        // to the stale Latin buffer.
        cx.update_window(window, |_, window, cx| window.press("ctrl-z", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            let text = app.read(cx).composer.draft.clone();
            text.update(cx, |draft, cx| {
                draft.replace_text_in_range(None, "b", window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            value(cx),
            "බ්",
            "typing after undo starts a fresh word at the cursor"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_defaults_the_voice_to_the_first_downloaded_model(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-voice");
        let root = std::env::temp_dir().join(format!("bedub-editor-voice-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();

        assert_eq!(
            cx.read(|cx| {
                let app = app.read(cx);
                app.composer.draft.read(cx).voice().map(str::to_owned)
            }),
            Some(models::CATALOGUE[0].voice.name.to_owned()),
            "the first downloaded Voice is offered"
        );

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("Spoken by Sanjaya", cx);
            window.press("enter", cx);
        })
        .unwrap();

        let (script, next_voice) = cx.read(|cx| {
            let app = app.read(cx);
            (
                app.open_script.as_ref().unwrap().project().script.clone(),
                app.composer.draft.read(cx).voice().map(str::to_owned),
            )
        });
        assert_eq!(
            script[0].voice.as_deref(),
            Some(models::CATALOGUE[0].voice.name)
        );
        assert_eq!(
            next_voice.as_deref(),
            Some(models::CATALOGUE[0].voice.name),
            "the next line keeps the line above's Voice"
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn editor_marks_a_line_whose_voice_is_not_downloaded(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "composer-voice-missing");
        app.update(cx, |app, _| {
            app.store
                .save_script(
                    &project.id,
                    &[crate::script::ScriptLine {
                        text: "Kept".to_owned(),
                        start_ms: Some(0),
                        end_ms: Some(1_000),
                        voice: Some("Roshan".to_owned()),
                    }],
                )
                .unwrap();
        });

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            assert!(
                drawn(window, "Roshan (not downloaded)"),
                "a stored Voice whose Model is gone stays visible and is marked"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn editor_opens_a_legacy_text_script_with_blank_times(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "legacy-script");
        let legacy = serde_json::json!({
            "id": project.id,
            "name": project.name,
            "created_at": project.created_at,
            "updated_at": project.updated_at,
            "script": ["First", "Second"],
        });
        fs::write(
            dir.join(&project.id).join("project.json"),
            legacy.to_string(),
        )
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            assert!(drawn(window, "First"), "the legacy text is on screen");
            let dashes = test_support::texts(window)
                .iter()
                .filter(|snapshot| {
                    snapshot.text() == "\u{2014}"
                        && snapshot
                            .path()
                            .iter()
                            .any(|id| format!("{id:?}").contains("script-line-0"))
                })
                .count();
            assert_eq!(dashes, 2, "both time columns draw an em dash");
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_page_header_holds_title_count_search_filters_and_more_actions(
        cx: &mut TestAppContext,
    ) {
        let (window, _app, dir) = open_logs_page(cx, "header").await;
        cx.simulate_window_resize(window, size(px(1024.), px(700.)));

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn_under(window, "logs-header", "Logs"),
                "the Page header names the screen"
            );
            assert!(
                drawn_under(window, "logs-header", "3 entries"),
                "the Page header counts every entry"
            );
            for control in ["logs-search", "logs-filters", "logs-more-actions"] {
                let bounds = window
                    .within("logs-header")
                    .try_find(control)
                    .unwrap_or_else(|| {
                        panic!("{control} sits in the Page header, not a second toolbar")
                    })
                    .bounds();
                assert!(
                    bounds.right() <= window.viewport_size().width - px(15.),
                    "{control} stays fully visible at the 1024px minimum"
                );
            }
            assert!(
                row_height(window, "logs-header") <= HEADER_HEIGHT,
                "the Logs Page header keeps its controls on one row"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters"),
                "the trigger counts no filters yet"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_filters_apply_live_and_reset_every_level_and_source(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "filters").await;

        cx.update_window(window, |_, window, cx| {
            window.click("logs-filters", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("logs-filters-reset").disabled(),
                Some(true),
                "Reset sits in the footer, disabled while no filter is active"
            );
            window.click("log-level-0", cx); // Error off
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "2 of 3 entries"),
                "the level toggle narrows the page live"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters (1)"),
                "the trigger counts the active filter"
            );
            assert_ne!(
                window.find("logs-filters-reset").disabled(),
                Some(true),
                "Reset enables once a filter is active"
            );
            window.click("log-sources", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let mut cursor = None;
        toggle_source(cx, window, &mut cursor, 0); // App
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 of 3 entries"),
                "the source picker narrows the page live"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters (2)"),
                "the trigger counts the level and the source"
            );
            window.press("escape", cx); // close the source list before Reset
            window.render_frame(cx);
            window.click("logs-filters-reset", cx);
            window.render_frame(cx);
            assert!(
                drawn(window, "3 entries"),
                "Reset restores every level and every Source"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters"),
                "Reset clears the active count"
            );
            assert_eq!(
                window.find("logs-filters-reset").disabled(),
                Some(true),
                "Reset returns to disabled when nothing is active"
            );
            for level in ["log-level-0", "log-level-1", "log-level-2"] {
                assert_eq!(
                    window.find(level).checked(),
                    Some(true),
                    "Reset restores {level}"
                );
            }
            assert!(
                window.within("log-sources").try_find("clean").is_none(),
                "Reset clears the Source selection"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_filters_footer_band_stays_put_as_filters_change(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "filters-footer").await;

        let reset_top = cx
            .update_window(window, |_, window, cx| {
                window.click("logs-filters", cx);
                window.render_frame(cx);

                let footer = logs_filters_footer(window);
                assert_eq!(
                    footer.bounds().bottom().as_f32(),
                    bottom_of(window, "logs-filters-popover"),
                    "the bled footer band reaches the popover's bottom edge"
                );
                let reset_top = window.find("logs-filters-reset").bounds().top().as_f32();

                window.click("log-level-0", cx); // Error off
                window.render_frame(cx);
                assert_eq!(
                    window.find("logs-filters-reset").bounds().top().as_f32(),
                    reset_top,
                    "the panel keeps its height when the first filter is applied"
                );

                window.click("log-sources", cx);
                window.render_frame(cx);
                reset_top
            })
            .unwrap();
        let mut cursor = None;
        toggle_source(cx, window, &mut cursor, 0); // App
        cx.update_window(window, |_, window, cx| {
            window.press("escape", cx); // close the source list before measuring Reset
            window.render_frame(cx);
            assert_eq!(
                window.find("logs-filters-reset").bounds().top().as_f32(),
                reset_top,
                "the panel keeps its height with both families active"
            );

            window.click("logs-filters-reset", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("logs-filters-reset").bounds().top().as_f32(),
                reset_top,
                "the panel keeps its height after Reset"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_filter_groups_fill_the_popover_with_equal_targets(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "segmented").await;

        cx.update_window(window, |_, window, cx| {
            window.click("logs-filters", cx);
            window.render_frame(cx);

            // The 300px popover less its 12px sides.
            let panel_width = 276.;
            let buttons = ["log-level-0", "log-level-1", "log-level-2"];
            let bounds: Vec<_> = buttons
                .iter()
                .map(|button| window.find(*button).bounds())
                .collect();
            let group_width = bounds.last().unwrap().right().as_f32() - bounds[0].left().as_f32();
            assert!(
                (group_width - panel_width).abs() <= 2.,
                "log-levels spans the popover's content width ({group_width} vs {panel_width})"
            );
            let widths: Vec<f32> = bounds
                .iter()
                .map(|bounds| bounds.size.width.as_f32())
                .collect();
            assert!(
                widths.iter().all(|width| (width - widths[0]).abs() <= 1.),
                "log-levels gives every option an equal target: {widths:?}"
            );
            let picker_width = window.find("log-sources").bounds().size.width.as_f32();
            assert!(
                (picker_width - panel_width).abs() <= 2.,
                "the source picker spans the popover's content width ({picker_width} vs {panel_width})"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_levels_toggle_independently(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "levels").await;

        cx.update_window(window, |_, window, cx| {
            window.click("logs-filters", cx);
            window.render_frame(cx);
            for level in ["log-level-0", "log-level-1", "log-level-2"] {
                assert_eq!(
                    window.find(level).checked(),
                    Some(true),
                    "{level} starts on"
                );
            }
            window.click("log-level-0", cx); // Error off
            window.render_frame(cx);
            assert_eq!(
                window.find("log-level-0").checked(),
                Some(false),
                "Error toggles off on its own"
            );
            assert_eq!(
                window.find("log-level-1").checked(),
                Some(true),
                "Warn stays on when Error is off"
            );
            window.click("log-level-1", cx); // Warn off
            window.render_frame(cx);
            assert_eq!(
                window.find("log-level-1").checked(),
                Some(false),
                "Warn toggles off on its own"
            );
            assert_eq!(
                window.find("log-level-2").checked(),
                Some(true),
                "Info stays on while the other levels are off"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_starts_with_all_sources(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-initial").await;
        open_source_picker(cx, window);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the Source dropdown opens"
            );
            assert!(
                drawn(window, "3 entries"),
                "every Log source shows while nothing is selected"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters"),
                "an empty Source selection counts as no filter"
            );
            assert_eq!(
                window.find("logs-filters-reset").disabled(),
                Some(true),
                "Reset stays disabled while every source shows"
            );
            assert!(
                window.within("log-sources").try_find("clean").is_none(),
                "the clear control hides with nothing selected"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_is_not_searchable(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-search").await;
        open_source_picker(cx, window);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the Source dropdown opens"
            );
            let inputs = window.find_all_by_role(gpui_kit::Role::TextInput);
            assert_eq!(
                inputs.len(),
                1,
                "the Source picker adds no search field beyond the page search"
            );
            assert_eq!(inputs[0].label(), Some("Search logs…"));
            window.input("zzz", cx);
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "typing keeps the Source dropdown open"
            );
            assert_eq!(
                window.find_all_by_role(gpui_kit::Role::TextInput).len(),
                1,
                "typing does not reveal a search field"
            );
            window.press("down", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 of 3 entries"),
                "typing leaves the source rows unfiltered and selectable"
            );
            assert!(
                drawn(window, "Bedub started"),
                "the first source row selects App"
            );
            assert!(
                !drawn(window, "Download failed  ·  repo"),
                "the narrowed Log hides Download"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_clear_restores_every_source(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-clear").await;
        open_source_picker(cx, window);
        let mut cursor = None;
        toggle_source(cx, window, &mut cursor, 0); // App

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 of 3 entries"),
                "the source picker narrows the page live"
            );
            assert!(
                drawn(window, "Bedub started"),
                "the narrowed Log shows the selected source's entry"
            );
            assert!(
                !drawn(window, "Download failed  ·  repo"),
                "the narrowed Log hides the other sources"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters (1)"),
                "the narrowed source counts as one filter"
            );
            assert_ne!(
                window.find("logs-filters-reset").disabled(),
                Some(true),
                "Reset enables while the Source subset narrows the Log"
            );
            assert_eq!(
                window.within("log-sources").find("clean").label(),
                Some("Clear"),
                "the picker offers a clear control while sources are selected"
            );
            window.within("log-sources").click("clean", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "3 entries"),
                "clearing restores every Log source"
            );
            assert!(
                drawn(window, "Bedub started")
                    && drawn(window, "Opened project  ·  project 42")
                    && drawn(window, "Download failed  ·  repo"),
                "every source entry shows after clearing"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters"),
                "clearing drops the active count"
            );
            assert_eq!(
                window.find("logs-filters-reset").disabled(),
                Some(true),
                "Reset disables again once Source is cleared"
            );
            assert!(
                window.within("log-sources").try_find("clean").is_none(),
                "the clear control disappears after clearing"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_selects_multiple_sources(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-multi").await;
        open_source_picker(cx, window);
        let mut cursor = None;

        toggle_source(cx, window, &mut cursor, 0); // App
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 of 3 entries"),
                "toggling App narrows the page live"
            );
            assert!(
                drawn(window, "Bedub started"),
                "the narrowed Log shows App's entry"
            );
            assert!(
                !drawn(window, "Opened project  ·  project 42"),
                "the narrowed Log hides Project's entry"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters (1)"),
                "the narrowed source counts as one filter"
            );
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the dropdown stays open while toggling"
            );
        })
        .unwrap();

        toggle_source(cx, window, &mut cursor, 1); // Project
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "2 of 3 entries"),
                "a second toggle adds Project without clearing App"
            );
            assert!(
                drawn(window, "Bedub started") && drawn(window, "Opened project  ·  project 42"),
                "the Log shows both selected sources' entries"
            );
            assert!(
                !drawn(window, "Download failed  ·  repo"),
                "the Log still hides Download"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters (1)"),
                "a multi-source subset still counts as one filter"
            );
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the dropdown stays open after a second toggle"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_removes_only_the_toggled_source(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-remove").await;
        open_source_picker(cx, window);
        let mut cursor = None;
        toggle_source(cx, window, &mut cursor, 0); // App
        toggle_source(cx, window, &mut cursor, 1); // Project
        toggle_source(cx, window, &mut cursor, 0); // App off

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 of 3 entries"),
                "toggling a selected source removes only that source"
            );
            assert!(
                drawn(window, "Opened project  ·  project 42"),
                "the Log keeps Project's entry"
            );
            assert!(
                !drawn(window, "Bedub started"),
                "the Log hides the removed App entry"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters (1)"),
                "the remaining subset still counts as one filter"
            );
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the dropdown stays open while removing a source"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_selecting_all_four_counts_as_no_filter(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-all-four").await;
        open_source_picker(cx, window);
        let mut cursor = None;
        for row in 0..4 {
            toggle_source(cx, window, &mut cursor, row);
        }

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "3 entries"),
                "selecting all four sources narrows nothing"
            );
            assert!(
                drawn(window, "Bedub started")
                    && drawn(window, "Opened project  ·  project 42")
                    && drawn(window, "Download failed  ·  repo"),
                "every source entry still shows with all four selected"
            );
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the dropdown stays open through four toggles"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters"),
                "selecting all four sources counts as no filter"
            );
            assert_eq!(
                window.find("logs-filters-reset").disabled(),
                Some(true),
                "Reset stays disabled while only all four sources are selected"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_keyboard_opens_and_toggles_source_rows(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-keyboard").await;

        cx.update_window(window, |_, window, cx| {
            window.click("logs-filters", cx);
            window.render_frame(cx);
            window.click("log-sources", cx);
            window.render_frame(cx);
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("log-level-0").is_some(),
                "Escape closes the Source dropdown before the Filters popover"
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.press("enter", cx); // open the Source dropdown from its trigger
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "keyboard opens the Source dropdown from its trigger"
            );
            window.press("down", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 of 3 entries"),
                "keyboard toggles the App source row"
            );
            assert!(
                drawn(window, "Bedub started"),
                "the keyboard-selected App entry shows"
            );
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "toggling keeps the Source dropdown open"
            );
            assert!(
                window.try_find("log-level-0").is_some(),
                "toggling keeps the Filters popover open"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_escape_closes_dropdown_before_popover(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-escape").await;
        open_source_picker(cx, window);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the Source dropdown opens"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(false),
                "the first Escape closes the Source dropdown"
            );
            assert!(
                window.try_find("log-level-0").is_some(),
                "the first Escape leaves the Filters popover open"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("log-level-0").is_none(),
                "a second Escape closes the Filters popover"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_inside_click_closes_only_dropdown(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-inside").await;
        open_source_picker(cx, window);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the Source dropdown opens"
            );
            window.click("log-level-1", cx); // inside the popover, outside the dropdown
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(false),
                "an inside click closes the Source dropdown"
            );
            assert!(
                window.try_find("log-level-0").is_some(),
                "an inside click leaves the Filters popover open"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("log-level-0").is_none(),
                "the next Escape closes the Filters popover directly"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_outside_click_closes_popover(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "source-outside").await;
        open_source_picker(cx, window);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                source_picker_expanded(window),
                Some(true),
                "the Source dropdown opens"
            );
            window.click("logs-search", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("log-level-0").is_none(),
                "an outside click closes the Filters popover"
            );
            window.click("logs-filters", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("log-level-0").is_some(),
                "the Filters popover reopens"
            );
            assert_eq!(
                source_picker_expanded(window),
                Some(false),
                "the Source dropdown does not reopen with the Filters popover"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_source_picker_filters_combine_with_level_and_search(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "combined").await;
        open_source_picker(cx, window);
        let mut cursor = None;
        toggle_source(cx, window, &mut cursor, 2); // Download
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 of 3 entries"),
                "the source picker narrows the page live"
            );
            assert!(
                drawn(window, "Download failed  ·  repo"),
                "the narrowed Log shows Download's entry"
            );
            assert!(
                !drawn(window, "Bedub started"),
                "the narrowed Log hides the other sources"
            );
            assert_eq!(window.find("logs-filters").label(), Some("Filters (1)"));
            window.press("escape", cx); // close the source list before toggling Level
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("log-level-0", cx); // Error off
            window.render_frame(cx);
            assert!(drawn(window, "0 of 3 entries"), "Level and Source combine");
            assert_eq!(window.find("logs-filters").label(), Some("Filters (2)"));
            window.click("log-level-0", cx); // Error on
            window.render_frame(cx);
            assert!(drawn(window, "1 of 3 entries"));
            assert_eq!(window.find("logs-filters").label(), Some("Filters (1)"));
            window.click("logs-search", cx); // outside closes the filter popover
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("failed", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "1 of 3 entries"),
                "Level, Source and search combine"
            );
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters (1)"),
                "search never counts as a filter"
            );
            for _ in 0.."failed".len() {
                window.press("backspace", cx);
            }
            window.input("opened", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "0 of 3 entries"),
                "search narrows within the Level and Source subset"
            );
            assert_eq!(window.find("logs-filters").label(), Some("Filters (1)"));
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_filter_popover_closes_on_escape_and_outside_click(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "dismiss").await;

        cx.update_window(window, |_, window, cx| {
            window.click("logs-filters", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("log-level-0").is_some(),
                "the filter popover opens"
            );
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("log-level-0").is_none(),
                "Escape closes the filter popover"
            );
            window.click("logs-filters", cx);
            window.render_frame(cx);
            window.click("logs-search", cx); // outside the popover
            window.render_frame(cx);
            assert!(
                window.try_find("log-level-0").is_none(),
                "an outside click closes the filter popover"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_search_narrows_the_count_without_counting_as_a_filter(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "search").await;

        cx.update_window(window, |_, window, cx| {
            window.click("logs-search", cx);
            window.input("failed", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "1 of 3 entries"), "search narrows the page");
            assert_eq!(
                window.find("logs-filters").label(),
                Some("Filters"),
                "search never counts as a filter"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_error_sits_below_the_page_header(cx: &mut TestAppContext) {
        let (window, app, dir) = open_logs_page(cx, "error").await;
        app.update(cx, |app, cx| {
            app.logs_page.update(cx, |page, cx| {
                page.set_error(Some("Could not read the log.".to_owned()), cx)
            });
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let band = text_bounds(window, "Could not read the log.");
            assert!(
                band.top().as_f32() >= bottom_of(window, "logs-header"),
                "the error band sits below the Page header"
            );
            assert!(
                band.bottom().as_f32() <= top_of(window, "logs-list"),
                "the error band sits above the entries"
            );
            assert!(
                !drawn_under(window, "logs-header", "Could not read the log."),
                "the error stays out of the Page header"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_overflow_menu_only_offers_open_folder(cx: &mut TestAppContext) {
        let (window, _app, dir) = open_logs_page(cx, "overflow").await;

        cx.update_window(window, |_, window, cx| {
            window.click("logs-more-actions", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("popup-menu").is_some(),
                "the page's more actions open"
            );
            window.within("popup-menu").find_by_label("Open folder");
            assert!(
                window.try_find_by_label("Clear").is_none(),
                "Clear is not offered"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn logs_list_keeps_its_scroll_on_redraw(cx: &mut TestAppContext) {
        let (window, app, dir) = open_logs_page(cx, "scroll").await;
        cx.simulate_window_resize(window, size(px(1024.), px(700.)));
        app.update(cx, |app, cx| {
            app.logs_page.update(cx, |page, cx| {
                page.set_entries(
                    (0..200)
                        .map(|n| LogEntry::new(LogLevel::Info, LogSource::App, format!("line {n}")))
                        .collect(),
                    cx,
                )
            });
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
        })
        .unwrap();

        let handle = cx.read(|cx| app.read(cx).logs_page.read(cx).scroll_handle());
        assert!(
            handle.max_offset().y > px(0.),
            "the list drives the page's scroll handle"
        );

        app.update(cx, |app, cx| {
            app.logs_page
                .read(cx)
                .scroll_handle()
                .set_offset(point(px(0.), px(-112.)));
        });
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).logs_page.read(cx).scroll_handle().offset().y),
            px(-112.),
            "a redraw keeps the scrolled position"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn close_project_follows_the_open_project_without_a_restart(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "close");

        assert!(close_project_disabled(cx, window).await);

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        assert!(!close_project_disabled(cx, window).await);

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();
        assert!(close_project_disabled(cx, window).await);

        let _ = fs::remove_dir_all(dir);
    }

    /// The test platform's `start_window_move` is unimplemented, so an empty
    /// stretch of title bar that still drags shows up as this panic.
    #[gpui_kit::test]
    #[should_panic(expected = "not implemented")]
    fn empty_title_bar_space_still_drags_the_window(cx: &mut TestAppContext) {
        let (window, _app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let help = window.find("Help").bounds();
            let empty = point(help.right() + px(40.), help.center().y);
            window.drag(empty, point(empty.x + px(1.), empty.y), cx);
        })
        .unwrap();
    }

    /// The test platform's `start_window_move` is unimplemented, so a title-bar
    /// drag while a dialog is open shows up as this panic.
    #[gpui_kit::test]
    #[should_panic(expected = "not implemented")]
    fn title_bar_still_drags_while_a_dialog_is_open(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_about(window, cx));
            window.render_frame(cx);
            let help = window.find("Help").bounds();
            let empty = point(help.right() + px(40.), help.center().y);
            window.drag(empty, point(empty.x + px(1.), empty.y), cx);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn dialogs_block_title_bar_app_controls_but_keep_the_title_bar_reachable(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "dialog-titlebar");
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            app.update(cx, |app, cx| app.open_about(window, cx));
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx), "the dialog is open");
            let dialog = window.find_by_label("About Bedub");
            assert_eq!(
                dialog.role(),
                Some(gpui_kit::Role::Dialog),
                "the open modal keeps its dialog semantics"
            );
            assert_eq!(
                dialog.focused(),
                Some(true),
                "the open dialog holds keyboard focus"
            );
            let nav_back = window.find("nav-back").bounds();
            window.click_at(
                "nav-back",
                point(nav_back.size.width / 2., nav_back.size.height / 2.),
                cx,
            );
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx), "the dialog stays open");
            assert_eq!(
                window.find_by_label("About Bedub").focused(),
                Some(true),
                "an inert title-bar control does not take focus from the dialog"
            );
            let nav_forward = window.find("nav-forward").bounds();
            window.click_at(
                "nav-forward",
                point(nav_forward.size.width / 2., nav_forward.size.height / 2.),
                cx,
            );
            window.render_frame(cx);
            assert!(
                window.has_active_dialog(cx),
                "a disabled title-bar control does not dismiss the dialog"
            );
            assert_eq!(
                window.find_by_label("About Bedub").focused(),
                Some(true),
                "a disabled title-bar control does not take focus from the dialog"
            );
            for menu in ["File", "Edit", "Help"] {
                window.click(menu, cx);
                window.render_frame(cx);
                assert!(
                    window.has_active_dialog(cx),
                    "the inert {menu} menu trigger does not dismiss the dialog"
                );
                assert!(
                    window.try_find("popup-menu").is_none(),
                    "the inert {menu} menu trigger stays shut"
                );
            }
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_some()),
            "Back behind the modal does not navigate"
        );

        cx.update_window(window, |_, window, cx| {
            window.click("about-close", cx);
            window.render_frame(cx);
            assert!(!window.has_active_dialog(cx), "Close dismisses the dialog");
            window.click("File", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("popup-menu").is_some(),
                "the title-bar menus work again once the dialog closes"
            );
        })
        .unwrap();
        dismiss_menu(cx, window).await;
        cx.update_window(window, |_, window, cx| {
            window.click("nav-back", cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Back works again once the dialog closes"
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn dialogs_keep_title_bar_update_and_downloads_inert_until_closed(
        cx: &mut TestAppContext,
    ) {
        let (window, app) = open_bedub(cx);
        let root =
            std::env::temp_dir().join(format!("bedub-dialog-title-bar-queue-{}", now_millis()));
        let model = &models::CATALOGUE[0];
        let model_dir = root.join(model.repo);
        fs::create_dir_all(&model_dir).unwrap();
        fs::write(
            model_dir.join(format!("{}.part", model.files[0].name)),
            b"x",
        )
        .unwrap();
        app.update(cx, |app, _| {
            app.downloads = Downloads::at(root.clone(), "http://127.0.0.1:1");
            app.update_available = Some(test_update_release());
        });

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("update-available").is_some());
            assert!(window.try_find("downloads").is_some());
            app.update(cx, |app, cx| app.open_about(window, cx));
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx), "the dialog is open");

            window.click("update-available", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("update-install").is_none(),
                "the inert Update trigger does not open the Update dialog"
            );
            assert!(
                window.has_active_dialog(cx) && window.try_find("about-close").is_some(),
                "the inert Update trigger keeps the open dialog"
            );

            window.click("downloads", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("queue-resume-0").is_none(),
                "the inert Downloads trigger does not open the queue"
            );
            assert!(
                window.has_active_dialog(cx) && window.try_find("about-close").is_some(),
                "the inert Downloads trigger keeps the open dialog"
            );

            window.click("about-close", cx);
            window.render_frame(cx);
            assert!(!window.has_active_dialog(cx), "Close dismisses the dialog");
            window.click("update-available", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("update-install").is_some(),
                "Update works again once the dialog closes"
            );
            window.click("update-later", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("update-install").is_none()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.click("downloads", cx);
            window.render_frame(cx);
            assert!(
                window.try_find("queue-resume-0").is_some(),
                "Downloads works again once the dialog closes"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(root);
    }

    #[gpui_kit::test]
    async fn menus_keep_opening_after_navigation(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "navigation");

        // Project Browser.
        open_each_menu(cx, window).await;

        // Editor.
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
        })
        .unwrap();
        open_each_menu(cx, window).await;

        // Settings page.
        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "File");
            window.within("popup-menu").click(0usize, cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).settings_open)
            .await;
        open_each_menu(cx, window).await;

        // Back to the Editor, then close the Project.
        cx.update_window(window, |_, window, cx| window.click("nav-back", cx))
            .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| !app.read(cx).settings_open)
            .await;
        open_each_menu(cx, window).await;
        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.close_project(window, cx));
        })
        .unwrap();

        // Project Browser again.
        open_each_menu(cx, window).await;

        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn edit_is_disabled_after_its_field_leaves_the_screen_but_help_still_opens(
        cx: &mut TestAppContext,
    ) {
        let (window, app) = open_bedub(cx);

        // Leaving the Browser with its search focused unmounts that field, so Edit
        // loses its target, while app-wide actions still reach the window.
        cx.update_window(window, |_, window, cx| {
            type_search(window, cx, "bedub");
            open_menu(window, cx, "File");
            window.within("popup-menu").click(0usize, cx); // Settings
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).settings_open)
            .await;

        // Edit has no target field now, but Help > About Bedub still opens.
        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Edit");
            assert_eq!(
                window.within("popup-menu").find_by_label("Undo").disabled(),
                Some(true),
                "Undo is disabled after its field leaves the screen"
            );
        })
        .unwrap();
        dismiss_menu(cx, window).await;
        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Help");
            window.within("popup-menu").click(3usize, cx); // Changelog, Logs, separator, About
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("about-close").is_some()
        })
        .await;
    }

    #[gpui_kit::test]
    async fn returning_to_the_browser_drops_the_screen_focus(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "browser-focus");

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.render_frame(cx);
            window.click("nav-back", cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).open_script.is_none()),
            "Back shows the Project Browser"
        );

        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Edit");
            assert_edit_items_disabled(window);
        })
        .unwrap();
        dismiss_menu(cx, window).await;

        let _ = fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    async fn closing_the_project_drops_the_screen_focus(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "close-focus");

        cx.update_window(window, |_, window, cx| {
            app.update(cx, |app, cx| app.open_project(&project.id, window, cx));
            window.press("ctrl-w", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).open_script.is_none()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            open_menu(window, cx, "Edit");
            assert_edit_items_disabled(window);
        })
        .unwrap();
        dismiss_menu(cx, window).await;

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_queue_trigger_hides_unless_work_is_unfinished() {
        let state = |state| Download {
            state,
            ..Download::default()
        };

        assert!(!has_unfinished_downloads(&[state(
            DownloadState::NotDownloaded
        )]));
        assert!(!has_unfinished_downloads(&[state(
            DownloadState::Downloaded
        )]));
        assert!(has_unfinished_downloads(&[state(
            DownloadState::Downloading
        )]));
        assert!(has_unfinished_downloads(&[state(DownloadState::Paused)]));
        assert!(has_unfinished_downloads(&[state(DownloadState::Failed)]));
        assert!(has_unfinished_downloads(&[state(DownloadState::Removing)]));
    }

    #[test]
    fn test_voice_is_available_between_jobs() {
        assert!(can_test_voice(JobState::Idle));
        assert!(!can_test_voice(JobState::Queued));
        assert!(!can_test_voice(JobState::Loading));
        assert!(!can_test_voice(JobState::Running));
        assert!(!can_test_voice(JobState::Cancelling));
    }

    #[gpui_kit::test]
    async fn test_voice_appears_only_for_a_downloaded_model(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.within("model-actions-0").click("popup", cx);
            window.render_frame(cx);
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label("Test voice")
                    .is_none(),
                "a Model that is not Downloaded has no Test voice"
            );
        })
        .unwrap();
        dismiss_menu(cx, window).await;

        // Store every file at its expected size so the first Model reads as Downloaded.
        let root = std::env::temp_dir().join(format!("bedub-test-voice-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.within("model-actions-0").click("popup", cx);
            window.render_frame(cx);
            assert_ne!(
                window
                    .within("popup-menu")
                    .find_by_label("Test voice")
                    .disabled(),
                Some(true),
                "a Downloaded Model can open Test voice"
            );
        })
        .unwrap();
        dismiss_menu(cx, window).await;
        let _ = fs::remove_dir_all(root);
    }

    /// Stores the first Model's files so the card reads as Downloaded.
    fn store_test_voice_model(
        app: &Entity<BedubApp>,
        root: &std::path::Path,
        cx: &mut TestAppContext,
    ) {
        downloads::store_complete_model(root, &models::CATALOGUE[0]);
        let root = root.to_owned();
        app.update(cx, |app, _| {
            app.downloads = Downloads::at(root.clone(), "http://127.0.0.1:1");
            app.synthesis_dir = root.join("synthesis");
        });
    }

    /// Opens the first Model's options menu and chooses Test voice.
    fn open_test_voice(window: AnyWindowHandle, cx: &mut TestAppContext) {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.within("model-actions-0").click("popup", cx);
            window.render_frame(cx);
            window.within("popup-menu").click(1usize, cx);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn test_voice_opens_idle_with_the_sample_text(cx: &mut TestAppContext) {
        let (window, app, engine) = open_bedub_with_engine(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-idle-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        open_test_voice(window, cx);

        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let app = app.read(cx);
            let (_, view) = app.test_voice.as_ref().expect("the dialog stays open");
            assert_eq!(
                view.read(cx).text_value(cx),
                SHARED_SENTENCE,
                "the sample sentence is prefilled"
            );
            assert!(
                engine.lock().unwrap().is_empty(),
                "opening the dialog does not generate"
            );
            assert_eq!(
                window
                    .try_find("test-voice-play")
                    .and_then(|button| button.disabled()),
                Some(true),
                "the player is visible but inactive before a take"
            );
            assert!(
                !drawn(window, "Generate to hear this voice."),
                "the idle state has no status copy"
            );
            assert_ne!(
                window
                    .try_find("test-voice-generate")
                    .and_then(|button| button.disabled()),
                Some(true),
                "Generate is ready"
            );
            assert!(
                window.try_find("test-voice-close").is_none(),
                "the footer has no Close button; the header X dismisses"
            );
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.press("escape", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_none()
        })
        .await;
        assert!(
            cx.read(|cx| app.read(cx).test_voice.is_none()),
            "closing drops the app's dialog handle"
        );
        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn test_voice_generates_saves_and_plays_a_take(cx: &mut TestAppContext) {
        let (window, app, _engine) = open_bedub_with_engine(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-take-{}", now_millis()));
        let cleanup = root.clone();
        let voice = models::CATALOGUE[0].voice.name;
        let dir = root.join("synthesis").join(voice);
        store_test_voice_model(&app, &root, cx);
        app.update(cx, |app, _| app.open_test_voice = failing_open);
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, _| {
            fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_some())
        })
        .await;
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, "Done"))
            .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "Done"), "the status reports success");
            let play = window.find("test-voice-play").bounds();
            assert_eq!(
                (play.size.width, play.size.height),
                (px(28.), px(28.)),
                "Test voice's Play/Pause is a 28px circular control"
            );
            let (label_top, label_left) = text_origin(window, "Text");
            let (status_top, status_left) = text_origin(window, "Done");
            assert!(
                status_left > label_left,
                "the status sits to the right of the Text label"
            );
            assert!(
                (label_top - status_top).abs() < 2.0,
                "the status shares the label's row"
            );
            assert!(
                window.try_find("test-voice-open-file").is_some(),
                "the saved take can be opened outside the app"
            );
            window.click("test-voice-open-file", cx);
            window.render_frame(cx);
            assert!(
                drawn(window, "Could not open the audio file: no audio app"),
                "an Open file failure stays inside the dialog"
            );
            assert!(
                window
                    .try_find_by_label("Test voice \u{2014} Sanjaya")
                    .is_some(),
                "the dialog survives an Open file failure"
            );
        })
        .unwrap();

        cx.update_window(window, |_, window, cx| {
            window.press("escape", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_none()
        })
        .await;
        let _ = fs::remove_dir_all(cleanup);
    }

    /// Opens the first Model's Test voice dialog and generates a one-second Take.
    async fn open_test_voice_with_one_second_take(
        cx: &mut TestAppContext,
        label: &str,
    ) -> (AnyWindowHandle, Entity<BedubApp>, PathBuf) {
        let (window, app, _engine) = open_bedub_with_engine(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-keys-{label}-{}", now_millis()));
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        app.update(cx, move |app, _| {
            app.synthesis = Synthesis::with_runner(
                PathBuf::from("synthesis"),
                Box::new(StagedEngine {
                    calls: Arc::new(Mutex::new(Vec::new())),
                    load_gate: Arc::clone(&gate),
                    synth_gate: gate,
                }),
            );
        });
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, "Done"))
            .await;
        (window, app, root)
    }

    #[gpui_kit::test]
    async fn test_voice_player_shortcuts_keep_text_field_keys(cx: &mut TestAppContext) {
        let (window, app, root) = open_test_voice_with_one_second_take(cx, "typing").await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "0:00 / 0:01"));
            let view = app
                .read(cx)
                .test_voice
                .as_ref()
                .expect("the dialog is open")
                .1
                .clone();
            window.focus(&view.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
            window.press("right", cx);
            window.press("space", cx);
            window.render_frame(cx);
            assert!(
                drawn(window, "0:00 / 0:01"),
                "a focused text field keeps arrow and Space keys"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[gpui_kit::test]
    async fn test_voice_player_shortcuts_seek_when_focused(cx: &mut TestAppContext) {
        let (window, _app, root) = open_test_voice_with_one_second_take(cx, "seek").await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let waveform = window.find("test-voice-play-waveform").bounds();
            assert!(
                window
                    .try_find("test-voice-play-waveform-progress")
                    .is_none(),
                "no played prefix shows at the start"
            );
            window.click_at(
                ElementId::Name("test-voice-play-box".into()),
                point(px(6.), px(6.)),
                cx,
            );
            window.render_frame(cx);
            assert_eq!(
                window.find("test-voice-play-box").focused(),
                Some(true),
                "the Test voice player panel takes keyboard focus"
            );
            window.press("right", cx);
            window.render_frame(cx);
            assert!(
                drawn(window, "0:01 / 0:01"),
                "Right seeks the focused Test voice player"
            );
            assert_eq!(
                window.find("test-voice-play-waveform-progress").bounds(),
                waveform,
                "the played prefix keeps the full waveform geometry"
            );
            window.press("left", cx);
            window.render_frame(cx);
            assert!(drawn(window, "0:00 / 0:01"), "Left seeks back 5 seconds");
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[gpui_kit::test]
    async fn test_voice_player_shortcuts_toggle_space_when_focused(cx: &mut TestAppContext) {
        let (window, app, root) = open_test_voice_with_one_second_take(cx, "space").await;
        cx.update_window(window, |_, window, cx| {
            let view = app
                .read(cx)
                .test_voice
                .as_ref()
                .expect("the dialog is open")
                .1
                .clone();
            view.update(cx, |view, cx| {
                view.test_seed_playing(Duration::from_secs(12), Duration::from_secs(3), cx);
            });
            window.render_frame(cx);
            assert!(drawn(window, "0:03 / 0:12"));
            assert_eq!(
                window.find("test-voice-play").label(),
                Some("Pause (Space)")
            );
            window.click_at(
                ElementId::Name("test-voice-play-box".into()),
                point(px(6.), px(6.)),
                cx,
            );
            window.render_frame(cx);
            window.press("space", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("test-voice-play").label(),
                Some("Play (Space)"),
                "Space pauses the focused Test voice player"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[gpui_kit::test]
    async fn test_voice_player_shortcuts_work_from_a_footer_button(cx: &mut TestAppContext) {
        let (window, app, root) = open_test_voice_with_one_second_take(cx, "space-footer").await;
        cx.update_window(window, |_, window, cx| {
            let view = app
                .read(cx)
                .test_voice
                .as_ref()
                .expect("the dialog is open")
                .1
                .clone();
            view.update(cx, |view, cx| {
                view.test_seed_playing(Duration::from_secs(12), Duration::from_secs(3), cx);
            });
            window.render_frame(cx);
            assert_eq!(
                window.find("test-voice-play").label(),
                Some("Pause (Space)")
            );
            let footer_focus = view.read(cx).footer_focus();
            window.focus(&footer_focus, cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("test-voice-open-file").focused(),
                Some(true),
                "the footer Open file button holds focus"
            );
            window.press("space", cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("test-voice-play").label(),
                Some("Play (Space)"),
                "Space works while a footer button has focus and audio is playing"
            );
            window.press("escape", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[gpui_kit::test]
    async fn test_voice_generates_the_trimmed_custom_text(cx: &mut TestAppContext) {
        let (window, app, engine) = open_bedub_with_engine(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-custom-{}", now_millis()));
        let cleanup = root.clone();
        let voice = models::CATALOGUE[0].voice.name;
        let dir = root.join("synthesis").join(voice);
        store_test_voice_model(&app, &root, cx);
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            let view = app
                .read(cx)
                .test_voice
                .as_ref()
                .expect("the dialog is open")
                .1
                .clone();
            view.update(cx, |view, cx| view.set_text("  මගේ පාඩම  ", window, cx));
            window.render_frame(cx);
            assert_ne!(
                window
                    .try_find("test-voice-generate")
                    .and_then(|button| button.disabled()),
                Some(true),
                "trimmed custom text can be generated"
            );
            window.click("test-voice-generate", cx);
        })
        .unwrap();

        cx.wait_for(window, UI_TIMEOUT, |_, _| {
            engine
                .lock()
                .unwrap()
                .iter()
                .any(|event| event == "synthesize මගේ පාඩම")
        })
        .await;
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, "Done"))
            .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_some()),
                "the take is written to disk"
            );
            assert_ne!(
                window
                    .try_find("test-voice-play")
                    .and_then(|button| button.disabled()),
                Some(true),
                "the take is playable"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn test_voice_generate_requires_non_whitespace_text(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-empty-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            let view = app
                .read(cx)
                .test_voice
                .as_ref()
                .expect("the dialog is open")
                .1
                .clone();
            view.update(cx, |view, cx| view.set_text("   \n", window, cx));
            window.render_frame(cx);
            assert_eq!(
                window
                    .try_find("test-voice-generate")
                    .and_then(|button| button.disabled()),
                Some(true),
                "whitespace cannot be generated"
            );
            view.update(cx, |view, cx| view.set_text("පාඩම", window, cx));
            window.render_frame(cx);
            assert_ne!(
                window
                    .try_find("test-voice-generate")
                    .and_then(|button| button.disabled()),
                Some(true),
                "text enables Generate"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn test_voice_reports_staged_status_behind_another_voice(cx: &mut TestAppContext) {
        let (window, app, _engine) = open_bedub_with_engine(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-staged-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let load_gate = Arc::new(Gate::default());
        let synth_gate = Arc::new(Gate::default());
        let _resume_load = ResumeOnDrop(Arc::clone(&load_gate));
        let _resume_synth = ResumeOnDrop(Arc::clone(&synth_gate));
        synth_gate.pause();
        {
            let calls = Arc::clone(&calls);
            let load_gate = Arc::clone(&load_gate);
            let synth_gate = Arc::clone(&synth_gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(StagedEngine {
                        calls,
                        load_gate,
                        synth_gate,
                    }),
                );
            });
        }
        // Another Model holds the shared worker while the dialog queues behind it.
        app.update(cx, |app, _| app.synthesis.submit(1, "other"));
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[1].state == JobState::Running
        })
        .await;

        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Waiting for another voice\u{2026}")
        })
        .await;

        load_gate.pause();
        synth_gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Loading the model\u{2026}")
        })
        .await;

        load_gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, "Done"))
            .await;
        assert!(
            calls
                .lock()
                .unwrap()
                .iter()
                .any(|event| event == "synthesize other"),
            "the other voice ran first"
        );
        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn test_voice_disables_its_controls_while_a_job_runs(cx: &mut TestAppContext) {
        let (window, app, _engine) = open_bedub_with_engine(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-busy-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let load_gate = Arc::new(Gate::default());
        let synth_gate = Arc::new(Gate::default());
        let _resume_load = ResumeOnDrop(Arc::clone(&load_gate));
        let _resume_synth = ResumeOnDrop(Arc::clone(&synth_gate));
        {
            let calls = Arc::clone(&calls);
            let load_gate = Arc::clone(&load_gate);
            let synth_gate = Arc::clone(&synth_gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(StagedEngine {
                        calls,
                        load_gate,
                        synth_gate,
                    }),
                );
            });
        }
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, "Done"))
            .await;

        synth_gate.pause();
        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let view = app
                .read(cx)
                .test_voice
                .as_ref()
                .expect("the dialog is open")
                .1
                .clone();
            assert!(
                view.read(cx).text_disabled(cx),
                "the text field is disabled while a job runs"
            );
            assert_eq!(
                window.find("test-voice-input-mode").disabled(),
                Some(true),
                "the Input mode toggle is disabled while a job runs"
            );
            let sinhala = app.read(cx).sinhala_input();
            window.click("test-voice-input-mode", cx);
            assert_eq!(
                app.read(cx).sinhala_input(),
                sinhala,
                "clicking the disabled Input mode toggle does not change Input mode"
            );
            assert_eq!(
                window
                    .try_find("test-voice-play")
                    .and_then(|button| button.disabled()),
                Some(true),
                "the player is disabled while a job runs"
            );
            assert!(
                drawn(window, "0:00 / 0:00"),
                "a running job shows the inactive player, not the previous Take's time"
            );
            assert_eq!(
                window
                    .try_find("test-voice-open-file")
                    .and_then(|button| button.disabled()),
                Some(true),
                "Open file is disabled while a job runs"
            );
        })
        .unwrap();

        synth_gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, "Done"))
            .await;
        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn test_voice_keeps_the_player_and_take_after_a_failed_regeneration(
        cx: &mut TestAppContext,
    ) {
        let (window, app, _engine) = open_bedub_with_engine(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-keep-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        let calls = Arc::new(Mutex::new(Vec::new()));
        app.update(cx, move |app, _| {
            app.synthesis = Synthesis::with_runner(
                PathBuf::from("synthesis"),
                Box::new(SuccessThenFailEngine {
                    calls,
                    succeeded: false,
                }),
            );
        });
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, "Done"))
            .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_ne!(
                window
                    .try_find("test-voice-play")
                    .and_then(|button| button.disabled()),
                Some(true),
                "Done enables the play button"
            );
            assert!(
                window
                    .try_find_by_label("Playback position \u{2014} Left and Right seek 5 seconds")
                    .is_some(),
                "Done shows the seek slider"
            );
            assert!(
                drawn(window, "0:00 / 0:00"),
                "Done shows the elapsed and total time"
            );
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Synthesis failed: injected")
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "Failed"), "the status reports failure");
            assert!(
                window.try_find("test-voice-play").is_some(),
                "a failed regeneration keeps the player"
            );
            assert!(
                window.try_find("test-voice-open-file").is_some(),
                "the previous take is still there"
            );
        })
        .unwrap();
        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn test_voice_blocks_the_backdrop_and_header_close_while_busy(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-dismiss-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        let _resume_on_drop = ResumeOnDrop(Arc::clone(&gate));
        gate.pause();
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Generating audio\u{2026}")
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            // The kit's dialog X shares its id with the window controls, so click its
            // centre through the uniquely named surface instead.
            let surface = window.find("surface").bounds();
            let close = window
                .find_all("close")
                .into_iter()
                .find(|element| {
                    element
                        .path()
                        .iter()
                        .any(|id| format!("{id:?}").contains("dialog-close"))
                })
                .expect("the dialog has a header close button");
            let center = close.bounds().center();
            let offset = point(center.x - surface.origin.x, center.y - surface.origin.y);
            window.click_at("surface", offset, cx);
            window.render_frame(cx);
            assert!(
                window
                    .try_find_by_label("Test voice \u{2014} Sanjaya")
                    .is_some(),
                "the header X cannot dismiss a busy dialog"
            );
            window.click_at("dialog", point(px(8.), px(100.)), cx);
            window.render_frame(cx);
            assert!(
                window
                    .try_find_by_label("Test voice \u{2014} Sanjaya")
                    .is_some(),
                "the backdrop cannot dismiss a busy dialog"
            );
        })
        .unwrap();

        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Synthesis failed: injected")
        })
        .await;
        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn a_failed_generation_stays_inline_and_can_retry(cx: &mut TestAppContext) {
        crate::logging::ensure_test_subscriber();
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-inline-{}", now_millis()));
        let cleanup = root.clone();
        store_test_voice_model(&app, &root, cx);
        let cause = "Synthesis failed: injected";
        let calls = Arc::new(Mutex::new(Vec::new()));
        let entries = Arc::new(Mutex::new(Vec::new()));
        {
            let calls = Arc::clone(&calls);
            let entries = Arc::clone(&entries);
            let subscriber =
                tracing_subscriber::registry().with(crate::logging::LogLayer::new(move |entry| {
                    entries.lock().unwrap().push(entry)
                }));
            app.update(cx, move |app, _| {
                let runner = Box::new(FailingEngine { cause, calls });
                app.synthesis = tracing::subscriber::with_default(subscriber, || {
                    Synthesis::with_runner(PathBuf::from("synthesis"), runner)
                });
            });
        }
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, cause))
            .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(window, "Failed"), "the status reports failure");
            assert!(
                window.try_find("synthesis-error-close").is_none(),
                "no second modal stacks on the dialog"
            );
            let entries = entries.lock().unwrap();
            assert_eq!(entries.len(), 1, "the failure is logged exactly once");
            assert_eq!(entries[0].level, LogLevel::Error);
            assert_eq!(entries[0].source, LogSource::Synthesis);
            assert_eq!(
                entries[0].model.as_deref(),
                Some(models::CATALOGUE[0].repo),
                "the entry names the Model"
            );
            drop(entries);
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, _| calls.lock().unwrap().len() == 2)
            .await;
        let _ = fs::remove_dir_all(cleanup);
    }

    #[gpui_kit::test]
    async fn cancelling_keeps_the_dialog_closed_until_the_worker_stops(cx: &mut TestAppContext) {
        let (window, app) = open_bedub(cx);
        open_settings_from_the_file_menu(cx, window, &app).await;
        select_settings_section(cx, window, SettingsSection::Models);

        let root = std::env::temp_dir().join(format!("bedub-test-cancel-{}", now_millis()));
        let cleanup = root.clone();
        let voice = models::CATALOGUE[0].voice.name;
        let dir = root.join("synthesis").join(voice);
        store_test_voice_model(&app, &root, cx);
        let gate = Arc::new(Gate::default());
        gate.pause();
        let _resume_on_drop = ResumeOnDrop(Arc::clone(&gate));
        {
            let gate = Arc::clone(&gate);
            app.update(cx, move |app, _| {
                app.synthesis = Synthesis::with_runner(
                    PathBuf::from("synthesis"),
                    Box::new(GatedEngine {
                        gate,
                        cause: "Synthesis failed: injected",
                    }),
                );
            });
        }
        open_test_voice(window, cx);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_some()
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.click("test-voice-generate", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).synthesis.snapshots()[0].state == JobState::Running
        })
        .await;
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            drawn(window, "Generating audio\u{2026}")
        })
        .await;

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(
                window
                    .try_find_by_label("Test voice \u{2014} Sanjaya")
                    .is_some(),
                "Escape cannot dismiss a busy Test voice dialog"
            );
            assert!(
                app.read(cx).settings_open,
                "Escape cannot navigate the page behind the dialog"
            );
            window.click("test-voice-cancel", cx);
            window.render_frame(cx);
            assert!(drawn(window, "Cancelling\u{2026}"));
        })
        .unwrap();

        gate.resume();
        cx.wait_for(window, UI_TIMEOUT, |window, _| drawn(window, "Cancelled"))
            .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                !dir.exists()
                    || fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_none()),
                "a cancelled job writes no WAV"
            );
            window.press("escape", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window
                .try_find_by_label("Test voice \u{2014} Sanjaya")
                .is_none()
        })
        .await;
        let _ = fs::remove_dir_all(cleanup);
    }

    /// Clicks the Editor's Import action and answers the open prompt with `path`.
    fn pick_import_file(cx: &mut TestAppContext, window: AnyWindowHandle, path: PathBuf) {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("import-subtitle", cx);
        })
        .unwrap();
        assert!(cx.did_prompt_for_paths(), "Import asks for a subtitle file");
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files, "the prompt picks files");
            assert!(!options.directories, "the prompt does not pick folders");
            assert!(!options.multiple, "the prompt picks one file");
            assert_eq!(options.prompt.as_deref(), Some("Import subtitle"));
            Some(vec![path])
        });
    }

    #[gpui_kit::test]
    async fn import_subtitle_replaces_the_script_and_deletes_rendered_audio(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-replace");
        let model_root = std::env::temp_dir().join(format!("bedub-import-model-{}", now_millis()));
        store_test_voice_model(&app, &model_root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Old")]);
        let audio = dir.join(&project.id).join("audio").join("0001.wav");
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"old rendered audio").unwrap();
        let srt = dir.join("episode.srt");
        fs::write(
            &srt,
            "1\n00:00:01,000 --> 00:00:03,500\nImported <i>text</i>\n\n\
             2\n00:00:04,000 --> 00:00:05,000\nSecond\n",
        )
        .unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-replace").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let dialog = window
                .find_all_by_label("Import subtitle")
                .into_iter()
                .find(|element| element.role() == Some(gpui_kit::Role::Dialog))
                .expect("the Import subtitle dialog is open");
            assert_eq!(dialog.role(), Some(gpui_kit::Role::Dialog));
            assert!(
                drawn(
                    window,
                    "episode.srt has 2 lines. New Project saves this Project and opens the new one in the Editor. Replace Script replaces this Project's Script and deletes its rendered audio."
                ),
                "the dialog describes the file, line count and both outcomes"
            );
            assert_eq!(
                window.find("surface").bounds().size.width,
                px(500.),
                "the Import subtitle dialog is 500px wide"
            );
            let cancel = window.find("import-cancel");
            let new_project = window.find("import-new-project");
            let replace = window.find("import-replace");
            assert_eq!(cancel.label(), Some("Cancel"));
            assert_eq!(new_project.label(), Some("New Project"));
            assert_eq!(replace.label(), Some("Replace Script"));
            assert_eq!(
                cancel.focused(),
                Some(true),
                "Cancel is the focused, safe action"
            );
            assert!(
                cancel.bounds().origin.x < new_project.bounds().origin.x
                    && new_project.bounds().origin.x < replace.bounds().origin.x,
                "Cancel, New Project, Replace Script sit left to right"
            );
            let remember = window.find("import-remember");
            assert_eq!(remember.role(), Some(gpui_kit::Role::CheckBox));
            assert_eq!(remember.checked(), Some(false));
            assert_eq!(
                remember.label(),
                Some("Remember my choice"),
                "the checkbox names its visible label"
            );
            assert!(drawn(window, "You can change this later in Settings > Editor."));
            window.click("import-replace", cx);
            window.render_frame(cx);
        })
        .unwrap();

        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx).open_script.as_ref().is_some_and(|open| {
                open.script().len() == 2 && open.script()[0].text == "Imported text"
            })
        })
        .await;
        cx.read(|cx| {
            let app = app.read(cx);
            let open = app.open_script.as_ref().unwrap();
            assert_eq!(open.script()[0].start_ms, Some(1_000));
            assert_eq!(open.script()[0].end_ms, Some(3_500));
            assert_eq!(open.script()[0].voice.as_deref(), Some("Sanjaya"));
            assert_eq!(open.script()[1].text, "Second");
            assert_eq!(open.rendered_count(), 0);
            assert!(app.error.is_none());
            let saved = app
                .store
                .list()
                .into_iter()
                .find(|candidate| candidate.id == project.id)
                .unwrap();
            assert_eq!(saved.script, open.script());
        });
        assert!(
            !audio.exists(),
            "Replace Script deletes the Project's rendered audio"
        );
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.try_find("import-replace").is_none(),
                true,
                "the prompt closes after choosing"
            );
        })
        .unwrap();

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&model_root);
    }

    #[gpui_kit::test]
    async fn remembering_the_import_choice_saves_the_setting_and_skips_later_prompts(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-remember");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Old")]);
        let settings_path = cx.read(|cx| app.read(cx).settings_path.clone());
        let first = dir.join("first.srt");
        fs::write(&first, "1\n00:00:00,000 --> 00:00:01,000\nFirst import\n").unwrap();

        pick_import_file(cx, window, first);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-replace").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("import-remember", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert!(
            cx.read(|cx| app.read(cx).import_remember),
            "the checkbox toggles to ticked"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).settings.subtitle_import),
            crate::settings::SubtitleImport::Ask,
            "ticking Remember does not change the setting until an action is chosen"
        );
        cx.update_window(window, |_, window, cx| {
            window.click("import-replace", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.script()[0].text == "First import")
        })
        .await;
        assert_eq!(
            crate::settings::load(&settings_path).subtitle_import,
            crate::settings::SubtitleImport::Replace
        );

        let second = dir.join("second.srt");
        fs::write(&second, "1\n00:00:00,000 --> 00:00:01,000\nSecond import\n").unwrap();
        pick_import_file(cx, window, second);
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.script()[0].text == "Second import")
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("import-new-project").is_none(),
                "a remembered Replace imports without asking"
            );
        })
        .unwrap();
        let _ = fs::remove_file(settings_path);
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn importing_as_a_new_project_saves_the_current_project_and_opens_the_new_editor(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-new-project");
        let model_root =
            std::env::temp_dir().join(format!("bedub-import-new-model-{}", now_millis()));
        store_test_voice_model(&app, &model_root, cx);
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Old")]);
        app.update(cx, |app, _| app.settings.auto_save = false);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("Committed in memory", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        })
        .unwrap();
        let srt = dir.join("episode1.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:02,000\nImported line\n").unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-new-project").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.click("import-new-project", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id != project.id)
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, "episode1"),
                "the Editor shows the new Project's name"
            );
        })
        .unwrap();
        cx.read(|cx| {
            let app = app.read(cx);
            let open = app.open_script.as_ref().unwrap();
            assert_eq!(open.project().name, "episode1");
            assert_eq!(open.script().len(), 1);
            assert_eq!(open.script()[0].text, "Imported line");
            assert_eq!(open.script()[0].voice.as_deref(), Some("Sanjaya"));
            assert_eq!(open.rendered_count(), 0);
            assert!(app
                .projects
                .iter()
                .any(|candidate| candidate.id == open.project().id));
            let old = app
                .store
                .list()
                .into_iter()
                .find(|candidate| candidate.id == project.id)
                .unwrap();
            assert_eq!(
                old.script.last().map(|line| line.text.as_str()),
                Some("Committed in memory"),
                "New Project saves the current Project before switching"
            );
        });
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&model_root);
    }

    #[gpui_kit::test]
    async fn importing_into_an_empty_script_skips_the_prompt(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-empty");
        open_editor_with_script(cx, window, &app, &project, &[]);
        let srt = dir.join("empty-project.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nInto empty\n").unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id == project.id && open.script().len() == 1)
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("import-new-project").is_none());
            assert!(
                drawn(window, "Into empty"),
                "the imported line appears in the Editor"
            );
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().script()[0]
                .voice
                .clone()),
            None,
            "no downloaded Voice leaves the imported lines unvoiced"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn a_remembered_new_project_applies_even_when_the_script_is_empty(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-remember-new");
        open_editor_with_script(cx, window, &app, &project, &[]);
        app.update(cx, |app, cx| {
            app.set_subtitle_import(crate::settings::SubtitleImport::NewProject, cx);
        });
        let srt = dir.join("fresh.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nFresh project\n").unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.project().id != project.id)
        })
        .await;
        cx.read(|cx| {
            let app = app.read(cx);
            let open = app.open_script.as_ref().unwrap();
            assert_eq!(open.project().name, "fresh");
            assert_eq!(open.script()[0].text, "Fresh project");
        });
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn import_failures_show_in_the_editor_danger_band(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-fail");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Kept")]);
        let bad = dir.join("bad.srt");
        fs::write(&bad, "not a subtitle file").unwrap();

        pick_import_file(cx, window, bad);
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).error.is_some())
            .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                drawn(window, crate::subtitle::NO_USABLE_CUES_ERROR),
                "the cause sits in the Editor danger band"
            );
            assert!(window.try_find("import-new-project").is_none());
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().script()[0]
                .text
                .clone()),
            "Kept",
            "a failed import changes nothing"
        );

        let foreign = dir.join("notes.txt");
        fs::write(&foreign, "1\n00:00:00,000 --> 00:00:01,000\nIgnored\n").unwrap();
        pick_import_file(cx, window, foreign);
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .error
                .as_deref()
                .is_some_and(|error| error.starts_with("Unsupported subtitle file type."))
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(drawn(
                window,
                "Unsupported subtitle file type. Choose a .srt file."
            ));
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn importing_over_an_unsaved_draft_asks_before_replacing(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-draft");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Old")]);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("Draft line", cx);
        })
        .unwrap();
        let srt = dir.join("draft.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nReplacement\n").unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-replace").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.click("import-replace", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert_discard_alert(window);
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().script()[0]
                .text
                .clone()),
            "Old",
            "nothing is replaced until the draft discard is confirmed"
        );
        cx.update_window(window, |_, window, cx| {
            window.click("discard-unsaved-confirm", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.script()[0].text == "Replacement")
        })
        .await;
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn dismissing_the_import_prompt_with_the_backdrop_leaves_the_setting_and_script_unchanged(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-backdrop");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Old")]);
        let settings_path = cx.read(|cx| app.read(cx).settings_path.clone());
        let srt = dir.join("backdrop.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nReplacement\n").unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-replace").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("import-remember", cx);
            window.render_frame(cx);
            window.click_at("dialog", point(px(8.), px(100.)), cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-replace").is_none()
        })
        .await;
        assert_eq!(
            cx.read(|cx| app.read(cx).settings.subtitle_import),
            crate::settings::SubtitleImport::Ask
        );
        assert_eq!(
            crate::settings::load(&settings_path).subtitle_import,
            crate::settings::SubtitleImport::Ask
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().script()[0]
                .text
                .clone()),
            "Old",
            "dismissing the prompt changes nothing"
        );
        let _ = fs::remove_file(settings_path);
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn cancelling_the_discard_confirmation_does_not_remember_the_import_choice(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-discard-cancel");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Old")]);
        let settings_path = cx.read(|cx| app.read(cx).settings_path.clone());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("Draft line", cx);
        })
        .unwrap();
        let srt = dir.join("draft-cancel.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nReplacement\n").unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-replace").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("import-remember", cx);
            window.render_frame(cx);
            window.click("import-replace", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert_discard_alert(window);
            window.click("discard-unsaved-cancel", cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| app.read(cx).settings.subtitle_import),
            crate::settings::SubtitleImport::Ask
        );
        assert_eq!(
            crate::settings::load(&settings_path).subtitle_import,
            crate::settings::SubtitleImport::Ask
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().script()[0]
                .text
                .clone()),
            "Old"
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).composer.draft.read(cx).text(cx)),
            "Draft line",
            "Cancel keeps the Unsaved draft"
        );
        let _ = fs::remove_file(settings_path);
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn a_failed_import_does_not_remember_the_import_choice(cx: &mut TestAppContext) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-remember-fails");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Old")]);
        let settings_path = cx.read(|cx| app.read(cx).settings_path.clone());
        let srt = dir.join("fails.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nReplacement\n").unwrap();
        fs::remove_dir_all(dir.join(&project.id)).unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-replace").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("import-remember", cx);
            window.render_frame(cx);
            window.click("import-replace", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| app.read(cx).error.is_some())
            .await;
        assert_eq!(
            cx.read(|cx| app.read(cx).settings.subtitle_import),
            crate::settings::SubtitleImport::Ask
        );
        assert_eq!(
            crate::settings::load(&settings_path).subtitle_import,
            crate::settings::SubtitleImport::Ask
        );
        assert_eq!(
            cx.read(|cx| app.read(cx).open_script.as_ref().unwrap().script()[0]
                .text
                .clone()),
            "Old",
            "a failed Replace leaves the Script and setting alone"
        );
        let _ = fs::remove_file(settings_path);
        let _ = fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    async fn confirming_the_discard_runs_the_import_and_then_remembers_the_choice(
        cx: &mut TestAppContext,
    ) {
        let (window, app, dir, project) = open_bedub_with_project(cx, "import-discard-remember");
        open_editor_with_script(cx, window, &app, &project, &[downloaded_line("Old")]);
        let settings_path = cx.read(|cx| app.read(cx).settings_path.clone());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.input("Draft line", cx);
        })
        .unwrap();
        let srt = dir.join("discard-remember.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nReplacement\n").unwrap();

        pick_import_file(cx, window, srt);
        cx.wait_for(window, UI_TIMEOUT, |window, _| {
            window.try_find("import-replace").is_some()
        })
        .await;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("import-remember", cx);
            window.render_frame(cx);
            window.click("import-replace", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert_discard_alert(window);
            assert_eq!(
                crate::settings::load(&settings_path).subtitle_import,
                crate::settings::SubtitleImport::Ask,
                "Discard is not confirmed yet"
            );
            window.click("discard-unsaved-confirm", cx);
        })
        .unwrap();
        cx.wait_for(window, UI_TIMEOUT, |_, cx| {
            app.read(cx)
                .open_script
                .as_ref()
                .is_some_and(|open| open.script()[0].text == "Replacement")
        })
        .await;
        assert_eq!(
            cx.read(|cx| app.read(cx).settings.subtitle_import),
            crate::settings::SubtitleImport::Replace
        );
        assert_eq!(
            crate::settings::load(&settings_path).subtitle_import,
            crate::settings::SubtitleImport::Replace
        );
        let _ = fs::remove_file(settings_path);
        let _ = fs::remove_dir_all(&dir);
    }

    fn failing_open(_: &Path) -> std::io::Result<()> {
        Err(std::io::Error::other("no audio app"))
    }
}
