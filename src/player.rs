//! Playing rendered Script line audio in process, shared by the row button and
//! the Line dialog.

use std::{cell::Cell, fs::File, path::PathBuf, rc::Rc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        chart::LineChart,
        label::Label,
        slider::{Slider, SliderEvent, SliderState, SliderValue},
        ActiveTheme as _, Disableable as _, ThemeStyled as _,
    },
    prelude::*,
    *,
};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::app::row_control_button;

/// Points in the player's waveform; enough shape for a sentence, little enough to render.
pub(crate) const WAVEFORM_POINTS: usize = 56;
/// How often the player samples its own playhead.
const PLAYER_TICK: Duration = Duration::from_millis(50);
/// Height of the player's waveform, in px.
const WAVEFORM_HEIGHT: f32 = 28.;
/// Vertical room the waveform curve keeps clear of its top and bottom edges.
const WAVEFORM_PADDING: f32 = 2.;
/// How far the player's Left and Right keys move the playhead.
pub(crate) const SEEK_SECONDS: f32 = 5.;

/// The shared player's keyboard shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayerKey {
    /// Space toggles Play/Pause.
    Toggle,
    /// Left seeks back.
    Back,
    /// Right seeks forward.
    Forward,
}

/// Maps unmodified Space and Left/Right to the player's shortcuts.
pub(crate) fn player_key(event: &KeyDownEvent) -> Option<PlayerKey> {
    if event.keystroke.modifiers.modified() {
        return None;
    }
    match event.keystroke.key.as_str() {
        "space" => Some(PlayerKey::Toggle),
        "left" => Some(PlayerKey::Back),
        "right" => Some(PlayerKey::Forward),
        _ => None,
    }
}

/// Whether a player shortcut should act: not typing, and the player is focused
/// or audio is playing.
pub(crate) fn player_key_active(typing: bool, focused: bool, playing: bool) -> bool {
    !typing && (focused || playing)
}

/// Maps a player shortcut to its seek delta, or `None` to toggle Play/Pause.
pub(crate) fn player_key_seek(key: PlayerKey) -> Option<f32> {
    match key {
        PlayerKey::Toggle => None,
        PlayerKey::Back => Some(-SEEK_SECONDS),
        PlayerKey::Forward => Some(SEEK_SECONDS),
    }
}

/// Consumes a handled player shortcut so the focused control does not also act.
pub(crate) fn consume_player_key(window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    window.prevent_default();
}

/// Seeks the loaded audio player to `target`, resuming only if it was playing.
pub(crate) fn seek_player(
    player: Option<&Player>,
    target: Duration,
    playing: &mut bool,
) -> Result<(), String> {
    let Some(player) = player else {
        return Ok(());
    };
    match player.try_seek(target) {
        Ok(()) => {
            if *playing {
                player.play();
            }
            Ok(())
        }
        Err(cause) => {
            *playing = false;
            Err(format!("Could not seek the audio: {cause}"))
        }
    }
}

/// Pauses a playing clip on the first slider-drag change, marking the drag active.
pub(crate) fn pause_during_seek_drag(player: Option<&Player>, playing: bool, seeking: &mut bool) {
    if *seeking {
        return;
    }
    if playing {
        if let Some(player) = player {
            player.pause();
        }
    }
    *seeking = true;
}

/// One line's rendered audio, as loaded from the Project's `audio` folder.
#[derive(Clone, Debug)]
pub(crate) struct LineAudio {
    pub path: PathBuf,
    pub duration: Duration,
    pub peaks: Vec<f32>,
}

/// Reshapes full-file waveform peaks to cover only the first `limit` of `duration`.
pub(crate) fn clip_peaks(peaks: &[f32], duration: Duration, limit: Duration) -> Vec<f32> {
    if peaks.is_empty() || duration.is_zero() || limit >= duration {
        return peaks.to_vec();
    }
    let fraction = (limit.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.);
    let last = peaks.len() - 1;
    (0..peaks.len())
        .map(|index| {
            let source = (((index as f64 + 0.5) * fraction).floor() as usize).min(last);
            peaks[source]
        })
        .collect()
}

#[derive(Clone)]
struct PlaybackClip {
    /// The Script line this clip belongs to, or `None` for a Test voice Take.
    line: Option<usize>,
    path: PathBuf,
    duration: Duration,
}

#[derive(Clone)]
struct PlaybackError {
    line: Option<usize>,
    message: String,
}

/// One player's playback engine: at most one clip is loaded at a time.
pub struct ClipPlayer {
    clip: Option<PlaybackClip>,
    playing: bool,
    position: Duration,
    /// A dialog slider drag owns the playhead until it releases.
    seeking: bool,
    ticking: bool,
    player: Option<Player>,
    /// The device sink must outlive the player; dropping it stops playback.
    sink: Option<MixerDeviceSink>,
    error: Option<PlaybackError>,
}

impl ClipPlayer {
    /// An idle player with no clip loaded or error set.
    pub fn new() -> Self {
        Self {
            clip: None,
            playing: false,
            position: Duration::ZERO,
            seeking: false,
            ticking: false,
            player: None,
            sink: None,
            error: None,
        }
    }

    /// The Script line the loaded clip belongs to, or `None` for a Take or no clip.
    pub fn active_line(&self) -> Option<usize> {
        self.clip.as_ref().and_then(|clip| clip.line)
    }

    /// Whether audio is currently playing.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The playhead position within the loaded clip.
    pub fn position(&self) -> Duration {
        self.position
    }

    /// The percentage of `line`'s audio heard so far, or 0 when it is not loaded.
    pub fn progress_for_line(&self, line: usize) -> f32 {
        match &self.clip {
            Some(clip) if clip.line == Some(line) && !clip.duration.is_zero() => {
                (self.position.as_secs_f32() / clip.duration.as_secs_f32()).clamp(0., 1.)
            }
            _ => 0.,
        }
    }

    /// The percentage of the loaded clip heard so far, or 0 when none is loaded.
    pub fn progress(&self) -> f32 {
        self.clip
            .as_ref()
            .filter(|clip| !clip.duration.is_zero())
            .map_or(0., |clip| {
                (self.position.as_secs_f32() / clip.duration.as_secs_f32()).clamp(0., 1.)
            })
    }

    /// The playback error the Editor's danger band shows, whichever line failed.
    pub fn error(&self) -> Option<&str> {
        self.error.as_ref().map(|error| error.message.as_str())
    }

    /// The playback error `line` itself failed with, for the Line dialog's player.
    pub fn error_for_line(&self, line: usize) -> Option<&str> {
        self.error
            .as_ref()
            .filter(|error| error.line == Some(line))
            .map(|error| error.message.as_str())
    }

    fn set_error(&mut self, line: Option<usize>, message: String) {
        self.error = Some(PlaybackError { line, message });
    }

    /// Starts `line` from its beginning, stopping any other line first.
    pub fn play_from_start(
        &mut self,
        line: usize,
        path: PathBuf,
        duration: Duration,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        self.load_clip(Some(line), path, duration);
        self.start_clip(cx);
        cx.notify();
    }

    /// Loads a clip's duration and path without opening the audio device, so a
    /// slider or shortcut can seek before the first Play.
    pub fn prepare(
        &mut self,
        line: Option<usize>,
        path: PathBuf,
        duration: Duration,
        cx: &mut Context<Self>,
    ) {
        self.load_clip(line, path, duration);
        self.error = None;
        cx.notify();
    }

    /// The dialog's Play/Pause path: resumes a paused clip or starts a new one.
    pub fn toggle_play_pause(
        &mut self,
        line: Option<usize>,
        path: PathBuf,
        duration: Duration,
        start: Duration,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        if self.clip.as_ref().is_some_and(|clip| clip.line == line) {
            if self.playing {
                if let Some(player) = &self.player {
                    player.pause();
                    self.position = player.get_pos();
                }
                self.playing = false;
            } else {
                if let Some(clip) = &self.clip {
                    if self.position >= clip.duration || clip.duration.is_zero() {
                        self.position = Duration::ZERO;
                    }
                }
                if self.ensure_player() {
                    let resumed = match self.player.as_ref() {
                        Some(player) => {
                            if self.position.is_zero() {
                                player.play();
                                Ok(())
                            } else {
                                match player.try_seek(self.position) {
                                    Ok(()) => {
                                        player.play();
                                        Ok(())
                                    }
                                    Err(error) => Err(format!("Could not seek the audio: {error}")),
                                }
                            }
                        }
                        None => Err("Could not play audio.".to_owned()),
                    };
                    match resumed {
                        Ok(()) => {
                            self.playing = true;
                            self.tick(cx);
                        }
                        Err(cause) => self.set_error(line, cause),
                    }
                }
            }
            cx.notify();
            return;
        }
        self.load_clip(line, path, duration);
        self.position = if duration.is_zero() || start >= duration {
            Duration::ZERO
        } else {
            start
        };
        self.start_clip(cx);
        cx.notify();
    }

    fn load_clip(&mut self, line: Option<usize>, path: PathBuf, duration: Duration) {
        self.stop_current();
        self.clip = Some(PlaybackClip {
            line,
            path,
            duration,
        });
    }

    fn start_clip(&mut self, cx: &mut Context<Self>) {
        if !self.ensure_player() {
            return;
        }
        if let Some(player) = &self.player {
            player.play();
            self.playing = true;
            self.tick(cx);
        }
    }

    /// Stops playback and resets the playhead, forgetting the loaded line.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop_current();
        self.error = None;
        cx.notify();
    }

    fn stop_current(&mut self) {
        if let Some(player) = self.player.take() {
            player.stop();
        }
        self.sink = None;
        self.clip = None;
        self.playing = false;
        self.position = Duration::ZERO;
        self.seeking = false;
    }

    fn clip_duration(&self, line: Option<usize>) -> Option<Duration> {
        self.clip
            .as_ref()
            .filter(|clip| clip.line == line)
            .map(|clip| clip.duration)
    }

    /// Moves the playhead and decoder to `target`, keeping the playback state.
    fn seek_to(&mut self, line: Option<usize>, target: Duration, cx: &mut Context<Self>) {
        self.position = target;
        if let Err(message) = seek_player(self.player.as_ref(), target, &mut self.playing) {
            self.set_error(line, message);
        }
        cx.notify();
    }

    /// A drag in the dialog pauses audio and moves the playhead to `fraction` of
    /// the clip without seeking the decoder yet.
    pub fn seek_preview(&mut self, line: Option<usize>, fraction: f32, cx: &mut Context<Self>) {
        let Some(duration) = self.clip_duration(line) else {
            return;
        };
        pause_during_seek_drag(self.player.as_ref(), self.playing, &mut self.seeking);
        self.position = duration.mul_f32(fraction.clamp(0., 1.));
        cx.notify();
    }

    /// Moves a paused or playing clip `seconds` from its current position, clamped
    /// to the clip; playback keeps its state.
    pub fn seek_by(&mut self, line: Option<usize>, seconds: f32, cx: &mut Context<Self>) {
        if self.seeking {
            return;
        }
        let Some(duration) = self
            .clip_duration(line)
            .filter(|duration| !duration.is_zero())
        else {
            return;
        };
        let target = Duration::from_secs_f64(
            (self.position.as_secs_f64() + seconds as f64).clamp(0., duration.as_secs_f64()),
        );
        self.seek_to(line, target, cx);
    }

    /// Releasing the dialog slider applies `fraction` of the clip as a seek,
    /// resuming playback if the drag paused it.
    pub fn seek_release(&mut self, line: Option<usize>, fraction: f32, cx: &mut Context<Self>) {
        let Some(duration) = self.clip_duration(line) else {
            return;
        };
        self.seeking = false;
        let target = duration.mul_f32(fraction.clamp(0., 1.));
        self.seek_to(line, target, cx);
    }

    /// Opens the device and loads the clip on first Play, or after it ended.
    fn ensure_player(&mut self) -> bool {
        if self.player.as_ref().is_some_and(|player| !player.empty()) {
            return true;
        }
        self.player = None;
        self.sink = None;
        let Some(clip) = self.clip.clone() else {
            return false;
        };
        let line = clip.line;
        let sink = match DeviceSinkBuilder::open_default_sink() {
            Ok(sink) => sink,
            Err(error) => {
                self.set_error(line, format!("Could not play audio: {error}"));
                return false;
            }
        };
        let player = Player::connect_new(sink.mixer());
        player.pause();
        let file = match File::open(&clip.path) {
            Ok(file) => file,
            Err(error) => {
                self.set_error(line, format!("Could not read the audio file: {error}"));
                return false;
            }
        };
        let source = match Decoder::try_from(file) {
            Ok(source) => source,
            Err(error) => {
                self.set_error(line, format!("Could not decode the audio file: {error}"));
                return false;
            }
        };
        player.append(source);
        if !self.position.is_zero() {
            if let Err(error) = player.try_seek(self.position.min(clip.duration)) {
                self.set_error(line, format!("Could not seek the audio: {error}"));
                return false;
            }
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
                .update_in(cx, |this, _window, cx| {
                    if !this.playing {
                        this.ticking = false;
                        return false;
                    }
                    let Some(clip) = this.clip.clone() else {
                        this.playing = false;
                        this.ticking = false;
                        return false;
                    };
                    let Some(player) = this.player.as_ref() else {
                        this.playing = false;
                        this.ticking = false;
                        return false;
                    };
                    let ended = player.empty() || player.get_pos() >= clip.duration;
                    let pos = player.get_pos().min(clip.duration);
                    if ended {
                        this.end_playback();
                    } else if !this.seeking {
                        this.position = pos;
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

    /// Ends playback at the clip's end: a Take keeps its clip metadata for the
    /// slider and shortcuts; a Script line forgets its clip.
    fn end_playback(&mut self) {
        self.player = None;
        self.sink = None;
        self.playing = false;
        self.ticking = false;
        self.position = Duration::ZERO;
        self.seeking = false;
        if self.clip.as_ref().is_some_and(|clip| clip.line.is_some()) {
            self.clip = None;
        }
    }
}

#[cfg(test)]
impl ClipPlayer {
    /// Seeds a Script line's clip without an audio device, so UI tests can exercise shortcuts.
    pub(crate) fn test_seed(
        &mut self,
        line: usize,
        path: PathBuf,
        duration: Duration,
        playing: bool,
        position: Duration,
    ) {
        self.test_seed_clip(Some(line), path, duration, playing, position);
    }

    /// Seeds a clip for either a Script line or a Test voice Take without an audio device.
    pub(crate) fn test_seed_clip(
        &mut self,
        line: Option<usize>,
        path: PathBuf,
        duration: Duration,
        playing: bool,
        position: Duration,
    ) {
        *self = Self {
            clip: Some(PlaybackClip {
                line,
                path,
                duration,
            }),
            playing,
            position,
            seeking: false,
            ticking: false,
            player: None,
            sink: None,
            error: None,
        };
    }
}

/// The audio a dialog wants the Player to play.
#[derive(Clone)]
pub struct PanelClip {
    /// The audio file to play.
    pub path: PathBuf,
    /// The clip's playback length.
    pub duration: Duration,
}

/// What the shell supplies to draw the Player panel.
pub struct PlayerPanelView<'a> {
    /// Whether there is playable audio to show and control.
    pub active: bool,
    /// The clip's playback length.
    pub duration: Duration,
    /// Waveform peaks for the clip.
    pub peaks: &'a [f32],
    /// An inline playback error to show under the player.
    pub error: Option<&'a str>,
    /// An optional leading icon control before Play/Pause.
    pub control: Option<AnyElement>,
}

/// One dialog's Player panel: playhead, slider, focus and shortcut rules.
pub struct PlayerPanel {
    player: Entity<ClipPlayer>,
    slider: Entity<SliderState>,
    focus: FocusHandle,
    /// The Script line this panel plays, or `None` for a Test voice Take.
    line: Option<usize>,
    /// The shell's current clip length, kept current on each render for pre-play seeks.
    duration: Rc<Cell<Duration>>,
    /// The playhead a seek made before playback starts sets.
    pre_play_start: Duration,
    /// Whether the shared player was last seen on this panel's line.
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl PlayerPanel {
    /// A panel driving `player` for Script line `line`, or `None` for a Test voice Take.
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        player: Entity<ClipPlayer>,
        line: Option<usize>,
    ) -> Self {
        let progress = {
            let player = player.read(cx);
            match line {
                Some(line) => player.progress_for_line(line),
                None => player.progress(),
            }
        };
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(0.1)
                .default_value(progress * 100.0)
        });
        let was_active = line.is_some_and(|line| player.read(cx).active_line() == Some(line));
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
            this.on_slider(event, cx)
        }));
        subscriptions.push(cx.observe_in(&player, window, |this, player, window, cx| {
            this.on_player_changed(&player, window, cx)
        }));
        Self {
            player,
            slider,
            focus: cx.focus_handle().tab_stop(true),
            line,
            duration: Rc::new(Cell::new(Duration::ZERO)),
            pre_play_start: Duration::ZERO,
            was_active,
            _subscriptions: subscriptions,
        }
    }

    /// Updates the clip length the shell is showing, without notifying.
    pub fn set_duration(&self, duration: Duration) {
        self.duration.set(duration);
    }

    /// The Player's playback error for this panel's line or Take.
    pub fn error(&self, cx: &App) -> Option<String> {
        let player = self.player.read(cx);
        match self.line {
            Some(line) => player.error_for_line(line),
            None => player.error(),
        }
        .map(str::to_owned)
    }

    /// Loads a Take's clip metadata so the slider can seek before the first Play.
    pub fn prepare(&mut self, clip: PanelClip, cx: &mut Context<Self>) {
        let line = self.line;
        self.player.update(cx, |player, cx| {
            player.prepare(line, clip.path, clip.duration, cx)
        });
        cx.notify();
    }

    /// Stops playback; the player's change resets the slider and pre-play state.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.player.update(cx, |player, cx| player.stop(cx));
        cx.notify();
    }

    /// The injected clip player this panel drives, for tests.
    #[cfg(test)]
    pub fn player(&self) -> &Entity<ClipPlayer> {
        &self.player
    }

    /// The panel's focus handle, for tests.
    #[cfg(test)]
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// The Player slider's current value, for tests.
    #[cfg(test)]
    pub fn slider_value(&self, cx: &App) -> f32 {
        match self.slider.read(cx).value() {
            SliderValue::Single(value) => value,
            _ => 0.0,
        }
    }

    /// Applies a Player slider drag to `percent`, for tests.
    #[cfg(test)]
    pub fn drag_slider(&mut self, percent: f32, cx: &mut Context<Self>) {
        self.on_slider(&SliderEvent::Change(SliderValue::Single(percent)), cx);
    }

    /// Applies a Player slider release at `percent`, for tests.
    #[cfg(test)]
    pub fn release_slider(&mut self, percent: f32, cx: &mut Context<Self>) {
        self.on_slider(&SliderEvent::Release(SliderValue::Single(percent)), cx);
    }

    /// Whether `player` owns this panel's Script line, or always for a Take.
    fn is_active_on(&self, player: &ClipPlayer) -> bool {
        self.line
            .is_none_or(|line| player.active_line() == Some(line))
    }

    fn on_slider(&mut self, event: &SliderEvent, cx: &mut Context<Self>) {
        let SliderValue::Single(percent) = (match event {
            SliderEvent::Change(value) | SliderEvent::Release(value) => *value,
        }) else {
            return;
        };
        let fraction = (percent / 100.0).clamp(0.0, 1.0);
        let active = self.is_active_on(self.player.read(cx));
        if active {
            self.player.update(cx, |player, cx| match event {
                SliderEvent::Change(_) => player.seek_preview(self.line, fraction, cx),
                SliderEvent::Release(_) => player.seek_release(self.line, fraction, cx),
            });
        } else {
            self.pre_play_start = self.duration.get().mul_f64(fraction.clamp(0., 1.) as f64);
        }
        cx.notify();
    }

    /// Moves the playhead, or the pre-play playhead when this line is not loaded.
    fn seek_by(
        &mut self,
        clip: &PanelClip,
        seconds: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.is_active_on(self.player.read(cx));
        if active {
            let line = self.line;
            self.player
                .update(cx, |player, cx| player.seek_by(line, seconds, cx));
        } else {
            let duration = clip.duration.as_secs_f64();
            self.pre_play_start = Duration::from_secs_f64(
                (self.pre_play_start.as_secs_f64() + seconds as f64).clamp(0., duration),
            );
            if duration > 0. {
                let percent = self.pre_play_start.as_secs_f32() / duration as f32 * 100.0;
                self.slider
                    .update(cx, |state, cx| state.set_value(percent, window, cx));
            }
        }
        cx.notify();
    }

    /// Toggles Play/Pause on `clip`, starting at the line's pre-play playhead.
    pub fn toggle_play(&mut self, clip: PanelClip, cx: &mut Context<Self>) {
        let start = if self.line.is_some() {
            self.pre_play_start
        } else {
            Duration::ZERO
        };
        let line = self.line;
        self.player.update(cx, |player, cx| {
            player.toggle_play_pause(line, clip.path, clip.duration, start, cx);
        });
        self.was_active = true;
        cx.notify();
    }

    /// Handles Space and Left/Right while the Player is focused or playing.
    pub fn on_key_down(
        &mut self,
        clip: Option<PanelClip>,
        typing: bool,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = player_key(event) else {
            return;
        };
        let Some(clip) = clip else {
            return;
        };
        let player_focused = self.focus.contains_focused(window, cx);
        let playing = {
            let player = self.player.read(cx);
            self.is_active_on(player) && player.is_playing()
        };
        if !player_key_active(typing, player_focused, playing) {
            return;
        }
        match player_key_seek(key) {
            Some(seconds) => self.seek_by(&clip, seconds, window, cx),
            None => self.toggle_play(clip, cx),
        }
        consume_player_key(window, cx);
    }

    fn on_player_changed(
        &mut self,
        player: &Entity<ClipPlayer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let player = player.read(cx);
        let progress = match self.line {
            Some(line) if self.is_active_on(player) => {
                self.was_active = true;
                Some(player.progress_for_line(line))
            }
            Some(_) if self.was_active => {
                self.was_active = false;
                self.pre_play_start = Duration::ZERO;
                Some(0.0)
            }
            Some(_) => None,
            None => Some(player.progress()),
        };
        if let Some(progress) = progress {
            self.slider.update(cx, |state, cx| {
                state.set_value(progress * 100.0, window, cx)
            });
        }
        cx.notify();
    }

    /// Renders the shared Player box from this panel's slider and focus.
    pub fn render(
        &self,
        play_id: &'static str,
        view: PlayerPanelView<'_>,
        on_play: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let player = self.player.read(cx);
        let active_line = self.is_active_on(player);
        let playing = view.active && active_line && player.is_playing();
        let position = if self.line.is_some() {
            if active_line {
                player.position()
            } else {
                self.pre_play_start
            }
        } else if view.active {
            player.position()
        } else {
            Duration::ZERO
        };
        player_box(
            play_id,
            PlayerView {
                active: view.active,
                playing,
                position,
                duration: view.duration,
                peaks: view.peaks,
                slider: &self.slider,
                error: view.error,
                focus: &self.focus,
                control: view.control,
            },
            on_play,
            window,
            cx,
        )
    }
}

/// The state the shared player panel renders.
pub(crate) struct PlayerView<'a> {
    pub active: bool,
    pub playing: bool,
    pub position: Duration,
    pub duration: Duration,
    pub peaks: &'a [f32],
    pub slider: &'a Entity<SliderState>,
    pub error: Option<&'a str>,
    pub focus: &'a FocusHandle,
    /// An optional icon control shown before Play/Pause (the Line dialog's Render line).
    pub control: Option<AnyElement>,
}

/// The shared Test voice / Line dialog player panel.
pub(crate) fn player_box(
    play_id: &'static str,
    view: PlayerView<'_>,
    on_play: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let PlayerView {
        active,
        playing,
        position,
        duration,
        peaks,
        slider,
        error,
        focus,
        control,
    } = view;
    let progress = if duration.is_zero() {
        0.0
    } else {
        (position.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0)
    };
    let icon = if playing {
        IconName::Pause
    } else {
        IconName::Play
    };
    let label = if playing { "Pause" } else { "Play" };

    let points: Vec<(usize, f32)> = (0..WAVEFORM_POINTS)
        .map(|index| {
            let peak = if active {
                peaks.get(index).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            (index, peak)
        })
        .collect();
    let waveform = div()
        .id(ElementId::Name(format!("{play_id}-waveform").into()))
        .test_support()
        .relative()
        .w_full()
        .h(px(WAVEFORM_HEIGHT))
        .child(div().absolute().size_full().child(waveform_chart(
            ElementId::Name(format!("{play_id}-waveform-line").into()),
            points.clone(),
            cx.theme().foreground.opacity(0.2),
        )));
    let waveform = if active && progress > 0.0 {
        waveform.child(
            div()
                .id(ElementId::Name(
                    format!("{play_id}-waveform-progress").into(),
                ))
                .test_support()
                .absolute()
                .size_full()
                .child(PrefixClip::new(
                    progress,
                    waveform_chart(
                        ElementId::Name(format!("{play_id}-waveform-progress-line").into()),
                        points,
                        cx.theme().foreground,
                    )
                    .into_any_element(),
                )),
        )
    } else {
        waveform
    };

    let play_tooltip = format!("{label} (Space)");
    let controls = div()
        .flex()
        .items_center()
        .gap_1()
        .when_some(control, |this, control| this.child(control))
        .child(
            row_control_button(play_id, cx)
                .icon(icon)
                .tooltip(play_tooltip.clone())
                .accessibility_label(play_tooltip)
                .disabled(!active)
                .on_click(on_play),
        );
    let row = div()
        .flex()
        .items_center()
        .gap_3()
        .w_full()
        .child(controls)
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.))
                .flex_col()
                .gap_1()
                .child(waveform)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(
                            Slider::new(slider).disabled(!active).accessibility_label(format!(
                                "Playback position \u{2014} Left and Right seek {SEEK_SECONDS} seconds",
                            )),
                        ))
                        .child(
                            Label::new(format!(
                                "{} / {}",
                                time_label(position),
                                time_label(duration)
                            ))
                            .text_sm()
                            .font_family(crate::app::STATUS_FONT)
                            .text_color(cx.theme().muted_foreground),
                        ),
                ),
        );

    let mut player = div()
        .id(ElementId::Name(format!("{play_id}-box").into()))
        .test_support()
        .track_focus(focus)
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .p_3()
        .rounded(cx.theme().radius)
        .bg(cx.theme().muted)
        .border_1()
        .border_color(cx.theme().border)
        .when(!active, |this| this.opacity(0.5))
        .when(focus.is_focused(window), |this| {
            this.focus_ring_style(window, cx)
        })
        .child(row);
    if let Some(error) = error {
        player = player.child(
            Label::new(error.to_owned())
                .text_sm()
                .text_color(cx.theme().danger),
        );
    }
    player.into_any_element()
}

/// Paints its child clipped to the leading `fraction` of its own bounds, so the
/// played waveform keeps the full curve's exact x-domain and geometry.
struct PrefixClip {
    fraction: f32,
    child: AnyElement,
}

impl PrefixClip {
    fn new(fraction: f32, child: AnyElement) -> Self {
        Self {
            fraction: fraction.clamp(0., 1.),
            child,
        }
    }
}

impl Element for PrefixClip {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.fraction >= 1.0 {
            self.child.paint(window, cx);
            return;
        }
        let right = bounds.left() + bounds.size.width * self.fraction;
        let mask = ContentMask {
            bounds: Bounds::from_corners(bounds.origin, gpui_kit::point(right, bounds.bottom())),
        };
        window.with_content_mask(Some(mask), |window| self.child.paint(window, cx));
    }
}

/// One layer of the player's waveform: a fixed-scale smooth curve over the peaks.
fn waveform_chart(
    id: ElementId,
    data: Vec<(usize, f32)>,
    stroke: Hsla,
) -> LineChart<(usize, f32), String, f32> {
    LineChart::new(data)
        .id(id)
        .x(|(index, _)| index.to_string())
        .y(|(_, peak)| *peak)
        .natural()
        .stroke(stroke)
        .point_count(WAVEFORM_POINTS)
        .x_axis(false)
        .grid(false)
        .interactive(false)
        .appear(false)
        .y_domain(0.0, 1.0)
        .y_padding(WAVEFORM_PADDING, WAVEFORM_PADDING)
}

fn time_label(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, time::Duration};

    use super::{
        ClipPlayer, KeyDownEvent, Keystroke, Modifiers, PanelClip, PlayerPanel, PlayerPanelView,
    };
    use gpui_kit::{
        prelude::*, test::TestWindowExt as _, AnyWindowHandle, Context, Entity, IntoElement,
        Render, TestAppContext, Window, WindowOptions,
    };

    fn missing_clip() -> PathBuf {
        std::env::temp_dir().join("bedub-missing-line.wav")
    }

    struct PanelHarness {
        panel: Entity<PlayerPanel>,
        duration: Duration,
    }

    impl Render for PanelHarness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let panel = self.panel.read(cx);
            panel.set_duration(self.duration);
            panel.render(
                "test-play",
                PlayerPanelView {
                    active: true,
                    duration: self.duration,
                    peaks: &[],
                    error: None,
                    control: None,
                },
                |_, _, _| {},
                window,
                cx,
            )
        }
    }

    fn open_panel(
        cx: &mut TestAppContext,
        line: Option<usize>,
        seed: impl FnOnce(&mut ClipPlayer),
    ) -> (AnyWindowHandle, Entity<ClipPlayer>, Entity<PlayerPanel>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(cx);
        });
        let mut handles = None;
        let (window, _root) = cx
            .update(|cx| {
                gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                    let player = cx.new(|_| ClipPlayer::new());
                    player.update(cx, |player, _| seed(player));
                    let panel = cx.new(|cx| PlayerPanel::new(window, cx, player.clone(), line));
                    let player_handle = player.clone();
                    let panel_handle = panel.clone();
                    let harness = cx.new(|_| PanelHarness {
                        panel,
                        duration: Duration::from_secs(10),
                    });
                    handles = Some((player_handle, panel_handle));
                    harness
                })
            })
            .expect("open the test window");
        let (player, panel) = handles.unwrap();
        (window, player, panel)
    }

    fn assert_secs(actual: Duration, expected: f32) {
        assert!(
            (actual.as_secs_f32() - expected).abs() < 0.001,
            "{actual:?} is not {expected}s"
        );
    }

    fn key(key: &str, modifiers: Modifiers) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers,
                key: key.to_owned(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        }
    }

    fn focus_panel(cx: &mut TestAppContext, window: AnyWindowHandle, panel: &Entity<PlayerPanel>) {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let focus = panel.read(cx).focus_handle();
            window.focus(&focus, cx);
            window.render_frame(cx);
        })
        .unwrap();
    }

    #[test]
    fn clipping_peaks_keeps_the_opening_of_the_waveform() {
        let peaks = [0.1, 0.2, 0.3, 0.4];
        assert_eq!(
            crate::player::clip_peaks(&peaks, Duration::from_secs(4), Duration::from_secs(2)),
            vec![0.1, 0.1, 0.2, 0.2]
        );
        assert_eq!(
            crate::player::clip_peaks(&peaks, Duration::from_secs(4), Duration::from_secs(4)),
            peaks
        );
    }

    #[gpui_kit::test]
    fn one_line_plays_at_a_time_and_stop_resets_the_playhead(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let player = cx.new(|_| ClipPlayer::new());
            let path = missing_clip();
            let duration = Duration::from_secs(5);
            player.update(cx, |player, cx| {
                player.play_from_start(0, path.clone(), duration, cx)
            });
            assert_eq!(player.read(cx).active_line(), Some(0));

            player.update(cx, |player, cx| {
                player.play_from_start(1, path.clone(), duration, cx)
            });
            assert_eq!(
                player.read(cx).active_line(),
                Some(1),
                "starting a second line stops the first"
            );
            assert_eq!(player.read(cx).progress_for_line(0), 0.0);

            player.update(cx, |player, cx| player.seek_release(Some(1), 0.5, cx));
            assert!((player.read(cx).progress_for_line(1) - 0.5).abs() < 0.001);
            player.update(cx, |player, cx| player.stop(cx));
            assert_eq!(player.read(cx).active_line(), None);
            assert_eq!(player.read(cx).progress_for_line(1), 0.0);
            assert_eq!(player.read(cx).position(), Duration::ZERO);
        });
    }

    #[gpui_kit::test]
    fn a_dialog_start_position_and_seeks_update_the_playhead(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let player = cx.new(|_| ClipPlayer::new());
            let path = missing_clip();
            let duration = Duration::from_secs(5);
            player.update(cx, |player, cx| {
                player.toggle_play_pause(Some(0), path, duration, Duration::from_secs(2), cx)
            });
            assert_eq!(player.read(cx).position(), Duration::from_secs(2));
            assert!((player.read(cx).progress_for_line(0) - 0.4).abs() < 0.001);

            player.update(cx, |player, cx| player.seek_preview(Some(0), 0.8, cx));
            assert!(
                (player.read(cx).position().as_secs_f32() - 4.0).abs() < 0.001,
                "a preview moves the playhead"
            );
            player.update(cx, |player, cx| player.seek_release(Some(0), 1.5, cx));
            assert_eq!(
                player.read(cx).position(),
                duration,
                "the player clamps a seek past the end"
            );
        });
    }

    #[gpui_kit::test]
    fn a_take_clip_toggles_and_seeks_without_a_line_identity(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let player = cx.new(|_| ClipPlayer::new());
            let path = missing_clip();
            let duration = Duration::from_secs(5);
            player.update(cx, |player, cx| {
                player.prepare(None, path.clone(), duration, cx)
            });
            assert_eq!(player.read(cx).active_line(), None);
            assert_eq!(player.read(cx).progress_for_line(0), 0.0);

            player.update(cx, |player, cx| player.seek_release(None, 0.6, cx));
            assert!((player.read(cx).position().as_secs_f32() - 3.0).abs() < 0.001);

            player.update(cx, |player, cx| {
                player.toggle_play_pause(None, path, duration, Duration::ZERO, cx)
            });
            assert!(
                player.read(cx).error().is_some(),
                "a missing Take reports its playback error"
            );
            assert_eq!(
                player.read(cx).error_for_line(0),
                None,
                "a Take error does not attach to a Script line"
            );
            assert_eq!(player.read(cx).active_line(), None);

            player.update(cx, |player, cx| player.stop(cx));
            assert_eq!(player.read(cx).position(), Duration::ZERO);
        });
    }

    #[gpui_kit::test]
    fn seeking_pauses_without_flipping_the_playing_state(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let duration = Duration::from_secs(5);
            let clip = |playing| {
                let mut player = ClipPlayer::new();
                player.clip = Some(super::PlaybackClip {
                    line: Some(0),
                    path: missing_clip(),
                    duration,
                });
                player.playing = playing;
                player
            };
            let playing = cx.new(|_| clip(true));
            playing.update(cx, |player, cx| player.seek_preview(Some(0), 0.4, cx));
            assert!(
                playing.read(cx).is_playing(),
                "dragging keeps the playing state"
            );
            assert!(
                (playing.read(cx).position().as_secs_f32() - 2.0).abs() < 0.001,
                "the preview follows the drag"
            );
            playing.update(cx, |player, cx| player.seek_release(Some(0), 0.8, cx));
            assert!(
                playing.read(cx).is_playing(),
                "release resumes a playing clip"
            );
            assert!((playing.read(cx).position().as_secs_f32() - 4.0).abs() < 0.001);

            let paused = cx.new(|_| clip(false));
            paused.update(cx, |player, cx| player.seek_preview(Some(0), 0.4, cx));
            paused.update(cx, |player, cx| player.seek_release(Some(0), 0.8, cx));
            assert!(
                !paused.read(cx).is_playing(),
                "seeking a paused clip stays paused"
            );
            assert!((paused.read(cx).position().as_secs_f32() - 4.0).abs() < 0.001);
        });
    }

    #[gpui_kit::test]
    fn keyboard_seeks_step_clamp_and_keep_the_playback_state(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let duration = Duration::from_secs(8);
            let seed = |playing| {
                let mut player = ClipPlayer::new();
                player.clip = Some(super::PlaybackClip {
                    line: Some(0),
                    path: missing_clip(),
                    duration,
                });
                player.playing = playing;
                player.position = Duration::from_secs(2);
                player
            };
            let paused = cx.new(|_| seed(false));
            paused.update(cx, |player, cx| player.seek_by(Some(0), 5., cx));
            assert_eq!(paused.read(cx).position(), Duration::from_secs(7));
            assert!(
                !paused.read(cx).is_playing(),
                "seeking a paused clip stays paused"
            );
            paused.update(cx, |player, cx| player.seek_by(Some(0), 5., cx));
            assert_eq!(
                paused.read(cx).position(),
                duration,
                "a seek clamps to the end"
            );
            paused.update(cx, |player, cx| player.seek_by(Some(0), -5., cx));
            assert_eq!(paused.read(cx).position(), Duration::from_secs(3));
            paused.update(cx, |player, cx| player.seek_by(Some(0), -10., cx));
            assert_eq!(paused.read(cx).position(), Duration::ZERO);

            let playing = cx.new(|_| seed(true));
            playing.update(cx, |player, cx| player.seek_by(Some(0), 5., cx));
            assert_eq!(playing.read(cx).position(), Duration::from_secs(7));
            assert!(
                playing.read(cx).is_playing(),
                "seeking a playing clip keeps playing"
            );
        });
    }

    #[gpui_kit::test]
    fn playback_end_keeps_a_take_clip_and_clears_a_line_clip(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let duration = Duration::from_secs(5);
            let take = cx.new(|cx| {
                let mut player = ClipPlayer::new();
                player.prepare(None, missing_clip(), duration, cx);
                player.playing = true;
                player.ticking = true;
                player.seeking = true;
                player.position = Duration::from_secs(3);
                player
            });
            take.update(cx, |player, _| player.end_playback());
            let take = take.read(cx);
            assert_eq!(take.position(), Duration::ZERO);
            assert!(!take.is_playing());
            assert!(!take.seeking);
            assert!(!take.ticking);
            assert!(take.player.is_none());
            assert!(take.sink.is_none());
            assert_eq!(
                take.clip.as_ref().map(|clip| (clip.line, clip.duration)),
                Some((None, duration)),
                "a Take keeps its clip metadata after playback ends"
            );

            let line = cx.new(|cx| {
                let mut player = ClipPlayer::new();
                player.prepare(Some(0), missing_clip(), duration, cx);
                player.playing = true;
                player.seeking = true;
                player.position = Duration::from_secs(3);
                player
            });
            line.update(cx, |player, _| player.end_playback());
            let line = line.read(cx);
            assert_eq!(line.position(), Duration::ZERO);
            assert!(!line.is_playing());
            assert!(!line.seeking);
            assert!(line.clip.is_none(), "a Script line forgets its clip");
        });
    }

    #[gpui_kit::test]
    fn playback_errors_clear_on_stop_and_before_a_retry(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let player = cx.new(|_| ClipPlayer::new());
            let path = missing_clip();
            let duration = Duration::from_secs(5);
            player.update(cx, |player, cx| {
                player.prepare(None, path.clone(), duration, cx);
                player.set_error(None, "Stale error".to_owned());
            });
            assert_eq!(player.read(cx).error(), Some("Stale error"));

            player.update(cx, |player, cx| {
                player.toggle_play_pause(None, path.clone(), duration, Duration::ZERO, cx)
            });
            let retried = player.read(cx).error().map(str::to_owned);
            assert!(
                retried
                    .as_deref()
                    .is_some_and(|message| message != "Stale error"),
                "a retry clears the stale error before reporting its own"
            );
            player.update(cx, |player, cx| player.stop(cx));
            assert_eq!(player.read(cx).error(), None, "Stop clears the error");

            player.update(cx, |player, cx| {
                player.set_error(None, "Stale error".to_owned());
                player.play_from_start(0, path, duration, cx);
            });
            let started = player.read(cx).error().map(str::to_owned);
            assert!(
                started
                    .as_deref()
                    .is_some_and(|message| message != "Stale error"),
                "starting a clip clears the stale error before reporting its own"
            );
            player.update(cx, |player, cx| player.stop(cx));
            assert_eq!(player.read(cx).error(), None, "Stop clears the error");
        });
    }

    #[gpui_kit::test]
    fn panel_slider_drag_seeks_the_injected_player(cx: &mut TestAppContext) {
        let (_window, player, panel) = open_panel(cx, Some(0), |player| {
            player.test_seed(
                0,
                missing_clip(),
                Duration::from_secs(10),
                true,
                Duration::from_secs(2),
            );
        });
        assert_eq!(
            cx.read(|cx| panel.read(cx).slider_value(cx)),
            20.0,
            "the slider starts at the player's progress"
        );
        cx.update(|cx| {
            panel.update(cx, |panel, cx| panel.drag_slider(50.0, cx));
        });
        assert_secs(cx.read(|cx| player.read(cx).position()), 5.0);
        assert!(
            cx.read(|cx| player.read(cx).is_playing()),
            "dragging keeps the playing state"
        );
        cx.update(|cx| {
            panel.update(cx, |panel, cx| panel.release_slider(80.0, cx));
        });
        assert_secs(cx.read(|cx| player.read(cx).position()), 8.0);
        assert!(cx.read(|cx| player.read(cx).is_playing()));
        assert_eq!(
            cx.read(|cx| panel.read(cx).slider_value(cx)),
            80.0,
            "the slider follows the player's new progress"
        );
    }

    #[gpui_kit::test]
    fn pre_play_playhead_comes_from_the_slider_or_shortcuts(cx: &mut TestAppContext) {
        let (_window, player, panel) = open_panel(cx, Some(1), |player| {
            player.test_seed(
                0,
                missing_clip(),
                Duration::from_secs(10),
                false,
                Duration::ZERO,
            );
        });
        let clip = PanelClip {
            path: missing_clip(),
            duration: Duration::from_secs(10),
        };
        cx.update(|cx| {
            panel.update(cx, |panel, cx| panel.drag_slider(30.0, cx));
        });
        cx.update(|cx| {
            panel.update(cx, |panel, cx| panel.toggle_play(clip.clone(), cx));
        });
        assert_eq!(cx.read(|cx| player.read(cx).active_line()), Some(1));
        assert_secs(cx.read(|cx| player.read(cx).position()), 3.0);

        let (window, player, panel) = open_panel(cx, Some(2), |player| {
            player.test_seed(
                0,
                missing_clip(),
                Duration::from_secs(10),
                false,
                Duration::ZERO,
            );
        });
        focus_panel(cx, window, &panel);
        cx.update_window(window, |_, window, cx| {
            for _ in 0..3 {
                panel.update(cx, |panel, cx| {
                    panel.on_key_down(
                        Some(clip.clone()),
                        false,
                        &key("right", Modifiers::default()),
                        window,
                        cx,
                    )
                });
            }
            panel.update(cx, |panel, cx| {
                panel.on_key_down(
                    Some(clip.clone()),
                    false,
                    &key("left", Modifiers::default()),
                    window,
                    cx,
                )
            });
        })
        .unwrap();
        cx.update(|cx| {
            panel.update(cx, |panel, cx| panel.toggle_play(clip.clone(), cx));
        });
        assert_secs(cx.read(|cx| player.read(cx).position()), 5.0);
    }

    #[gpui_kit::test]
    fn panel_shortcuts_toggle_and_seek_only_when_focused_or_playing_and_not_typing(
        cx: &mut TestAppContext,
    ) {
        let (window, player, panel) = open_panel(cx, Some(0), |player| {
            player.test_seed(
                0,
                missing_clip(),
                Duration::from_secs(10),
                true,
                Duration::from_secs(4),
            );
        });
        let clip = PanelClip {
            path: missing_clip(),
            duration: Duration::from_secs(10),
        };
        cx.update_window(window, |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.on_key_down(
                    Some(clip.clone()),
                    false,
                    &key("space", Modifiers::default()),
                    window,
                    cx,
                )
            });
        })
        .unwrap();
        assert!(
            !cx.read(|cx| player.read(cx).is_playing()),
            "Space pauses a playing clip even when the panel is not focused"
        );

        cx.update(|cx| {
            player.update(cx, |player, _| {
                player.test_seed(
                    0,
                    missing_clip(),
                    Duration::from_secs(10),
                    false,
                    Duration::from_secs(4),
                );
            });
        });
        cx.update_window(window, |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.on_key_down(
                    Some(clip.clone()),
                    false,
                    &key("right", Modifiers::default()),
                    window,
                    cx,
                )
            });
        })
        .unwrap();
        assert_secs(cx.read(|cx| player.read(cx).position()), 4.0);

        cx.update(|cx| {
            player.update(cx, |player, _| {
                player.test_seed(
                    0,
                    missing_clip(),
                    Duration::from_secs(10),
                    true,
                    Duration::from_secs(4),
                );
            });
        });
        focus_panel(cx, window, &panel);
        cx.update_window(window, |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.on_key_down(
                    Some(clip.clone()),
                    true,
                    &key("right", Modifiers::default()),
                    window,
                    cx,
                )
            });
            panel.update(cx, |panel, cx| {
                panel.on_key_down(
                    Some(clip.clone()),
                    true,
                    &key("space", Modifiers::default()),
                    window,
                    cx,
                )
            });
        })
        .unwrap();
        assert_secs(cx.read(|cx| player.read(cx).position()), 4.0);
        assert!(cx.read(|cx| player.read(cx).is_playing()));

        cx.update(|cx| {
            player.update(cx, |player, _| {
                player.test_seed(
                    0,
                    missing_clip(),
                    Duration::from_secs(10),
                    false,
                    Duration::from_secs(4),
                );
            });
        });
        let modified = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        cx.update_window(window, |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.on_key_down(
                    Some(clip.clone()),
                    false,
                    &key("right", modified),
                    window,
                    cx,
                )
            });
            for _ in 0..2 {
                panel.update(cx, |panel, cx| {
                    panel.on_key_down(
                        Some(clip.clone()),
                        false,
                        &key("right", Modifiers::default()),
                        window,
                        cx,
                    )
                });
            }
            for _ in 0..2 {
                panel.update(cx, |panel, cx| {
                    panel.on_key_down(
                        Some(clip.clone()),
                        false,
                        &key("left", Modifiers::default()),
                        window,
                        cx,
                    )
                });
            }
        })
        .unwrap();
        assert_secs(cx.read(|cx| player.read(cx).position()), 0.0);
        assert!(!cx.read(|cx| player.read(cx).is_playing()));
    }

    #[gpui_kit::test]
    fn panel_errors_follow_the_line_or_take_and_prepare_keeps_take_metadata(
        cx: &mut TestAppContext,
    ) {
        let (_window, player, panel) = open_panel(cx, Some(0), |_| {});
        cx.update(|cx| {
            player.update(cx, |player, _| {
                player.set_error(Some(1), "Line 1 failed".to_owned())
            });
        });
        assert_eq!(
            cx.read(|cx| panel.read(cx).error(cx)),
            None,
            "another line's error does not show on this line's panel"
        );
        cx.update(|cx| {
            player.update(cx, |player, _| {
                player.set_error(Some(0), "Line 0 failed".to_owned())
            });
        });
        assert_eq!(
            cx.read(|cx| panel.read(cx).error(cx)),
            Some("Line 0 failed".to_owned())
        );

        let (_window, take_player, take_panel) = open_panel(cx, None, |_| {});
        cx.update(|cx| {
            take_player.update(cx, |player, _| {
                player.set_error(None, "Take failed".to_owned())
            });
        });
        assert_eq!(
            cx.read(|cx| take_panel.read(cx).error(cx)),
            Some("Take failed".to_owned())
        );
        assert_eq!(
            cx.read(|cx| panel.read(cx).error(cx)),
            Some("Line 0 failed".to_owned()),
            "a Take error does not attach to a Script line"
        );

        let duration = Duration::from_secs(10);
        let clip = PanelClip {
            path: missing_clip(),
            duration,
        };
        cx.update(|cx| {
            take_panel.update(cx, |panel, cx| panel.prepare(clip.clone(), cx));
        });
        assert_eq!(
            cx.read(|cx| take_player.read(cx).error().map(str::to_owned)),
            None,
            "prepare clears the previous error"
        );
        assert_eq!(
            cx.read(|cx| take_player.read(cx).active_line()),
            None,
            "a Take panel prepares metadata without a Script line identity"
        );
        cx.update(|cx| {
            take_panel.update(cx, |panel, cx| panel.release_slider(50.0, cx));
        });
        assert_secs(cx.read(|cx| take_player.read(cx).position()), 5.0);
        cx.update(|cx| {
            take_player.update(cx, |player, _| player.end_playback());
        });
        cx.update(|cx| {
            take_panel.update(cx, |panel, cx| panel.release_slider(40.0, cx));
        });
        assert_secs(cx.read(|cx| take_player.read(cx).position()), 4.0);

        let clip = PanelClip {
            path: missing_clip(),
            duration: Duration::from_secs(10),
        };
        let (_window, reset_player, reset_panel) = open_panel(cx, Some(0), |player| {
            player.test_seed(
                0,
                missing_clip(),
                Duration::from_secs(10),
                true,
                Duration::from_secs(5),
            );
        });
        assert_eq!(cx.read(|cx| reset_panel.read(cx).slider_value(cx)), 50.0);
        cx.update(|cx| {
            reset_player.update(cx, |player, cx| {
                player.prepare(Some(1), missing_clip(), Duration::from_secs(10), cx);
            });
        });
        cx.run_until_parked();
        assert_eq!(
            cx.read(|cx| reset_panel.read(cx).slider_value(cx)),
            0.0,
            "another line taking over resets the slider"
        );
        focus_panel(cx, _window, &reset_panel);
        cx.update_window(_window, |_, window, cx| {
            reset_panel.update(cx, |panel, cx| {
                panel.on_key_down(
                    Some(clip.clone()),
                    false,
                    &key("right", Modifiers::default()),
                    window,
                    cx,
                )
            });
        })
        .unwrap();
        cx.update(|cx| {
            reset_player.update(cx, |player, cx| {
                player.prepare(Some(0), missing_clip(), Duration::from_secs(10), cx);
            });
        });
        cx.run_until_parked();
        cx.update(|cx| {
            reset_player.update(cx, |player, cx| {
                player.prepare(Some(1), missing_clip(), Duration::from_secs(10), cx);
            });
        });
        cx.run_until_parked();
        cx.update(|cx| {
            reset_panel.update(cx, |panel, cx| panel.toggle_play(clip, cx));
        });
        assert_secs(cx.read(|cx| reset_player.read(cx).position()), 0.0);
    }
}
