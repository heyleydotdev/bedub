//! Playing rendered Script line audio in process, shared by the row button and
//! the Line dialog.

use std::{fs::File, path::PathBuf, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants as _},
        label::Label,
        slider::{Slider, SliderState},
        ActiveTheme as _, Disableable as _,
    },
    prelude::*,
    *,
};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};

/// Bars in the player's waveform; enough shape for a sentence, little enough to render.
pub(crate) const WAVEFORM_BARS: usize = 56;
/// How often the player samples its own playhead.
const PLAYER_TICK: Duration = Duration::from_millis(50);
/// A quiet waveform bar's height, in px.
const WAVEFORM_BAR_MIN_HEIGHT: f32 = 3.;
/// How much a full-peak sample adds to a waveform bar, in px.
const WAVEFORM_BAR_GAIN: f32 = 25.;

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

    /// A drag in the dialog moves the playhead to `fraction` of the clip without
    /// seeking the decoder yet.
    pub fn seek_preview(&mut self, line: usize, fraction: f32, cx: &mut Context<Self>) {
        let Some(duration) = self
            .clip
            .as_ref()
            .filter(|clip| clip.line == line)
            .map(|clip| clip.duration)
        else {
            return;
        };
        self.seeking = true;
        self.position = duration.mul_f32(fraction.clamp(0., 1.));
        cx.notify();
    }

    /// Releasing the dialog slider applies `fraction` of the clip as a seek.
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
        let sought = self
            .player
            .as_ref()
            .map(|player| player.try_seek(self.position));
        if let Some(Err(error)) = sought {
            self.set_error(line, format!("Could not seek the audio: {error}"));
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

/// The state the shared player panel renders.
pub(crate) struct PlayerView<'a> {
    pub active: bool,
    pub playing: bool,
    pub position: Duration,
    pub duration: Duration,
    pub peaks: &'a [f32],
    pub slider: &'a Entity<SliderState>,
    pub error: Option<&'a str>,
}

/// The shared Test voice / Line dialog player panel.
pub(crate) fn player_box(
    play_id: &'static str,
    view: PlayerView<'_>,
    on_play: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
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

    let mut bars = div().flex().items_end().gap_0p5().h(px(28.)).w_full();
    for index in 0..WAVEFORM_BARS {
        let peak = if active {
            peaks.get(index).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        let played = active && (index as f32 + 0.5) / WAVEFORM_BARS as f32 <= progress;
        bars = bars.child(
            div()
                .flex_1()
                .min_w(px(1.))
                .h(px(
                    WAVEFORM_BAR_MIN_HEIGHT + peak.clamp(0.0, 1.0) * WAVEFORM_BAR_GAIN
                ))
                .rounded(px(1.))
                .bg(if played {
                    cx.theme().foreground
                } else {
                    cx.theme().foreground.opacity(0.2)
                }),
        );
    }

    let row = div()
        .flex()
        .items_center()
        .gap_3()
        .w_full()
        .child(
            Button::new(play_id)
                .ghost()
                .icon(icon)
                .tooltip(label)
                .accessibility_label(label)
                .disabled(!active)
                .on_click(on_play),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.))
                .flex_col()
                .gap_1()
                .child(bars)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().flex_1().child(
                                Slider::new(slider)
                                    .disabled(!active)
                                    .accessibility_label("Playback position"),
                            ),
                        )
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
}
