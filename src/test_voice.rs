//! The Test voice dialog: type any text, generate audio, and play it without leaving.
//!
//! The dialog owns only presentation. Synthesis stays on the app's one worker; the app
//! routes its state and results here, and the dialog asks the app to submit or cancel.

use std::{fs::File, path::PathBuf, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants as _},
        input::{InputEditsEvent, InputEvent, Textarea, TextareaState},
        label::Label,
        progress::ProgressCircle,
        slider::{SliderEvent, SliderState, SliderValue},
        ActiveTheme as _, Disableable as _, Icon,
    },
    prelude::*,
    *,
};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::{
    app::{
        dialog_footer, input_mode_button, BedubApp, BODY_WEIGHT, DIALOG_PADDING, SINHALA_FONT,
        STATUS_FONT,
    },
    player::{self, player_box, PlayerView},
    synthesis::{self, JobState},
    wav,
};

/// How often the player samples its own playhead.
const PLAYER_TICK: Duration = Duration::from_millis(50);
/// The status line's leading icon; the same size for progress and success.
const STATUS_ICON_SIZE: f32 = 14.;

/// The Test voice dialog body.
pub struct TestVoice {
    app: WeakEntity<BedubApp>,
    model: usize,
    text: Entity<TextareaState>,
    /// The Latin word being typed into `text`, transliterated as it grows.
    typing: crate::transliterate::LatinTyping,
    phase: Phase,
    /// The job this dialog submitted; results for any other id are not its Take.
    job: Option<u64>,
    take: Option<Take>,
    player: Option<Player>,
    /// The device sink must outlive the player; dropping it stops playback.
    sink: Option<MixerDeviceSink>,
    playing: bool,
    position: Duration,
    /// A drag is in progress; the playhead must not yank the thumb back.
    seeking: bool,
    ticking: bool,
    slider: Entity<SliderState>,
    /// Keyboard focus for the player panel's Space and Left/Right shortcuts.
    player_focus: FocusHandle,
    /// Focus for the footer's Open file button, so shortcuts work over it.
    footer_focus: FocusHandle,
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
            TextareaState::new(window, cx).placeholder("Type the text to hear this voice say")
        });
        text.update(cx, |state, cx| {
            state.set_value(synthesis::SHARED_SENTENCE, window, cx)
        });
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(0.1)
                .default_value(0.0)
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(
            cx.subscribe(&text, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => cx.notify(),
                // A finished word must not keep offsets into a field it no longer owns.
                InputEvent::Blur => this.typing.reset(),
                _ => {}
            }),
        );
        subscriptions.push(cx.subscribe_in(
            &text,
            window,
            |this, text, event: &InputEditsEvent, window, cx| {
                let enabled = this
                    .app
                    .read_with(cx, |app, _| app.sinhala_input())
                    .unwrap_or(true);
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
                    // A reset (new text, blur) makes this rewrite stale.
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

        Self {
            app,
            model,
            text,
            typing: crate::transliterate::LatinTyping::default(),
            phase: Phase::Ready,
            job: None,
            take: None,
            player: None,
            sink: None,
            playing: false,
            position: Duration::ZERO,
            seeking: false,
            ticking: false,
            slider,
            player_focus: cx.focus_handle().tab_stop(true),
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

    fn toggle_input_mode(&mut self, cx: &mut Context<Self>) {
        let app = self.app.clone();
        app.update(cx, |app, cx| {
            let enabled = !app.sinhala_input();
            app.set_sinhala_input(enabled, cx);
        })
        .ok();
        self.typing.reset();
        cx.notify();
    }

    /// The text field's current contents, for the app's window tests.
    #[cfg(test)]
    pub fn text_value(&self, cx: &App) -> String {
        self.text.read(cx).value().to_string()
    }

    /// Replaces the text field's contents, for the app's window tests.
    #[cfg(test)]
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.typing.reset();
        self.text
            .update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    /// Whether the rendered text field is disabled, for the app's window tests.
    #[cfg(test)]
    pub fn text_disabled(&self, cx: &App) -> bool {
        self.text.read(cx).presentation().is_disabled()
    }

    /// Seeds a playable Take in a playing state without opening an audio device.
    #[cfg(test)]
    pub fn test_seed_playing(&mut self, duration: Duration, position: Duration) {
        self.take = Some(Take {
            path: PathBuf::new(),
            duration,
            peaks: vec![0.5; player::WAVEFORM_POINTS],
        });
        self.phase = Phase::Done;
        self.playing = true;
        self.position = position;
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
        !self.busy() && !self.text.read(cx).value().trim().is_empty()
    }

    /// Submits the current text, replacing the take on screen when it arrives.
    pub fn generate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_generate(cx) {
            return;
        }
        let text = self.text.read(cx).value().trim().to_owned();
        self.stop_playback(window, cx);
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_playback(window, cx);
        self.audio_error = None;
        match wav::analyse(bytes, player::WAVEFORM_POINTS) {
            Some(analysis) => {
                self.take = Some(Take {
                    path,
                    duration: analysis.duration,
                    peaks: analysis.peaks,
                });
                self.phase = Phase::Done;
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
        self.stop();
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |app, _| app.clear_test_voice());
        }
    }

    fn stop_playback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop();
        self.slider
            .update(cx, |state, cx| state.set_value(0.0, window, cx));
    }

    /// Stops audio without touching the slider; the dialog is leaving.
    pub fn stop(&mut self) {
        if let Some(player) = self.player.take() {
            player.stop();
        }
        self.sink = None;
        self.playing = false;
        self.position = Duration::ZERO;
        self.seeking = false;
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

    fn on_slider(&mut self, event: &SliderEvent, cx: &mut Context<Self>) {
        let SliderValue::Single(percent) = (match event {
            SliderEvent::Change(value) | SliderEvent::Release(value) => *value,
        }) else {
            return;
        };
        let Some(take) = &self.take else {
            return;
        };
        let percent = (percent / 100.0).clamp(0.0, 1.0);
        let duration = take.duration;
        self.position = Duration::from_secs_f64(duration.as_secs_f64() * percent as f64);
        match event {
            SliderEvent::Change(_) => {
                player::pause_during_seek_drag(
                    self.player.as_ref(),
                    self.playing,
                    &mut self.seeking,
                );
            }
            SliderEvent::Release(_) => {
                self.seeking = false;
                let position = self.position;
                if let Err(error) =
                    player::seek_player(self.player.as_ref(), position, &mut self.playing)
                {
                    self.audio_error = Some(error);
                }
            }
        }
        cx.notify();
    }

    /// Moves the take `seconds` from its position, clamped and keeping playback state.
    fn seek_by(&mut self, seconds: f32, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.seeking {
            return;
        }
        let Some(duration) = self.take.as_ref().map(|take| take.duration) else {
            return;
        };
        if duration.is_zero() {
            return;
        }
        let target = Duration::from_secs_f64(
            (self.position.as_secs_f64() + seconds as f64).clamp(0., duration.as_secs_f64()),
        );
        self.position = target;
        if let Err(error) = player::seek_player(self.player.as_ref(), target, &mut self.playing) {
            self.audio_error = Some(error);
        }
        let percent = target.as_secs_f32() / duration.as_secs_f32() * 100.0;
        self.slider
            .update(cx, |state, cx| state.set_value(percent, window, cx));
        cx.notify();
    }

    /// Space and Left/Right while the player is focused or playing, unless typing.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = player::player_key(event) else {
            return;
        };
        if self.busy() || self.take.is_none() {
            return;
        }
        let typing = self.text.read(cx).focus_handle(cx).is_focused(window);
        let player_focused = self.player_focus.contains_focused(window, cx);
        if !player::player_key_active(typing, player_focused, self.playing) {
            return;
        }
        match player::player_key_seek(key) {
            Some(seconds) => self.seek_by(seconds, window, cx),
            None => self.toggle_play(cx),
        }
        player::consume_player_key(window, cx);
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if self.playing {
            if let Some(player) = &self.player {
                player.pause();
                self.position = player.get_pos();
            }
            self.playing = false;
            cx.notify();
            return;
        }
        let Some(duration) = self.take.as_ref().map(|take| take.duration) else {
            return;
        };
        if self.position >= duration || duration.is_zero() {
            self.position = Duration::ZERO;
        }
        self.audio_error = None;
        if !self.ensure_player(duration) {
            cx.notify();
            return;
        }
        if let Some(player) = &self.player {
            player.play();
            self.playing = true;
            self.tick(cx);
        }
        cx.notify();
    }

    /// Opens the device and appends the take on first Play, or after a take ended.
    fn ensure_player(&mut self, duration: Duration) -> bool {
        if self.player.as_ref().is_some_and(|player| !player.empty()) {
            return true;
        }
        self.player = None;
        self.sink = None;
        let Some(take) = &self.take else {
            return false;
        };
        let sink = match DeviceSinkBuilder::open_default_sink() {
            Ok(sink) => sink,
            Err(error) => {
                self.audio_error = Some(format!("Could not play audio: {error}"));
                return false;
            }
        };
        let player = Player::connect_new(sink.mixer());
        player.pause();
        let file = match File::open(&take.path) {
            Ok(file) => file,
            Err(error) => {
                self.audio_error = Some(format!("Could not read the audio file: {error}"));
                return false;
            }
        };
        let source = match Decoder::try_from(file) {
            Ok(source) => source,
            Err(error) => {
                self.audio_error = Some(format!("Could not decode the audio file: {error}"));
                return false;
            }
        };
        player.append(source);
        if !self.position.is_zero() {
            let _ = player.try_seek(self.position.min(duration));
        }
        self.sink = Some(sink);
        self.player = Some(player);
        true
    }

    /// Samples the playhead while audio runs; one loop per playing stretch.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(PLAYER_TICK).await;
            let keep = this
                .update_in(cx, |this, window, cx| {
                    if !this.playing {
                        this.ticking = false;
                        return false;
                    }
                    let Some(duration) = this.take.as_ref().map(|take| take.duration) else {
                        this.playing = false;
                        this.ticking = false;
                        return false;
                    };
                    let Some(player) = this.player.as_ref() else {
                        this.playing = false;
                        this.ticking = false;
                        return false;
                    };
                    let ended = player.empty() || player.get_pos() >= duration;
                    if !this.seeking {
                        this.position = player.get_pos();
                    }
                    if ended {
                        this.player = None;
                        this.sink = None;
                        this.playing = false;
                        this.ticking = false;
                        this.position = Duration::ZERO;
                        this.slider
                            .update(cx, |state, cx| state.set_value(0.0, window, cx));
                    } else if !this.seeking {
                        let percent = if duration.is_zero() {
                            0.0
                        } else {
                            this.position.as_secs_f32() / duration.as_secs_f32() * 100.0
                        };
                        this.slider
                            .update(cx, |state, cx| state.set_value(percent, window, cx));
                    }
                    cx.notify();
                    !ended
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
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
        let position = if active {
            self.position
        } else {
            Duration::ZERO
        };
        let peaks = if active {
            take.map_or(&[][..], |take| take.peaks.as_slice())
        } else {
            &[]
        };
        let view = cx.entity();
        let on_play = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.toggle_play(cx));
        };
        player_box(
            "test-voice-play",
            PlayerView {
                active,
                playing: self.playing,
                position,
                duration,
                peaks,
                slider: &self.slider,
                error: self.audio_error.as_deref(),
                focus: &self.player_focus,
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
        let (mode_label, mode_tooltip, mode_accessibility) = crate::app::input_mode_toggle(sinhala);
        let text = Textarea::new(&self.text)
            .h(px(76.))
            .disabled(busy)
            .font_family(SINHALA_FONT)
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
                            .child(
                                input_mode_button("test-voice-input-mode")
                                    .label(mode_label)
                                    .tooltip(mode_tooltip)
                                    .accessibility_label(mode_accessibility)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_input_mode(cx);
                                        window.focus(&this.text.read(cx).focus_handle(cx), cx);
                                    })),
                            ),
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
