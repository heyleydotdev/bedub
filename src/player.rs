//! Playing rendered Script line audio in process, shared by the row button and
//! the Line dialog.

use std::{fs::File, path::PathBuf, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        chart::LineChart,
        label::Label,
        slider::{Slider, SliderState},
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
    Toggle,
    Back,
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

/// One line's rendered audio, as loaded from the Project's `audio` folder.
#[derive(Clone, Debug)]
pub(crate) struct LineAudio {
    pub path: PathBuf,
    pub duration: Duration,
    pub peaks: Vec<f32>,
}

#[derive(Clone)]
struct PlaybackClip {
    line: usize,
    path: PathBuf,
    duration: Duration,
}

#[derive(Clone)]
struct PlaybackError {
    line: usize,
    message: String,
}

/// The app's one line playback engine: at most one line is loaded at a time.
pub struct LinePlayer {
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

impl LinePlayer {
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

    pub fn active_line(&self) -> Option<usize> {
        self.clip.as_ref().map(|clip| clip.line)
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn position(&self) -> Duration {
        self.position
    }

    /// The percentage of `line`'s audio heard so far, or 0 when it is not loaded.
    pub fn progress_for_line(&self, line: usize) -> f32 {
        match &self.clip {
            Some(clip) if clip.line == line && !clip.duration.is_zero() => {
                (self.position.as_secs_f32() / clip.duration.as_secs_f32()).clamp(0., 1.)
            }
            _ => 0.,
        }
    }

    /// The playback error the Editor's danger band shows, whichever line failed.
    pub fn error(&self) -> Option<&str> {
        self.error.as_ref().map(|error| error.message.as_str())
    }

    /// The playback error `line` itself failed with, for the Line dialog's player.
    pub fn error_for_line(&self, line: usize) -> Option<&str> {
        self.error
            .as_ref()
            .filter(|error| error.line == line)
            .map(|error| error.message.as_str())
    }

    fn set_error(&mut self, line: usize, message: String) {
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
        self.stop_current();
        self.clip = Some(PlaybackClip {
            line,
            path,
            duration,
        });
        self.start_clip(cx);
        cx.notify();
    }

    /// The dialog's Play/Pause path: resumes a paused line or starts a new one.
    pub fn toggle_play_pause(
        &mut self,
        line: usize,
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
        self.stop_current();
        self.clip = Some(PlaybackClip {
            line,
            path,
            duration,
        });
        self.position = if duration.is_zero() || start >= duration {
            Duration::ZERO
        } else {
            start
        };
        self.start_clip(cx);
        cx.notify();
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

    /// A drag in the dialog pauses audio and moves the playhead to `fraction` of
    /// the clip without seeking the decoder yet.
    pub fn seek_preview(&mut self, line: usize, fraction: f32, cx: &mut Context<Self>) {
        let Some(duration) = self
            .clip
            .as_ref()
            .filter(|clip| clip.line == line)
            .map(|clip| clip.duration)
        else {
            return;
        };
        if !self.seeking {
            if self.playing {
                if let Some(player) = &self.player {
                    player.pause();
                }
            }
            self.seeking = true;
        }
        self.position = duration.mul_f32(fraction.clamp(0., 1.));
        cx.notify();
    }

    /// Moves a paused or playing clip `seconds` from its current position, clamped
    /// to the clip; playback keeps its state.
    pub fn seek_by(&mut self, line: usize, seconds: f32, cx: &mut Context<Self>) {
        if self.seeking {
            return;
        }
        let Some(duration) = self
            .clip
            .as_ref()
            .filter(|clip| clip.line == line)
            .map(|clip| clip.duration)
        else {
            return;
        };
        let target = Duration::from_secs_f64(
            (self.position.as_secs_f64() + seconds as f64).clamp(0., duration.as_secs_f64()),
        );
        self.position = target;
        let mut error = None;
        if let Some(player) = &self.player {
            match player.try_seek(target) {
                Ok(()) => {
                    if self.playing {
                        player.play();
                    }
                }
                Err(cause) => {
                    self.playing = false;
                    error = Some(format!("Could not seek the audio: {cause}"));
                }
            }
        }
        if let Some(error) = error {
            self.set_error(line, error);
        }
        cx.notify();
    }

    /// Releasing the dialog slider applies `fraction` of the clip as a seek,
    /// resuming playback if the drag paused it.
    pub fn seek_release(&mut self, line: usize, fraction: f32, cx: &mut Context<Self>) {
        let Some(duration) = self
            .clip
            .as_ref()
            .filter(|clip| clip.line == line)
            .map(|clip| clip.duration)
        else {
            return;
        };
        self.seeking = false;
        self.position = duration.mul_f32(fraction.clamp(0., 1.));
        let mut error = None;
        if let Some(player) = &self.player {
            match player.try_seek(self.position) {
                Ok(()) => {
                    if self.playing {
                        player.play();
                    }
                }
                Err(cause) => {
                    self.playing = false;
                    error = Some(format!("Could not seek the audio: {cause}"));
                }
            }
        }
        if let Some(error) = error {
            self.set_error(line, error);
        }
        cx.notify();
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
                        this.player = None;
                        this.sink = None;
                        this.playing = false;
                        this.ticking = false;
                        this.position = Duration::ZERO;
                        this.seeking = false;
                        this.clip = None;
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
}

#[cfg(test)]
impl LinePlayer {
    /// Seeds a clip without an audio device, so UI tests can exercise shortcuts.
    pub(crate) fn test_seed(
        &mut self,
        line: usize,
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
    let played_count = if active {
        ((progress * WAVEFORM_POINTS as f32) + 0.5)
            .floor()
            .clamp(0., WAVEFORM_POINTS as f32) as usize
    } else {
        0
    };
    let waveform =
        div()
            .relative()
            .w_full()
            .h(px(WAVEFORM_HEIGHT))
            .child(div().absolute().size_full().child(waveform_chart(
                ElementId::Name(format!("{play_id}-waveform").into()),
                points.clone(),
                cx.theme().foreground.opacity(0.2),
            )));
    let waveform = if played_count > 0 {
        waveform.child(div().absolute().size_full().child(waveform_chart(
            ElementId::Name(format!("{play_id}-waveform-progress").into()),
            points[..played_count].to_vec(),
            cx.theme().foreground,
        )))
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
                            Slider::new(slider).disabled(!active).accessibility_label(
                                "Playback position \u{2014} Left and Right seek 5 seconds",
                            ),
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

    use super::LinePlayer;
    use gpui_kit::{AppContext as _, TestAppContext};

    fn missing_clip() -> PathBuf {
        std::env::temp_dir().join("bedub-missing-line.wav")
    }

    #[gpui_kit::test]
    fn one_line_plays_at_a_time_and_stop_resets_the_playhead(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let player = cx.new(|_| LinePlayer::new());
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

            player.update(cx, |player, cx| player.seek_release(1, 0.5, cx));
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
            let player = cx.new(|_| LinePlayer::new());
            let path = missing_clip();
            let duration = Duration::from_secs(5);
            player.update(cx, |player, cx| {
                player.toggle_play_pause(0, path, duration, Duration::from_secs(2), cx)
            });
            assert_eq!(player.read(cx).position(), Duration::from_secs(2));
            assert!((player.read(cx).progress_for_line(0) - 0.4).abs() < 0.001);

            player.update(cx, |player, cx| player.seek_preview(0, 0.8, cx));
            assert!(
                (player.read(cx).position().as_secs_f32() - 4.0).abs() < 0.001,
                "a preview moves the playhead"
            );
            player.update(cx, |player, cx| player.seek_release(0, 1.5, cx));
            assert_eq!(
                player.read(cx).position(),
                duration,
                "the player clamps a seek past the end"
            );
        });
    }

    #[gpui_kit::test]
    fn seeking_pauses_without_flipping_the_playing_state(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let duration = Duration::from_secs(5);
            let clip = |playing| {
                let mut player = LinePlayer::new();
                player.clip = Some(super::PlaybackClip {
                    line: 0,
                    path: missing_clip(),
                    duration,
                });
                player.playing = playing;
                player
            };
            let playing = cx.new(|_| clip(true));
            playing.update(cx, |player, cx| player.seek_preview(0, 0.4, cx));
            assert!(
                playing.read(cx).is_playing(),
                "dragging keeps the playing state"
            );
            assert!(
                (playing.read(cx).position().as_secs_f32() - 2.0).abs() < 0.001,
                "the preview follows the drag"
            );
            playing.update(cx, |player, cx| player.seek_release(0, 0.8, cx));
            assert!(
                playing.read(cx).is_playing(),
                "release resumes a playing clip"
            );
            assert!((playing.read(cx).position().as_secs_f32() - 4.0).abs() < 0.001);

            let paused = cx.new(|_| clip(false));
            paused.update(cx, |player, cx| player.seek_preview(0, 0.4, cx));
            paused.update(cx, |player, cx| player.seek_release(0, 0.8, cx));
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
                let mut player = LinePlayer::new();
                player.clip = Some(super::PlaybackClip {
                    line: 0,
                    path: missing_clip(),
                    duration,
                });
                player.playing = playing;
                player.position = Duration::from_secs(2);
                player
            };
            let paused = cx.new(|_| seed(false));
            paused.update(cx, |player, cx| player.seek_by(0, 5., cx));
            assert_eq!(paused.read(cx).position(), Duration::from_secs(7));
            assert!(
                !paused.read(cx).is_playing(),
                "seeking a paused clip stays paused"
            );
            paused.update(cx, |player, cx| player.seek_by(0, 5., cx));
            assert_eq!(
                paused.read(cx).position(),
                duration,
                "a seek clamps to the end"
            );
            paused.update(cx, |player, cx| player.seek_by(0, -5., cx));
            assert_eq!(paused.read(cx).position(), Duration::from_secs(3));
            paused.update(cx, |player, cx| player.seek_by(0, -10., cx));
            assert_eq!(paused.read(cx).position(), Duration::ZERO);

            let playing = cx.new(|_| seed(true));
            playing.update(cx, |player, cx| player.seek_by(0, 5., cx));
            assert_eq!(playing.read(cx).position(), Duration::from_secs(7));
            assert!(
                playing.read(cx).is_playing(),
                "seeking a playing clip keeps playing"
            );
        });
    }
}
