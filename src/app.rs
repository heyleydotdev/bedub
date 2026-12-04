use std::{path::PathBuf, time::Duration};

use gpui_kit::component::{
    button::{Button, ButtonGroup, ButtonVariants as _},
    dialog::DialogFooter,
    form::{Field, Form},
    input::{
        Copy as CopyAction, Cut as CutAction, Input, InputEvent, InputState, Paste as PasteAction,
        Redo as RedoAction, SelectAll as SelectAllAction, Textarea, TextareaState,
        Undo as UndoAction,
    },
    label::Label,
    menu::{AppMenuBar, ContextMenuExt as _, PopupMenuItem},
    progress::Progress,
    tag::Tag,
    ActiveTheme as _, Disableable as _, GlobalState, Icon, IconName, Selectable as _, TitleBar,
    WindowExt as _,
};
use gpui_kit::{prelude::*, *};

use crate::{
    models::{self, Download, DownloadState},
    project::{now_millis, untitled_name, visible_projects, Project, Sort, Store},
    script,
};

/// Narrowest a Project card may get; the grid only adds a column once it fits.
const CARD_MIN_WIDTH: f32 = 230.;
/// Past this many columns the cards widen instead, so wide windows do not turn them into slivers.
const GRID_MAX_COLS: u16 = 6;
/// The grid's `gap_4`, in px; column math runs before layout applies the class.
const GRID_GAP: f32 = 16.;
/// The Browser's `p_6` on both sides, in px (24 each); move with the root padding.
const GRID_PADDING: f32 = 48.;
const DIALOG_WIDTH: f32 = 500.;
/// The dialog surface's inner padding; the footer band bleeds by this much to reach its edges.
const DIALOG_PADDING: f32 = 16.;
/// Fixed slot for a Model card's actions, so changing buttons never move the tags.
/// shortcut: fits the widest state (Downloaded plus Delete, ~191px); widen it if the actions grow.
const MODEL_ACTIONS_WIDTH: f32 = 200.;
/// Fixed slot for the download status text, so ticking numbers never resize the bar.
/// shortcut: fits today's longest readout, "951 MB of 952 MB \u{00b7} 80 MB/s \u{00b7} 1s left"
/// (~284px at `text_sm`); widen it if the copy grows.
const DOWNLOAD_STATUS_WIDTH: f32 = 320.;
/// The download status readout mixes numbers with labels, so its digits must be tabular;
/// Geist Mono is loaded in `main.rs`. No other text uses it.
const STATUS_FONT: &str = "Geist Mono";
/// Heading text: 15px at the theme's base size, a touch over normal.
const HEADING_WEIGHT: FontWeight = FontWeight(530.);
/// Everything that is not a heading; inherited from each view root.
const BODY_WEIGHT: FontWeight = FontWeight(440.);
/// How long typing must pause before the Script is written.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);

actions!(bedub, [NextField, CloseProject, Exit, About, Models]);

pub const APP_NAME: &str = "Bedub";
const ABOUT_DESCRIPTION: &str =
    "Desktop app for producing TTS audio from written material, using AI voice models.";
const MODELS_DESCRIPTION: &str = "Sinhala voice models by Dialog Axiata and the University of \
    Moratuwa, downloaded from Hugging Face.";

/// Close Project disables while no Project is open.
fn app_menus(has_project: bool) -> Vec<Menu> {
    vec![
        Menu::new("File").items([
            MenuItem::action("Models", Models),
            MenuItem::separator(),
            MenuItem::action("Close Project", CloseProject).disabled(!has_project),
            MenuItem::separator(),
            MenuItem::action("Exit", Exit),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", UndoAction),
            MenuItem::action("Redo", RedoAction),
            MenuItem::separator(),
            MenuItem::action("Cut", CutAction),
            MenuItem::action("Copy", CopyAction),
            MenuItem::action("Paste", PasteAction),
            MenuItem::separator(),
            MenuItem::action("Select All", SelectAllAction),
        ]),
        Menu::new("Help").items([MenuItem::action(format!("About {APP_NAME}"), About)]),
    ]
}

/// Replaces the stored menus; the menu bar renders from that store.
fn install_app_menus(has_project: bool, cx: &mut App) {
    GlobalState::global_mut(cx).set_app_menus(
        app_menus(has_project)
            .into_iter()
            .map(Menu::owned)
            .collect(),
    );
}

/// Pins content to the end of a fixed-width slot, so a card's other children never move
/// when the content's own width changes between states.
fn fixed_slot(width: f32, child: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_end()
        .w(px(width))
        .child(child)
}

pub struct BedubApp {
    store: Store,
    projects: Vec<Project>,
    sort: Sort,
    search: Entity<InputState>,
    open: Option<Project>,
    models_open: bool,
    downloads: Vec<Download>,
    downloads_ticking: bool,
    script: Entity<TextareaState>,
    menu_bar: Entity<AppMenuBar>,
    save_generation: u64,
    error: Option<String>,
    _search_sub: Subscription,
    _script_sub: Subscription,
}

impl BedubApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = Store::new();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search\u{2026}"));
        let search_sub = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });

        let script = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("Type the first line, Enter for the next")
        });
        let script_sub = cx.subscribe(&script, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.schedule_save(cx);
                cx.notify();
            }
        });

        let this = cx.entity().downgrade();
        let window_close = this.clone();
        window.on_window_should_close(cx, move |_, cx| {
            window_close
                .update(cx, |this, cx| this.save_script(cx))
                .unwrap_or(true)
        });

        // Global so Ctrl+W works with nothing focused, not only inside the Editor.
        let close = this.clone();
        App::on_action(cx, move |_: &CloseProject, cx| {
            let _ = close.update(cx, |this, cx| this.close_project(cx));
        });
        let exit = this.clone();
        App::on_action(cx, move |_: &Exit, cx| {
            let _ = exit.update(cx, |this, cx| this.exit_app(cx));
        });

        install_app_menus(false, cx);
        let menu_bar = AppMenuBar::new(cx);

        Self {
            projects: store.list(),
            store,
            sort: Sort::Modified,
            search,
            open: None,
            models_open: false,
            downloads: vec![Download::default(); models::CATALOGUE.len()],
            downloads_ticking: false,
            script,
            menu_bar,
            save_generation: 0,
            error: None,
            _search_sub: search_sub,
            _script_sub: script_sub,
        }
    }

    fn reload(&mut self) {
        self.projects = self.store.list();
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
                .child(view.clone())
                .footer(actions.clone())
        });
    }

    /// Creates the Project and lists it; an error stays with the dialog.
    fn create_project(&mut self, name: &str, location: &str) -> Result<(), String> {
        self.store.create(name, &PathBuf::from(location.trim()))?;
        self.error = None;
        self.reload();
        Ok(())
    }

    fn open_project(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.store.touch(id) {
            Ok(project) => {
                let text = script::join_lines(&project.script);
                self.script
                    .update(cx, |state, cx| state.set_value(text, window, cx));
                self.open = Some(project);
                self.error = None;
                self.refresh_menus(cx);
                cx.notify();
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn back_to_browser(&mut self, cx: &mut Context<Self>) {
        if !self.save_script(cx) {
            cx.notify();
            return;
        }
        self.open = None;
        self.refresh_menus(cx);
        self.reload();
        cx.notify();
    }

    fn refresh_menus(&self, cx: &mut Context<Self>) {
        install_app_menus(self.open.is_some(), cx);
        self.menu_bar.update(cx, |bar, cx| bar.reload(cx));
    }

    fn close_project(&mut self, cx: &mut Context<Self>) {
        if self.open.is_some() {
            self.back_to_browser(cx);
        }
    }

    /// Models sits above the Browser and Editor; opening it saves the Script and keeps the
    /// Project open, so Back returns to the Editor.
    fn open_models(&mut self, cx: &mut Context<Self>) {
        if !self.save_script(cx) {
            cx.notify();
            return;
        }
        self.models_open = true;
        cx.notify();
    }

    fn close_models(&mut self, cx: &mut Context<Self>) {
        self.models_open = false;
        cx.notify();
    }

    fn start_download(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(download) = self.downloads.get_mut(index) {
            download.start();
        }
        self.pump_downloads(cx);
        cx.notify();
    }

    fn pause_download(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(download) = self.downloads.get_mut(index) {
            download.pause();
        }
        cx.notify();
    }

    fn resume_download(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(download) = self.downloads.get_mut(index) {
            download.resume();
        }
        self.pump_downloads(cx);
        cx.notify();
    }

    fn retry_download(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(download) = self.downloads.get_mut(index) {
            download.retry();
        }
        self.pump_downloads(cx);
        cx.notify();
    }

    fn cancel_download(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(download) = self.downloads.get_mut(index) {
            download.cancel();
        }
        cx.notify();
    }

    /// One timer drives every running download, and stops when none is left.
    fn pump_downloads(&mut self, cx: &mut Context<Self>) {
        if self.downloads_ticking {
            return;
        }
        self.downloads_ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(models::TICK).await;
            let running = this
                .update(cx, |this, cx| {
                    let running = this.advance_downloads();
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

    fn advance_downloads(&mut self) -> bool {
        let mut running = false;
        for (download, model) in self.downloads.iter_mut().zip(models::CATALOGUE.iter()) {
            if download.state == DownloadState::Downloading {
                download.tick(model.bytes);
            }
            running |= download.state == DownloadState::Downloading;
        }
        running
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
            models::format_mb(model.bytes)
        );
        let app = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let app = app.clone();
            alert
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
                                        app.update(cx, |this, cx| this.cancel_download(index, cx));
                                }),
                        ),
                )
        });
    }

    fn exit_app(&mut self, cx: &mut Context<Self>) {
        if self.save_script(cx) {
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
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .font_weight(BODY_WEIGHT)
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

    /// Each keystroke supersedes the previous wait, so a save only runs once typing pauses.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.save_generation += 1;
        let generation = self.save_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| {
                if this.save_generation == generation {
                    this.save_script(cx);
                }
            });
        })
        .detach();
    }

    /// Script lines are trimmed on the way out, not while typing.
    /// Returns whether the Script made it to disk, so Exit can refuse to quit.
    fn save_script(&mut self, cx: &mut Context<Self>) -> bool {
        // an immediate save (Back, close) supersedes any debounced one still waiting
        self.save_generation += 1;
        let Some(project) = self.open.clone() else {
            return true;
        };
        let text = self.script.read(cx).value().to_string();
        let lines = script::parse_lines(&text);
        match self.store.save_script(&project.id, &lines) {
            Ok(saved) => {
                self.open = Some(saved);
                self.reload();
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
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
        match self.store.delete(id) {
            Ok(()) => self.error = None,
            Err(e) => self.error = Some(e),
        }
        self.reload();
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.blur_search(window, cx);
        }
    }

    /// Escape leaves the Models page; dialogs render outside this tree and handle their own.
    fn on_root_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.models_open && event.keystroke.key == "escape" {
            self.close_models(cx);
        }
    }

    fn on_models(&mut self, _: &Models, _: &mut Window, cx: &mut Context<Self>) {
        self.open_models(cx);
    }

    fn on_about(&mut self, _: &About, window: &mut Window, cx: &mut Context<Self>) {
        // The menu bar gives focus back to the field it took it from while
        // dismissing; wait for that, then open so the dialog keeps focus.
        let app = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let _ = app.update(cx, |this, cx| this.open_about(window, cx));
        });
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
        let cols = grid_cols(width);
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

        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Label::new("Projects")
                    .text_base()
                    .font_weight(HEADING_WEIGHT),
            )
            .child(
                Label::new(format!("{}", self.projects.len()))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(div().flex_1())
            .child(
                div()
                    .w(px(240.))
                    // The dialog overlays the Browser, so only blur our own field.
                    .on_mouse_down_out(
                        cx.listener(|this, _, window, cx| this.blur_search(window, cx)),
                    )
                    .child(Input::new(&self.search).bg(cx.theme().muted).prefix(
                        Icon::new(IconName::Search).text_color(cx.theme().muted_foreground),
                    )),
            )
            .child(self.sort_group(cx))
            .child(create);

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
            .flex_1()
            .h_full()
            .gap_4()
            .p_6()
            .font_weight(BODY_WEIGHT)
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key))
            .child(header)
            .when_some(self.error.clone(), |this, error| {
                this.child(Label::new(error).text_sm().text_color(cx.theme().danger))
            })
            .child(div().id("grid").flex_1().overflow_y_scroll().child(grid))
            .into_any_element()
    }

    fn models_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let back_app = cx.entity();
        let back = Button::new("models-back")
            .ghost()
            .icon(IconName::ArrowLeft)
            .label("Back")
            .on_click(move |_, _, cx| {
                back_app.update(cx, |this, cx| this.close_models(cx));
            });

        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .child(back)
            .child(Label::new("Models").text_base().font_weight(HEADING_WEIGHT))
            .child(
                Label::new(models::CATALOGUE.len().to_string())
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(div().flex_1());

        let mut list = div().flex().flex_col().gap_3();
        for (index, model) in models::CATALOGUE.iter().enumerate() {
            list = list.child(self.model_row(index, model, cx));
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .gap_4()
            .p_6()
            .font_weight(BODY_WEIGHT)
            .overflow_hidden()
            .child(header)
            .child(
                Label::new(MODELS_DESCRIPTION)
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .id("models-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(list),
            )
            .into_any_element()
    }

    fn model_row(&self, index: usize, model: &models::Model, cx: &mut Context<Self>) -> AnyElement {
        let download = self.downloads[index];
        let tags = div()
            .flex()
            .items_center()
            .gap_1()
            .child(tag(if model.voice.female { "Female" } else { "Male" }))
            .child(tag("Sinhala"))
            .child(tag("VITS \u{00b7} 22 kHz"))
            .child(tag("MPL-2.0"));

        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(cx.theme().radius)
            .bg(cx.theme().muted)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_1()
                            .child(
                                Label::new(model.voice.name)
                                    .text_base()
                                    .font_weight(HEADING_WEIGHT),
                            )
                            .child(
                                Label::new(model.repo)
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .whitespace_nowrap()
                                    .overflow_hidden(),
                            ),
                    )
                    .child(tags)
                    .child(fixed_slot(
                        MODEL_ACTIONS_WIDTH,
                        self.model_actions(index, cx),
                    )),
            )
            .child(self.download_status(index, model, download, cx))
            .into_any_element()
    }

    fn download_status(
        &self,
        index: usize,
        model: &models::Model,
        download: Download,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let failed = download.state == DownloadState::Failed;
        let text = download.status_text(model.bytes);
        let mut bar = Progress::new(ElementId::Name(format!("progress-{index}").into()))
            .value(download.percent(model.bytes));
        if failed {
            bar = bar.color(cx.theme().danger);
        }

        div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().flex_1().min_w(px(0.)).child(bar))
            .child(fixed_slot(
                DOWNLOAD_STATUS_WIDTH,
                Label::new(text)
                    .text_sm()
                    .font_family(STATUS_FONT)
                    .text_color(if failed {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .whitespace_nowrap(),
            ))
            .into_any_element()
    }

    fn model_actions(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.entity();
        let id = |suffix: &str| ElementId::Name(format!("{suffix}-{index}").into());
        let mut actions = div().flex().items_center().gap_2();

        match self.downloads[index].state {
            DownloadState::NotDownloaded => {
                let app = app.clone();
                actions = actions.child(
                    Button::new(id("download"))
                        .primary()
                        .icon(IconName::ArrowDown)
                        .label("Download")
                        .on_click(move |_, _, cx| {
                            app.update(cx, |this, cx| this.start_download(index, cx));
                        }),
                );
            }
            DownloadState::Downloading => {
                let pause_app = app.clone();
                let cancel_app = app.clone();
                actions = actions
                    .child(
                        Button::new(id("pause"))
                            .ghost()
                            .icon(IconName::Pause)
                            .label("Pause")
                            .on_click(move |_, _, cx| {
                                pause_app.update(cx, |this, cx| this.pause_download(index, cx));
                            }),
                    )
                    .child(Button::new(id("cancel")).ghost().label("Cancel").on_click(
                        move |_, _, cx| {
                            cancel_app.update(cx, |this, cx| this.cancel_download(index, cx));
                        },
                    ));
            }
            DownloadState::Paused => {
                let resume_app = app.clone();
                let cancel_app = app.clone();
                actions = actions
                    .child(
                        Button::new(id("resume"))
                            .primary()
                            .icon(IconName::Play)
                            .label("Resume")
                            .on_click(move |_, _, cx| {
                                resume_app.update(cx, |this, cx| this.resume_download(index, cx));
                            }),
                    )
                    .child(
                        Button::new(id("cancel-paused"))
                            .ghost()
                            .label("Cancel")
                            .on_click(move |_, _, cx| {
                                cancel_app.update(cx, |this, cx| this.cancel_download(index, cx));
                            }),
                    );
            }
            DownloadState::Downloaded => {
                let delete_app = app.clone();
                actions = actions
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(Icon::new(IconName::CircleCheck))
                            .child(
                                Label::new("Downloaded")
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground),
                            ),
                    )
                    .child(
                        Button::new(id("delete"))
                            .ghost()
                            .icon(IconName::Delete)
                            .label("Delete")
                            .on_click(move |_, window, cx| {
                                delete_app.update(cx, |this, cx| {
                                    this.open_delete_model_dialog(index, window, cx)
                                });
                            }),
                    );
            }
            DownloadState::Failed => {
                let retry_app = app.clone();
                let cancel_app = app.clone();
                actions = actions
                    .child(
                        Button::new(id("retry"))
                            .primary()
                            .icon(IconName::RefreshCw)
                            .label("Retry")
                            .on_click(move |_, _, cx| {
                                retry_app.update(cx, |this, cx| this.retry_download(index, cx));
                            }),
                    )
                    .child(
                        Button::new(id("cancel-failed"))
                            .ghost()
                            .label("Cancel")
                            .on_click(move |_, _, cx| {
                                cancel_app.update(cx, |this, cx| this.cancel_download(index, cx));
                            }),
                    );
            }
        }

        actions.into_any_element()
    }

    fn editor_view(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .font_weight(BODY_WEIGHT)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(48.))
                    .px_4()
                    .bg(cx.theme().title_bar)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Label::new(project.name.clone())
                            .text_base()
                            .font_weight(HEADING_WEIGHT),
                    )
                    .child(div().flex_1())
                    .when_some(self.error.clone(), |this, error| {
                        this.child(Label::new(error).text_sm().text_color(cx.theme().danger))
                    }),
            )
            .child(
                div().flex_1().min_h(px(0.)).p_6().child(
                    Textarea::new(&self.script)
                        .appearance(false)
                        .bordered(false)
                        .h(relative(1.0)),
                ),
            )
            .into_any_element()
    }
}

impl Render for BedubApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = if self.models_open {
            self.models_page(cx)
        } else if let Some(project) = self.open.clone() {
            self.editor_view(&project, cx)
        } else {
            self.browser(window, cx)
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .on_action(cx.listener(Self::on_about))
            .on_action(cx.listener(Self::on_models))
            .on_key_down(cx.listener(Self::on_root_key))
            .child(
                TitleBar::new()
                    .bg(cx.theme().secondary)
                    .border_color(cx.theme().border)
                    // On Linux the kit close button removes the window directly,
                    // bypassing the should-close save that native decorations run.
                    .on_close_window(cx.listener(|this, _, window, cx| {
                        if this.save_script(cx) {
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
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .child(self.menu_bar.clone()),
                    ),
            )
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
fn dialog_footer(cx: &App) -> DialogFooter {
    // shortcut: the kit fixes the surface padding at 16px, upgrade if it becomes theme-driven
    DialogFooter::new()
        .mx(px(-DIALOG_PADDING))
        .bg(cx.theme().secondary)
        .font_weight(BODY_WEIGHT)
        .px_4()
        .py_3()
}

/// A small outline chip: gender, language, format, size or licence.
fn tag(text: impl Into<SharedString>) -> Tag {
    Tag::secondary().outline().child(Label::new(text))
}

/// How many equal-width columns fit a viewport, capped so cards keep growing.
fn grid_cols(viewport_width: f32) -> u16 {
    (((viewport_width - GRID_PADDING + GRID_GAP) / (CARD_MIN_WIDTH + GRID_GAP)).floor() as u16)
        .clamp(1, GRID_MAX_COLS)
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
mod tests {
    use super::{app_menus, grid_cols, MenuItem};

    fn menu_labels(menu: &str, has_project: bool) -> Vec<String> {
        let menus = app_menus(has_project);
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

    #[test]
    fn edit_offers_text_actions_in_groups() {
        assert_eq!(
            menu_labels("Edit", false),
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
    fn help_offers_about_bedub() {
        assert_eq!(menu_labels("Help", false), ["About Bedub"]);
    }

    #[test]
    fn file_offers_models_then_the_project_then_exit() {
        assert_eq!(
            menu_labels("File", false),
            ["Models", "-", "Close Project", "-", "Exit"]
        );
    }

    #[test]
    fn models_is_enabled_with_or_without_a_project() {
        let disabled = |has_project, item| {
            app_menus(has_project)
                .into_iter()
                .find(|menu| menu.name.as_ref() == "File")
                .and_then(|menu| {
                    menu.items.into_iter().find_map(|entry| match entry {
                        MenuItem::Action { name, disabled, .. } if name.as_ref() == item => {
                            Some(disabled)
                        }
                        _ => None,
                    })
                })
                .expect("a File menu item")
        };

        assert!(!disabled(false, "Models"));
        assert!(!disabled(true, "Models"));
    }

    #[test]
    fn close_project_is_disabled_until_a_project_opens() {
        let disabled = |has_project| {
            app_menus(has_project)
                .into_iter()
                .find(|menu| menu.name.as_ref() == "File")
                .and_then(|menu| {
                    menu.items.into_iter().find_map(|item| match item {
                        MenuItem::Action { name, disabled, .. }
                            if name.as_ref() == "Close Project" =>
                        {
                            Some(disabled)
                        }
                        _ => None,
                    })
                })
                .expect("a Close Project item")
        };

        assert!(disabled(false));
        assert!(!disabled(true));
    }

    #[test]
    fn grid_counts_columns_to_the_cap() {
        assert_eq!(grid_cols(320.), 1);
        assert_eq!(grid_cols(1024.), 4);
        assert_eq!(grid_cols(1600.), 6);
        assert_eq!(grid_cols(2560.), 6);
    }
}
