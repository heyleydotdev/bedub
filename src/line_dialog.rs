//! The Line dialog: edit one Script line and play its rendered audio.

use std::time::Duration;

use gpui_kit::{
    component::{
        alert::Alert,
        button::{Button, ButtonVariants as _},
        label::Label,
        ActiveTheme as _, Disableable as _, WindowExt as _,
    },
    prelude::*,
    *,
};

use crate::{
    app::{dialog_footer, render_line_button, BedubApp, SubmitLine, BODY_WEIGHT, DIALOG_PADDING},
    player::{self, ClipPlayer, PanelClip, PlayerPanel, PlayerPanelView},
    script::{self, ScriptLine},
    script_line_draft::{self, ControlsOptions, ScriptLineDraft, ScriptLineDraftEvent},
};

const TEXT_MIN_HEIGHT: f32 = 96.;
const TEXT_MAX_HEIGHT: f32 = 400.;
const TEXT_RESIZE_HANDLE_HEIGHT: f32 = 8.;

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
    panel: Entity<PlayerPanel>,
    index: usize,
    draft: Entity<ScriptLineDraft>,
    text_height: f32,
    text_resize_start: Option<(f32, Pixels)>,
    error: Option<String>,
    /// Focus for the footer's Save Changes button, so shortcuts work over it.
    footer_focus: FocusHandle,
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
        let draft = cx.new(|cx| ScriptLineDraft::new(window, cx, app.clone(), drag_speed));
        draft.update(cx, |draft, cx| draft.load_line(line, window, cx));
        let panel = cx.new(|cx| PlayerPanel::new(window, cx, player, Some(index)));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &draft,
            window,
            |this, _, event: &ScriptLineDraftEvent, window, cx| match event {
                ScriptLineDraftEvent::TextChanged => cx.notify(),
                ScriptLineDraftEvent::TimeChanged => {
                    this.error = None;
                    if let Some(app) = this.app.upgrade() {
                        app.update(cx, |_, cx| cx.notify());
                    }
                    cx.notify();
                }
                ScriptLineDraftEvent::VoiceChanged => {
                    this.error = None;
                    cx.notify();
                }
                ScriptLineDraftEvent::Submitted => this.submit(window, cx),
            },
        ));
        subscriptions.push(cx.observe_in(&panel, window, |_, _, _, cx| cx.notify()));

        Self {
            app,
            panel,
            index,
            draft,
            text_height: TEXT_MIN_HEIGHT,
            text_resize_start: None,
            error: None,
            footer_focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// The app's facts for this dialog, with the draft Voice for its render action.
    fn snapshot(&self, cx: &App) -> Option<crate::app::LineDialogSnapshot> {
        let index = self.index;
        let voice = self.draft.read(cx).voice().map(str::to_owned);
        self.app
            .read_with(cx, |app, _| {
                app.line_dialog_snapshot(index, voice.as_deref())
            })
            .ok()
            .flatten()
    }

    /// Whether the user changed any field from the values the dialog opened with.
    pub(crate) fn draft_edited(&self, cx: &App) -> bool {
        self.draft.read(cx).edited(cx)
    }

    /// Whether this dialog edits Script line `index`.
    pub(crate) fn edits_line(&self, index: usize) -> bool {
        self.index == index
    }

    /// The draft's Start-to-End span, when the line is timed or its times were edited.
    pub(crate) fn draft_timeframe(&self, cx: &App) -> Option<Duration> {
        self.draft.read(cx).timeframe(cx)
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
        let end_ms = self.draft.read(cx).start_ms(cx).saturating_add(audio_ms);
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
        self.draft
            .update(cx, |draft, cx| draft.set_end_ms(end_ms, cx));
        self.error = None;
        cx.notify();
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.draft.read(cx).focus_handle(cx)
    }

    /// The footer Save Changes button's focus handle, for the app's window tests.
    #[cfg(test)]
    pub fn footer_focus(&self) -> FocusHandle {
        self.footer_focus.clone()
    }

    /// Stops playback and drops the app's handle to this dialog.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.draft
            .update(cx, |draft, cx| draft.reset_text_typing(cx));
        self.panel.update(cx, |panel, cx| panel.stop(cx));
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |app, cx| app.clear_line_dialog(cx));
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot(cx).is_some_and(|snapshot| snapshot.read_only) {
            return;
        }
        let line = match self.draft.read(cx).line(cx) {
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
            match self.draft.read(cx).line(cx) {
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

    /// The clip the Player should act on, or `None` while a render locks the dialog.
    fn panel_clip(&self, snapshot: &crate::app::LineDialogSnapshot, cx: &App) -> Option<PanelClip> {
        if snapshot.pending {
            return None;
        }
        let audio = snapshot.audio.as_ref()?;
        Some(PanelClip {
            path: audio.path.clone(),
            duration: self.play_duration(snapshot, cx),
        })
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot(cx) else {
            return;
        };
        let Some(clip) = self.panel_clip(&snapshot, cx) else {
            return;
        };
        self.panel
            .update(cx, |panel, cx| panel.toggle_play(clip, cx));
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
        let Some(snapshot) = self.snapshot(cx) else {
            return;
        };
        let clip = self.panel_clip(&snapshot, cx);
        let typing = self.draft.read(cx).is_typing(window, cx);
        self.panel.update(cx, |panel, cx| {
            panel.on_key_down(clip, typing, event, window, cx)
        });
    }

    fn editor(
        &self,
        snapshot: &crate::app::LineDialogSnapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let read_only = snapshot.read_only;
        let sinhala = self
            .app
            .read_with(cx, |app, _| app.sinhala_input())
            .unwrap_or(true);
        let downloaded = self
            .app
            .read_with(cx, |app, _| app.downloaded_voice_names())
            .unwrap_or_default();
        let message = self
            .error
            .clone()
            .filter(|message| !is_end_time_error(message));
        let danger = cx.theme().danger;
        let border = cx.theme().border;

        let text_field = div()
            .id("line-dialog-text-field")
            .test_support()
            .w_full()
            .child(
                self.draft
                    .read(cx)
                    .textarea(cx)
                    .h(px(self.text_height))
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

        let controls = script_line_draft::controls(
            &self.draft,
            ControlsOptions {
                start_id: "line-dialog-start",
                end_id: "line-dialog-end",
                voice_id: "line-dialog-voice",
                voice_dot_id: "line-dialog-voice-dot",
                input_mode_id: "line-dialog-input-mode",
                disabled: read_only,
                voice_anchor: Anchor::TopLeft,
                fill_voice: true,
                sinhala_input: sinhala,
                downloaded: &downloaded,
            },
            cx,
        )
        .gap_2()
        .w_full();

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
        let error = self.panel.read(cx).error(cx);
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
        self.panel.read(cx).set_duration(duration);
        let player = self.panel.read(cx).render(
            "line-dialog-play",
            PlayerPanelView {
                active,
                duration,
                peaks: &peaks,
                error: error.as_deref(),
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
