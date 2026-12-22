//! The Logs page: the Log newest first, filtered by level, source and text.

use std::{path::PathBuf, rc::Rc, sync::mpsc::Receiver, time::Duration};

use chrono::TimeZone as _;
use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonGroup, ButtonVariants as _},
        combobox::{Combobox, ComboboxEvent, ComboboxState},
        input::{Input, InputEvent, InputState},
        label::Label,
        menu::{DropdownMenu as _, PopupMenuItem},
        popover::Popover,
        scroll::Scrollbar,
        searchable_list::SearchableVec,
        v_virtual_list, ActiveTheme as _, Disableable as _, Icon, Selectable as _,
        VirtualListScrollHandle,
    },
    prelude::*,
    *,
};

use crate::{
    app::{
        page_controls, page_error, page_header, page_identity, page_search, ACTION_MENU_WIDTH,
        BODY_WEIGHT, STATUS_FONT,
    },
    logging::{self, Entry as LogEntry, Level as LogLevel, Source as LogSource},
};

/// One Logs page row; uniform so the list can virtualize without measuring.
const LOG_ROW_HEIGHT: f32 = 28.;
/// The Log sources the Logs page filter offers.
const LOG_SOURCES: [LogSource; 4] = [
    LogSource::App,
    LogSource::Project,
    LogSource::Download,
    LogSource::Synthesis,
];
/// The Logs page's filters popover.
const FILTERS_WIDTH: f32 = 300.;
/// The popover surface's inner padding; the footer band bleeds by this much.
// shortcut: the kit fixes the popover surface padding at 12px, upgrade if it becomes theme-driven
const POPOVER_PADDING: f32 = 12.;

/// The Logs page's state, background load and tail, filters and rendering.
pub struct LogsPage {
    dir: PathBuf,
    open: bool,
    focus: FocusHandle,
    search: Entity<InputState>,
    query: String,
    levels: [bool; 3],
    source_picker: Entity<ComboboxState<SearchableVec<&'static str>>>,
    sources: Vec<LogSource>,
    entries: Vec<LogEntry>,
    loading: bool,
    /// Indices into `entries` that pass the filters, newest first.
    visible: Vec<usize>,
    scroll: VirtualListScrollHandle,
    sub: Option<Receiver<LogEntry>>,
    /// Bumped when the page closes, so its load and tail tasks stop.
    generation: u64,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl LogsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, dir: PathBuf) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search logs\u{2026}"));
        let search_sub = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = this.search.read(cx).value().to_string();
                this.refilter();
                cx.notify();
            }
        });
        let source_picker = cx.new(|cx| {
            ComboboxState::new(
                SearchableVec::new(LOG_SOURCES.map(LogSource::label).to_vec()),
                vec![],
                window,
                cx,
            )
            .multiple(true)
            .searchable(false)
        });
        let picker_sub = cx.subscribe(
            &source_picker,
            |this, _, event: &ComboboxEvent<SearchableVec<&'static str>>, cx| {
                if let ComboboxEvent::Change(labels) = event {
                    this.sources = LOG_SOURCES
                        .into_iter()
                        .filter(|source| labels.contains(&source.label()))
                        .collect();
                    this.refilter();
                    cx.notify();
                }
            },
        );
        Self {
            dir,
            open: false,
            focus: cx.focus_handle(),
            search,
            query: String::new(),
            levels: [true; 3],
            source_picker,
            sources: Vec::new(),
            entries: Vec::new(),
            loading: false,
            visible: Vec::new(),
            scroll: VirtualListScrollHandle::new(),
            sub: None,
            generation: 0,
            error: None,
            _subscriptions: vec![search_sub, picker_sub],
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Starts loading the newest entries off the UI thread and focuses the page; the
    /// live feed starts once that snapshot lands.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.error = None;
        // Subscribe before reading, so an entry written during the read still reaches the page.
        self.sub = Some(logging::subscribe());
        self.entries.clear();
        self.visible.clear();
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.loading = true;
        self.generation += 1;
        let generation = self.generation;
        let dir = self.dir.clone();
        cx.spawn(async move |this, cx| {
            // Reading every kept file can be megabytes, so it never blocks the UI thread.
            let entries = cx
                .background_executor()
                .spawn(async move { logging::read_recent(&dir, logging::RECENT_LIMIT) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                // shortcut: an entry written while the read scanned its file can show in
                // both this snapshot and the feed; the two only overlap during a load.
                this.entries = entries;
                this.loading = false;
                this.refilter();
                // Start the feed after the snapshot lands, so it appends behind it.
                this.start_tail(cx);
                cx.notify();
            });
        })
        .detach();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            // The running load or tail task sees the new generation and stops.
            self.generation += 1;
            self.sub = None;
            self.loading = false;
            self.entries.clear();
            self.visible.clear();
            cx.notify();
        }
    }

    /// Appends entries written while the page is open, keeping the in-memory window bounded.
    fn start_tail(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let keep = this
                .update(cx, |this, cx| {
                    if this.generation != generation {
                        return false;
                    }
                    let Some(sub) = &this.sub else {
                        return false;
                    };
                    let mut changed = false;
                    while let Ok(entry) = sub.try_recv() {
                        this.entries.push(entry);
                        changed = true;
                    }
                    if changed {
                        let excess = this.entries.len().saturating_sub(logging::RECENT_LIMIT);
                        if excess > 0 {
                            this.entries.drain(..excess);
                        }
                        this.refilter();
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    /// Whether the Source selection narrows the Log: some but not all Log sources.
    fn source_filter_active(&self) -> bool {
        !self.sources.is_empty() && self.sources.len() < LOG_SOURCES.len()
    }

    fn refilter(&mut self) {
        let query = self.query.to_lowercase();
        let levels = self.levels;
        let source_filter = self.source_filter_active();
        let sources = self.sources.clone();
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, entry)| levels[entry.level.index()])
            .filter(|(_, entry)| !source_filter || sources.contains(&entry.source))
            .filter(|(_, entry)| query.is_empty() || entry.matches(&query))
            .map(|(index, _)| index)
            .collect();
    }

    fn reset_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.levels = [true; 3];
        self.sources.clear();
        self.source_picker.update(cx, |picker, cx| {
            picker.set_selected_values(&[], window, cx);
        });
        self.refilter();
        cx.notify();
    }

    fn open_folder(&mut self) {
        if let Err(error) = logging::open_folder(&self.dir) {
            tracing::error!(source = "app", "Could not open the log folder: {}", error);
        }
    }

    fn empty_state(cx: &App, text: &str) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(
                Label::new(text)
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element()
    }

    /// The Logs page's filters, in a popover because level and source are two families.
    fn filters(&self, cx: &mut Context<Self>) -> AnyElement {
        let source_active = self.source_filter_active();
        let active =
            self.levels.iter().filter(|enabled| !**enabled).count() + usize::from(source_active);
        let label = if active == 0 {
            "Filters".to_owned()
        } else {
            format!("Filters ({active})")
        };

        let trigger = Button::new("logs-filters")
            .ghost()
            .icon(IconName::Funnel)
            .label(label)
            .selected(active > 0)
            .tooltip("Filters");

        let footer = div()
            .id("logs-filters-footer")
            .test_support()
            .flex()
            .items_center()
            .justify_end()
            .mx(px(-POPOVER_PADDING))
            .mb(px(-POPOVER_PADDING))
            .rounded_b(cx.theme().radius)
            .bg(cx.theme().secondary)
            .border_t_1()
            .border_color(cx.theme().border)
            .px_4()
            .py_3()
            .child(
                Button::new("logs-filters-reset")
                    .outline()
                    .label("Reset")
                    .disabled(active == 0)
                    .on_click(cx.listener(|this, _, window, cx| this.reset_filters(window, cx))),
            );

        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Label::new("Level".to_owned())
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(self.level_toggles(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Label::new("Source".to_owned())
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(self.source_picker()),
            )
            .child(footer);

        Popover::new("logs-filters-popover")
            .anchor(Anchor::TopRight)
            .w(px(FILTERS_WIDTH))
            .trigger(trigger)
            .child(panel)
            .into_any_element()
    }

    /// The Logs page's secondary actions, in the Page header's overflow menu.
    fn more_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity();
        Button::new("logs-more-actions")
            .ghost()
            .icon(IconName::Ellipsis)
            .tooltip("More actions")
            .accessibility_label("More actions")
            // The trigger is the last control on the bar, so the menu grows leftwards.
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let open = page.clone();
                menu.min_w(px(ACTION_MENU_WIDTH))
                    .item(PopupMenuItem::new("Open folder").on_click(move |_, _, cx| {
                        open.update(cx, |this, _| this.open_folder());
                    }))
            })
            .into_any_element()
    }

    fn level_toggles(&self, cx: &mut Context<Self>) -> ButtonGroup {
        let page = cx.entity();
        let mut group = ButtonGroup::new("log-levels")
            .multiple(true)
            .w_full()
            .bg(cx.theme().muted)
            .rounded(cx.theme().radius);
        for level in [LogLevel::Error, LogLevel::Warn, LogLevel::Info] {
            let index = level.index();
            let page = page.clone();
            group = group.child(
                Button::new(format!("log-level-{index}"))
                    .label(level.label())
                    .ghost()
                    .flex_1()
                    // Equal shares are narrower than a default button; trim the sides, not the text.
                    .min_w_0()
                    .px_0p5()
                    .selected(self.levels[index])
                    .on_click(move |_, _, cx| {
                        page.update(cx, |this, cx| {
                            this.levels[index] = !this.levels[index];
                            this.refilter();
                            cx.notify();
                        });
                    }),
            );
        }
        group
    }

    fn source_picker(&self) -> impl IntoElement {
        div().id("log-sources").test_support().w_full().h_8().child(
            Combobox::new(&self.source_picker)
                .placeholder("All sources")
                .cleanable(true)
                .w_full(),
        )
    }

    fn log_row(&self, index: usize, cx: &App) -> Option<AnyElement> {
        let entry = self.entries.get(*self.visible.get(index)?)?;
        let level_color = match entry.level {
            LogLevel::Error => cx.theme().danger,
            LogLevel::Warn => cx.theme().warning,
            LogLevel::Info => cx.theme().muted_foreground,
        };
        let time = chrono::Local
            .timestamp_millis_opt(entry.time)
            .single()
            .map(|time| time.format("%m-%d %H:%M:%S").to_string())
            .unwrap_or_else(|| entry.time.to_string());

        let mut message = entry.message.clone();
        if let Some(project) = &entry.project {
            message.push_str(&format!("  \u{00b7}  project {project}"));
        }
        if let Some(model) = &entry.model {
            message.push_str(&format!("  \u{00b7}  {model}"));
        }

        Some(
            div()
                .flex()
                .items_center()
                .gap_3()
                .w_full()
                .h(px(LOG_ROW_HEIGHT))
                .px_4()
                .border_b_1()
                .border_color(cx.theme().border)
                .text_sm()
                .child(
                    Label::new(time)
                        .w(px(120.))
                        .font_family(STATUS_FONT)
                        .text_color(cx.theme().muted_foreground)
                        .whitespace_nowrap(),
                )
                .child(
                    Label::new(entry.level.label())
                        .w(px(44.))
                        .text_color(level_color),
                )
                .child(
                    Label::new(entry.source.label())
                        .w(px(72.))
                        .text_color(cx.theme().muted_foreground)
                        .whitespace_nowrap(),
                )
                .child(
                    Label::new(message)
                        .flex_1()
                        .min_w(px(0.))
                        .whitespace_nowrap()
                        .overflow_hidden(),
                )
                .into_any_element(),
        )
    }

    #[cfg(test)]
    pub fn set_dir(&mut self, dir: PathBuf) {
        self.dir = dir;
    }

    #[cfg(test)]
    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    #[cfg(test)]
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    #[cfg(test)]
    pub fn set_entries(&mut self, entries: Vec<LogEntry>, cx: &mut Context<Self>) {
        self.entries = entries;
        self.refilter();
        cx.notify();
    }

    #[cfg(test)]
    pub fn scroll_handle(&self) -> VirtualListScrollHandle {
        self.scroll.clone()
    }
}

impl Render for LogsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = if self.visible.len() == self.entries.len() {
            format!("{} entries", self.entries.len())
        } else {
            format!("{} of {} entries", self.visible.len(), self.entries.len())
        };

        let header = page_header(cx)
            .id("logs-header")
            .child(page_identity(cx, "Logs", Some(count)))
            .child(page_search(
                Input::new(&self.search)
                    .id("logs-search")
                    .bg(cx.theme().muted)
                    .prefix(Icon::new(IconName::Search).text_color(cx.theme().muted_foreground)),
            ))
            .child(page_controls([self.filters(cx), self.more_actions(cx)]));

        let body = if self.loading {
            Self::empty_state(cx, "Loading log\u{2026}")
        } else if self.visible.is_empty() {
            let empty = if self.entries.is_empty() {
                "No log entries yet."
            } else {
                "No entries match these filters."
            };
            Self::empty_state(cx, empty)
        } else {
            let sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
                (0..self.visible.len())
                    .map(|_| size(px(0.), px(LOG_ROW_HEIGHT)))
                    .collect(),
            );
            let list = v_virtual_list(
                cx.entity(),
                "logs-list",
                sizes,
                move |this, range, _, cx| range.filter_map(|ix| this.log_row(ix, cx)).collect(),
            )
            .track_scroll(&self.scroll);
            div()
                .relative()
                .flex_1()
                .min_h(px(0.))
                .child(list)
                .child(
                    Scrollbar::vertical(&self.scroll)
                        .id("logs-scrollbar")
                        .viewport_from_layout(),
                )
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .font_weight(BODY_WEIGHT)
            .overflow_hidden()
            .track_focus(&self.focus)
            .child(header)
            .when_some(self.error.clone(), |this, error| {
                this.child(page_error(cx, error))
            })
            .child(body)
            .into_any_element()
    }
}
