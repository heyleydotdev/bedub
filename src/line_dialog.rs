//! The Line dialog: edit one Script line, play its rendered audio and list its details.

use std::time::Duration;

use gpui_kit::{
    component::{
        button::{Button, ButtonVariants as _},
        input::{InputEditsEvent, InputEvent, Textarea, TextareaState},
        label::Label,
        menu::{DropdownMenu as _, PopupMenuItem},
        slider::{SliderEvent, SliderState, SliderValue},
        ActiveTheme as _, Disableable as _, WindowExt as _,
    },
    prelude::*,
    *,
};

use crate::{
    app::{
        dialog_footer, info_row, input_mode_toggle, BedubApp, SubmitLine, BODY_WEIGHT,
        DIALOG_PADDING, SINHALA_FONT, TIME_COLUMN_WIDTH, VOICE_COLUMN_WIDTH,
    },
    player::{player_box, LinePlayer},
    script::{self, ScriptLine},
    time_input::{TimeEdited, TimeInput, TimeInputState},
};

/// The Line dialog body.
pub struct LineDialog {
    app: WeakEntity<BedubApp>,
    player: Entity<LinePlayer>,
    index: usize,
    text: Entity<TextareaState>,
    typing: crate::transliterate::LatinTyping,
    start: Entity<TimeInputState>,
    end: Entity<TimeInputState>,
    voice: Option<String>,
    error: Option<String>,
    slider: Entity<SliderState>,
    /// A seek made before playback starts in this dialog.
    pre_play_position: Duration,
    /// Whether the shared player was last seen on this line, so its end resets the slider.
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl LineDialog {
    pub fn new(
        app: WeakEntity<BedubApp>,
        player: Entity<LinePlayer>,
        index: usize,
        line: &ScriptLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let start = cx.new(|cx| TimeInputState::new(window, cx));
        let end = cx.new(|cx| TimeInputState::new(window, cx));
        let (start_ms, end_ms) = script::editable_times(line);
        start.update(cx, |state, cx| state.set_ms(start_ms, cx));
        end.update(cx, |state, cx| state.set_ms(end_ms, cx));
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Type the line")
                .rows(3)
                .submit_on_enter(true)
        });
        text.update(cx, |state, cx| {
            state.set_value(line.text.clone(), window, cx)
        });
        let active_on_line = player.read(cx).active_line() == Some(index);
        let progress = player.read(cx).progress_for_line(index);
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(0.1)
                .default_value(progress * 100.0)
        });

        let mut subscriptions = Vec::new();
        for field in [&start, &end] {
            subscriptions.push(
                cx.subscribe_in(field, window, |this, _, _: &TimeEdited, _, cx| {
                    this.error = None;
                    cx.notify();
                }),
            );
        }
        subscriptions.push(cx.subscribe_in(
            &text,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { shift: false, .. } => this.submit(window, cx),
                InputEvent::Blur => this.typing.reset(),
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &text,
            window,
            |this, text, event: &InputEditsEvent, window, cx| {
                let enabled = this
                    .app
                    .read_with(cx, |app, _| !app.render_active() && app.sinhala_input())
                    .unwrap_or(false);
                if !enabled {
                    this.typing.reset();
                    return;
                }
                let Some(replacement) = this.typing.on_edits(event.edits()) else {
                    return;
                };
                let epoch = this.typing.epoch();
                let text = text.clone();
                cx.defer_in(window, move |this, window, cx| {
                    if this.typing.epoch() != epoch {
                        return;
                    }
                    this.typing.applied();
                    text.update(cx, |state, cx| {
                        state.set_selected_range(replacement.range, cx);
                        state.replace(replacement.text, window, cx);
                    });
                });
            },
        ));
        subscriptions.push(cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
            this.on_slider(event, cx)
        }));
        subscriptions.push(cx.observe_in(&player, window, |this, player, window, cx| {
            this.on_player_changed(&player, window, cx)
        }));

        Self {
            app,
            player,
            index,
            text,
            typing: crate::transliterate::LatinTyping::default(),
            start,
            end,
            voice: line.voice.clone(),
            error: None,
            slider,
            pre_play_position: Duration::ZERO,
            was_active: active_on_line,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.read(cx).focus_handle(cx)
    }

    #[cfg(test)]
    pub(crate) fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.typing.reset();
        self.text
            .update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    fn toggle_input_mode(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        app.update(cx, |app, cx| {
            let enabled = !app.sinhala_input();
            app.set_sinhala_input(enabled, cx);
        });
        self.typing.reset();
        cx.notify();
    }

    /// Stops playback and drops the app's handle to this dialog.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.typing.reset();
        self.player.update(cx, |player, cx| player.stop(cx));
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |app, _| app.clear_line_dialog());
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snapshot = self
            .app
            .read_with(cx, |app, _| app.line_dialog_snapshot(self.index))
            .ok()
            .flatten();
        if snapshot.as_ref().is_some_and(|snapshot| snapshot.read_only) {
            return;
        }
        let start = self.start.read(cx).ms();
        let end = self.end.read(cx).ms();
        let text = self.text.read(cx).value().to_string();
        let line = match script::line_from_fields(start, end, &text, self.voice.clone()) {
            Ok(line) => line,
            Err(message) => {
                self.error = Some(message);
                cx.notify();
                return;
            }
        };
        let Some(app) = self.app.upgrade() else {
            self.error = Some("The app is no longer open.".to_owned());
            cx.notify();
            return;
        };
        let result = app.update(cx, |app, cx| {
            app.update_line_from_dialog(self.index, line, cx)
        });
        match result {
            Ok(()) => {
                self.dismiss(cx);
                window.close_dialog(cx);
            }
            Err(cause) => {
                self.error = Some(cause);
                cx.notify();
            }
        }
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self
            .app
            .read_with(cx, |app, _| app.line_dialog_snapshot(self.index))
            .ok()
            .flatten()
        else {
            return;
        };
        if snapshot.pending {
            return;
        }
        let Some(audio) = snapshot.audio else {
            return;
        };
        let start = self.pre_play_position;
        self.player.update(cx, |player, cx| {
            player.toggle_play_pause(self.index, audio.path, audio.duration, start, cx);
        });
        self.was_active = true;
        cx.notify();
    }

    fn on_slider(&mut self, event: &SliderEvent, cx: &mut Context<Self>) {
        let SliderValue::Single(percent) = (match event {
            SliderEvent::Change(value) | SliderEvent::Release(value) => *value,
        }) else {
            return;
        };
        let Some(duration) = self
            .app
            .read_with(cx, |app, _| {
                app.line_dialog_snapshot(self.index)
                    .and_then(|snapshot| snapshot.audio.map(|audio| audio.duration))
            })
            .ok()
            .flatten()
        else {
            return;
        };
        let percent = (percent / 100.0).clamp(0.0, 1.0);
        let position = Duration::from_secs_f64(duration.as_secs_f64() * percent as f64);
        let active = self.player.read(cx).active_line() == Some(self.index);
        match event {
            SliderEvent::Change(_) => {
                if active {
                    self.player.update(cx, |player, cx| {
                        player.seek_preview(self.index, position, cx)
                    });
                } else {
                    self.pre_play_position = position;
                }
            }
            SliderEvent::Release(_) => {
                if active {
                    self.player.update(cx, |player, cx| {
                        player.seek_release(self.index, position, cx)
                    });
                } else {
                    self.pre_play_position = position;
                }
            }
        }
        cx.notify();
    }

    fn on_player_changed(
        &mut self,
        player: &Entity<LinePlayer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let player = player.read(cx);
        let active = player.active_line() == Some(self.index);
        if active {
            self.was_active = true;
            let progress = player.progress_for_line(self.index);
            self.slider.update(cx, |state, cx| {
                state.set_value(progress * 100.0, window, cx)
            });
        } else if self.was_active {
            self.was_active = false;
            self.pre_play_position = Duration::ZERO;
            self.slider
                .update(cx, |state, cx| state.set_value(0.0, window, cx));
        }
        cx.notify();
    }

    fn editor(
        &self,
        snapshot: &crate::app::LineDialogSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let read_only = snapshot.read_only;
        let app = self.app.clone();
        let (mode_label, mode_tooltip, mode_accessibility) = input_mode_toggle(
            self.app
                .read_with(cx, |app, _| app.sinhala_input())
                .unwrap_or(true),
        );
        let voice = self.voice.clone().unwrap_or_else(|| "None".to_owned());
        let text = self.text.read(cx);
        let start = self.start.read(cx).ms();
        let end = self.end.read(cx).ms();
        let empty = text.value().trim().is_empty();
        let estimate = script::estimate_ms(&text.value());
        let warning = (end > start && !empty && estimate > end - start)
            .then(|| {
                format!(
                    "Needs about {:.1} s \u{2014} the line has {:.1} s.",
                    estimate as f64 / 1_000.0,
                    (end - start) as f64 / 1_000.0
                )
            })
            .filter(|_| self.error.is_none());
        let message = self.error.clone().or(warning);
        let menu_view = cx.entity();
        let menu_app = app.clone();

        let editor = div()
            .id("line-dialog-editor")
            .flex()
            .flex_col()
            .w_full()
            .bg(cx.theme().muted)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius)
            .child(
                Textarea::new(&self.text)
                    .aria_label("Text")
                    .appearance(false)
                    .bordered(false)
                    .w_full()
                    .font_family(SINHALA_FONT)
                    .disabled(read_only),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .pb_2()
                    .child(
                        div().w(px(TIME_COLUMN_WIDTH)).flex_none().child(
                            TimeInput::new(&self.start, "line-dialog-start", "Start")
                                .disabled(read_only),
                        ),
                    )
                    .child(div().w(px(TIME_COLUMN_WIDTH)).flex_none().child(
                        TimeInput::new(&self.end, "line-dialog-end", "End").disabled(read_only),
                    ))
                    .child(
                        div().w(px(VOICE_COLUMN_WIDTH)).flex_none().child(
                            Button::new("line-dialog-voice")
                                .label(voice)
                                .w_full()
                                .justify_start()
                                .dropdown_caret(true)
                                .tooltip("Voice")
                                .accessibility_label("Voice")
                                .disabled(read_only)
                                .dropdown_menu_with_anchor(
                                    Anchor::BottomLeft,
                                    move |menu, _, cx| {
                                        let names = menu_app
                                            .read_with(cx, |app, _| app.downloaded_voice_names())
                                            .unwrap_or_default();
                                        let mut menu = menu.min_w(px(VOICE_COLUMN_WIDTH));
                                        if names.is_empty() {
                                            return menu.item(
                                                PopupMenuItem::new("No downloaded voices")
                                                    .disabled(true),
                                            );
                                        }
                                        for name in names {
                                            let chosen = name.to_owned();
                                            let view = menu_view.clone();
                                            menu = menu.item(PopupMenuItem::new(name).on_click(
                                                move |_, _, cx| {
                                                    view.update(cx, |this, cx| {
                                                        this.voice = Some(chosen.clone());
                                                        this.error = None;
                                                        cx.notify();
                                                    });
                                                },
                                            ));
                                        }
                                        menu
                                    },
                                ),
                        ),
                    )
                    .child(
                        Button::new("line-dialog-input-mode")
                            .compact()
                            .font_family(SINHALA_FONT)
                            .label(mode_label)
                            .tooltip(mode_tooltip)
                            .accessibility_label(mode_accessibility)
                            .disabled(read_only)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_input_mode(cx);
                                window.focus(&this.text.read(cx).focus_handle(cx), cx);
                            })),
                    )
                    .child(div().flex_1()),
            )
            .when_some(message, |this, message| {
                this.child(
                    div()
                        .px_2()
                        .pb_2()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(Label::new(message)),
                )
            });
        editor.into_any_element()
    }
}

impl Render for LineDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(snapshot) = self
            .app
            .read_with(cx, |app, _| app.line_dialog_snapshot(self.index))
            .ok()
            .flatten()
        else {
            return div().into_any_element();
        };
        let audio = snapshot.audio.as_ref();
        let active = audio.is_some() && !snapshot.pending;
        let player = self.player.read(cx);
        let active_line = player.active_line() == Some(self.index);
        let playing = active && active_line && player.is_playing();
        let position = if active_line {
            player.position()
        } else {
            self.pre_play_position
        };
        let duration = audio.map_or(Duration::ZERO, |audio| audio.duration);
        let peaks = audio.map_or(&[][..], |audio| audio.peaks.as_slice());
        let error = player.error().map(str::to_owned);
        let play_view = cx.entity();
        let on_play = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            play_view.update(cx, |this, cx| this.toggle_play(cx));
        };
        let player = player_box(
            "line-dialog-play",
            active,
            playing,
            position,
            duration,
            peaks,
            &self.slider,
            error.as_deref(),
            on_play,
            cx,
        );

        let details = div()
            .id("line-dialog-details")
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(info_row("Line", &snapshot.line, cx))
            .child(info_row("Start", &snapshot.start, cx))
            .child(info_row("End", &snapshot.end, cx))
            .child(info_row("Duration", &snapshot.duration, cx))
            .child(info_row("Needs", &snapshot.needs, cx))
            .child(info_row("Voice", &snapshot.voice, cx))
            .child(info_row("Render", &snapshot.render, cx))
            .child(info_row("Audio", &snapshot.audio_duration, cx))
            .child(info_row("File", &snapshot.file, cx));

        div()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .font_weight(BODY_WEIGHT)
            .on_action(cx.listener(|this, _: &SubmitLine, window, cx| this.submit(window, cx)))
            .child(
                div()
                    .id("line-dialog-body")
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w_full()
                    .max_h(px(480.))
                    .overflow_y_scroll()
                    .child(self.editor(&snapshot, cx))
                    .child(player)
                    .child(details),
            )
            .into_any_element()
    }
}

/// The Line dialog footer, kept as its own view so Update follows render locking.
pub struct LineDialogActions {
    view: Entity<LineDialog>,
    _view_sub: Subscription,
}

impl LineDialogActions {
    pub fn new(view: Entity<LineDialog>, cx: &mut Context<Self>) -> Self {
        let _view_sub = cx.observe(&view, |_, _, cx| cx.notify());
        Self { view, _view_sub }
    }
}

impl Render for LineDialogActions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.view.read(cx);
        let read_only = view
            .app
            .read_with(cx, |app, _| app.render_active())
            .unwrap_or(true);
        let cancel_view = self.view.clone();
        let update_view = self.view.clone();

        dialog_footer(cx).mb(px(-DIALOG_PADDING)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .child(Button::new("line-dialog-cancel").label("Cancel").on_click(
                    move |_, window, cx| {
                        cancel_view.update(cx, |view, cx| view.dismiss(cx));
                        window.close_dialog(cx);
                    },
                ))
                .child(
                    Button::new("line-dialog-update")
                        .primary()
                        .label("Update line")
                        .disabled(read_only)
                        .on_click(move |_, window, cx| {
                            update_view.update(cx, |view, cx| view.submit(window, cx));
                        }),
                ),
        )
    }
}
