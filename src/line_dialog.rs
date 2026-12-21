//! The Line dialog: edit one Script line and play its rendered audio.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    component::{
        alert::Alert,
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
        dialog_footer, input_mode_button, input_mode_toggle, render_line_button,
        voice_select_label, BedubApp, SubmitLine, BODY_WEIGHT, DIALOG_PADDING, SINHALA_FONT,
    },
    player::{self, player_box, player_key, ClipPlayer, PlayerView},
    script::{self, ScriptLine},
    time_input::{TimeEdited, TimeInput, TimeInputState},
};

const TEXT_MIN_HEIGHT: f32 = 96.;
const TEXT_MAX_HEIGHT: f32 = 400.;
const TEXT_RESIZE_HANDLE_HEIGHT: f32 = 8.;
const VOICE_TRAY_MIN_WIDTH: f32 = 160.;

/// Whether `message` is the End-after-Start refusal, which the alert area owns.
fn is_end_time_error(message: &str) -> bool {
    message == script::END_AFTER_START_ERROR
}

/// The smallest whole millisecond at least as long as `duration`.
fn ceiling_ms(duration: Duration) -> u64 {
    let ms = duration.as_millis() as u64;
    if duration > Duration::from_millis(ms) {
        ms + 1
    } else {
        ms
    }
}

#[derive(Clone, Copy)]
struct TextResizeDrag;

impl Render for TextResizeDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The Line dialog body.
pub struct LineDialog {
    app: WeakEntity<BedubApp>,
    player: Entity<ClipPlayer>,
    index: usize,
    /// The draft when the dialog opened, so an untouched legacy line is not rewritten.
    initial_text: String,
    initial_start_ms: u64,
    initial_end_ms: u64,
    initial_timed: bool,
    initial_voice: Option<String>,
    text: Entity<TextareaState>,
    text_height: f32,
    text_resize_start: Option<(f32, Pixels)>,
    typing: crate::transliterate::LatinTyping,
    start: Entity<TimeInputState>,
    end: Entity<TimeInputState>,
    voice: Option<String>,
    error: Option<String>,
    slider: Entity<SliderState>,
    /// The playhead a seek made before playback starts in this dialog sets.
    pre_play_start: Duration,
    /// Keyboard focus for the player panel's Space and Left/Right shortcuts.
    player_focus: FocusHandle,
    /// Focus for the footer's Save Changes button, so shortcuts work over it.
    footer_focus: FocusHandle,
    /// Whether the shared player was last seen on this line, so its end resets the slider.
    was_active: bool,
    /// Last measured width of the Voice selector, so its menu matches the input.
    voice_width: Rc<Cell<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl LineDialog {
    pub fn new(
        app: WeakEntity<BedubApp>,
        player: Entity<ClipPlayer>,
        index: usize,
        line: &ScriptLine,
        drag_speed: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let start = cx.new(|cx| TimeInputState::new(window, cx).with_drag_speed(drag_speed));
        let end = cx.new(|cx| TimeInputState::new(window, cx).with_drag_speed(drag_speed));
        let (start_ms, end_ms) = script::editable_times(line);
        let initial_timed = script::timeframe(line).is_some();
        start.update(cx, |state, cx| state.set_ms(start_ms, cx));
        let start_ms = start.read(cx).ms();
        end.update(cx, |state, cx| {
            state.set_min_ms(start_ms, cx);
            state.set_ms(end_ms, cx);
        });
        let end_ms = end.read(cx).ms();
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
                    if let Some(app) = this.app.upgrade() {
                        app.update(cx, |_, cx| cx.notify());
                    }
                    cx.notify();
                }),
            );
        }
        subscriptions.push(
            cx.subscribe_in(&start, window, |this, _, _: &TimeEdited, _, cx| {
                let start_ms = this.start.read(cx).ms();
                this.end
                    .update(cx, |state, cx| state.set_min_ms(start_ms, cx));
                cx.notify();
            }),
        );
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
            initial_text: line.text.clone(),
            initial_start_ms: start_ms,
            initial_end_ms: end_ms,
            initial_timed,
            initial_voice: line.voice.clone(),
            text,
            text_height: TEXT_MIN_HEIGHT,
            text_resize_start: None,
            typing: crate::transliterate::LatinTyping::default(),
            start,
            end,
            voice: line.voice.clone(),
            error: None,
            slider,
            pre_play_start: Duration::ZERO,
            player_focus: cx.focus_handle().tab_stop(true),
            footer_focus: cx.focus_handle(),
            was_active: active_on_line,
            voice_width: Rc::new(Cell::new(px(0.))),
            _subscriptions: subscriptions,
        }
    }

    /// The app's facts for this dialog, with the draft Voice for its render action.
    fn snapshot(&self, cx: &App) -> Option<crate::app::LineDialogSnapshot> {
        let index = self.index;
        let voice = self.voice.as_deref();
        self.app
            .read_with(cx, |app, _| app.line_dialog_snapshot(index, voice))
            .ok()
            .flatten()
    }

    /// Whether the user changed any field from the values the dialog opened with.
    fn draft_edited(&self, cx: &App) -> bool {
        self.text.read(cx).value().as_ref() != self.initial_text
            || self.start.read(cx).ms() != self.initial_start_ms
            || self.end.read(cx).ms() != self.initial_end_ms
            || self.voice != self.initial_voice
    }

    /// Whether this dialog edits Script line `index`.
    pub(crate) fn edits_line(&self, index: usize) -> bool {
        self.index == index
    }

    /// The draft's Start-to-End span, when the line is timed or its times were edited.
    pub(crate) fn draft_timeframe(&self, cx: &App) -> Option<Duration> {
        let start = self.start.read(cx).ms();
        let end = self.end.read(cx).ms();
        if !self.initial_timed && start == self.initial_start_ms && end == self.initial_end_ms {
            return None;
        }
        (end > start).then(|| Duration::from_millis(end - start))
    }

    /// The rendered audio's playback length, trimmed to the draft timeframe.
    fn play_duration(&self, snapshot: &crate::app::LineDialogSnapshot, cx: &App) -> Duration {
        let Some(audio) = snapshot.audio.as_ref() else {
            return Duration::ZERO;
        };
        self.draft_timeframe(cx)
            .map_or(audio.duration, |slot| audio.duration.min(slot))
    }

    /// The End-after-Start refusal, shown in the alert area beneath the Player.
    fn end_time_error(&self) -> Option<String> {
        self.error
            .as_ref()
            .filter(|message| is_end_time_error(message.as_str()))
            .cloned()
    }

    /// The overrun message and the draft End that makes the timeframe fit the audio.
    fn overrun(
        &self,
        snapshot: &crate::app::LineDialogSnapshot,
        cx: &App,
    ) -> Option<(String, u64)> {
        let audio = snapshot.audio.as_ref()?;
        let slot = self.draft_timeframe(cx)?;
        if audio.duration <= slot {
            return None;
        }
        let audio_ms = ceiling_ms(audio.duration);
        let end_ms = self.start.read(cx).ms().saturating_add(audio_ms);
        let note = if snapshot.read_only {
            "Playback and Export trim the end to fit.".to_owned()
        } else {
            format!(
                "Close this warning to set End to {}.",
                script::format_time(end_ms)
            )
        };
        Some((
            format!(
                "Audio is {} \u{2014} the line has {}. {note}",
                script::format_time(audio_ms),
                script::format_time(slot.as_millis() as u64),
            ),
            end_ms,
        ))
    }

    fn fit_timeframe(&mut self, end_ms: u64, cx: &mut Context<Self>) {
        self.end.update(cx, |state, cx| state.set_ms(end_ms, cx));
        self.error = None;
        cx.notify();
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.read(cx).focus_handle(cx)
    }

    /// The footer Save Changes button's focus handle, for the app's window tests.
    #[cfg(test)]
    pub fn footer_focus(&self) -> FocusHandle {
        self.footer_focus.clone()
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
            app.update(cx, |app, cx| app.clear_line_dialog(cx));
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot(cx).is_some_and(|snapshot| snapshot.read_only) {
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

    /// Validates an edited draft and asks the app to render this line without
    /// closing the dialog; no edits render the saved line again.
    fn render_line(&mut self, cx: &mut Context<Self>) {
        let draft = if self.draft_edited(cx) {
            let start = self.start.read(cx).ms();
            let end = self.end.read(cx).ms();
            let text = self.text.read(cx).value().to_string();
            match script::line_from_fields(start, end, &text, self.voice.clone()) {
                Ok(line) => Some(line),
                Err(message) => {
                    self.error = Some(message);
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let Some(app) = self.app.upgrade() else {
            self.error = Some("The app is no longer open.".to_owned());
            cx.notify();
            return;
        };
        let index = self.index;
        let result = app.update(cx, |app, cx| app.render_line_from_dialog(index, draft, cx));
        match result {
            Ok(()) => self.error = None,
            Err(cause) => self.error = Some(cause),
        }
        cx.notify();
    }

    fn cancel_render(&mut self, cx: &mut Context<Self>) {
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |app, cx| app.cancel_render_from_dialog(cx));
        }
        cx.notify();
    }

    fn seek_by(&mut self, seconds: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot(cx) else {
            return;
        };
        if snapshot.pending {
            return;
        }
        let duration = self.play_duration(&snapshot, cx);
        if duration.is_zero() {
            return;
        }
        if self.player.read(cx).active_line() == Some(self.index) {
            self.player.update(cx, |player, cx| {
                player.seek_by(Some(self.index), seconds, cx)
            });
        } else {
            self.pre_play_start = Duration::from_secs_f64(
                (self.pre_play_start.as_secs_f64() + seconds as f64)
                    .clamp(0., duration.as_secs_f64()),
            );
            let percent = self.pre_play_start.as_secs_f32() / duration.as_secs_f32() * 100.0;
            self.slider
                .update(cx, |state, cx| state.set_value(percent, window, cx));
        }
        cx.notify();
    }

    fn on_text_resize(
        &mut self,
        event: &DragMoveEvent<TextResizeDrag>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((start_height, start_y)) = self.text_resize_start else {
            return;
        };
        let delta = f32::from(event.event.position.y - start_y);
        let height = (start_height + delta).clamp(TEXT_MIN_HEIGHT, TEXT_MAX_HEIGHT);
        if (height - self.text_height).abs() > f32::EPSILON {
            self.text_height = height;
            cx.notify();
        }
    }

    /// Space and Left/Right while the player is focused or this line is playing,
    /// unless a text field owns the keyboard.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = player_key(event) else {
            return;
        };
        let Some(snapshot) = self.snapshot(cx) else {
            return;
        };
        if snapshot.pending || snapshot.audio.is_none() {
            return;
        }
        let typing = self.text.read(cx).focus_handle(cx).is_focused(window)
            || self.start.read(cx).is_focused(window)
            || self.end.read(cx).is_focused(window);
        let player_focused = self.player_focus.contains_focused(window, cx);
        let playing = {
            let player = self.player.read(cx);
            player.active_line() == Some(self.index) && player.is_playing()
        };
        if !player::player_key_active(typing, player_focused, playing) {
            return;
        }
        match player::player_key_seek(key) {
            Some(seconds) => self.seek_by(seconds, window, cx),
            None => self.toggle_play(cx),
        }
        player::consume_player_key(window, cx);
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot(cx) else {
            return;
        };
        if snapshot.pending {
            return;
        }
        let duration = self.play_duration(&snapshot, cx);
        let Some(audio) = snapshot.audio else {
            return;
        };
        let start = self.pre_play_start;
        self.player.update(cx, |player, cx| {
            player.toggle_play_pause(Some(self.index), audio.path, duration, start, cx);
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
        let fraction = (percent / 100.0).clamp(0.0, 1.0);
        let active = self.player.read(cx).active_line() == Some(self.index);
        match event {
            SliderEvent::Change(_) => {
                if active {
                    self.player.update(cx, |player, cx| {
                        player.seek_preview(Some(self.index), fraction, cx)
                    });
                } else {
                    self.set_pre_play(fraction, cx);
                }
            }
            SliderEvent::Release(_) => {
                if active {
                    self.player.update(cx, |player, cx| {
                        player.seek_release(Some(self.index), fraction, cx)
                    });
                } else {
                    self.set_pre_play(fraction, cx);
                }
            }
        }
        cx.notify();
    }

    fn set_pre_play(&mut self, fraction: f32, cx: &App) {
        let Some(snapshot) = self.snapshot(cx) else {
            return;
        };
        let duration = self.play_duration(&snapshot, cx);
        self.pre_play_start =
            Duration::from_secs_f64(duration.as_secs_f64() * fraction.clamp(0., 1.) as f64);
    }

    fn on_player_changed(
        &mut self,
        player: &Entity<ClipPlayer>,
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
            self.pre_play_start = Duration::ZERO;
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
        let downloaded = self
            .app
            .read_with(cx, |app, _| app.downloaded_voice_names())
            .unwrap_or_default();
        let voice = voice_select_label("line-dialog-voice-dot", self.voice.as_deref(), &downloaded);
        let message = self
            .error
            .clone()
            .filter(|message| !is_end_time_error(message));
        let menu_view = cx.entity();
        let menu_app = app.clone();
        let danger = cx.theme().danger;
        let border = cx.theme().border;

        let text_field = div()
            .id("line-dialog-text-field")
            .test_support()
            .w_full()
            .child(
                Textarea::new(&self.text)
                    .aria_label("Text")
                    .h(px(self.text_height))
                    .w_full()
                    .font_family(SINHALA_FONT)
                    .bg(cx.theme().muted)
                    .disabled(read_only),
            );
        let resize_handle = div()
            .id("line-dialog-text-resize")
            .test_support()
            .h(px(TEXT_RESIZE_HANDLE_HEIGHT))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_row_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.text_resize_start = Some((this.text_height, event.position.y));
                }),
            )
            .on_drag(TextResizeDrag, |drag, _, _, cx| cx.new(|_| *drag))
            .on_drag_move(cx.listener(Self::on_text_resize))
            .child(div().w(px(36.)).h(px(2.)).rounded_full().bg(border));
        let text_box = div()
            .flex()
            .flex_col()
            .w_full()
            .child(text_field)
            .child(resize_handle);

        let selector_width = self.voice_width.clone();
        let measured_width = selector_width.clone();
        let controls = div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .child(div().flex_none().child(
                TimeInput::new(&self.start, "line-dialog-start", "Start").disabled(read_only),
            ))
            .child(
                div()
                    .flex_none()
                    .child(TimeInput::new(&self.end, "line-dialog-end", "End").disabled(read_only)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .on_prepaint(move |bounds, _, _| {
                        measured_width.set(bounds.size.width);
                    })
                    .child(
                        Button::new("line-dialog-voice")
                            .child(voice)
                            .w_full()
                            .justify_start()
                            .dropdown_caret(true)
                            .tooltip("Voice")
                            .accessibility_label("Voice")
                            .disabled(read_only)
                            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                                let names = menu_app
                                    .read_with(cx, |app, _| app.downloaded_voice_names())
                                    .unwrap_or_default();
                                let width =
                                    px(selector_width.get().as_f32().max(VOICE_TRAY_MIN_WIDTH));
                                let mut menu = menu.min_w(width).max_w(width);
                                if names.is_empty() {
                                    return menu.item(
                                        PopupMenuItem::new("No downloaded voices").disabled(true),
                                    );
                                }
                                for name in names {
                                    let chosen = name.to_owned();
                                    let view = menu_view.clone();
                                    menu = menu.item(crate::app::voice_menu_item(name).on_click(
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
                            }),
                    ),
            )
            .child(
                input_mode_button("line-dialog-input-mode")
                    .label(mode_label)
                    .tooltip(mode_tooltip)
                    .accessibility_label(mode_accessibility)
                    .disabled(read_only)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_input_mode(cx);
                        window.focus(&this.text.read(cx).focus_handle(cx), cx);
                    })),
            );

        let editor = div()
            .id("line-dialog-editor")
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .child(text_box)
            .child(controls)
            .when_some(message, |this, message| {
                this.child(
                    div()
                        .text_sm()
                        .text_color(danger)
                        .child(Label::new(message)),
                )
            });
        editor.into_any_element()
    }
}

impl Render for LineDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(snapshot) = self.snapshot(cx) else {
            return div().into_any_element();
        };
        let audio = snapshot.audio.as_ref();
        let active = audio.is_some() && !snapshot.pending;
        let duration = self.play_duration(&snapshot, cx);
        let peaks = audio
            .map(|audio| player::clip_peaks(&audio.peaks, audio.duration, duration))
            .unwrap_or_default();
        let player = self.player.read(cx);
        let active_line = player.active_line() == Some(self.index);
        let playing = active && active_line && player.is_playing();
        let position = if active_line {
            player.position()
        } else {
            self.pre_play_start
        };
        let error = player.error_for_line(self.index).map(str::to_owned);
        let play_view = cx.entity();
        let on_play = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            play_view.update(cx, |this, cx| this.toggle_play(cx));
        };
        let render_view = cx.entity();
        let cancel_view = cx.entity();
        let render_button = render_line_button(
            ElementId::Name("line-dialog-render".into()),
            ElementId::Name("line-dialog-render-progress".into()),
            snapshot.render_action,
            cx,
            move |_, _, cx| {
                render_view.update(cx, |this, cx| this.render_line(cx));
            },
            move |_, _, cx| {
                cancel_view.update(cx, |this, cx| this.cancel_render(cx));
            },
        );
        let player = player_box(
            "line-dialog-play",
            PlayerView {
                active,
                playing,
                position,
                duration,
                peaks: &peaks,
                slider: &self.slider,
                error: error.as_deref(),
                focus: &self.player_focus,
                control: Some(render_button),
            },
            on_play,
            window,
            cx,
        );

        let read_only = snapshot.read_only;
        let alert = if let Some((message, end_ms)) = self.overrun(&snapshot, cx) {
            let alert = Alert::warning("line-dialog-overrun-alert", message.clone());
            let alert = if read_only {
                alert
            } else {
                let fit_view = cx.entity();
                alert.on_close(move |_, _, cx| {
                    fit_view.update(cx, |this, cx| this.fit_timeframe(end_ms, cx));
                })
            };
            Some(
                div()
                    .id("line-dialog-overrun")
                    .test_support()
                    .aria_description(message)
                    .w_full()
                    .child(alert)
                    .into_any_element(),
            )
        } else {
            self.end_time_error().map(|message| {
                div()
                    .id("line-dialog-end-error")
                    .test_support()
                    .aria_description(message.clone())
                    .w_full()
                    .child(Alert::error("line-dialog-end-error-alert", message))
                    .into_any_element()
            })
        };

        div()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .font_weight(BODY_WEIGHT)
            .on_action(cx.listener(|this, _: &SubmitLine, window, cx| this.submit(window, cx)))
            .capture_key_down(cx.listener(Self::on_key_down))
            .child(
                div()
                    .id("line-dialog-body")
                    .test_support()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w_full()
                    .child(self.editor(&snapshot, cx))
                    .child(player)
                    .when_some(alert, |this, alert| this.child(alert)),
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
        let read_only = view.snapshot(cx).is_none_or(|snapshot| snapshot.read_only);
        let footer_focus = view.footer_focus.clone();
        let cancel_view = self.view.clone();
        let update_view = self.view.clone();
        let key_view = self.view.clone();

        dialog_footer(cx).mb(px(-DIALOG_PADDING)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .capture_key_down(cx.listener(move |_, event, window, cx| {
                    key_view.update(cx, |view, cx| view.on_key_down(event, window, cx));
                }))
                .child(Button::new("line-dialog-cancel").label("Cancel").on_click(
                    move |_, window, cx| {
                        cancel_view.update(cx, |view, cx| view.dismiss(cx));
                        window.close_dialog(cx);
                    },
                ))
                .child(
                    Button::new("line-dialog-update")
                        .primary()
                        .label("Save Changes")
                        .track_focus(&footer_focus)
                        .disabled(read_only)
                        .on_click(move |_, window, cx| {
                            update_view.update(cx, |view, cx| view.submit(window, cx));
                        }),
                ),
        )
    }
}
