//! The Test voice dialog: type any text, generate audio, and play it without leaving.
//!
//! The dialog owns only presentation. Synthesis stays on the app's one worker; the app
//! routes its state and results here, and the dialog asks the app to submit or cancel.

use std::{path::PathBuf, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants as _},
        label::Label,
        progress::ProgressCircle,
        ActiveTheme as _, Disableable as _, Icon,
    },
    prelude::*,
    *,
};

use crate::{
    app::{dialog_footer, BedubApp, BODY_WEIGHT, DIALOG_PADDING, STATUS_FONT},
    player::{self, ClipPlayer, PanelClip, PlayerPanel, PlayerPanelView},
    sinhala_field::{self, SinhalaField, SinhalaFieldEvent},
    synthesis::{self, JobState},
    wav,
};

/// The status line's leading icon; the same size for progress and success.
const STATUS_ICON_SIZE: f32 = 14.;

/// The Test voice dialog body.
pub struct TestVoice {
    app: WeakEntity<BedubApp>,
    model: usize,
    text: Entity<SinhalaField>,
    phase: Phase,
    /// The job this dialog submitted; results for any other id are not its Take.
    job: Option<u64>,
    take: Option<Take>,
    /// The dialog's own Player panel; Script playback has a separate instance.
    panel: Entity<PlayerPanel>,
    /// Focus for the footer's Open file button, so shortcuts work over it.
    footer_focus: FocusHandle,
    /// An Open file failure, shown in the player panel.
    audio_error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

/// What the dialog's status line is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    /// No generation yet in this dialog.
    Ready,
    Queued,
    Loading,
    Generating,
    Cancelling,
    Done,
    Cancelled,
    Failed(String),
}

impl Phase {
    /// Whether the worker still owns a job for this dialog.
    fn is_active(&self) -> bool {
        matches!(
            self,
            Phase::Queued | Phase::Loading | Phase::Generating | Phase::Cancelling
        )
    }
}

struct Take {
    path: PathBuf,
    duration: Duration,
    peaks: Vec<f32>,
}

impl TestVoice {
    pub fn new(
        app: WeakEntity<BedubApp>,
        model: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = cx.new(|cx| {
            SinhalaField::new(
                window,
                cx,
                app.clone(),
                "Type the text to hear this voice say",
                None,
                false,
            )
        });
        text.update(cx, |field, cx| {
            field.set_value(synthesis::SHARED_SENTENCE, window, cx)
        });
        let player = cx.new(|_| ClipPlayer::new());
        let panel = cx.new(|cx| PlayerPanel::new(window, cx, player, None));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(&text, |_, _, event: &SinhalaFieldEvent, cx| {
            if matches!(event, SinhalaFieldEvent::Changed) {
                cx.notify();
            }
        }));
        subscriptions.push(cx.observe_in(&panel, window, |_, _, _, cx| cx.notify()));

        Self {
            app,
            model,
            text,
            phase: Phase::Ready,
            job: None,
            take: None,
            panel,
            footer_focus: cx.focus_handle(),
            audio_error: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.read(cx).focus_handle(cx)
    }

    /// The footer Open file button's focus handle, for the app's window tests.
    #[cfg(test)]
    pub fn footer_focus(&self) -> FocusHandle {
        self.footer_focus.clone()
    }

    /// The text field's current contents, for the app's window tests.
    #[cfg(test)]
    pub fn text_value(&self, cx: &App) -> String {
        self.text.read(cx).value(cx)
    }

    /// Replaces the text field's contents, for the app's window tests.
    #[cfg(test)]
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.text
            .update(cx, |field, cx| field.set_value(text, window, cx));
        cx.notify();
    }

    /// Whether the rendered text field is disabled, for the app's window tests.
    #[cfg(test)]
    pub fn text_disabled(&self, cx: &App) -> bool {
        self.text.read(cx).is_disabled(cx)
    }

    /// Seeds a playable Take in a playing state without opening an audio device.
    #[cfg(test)]
    pub fn test_seed_playing(
        &mut self,
        duration: Duration,
        position: Duration,
        cx: &mut Context<Self>,
    ) {
        self.take = Some(Take {
            path: PathBuf::new(),
            duration,
            peaks: vec![0.5; player::WAVEFORM_POINTS],
        });
        self.phase = Phase::Done;
        let player = self.panel.read(cx).player().clone();
        player.update(cx, |player, _| {
            player.test_seed_clip(None, PathBuf::new(), duration, true, position);
        });
        cx.notify();
    }

    /// The footer reads this to keep every control in step with the job.
    pub fn busy(&self) -> bool {
        self.phase.is_active()
    }

    pub(crate) fn cancelling(&self) -> bool {
        self.phase == Phase::Cancelling
    }

    /// The job this dialog owns; the app delivers only its result here.
    pub(crate) fn job(&self) -> Option<u64> {
        self.job
    }

    pub fn can_generate(&self, cx: &App) -> bool {
        !self.busy() && !self.text.read(cx).value(cx).trim().is_empty()
    }

    /// Submits the current text, replacing the take on screen when it arrives.
    pub fn generate(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_generate(cx) {
            return;
        }
        let text = self.text.read(cx).value(cx).trim().to_owned();
        self.stop_playback(cx);
        self.phase = Phase::Queued;
        self.audio_error = None;
        match self.app.upgrade() {
            Some(app) => {
                self.job = app.update(cx, |app, cx| app.submit_test_voice(self.model, text, cx));
            }
            None => self.phase = Phase::Failed("The app is no longer open.".to_owned()),
        }
        cx.notify();
    }

    /// Asks the app to stop the running load or inference; the dialog unlocks only
    /// after the worker confirms with `Cancelled`.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.busy() || self.cancelling() {
            return;
        }
        self.phase = Phase::Cancelling;
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |app, cx| app.cancel_test_voice(self.job, cx));
        }
        cx.notify();
    }

    /// Mirrors the worker's stage while a job runs.
    pub fn job_changed(&mut self, state: JobState, cx: &mut Context<Self>) {
        let next = match state {
            JobState::Queued => Some(Phase::Queued),
            JobState::Loading => Some(Phase::Loading),
            JobState::Running => Some(Phase::Generating),
            JobState::Cancelling => Some(Phase::Cancelling),
            // The worker went idle without an outcome: the queued job was cancelled.
            JobState::Idle => self.phase.is_active().then_some(Phase::Cancelled),
        };
        if let Some(next) = next {
            self.phase = next;
            cx.notify();
        }
    }

    /// A successful take: stop the old audio and make the new one playable.
    pub fn completed(
        &mut self,
        path: PathBuf,
        bytes: &[u8],
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_playback(cx);
        self.audio_error = None;
        match wav::analyse(bytes, player::WAVEFORM_POINTS) {
            Some(analysis) => {
                let duration = analysis.duration;
                self.take = Some(Take {
                    path: path.clone(),
                    duration,
                    peaks: analysis.peaks,
                });
                self.phase = Phase::Done;
                self.panel.update(cx, |panel, cx| {
                    panel.prepare(PanelClip { path, duration }, cx)
                });
            }
            None => {
                self.phase = Phase::Failed("The generated audio could not be read.".to_owned());
            }
        }
        cx.notify();
    }

    /// A failed generation keeps any earlier take playable.
    pub fn failed(&mut self, cause: String, cx: &mut Context<Self>) {
        self.phase = Phase::Failed(cause);
        cx.notify();
    }

    pub fn cancelled(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Cancelled;
        cx.notify();
    }

    /// Closes the dialog and drops the app's handle to it.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.stop(cx));
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |app, _| app.clear_test_voice());
        }
    }

    fn stop_playback(&mut self, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.stop(cx));
    }

    pub fn open_file(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.take.as_ref().map(|take| take.path.clone()) else {
            return;
        };
        let Some(app) = self.app.upgrade() else {
            return;
        };
        match app.update(cx, |app, _| app.open_test_voice_file(&path)) {
            Ok(()) => self.audio_error = None,
            Err(error) => {
                self.audio_error = Some(format!("Could not open the audio file: {error}"));
            }
        }
        cx.notify();
    }

    fn panel_clip(&self) -> Option<PanelClip> {
        if self.busy() {
            return None;
        }
        let take = self.take.as_ref()?;
        Some(PanelClip {
            path: take.path.clone(),
            duration: take.duration,
        })
    }

    /// Space and Left/Right while the player is focused or playing, unless typing.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clip) = self.panel_clip() else {
            return;
        };
        let typing = self.text.read(cx).is_focused(window, cx);
        self.panel.update(cx, |panel, cx| {
            panel.on_key_down(Some(clip), typing, event, window, cx)
        });
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let Some(clip) = self.panel_clip() else {
            return;
        };
        self.audio_error = None;
        self.panel
            .update(cx, |panel, cx| panel.toggle_play(clip, cx));
        cx.notify();
    }

    /// The phase's compact status, for the right of the Text label; `Ready` has none.
    fn status(&self, cx: &App) -> Option<AnyElement> {
        let text = match &self.phase {
            Phase::Ready => return None,
            Phase::Queued => "Waiting for another voice\u{2026}",
            Phase::Loading => "Loading the model\u{2026}",
            Phase::Generating => "Generating audio\u{2026}",
            Phase::Cancelling => "Cancelling\u{2026}",
            Phase::Done => "Done",
            Phase::Cancelled => "Cancelled",
            Phase::Failed(_) => "Failed",
        };
        let loading = self.phase.is_active();
        let color = match &self.phase {
            Phase::Failed(_) => cx.theme().danger,
            Phase::Done => cx.theme().foreground,
            _ => cx.theme().muted_foreground,
        };

        let mut row = div().flex().items_center().gap_2().h(px(20.));
        if loading {
            row = row.child(
                ProgressCircle::new("test-voice-progress")
                    .loading(true)
                    .size(px(STATUS_ICON_SIZE))
                    .color(cx.theme().muted_foreground),
            );
        } else if matches!(self.phase, Phase::Done) {
            row = row.child(
                Icon::new(IconName::CircleCheck)
                    .text_color(color)
                    .size(px(STATUS_ICON_SIZE)),
            );
        }
        Some(
            row.child(Label::new(text).text_sm().text_color(color))
                .into_any_element(),
        )
    }

    /// The failure cause, below the text field; only a Failed phase has one.
    fn failure_cause(&self, cx: &App) -> Option<AnyElement> {
        let Phase::Failed(cause) = &self.phase else {
            return None;
        };
        Some(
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
                )
                .into_any_element(),
        )
    }

    /// Always drawn; without a Take, or while a job runs, it is inactive.
    fn player(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let take = self.take.as_ref();
        let active = !self.busy() && take.is_some();
        // Inactive means nothing to show yet: no Take, or its result is superseded by a running job.
        let duration = if active {
            take.map_or(Duration::ZERO, |take| take.duration)
        } else {
            Duration::ZERO
        };
        let error = self
            .panel
            .read(cx)
            .error(cx)
            .or_else(|| self.audio_error.clone());
        let peaks = if active {
            take.map_or(&[][..], |take| take.peaks.as_slice())
        } else {
            &[]
        };
        let view = cx.entity();
        let on_play = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.toggle_play(cx));
        };
        self.panel.read(cx).set_duration(duration);
        self.panel.read(cx).render(
            "test-voice-play",
            PlayerPanelView {
                active,
                duration,
                peaks,
                error: error.as_deref(),
                control: None,
            },
            on_play,
            window,
            cx,
        )
    }
}

impl Render for TestVoice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy();
        let sinhala = self
            .app
            .read_with(cx, |app, _| app.sinhala_input())
            .unwrap_or(true);
        let text = self
            .text
            .read(cx)
            .textarea()
            .h(px(76.))
            .disabled(busy)
            .bg(cx.theme().muted);

        div()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .font_weight(BODY_WEIGHT)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .w_full()
                    .h(px(20.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Label::new("Text")
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(sinhala_field::input_mode_button(
                                &self.text,
                                "test-voice-input-mode",
                                false,
                                sinhala,
                            )),
                    )
                    .when_some(self.status(cx), |this, status| this.child(status)),
            )
            .child(text)
            .when_some(self.failure_cause(cx), |this, cause| this.child(cause))
            .child(self.player(window, cx))
            .capture_key_down(cx.listener(Self::on_key_down))
            .into_any_element()
    }
}

/// The dialog footer, kept as its own view so every button follows the job state.
pub struct TestVoiceActions {
    view: Entity<TestVoice>,
    _view_sub: Subscription,
}

impl TestVoiceActions {
    pub fn new(view: Entity<TestVoice>, cx: &mut Context<Self>) -> Self {
        let _view_sub = cx.observe(&view, |_, _, cx| cx.notify());
        Self { view, _view_sub }
    }
}

impl Render for TestVoiceActions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.view.read(cx);
        let busy = view.busy();
        let cancelling = view.cancelling();
        let has_take = view.take.is_some();
        let can_generate = view.can_generate(cx);
        let footer_focus = view.footer_focus.clone();
        let open_view = self.view.clone();
        let cancel_view = self.view.clone();
        let generate_view = self.view.clone();
        let key_view = self.view.clone();

        let mut left = div().flex().items_center().gap_2();
        if has_take {
            left = left.child(
                Button::new("test-voice-open-file")
                    .label("Open file")
                    .track_focus(&footer_focus)
                    .disabled(busy)
                    .on_click(move |_, _, cx| {
                        open_view.update(cx, |view, cx| view.open_file(cx));
                    }),
            );
        }
        let action = if busy {
            Button::new("test-voice-cancel")
                .label("Cancel")
                .disabled(cancelling)
                .on_click(move |_, _, cx| {
                    cancel_view.update(cx, |view, cx| view.cancel(cx));
                })
                .into_any_element()
        } else {
            Button::new("test-voice-generate")
                .primary()
                .label("Generate")
                .disabled(!can_generate)
                .on_click(move |_, window, cx| {
                    generate_view.update(cx, |view, cx| view.generate(window, cx));
                })
                .into_any_element()
        };

        dialog_footer(cx).mb(px(-DIALOG_PADDING)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .capture_key_down(cx.listener(move |_, event, window, cx| {
                    key_view.update(cx, |view, cx| view.on_key_down(event, window, cx));
                }))
                .child(left)
                .child(action),
        )
    }
}
