//! The Composer's time fields: one `HH:MM:SS.mmm` value edited segment by segment.

use std::sync::Arc;

use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::{ActiveTheme as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, App, Context, DragMoveEvent, ElementId, Empty, Entity, EventEmitter, FocusHandle,
    Focusable, FontFeatures, IntoElement, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, Render, RenderOnce, Role, SharedString, TestSupportExt as _, Window,
};

use crate::{app::STATUS_FONT, script};

/// The key context of a time field's own bindings.
pub const CONTEXT: &str = "composer-time";

const MAX_MS: u64 = 99 * 3_600_000 + 59 * 60_000 + 59_000 + 999;

/// The Time field drag speed stops, as units moved per pixel of horizontal drag.
pub const DRAG_SPEEDS: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];

/// The speed stop index for a stored multiplier, defaulting to 1x.
pub fn drag_speed_stop(speed: f32) -> usize {
    if !speed.is_finite() || speed <= 0.0 {
        return 2;
    }
    let mut best = 0;
    let mut best_distance = f32::INFINITY;
    for (index, stop) in DRAG_SPEEDS.iter().enumerate() {
        let distance = (speed - stop).abs();
        if distance < best_distance {
            best = index;
            best_distance = distance;
        }
    }
    best
}

/// The speed multiplier for a slider stop index.
pub fn drag_speed_at(index: usize) -> f32 {
    DRAG_SPEEDS[index.min(DRAG_SPEEDS.len() - 1)]
}

/// Snaps a loaded or chosen speed to a stop so dragging cannot stall or reverse.
pub fn normalize_drag_speed(speed: f32) -> f32 {
    drag_speed_at(drag_speed_stop(speed))
}

/// The speed shown beside the slider, numbers only.
pub fn drag_speed_label(speed: f32) -> String {
    format!("{}\u{00d7}", normalize_drag_speed(speed))
}

/// Whole segment units moved by a pointer drag of `pixels` at `speed`.
fn scrub_delta(pixels: f32, speed: f32) -> i64 {
    (pixels * speed).trunc() as i64
}

gpui_kit::actions!(
    bedub,
    [
        NextTimeSegment,
        PreviousTimeSegment,
        IncrementTimeSegment,
        DecrementTimeSegment,
        ClearTimeSegment
    ]
);

/// Binds the time field's keys; `Enter` submits the Composer's draft.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", IncrementTimeSegment, Some(CONTEXT)),
        KeyBinding::new("down", DecrementTimeSegment, Some(CONTEXT)),
        KeyBinding::new("left", PreviousTimeSegment, Some(CONTEXT)),
        KeyBinding::new("right", NextTimeSegment, Some(CONTEXT)),
        KeyBinding::new("backspace", ClearTimeSegment, Some(CONTEXT)),
        KeyBinding::new("delete", ClearTimeSegment, Some(CONTEXT)),
        KeyBinding::new("enter", crate::app::SubmitLine, Some(CONTEXT)),
    ]);
}

/// One editable number of the time; a value stops at `99:59:59.999`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Segment {
    Hours,
    Minutes,
    Seconds,
    Millis,
}

impl Segment {
    const ALL: [Self; 4] = [Self::Hours, Self::Minutes, Self::Seconds, Self::Millis];

    fn unit(self) -> u64 {
        match self {
            Self::Hours => 3_600_000,
            Self::Minutes => 60_000,
            Self::Seconds => 1_000,
            Self::Millis => 1,
        }
    }

    fn max(self) -> u64 {
        match self {
            Self::Hours => 99,
            Self::Minutes | Self::Seconds => 59,
            Self::Millis => 999,
        }
    }

    fn digits(self) -> u32 {
        match self {
            Self::Millis => 3,
            _ => 2,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Hours => "hours",
            Self::Minutes => "minutes",
            Self::Seconds => "seconds",
            Self::Millis => "millis",
        }
    }

    fn index(self) -> isize {
        match self {
            Self::Hours => 0,
            Self::Minutes => 1,
            Self::Seconds => 2,
            Self::Millis => 3,
        }
    }
}

/// The pure editing rules of a time field, apart from focus so they test without a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Editor {
    ms: u64,
    segment: Segment,
    /// The digits typed into the selected segment so far, with their count.
    typed: Option<(u64, u32)>,
}

impl Editor {
    fn new() -> Self {
        Self {
            ms: 0,
            segment: Segment::Hours,
            typed: None,
        }
    }

    fn value(&self, segment: Segment) -> u64 {
        self.ms / segment.unit() % (segment.max() + 1)
    }

    fn set_ms(&mut self, ms: u64) -> bool {
        // A line saved above the ceiling still opens on a value the field can edit.
        let ms = ms.min(MAX_MS);
        if self.ms == ms {
            return false;
        }
        self.ms = ms;
        self.typed = None;
        true
    }

    fn select(&mut self, segment: Segment) {
        self.segment = segment;
        self.typed = None;
    }

    /// Select the segment `offset` places away, stopping at either end.
    fn move_segment(&mut self, offset: isize) -> bool {
        let last = Segment::ALL.len() as isize - 1;
        let next = Segment::ALL[(self.segment.index() + offset).clamp(0, last) as usize];
        if next == self.segment {
            return false;
        }
        self.select(next);
        true
    }

    /// Step the selected segment, carrying into its neighbours and clamping at the ends.
    fn step(&mut self, delta: i64) {
        self.typed = None;
        let step = delta as i128 * self.segment.unit() as i128;
        self.ms = (self.ms as i128 + step).clamp(0, MAX_MS as i128) as u64;
    }

    /// The value a horizontal drag of `segment` by `delta` units from `from` lands on.
    fn scrub(&mut self, segment: Segment, from: u64, delta: i64) {
        self.typed = None;
        let ms = from as i128 + delta as i128 * segment.unit() as i128;
        self.ms = ms.clamp(0, MAX_MS as i128) as u64;
    }

    /// Type one digit into the selected segment, advancing once it cannot take another.
    fn input_digit(&mut self, digit: u64) {
        let max = self.segment.max();
        let (value, count) = match self.typed {
            Some((typed, count)) => (typed * 10 + digit, count + 1),
            None => (digit, 1),
        };
        self.ms = self.with_value(self.segment, value);
        if count == self.segment.digits() || value * 10 > max {
            self.typed = None;
            self.move_segment(1);
        } else {
            self.typed = Some((value, count));
        }
    }

    /// Reset the selected segment to zero.
    fn clear_segment(&mut self) {
        self.typed = None;
        self.ms = self.with_value(self.segment, 0);
    }

    /// The whole value with one segment replaced.
    fn with_value(&self, segment: Segment, value: u64) -> u64 {
        let unit = segment.unit();
        let current = self.value(segment) * unit;
        self.ms
            .saturating_sub(current)
            .saturating_add(value * unit)
            .min(MAX_MS)
    }
}

/// The value and selected segment of one Composer time field.
pub struct TimeInputState {
    focus_handle: FocusHandle,
    editor: Editor,
    /// The segment under a press and the value and pointer `x` it started at.
    scrub: Option<Scrub>,
    /// Units moved per pixel while scrubbing.
    drag_speed: f32,
}

/// One pending drag: the pressed segment, its value at the press, and the press's `x`.
#[derive(Clone, Copy)]
struct Scrub {
    segment: Segment,
    from: u64,
    x: f32,
}

/// A drag on one time field; the name lets a sibling field ignore it.
#[derive(Clone, Copy)]
struct ScrubDrag(&'static str);

impl Render for ScrubDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// A user edit changed the field's value.
#[derive(Clone, Copy, Debug)]
pub struct TimeEdited;

impl EventEmitter<TimeEdited> for TimeInputState {}

impl TimeInputState {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            editor: Editor::new(),
            scrub: None,
            drag_speed: 1.0,
        }
    }

    /// Scale horizontal drags by `speed` units per pixel.
    pub fn with_drag_speed(mut self, speed: f32) -> Self {
        self.drag_speed = normalize_drag_speed(speed);
        self
    }

    /// Change how fast drags scrub without resetting the field's value.
    pub fn set_drag_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        let speed = normalize_drag_speed(speed);
        if self.drag_speed != speed {
            self.drag_speed = speed;
            cx.notify();
        }
    }

    /// Whether the field itself has keyboard focus.
    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    /// The field's value in milliseconds.
    pub fn ms(&self) -> u64 {
        self.editor.ms
    }

    /// Replace the value; the owner supplies it, so no user edit is recorded.
    pub fn set_ms(&mut self, ms: u64, cx: &mut Context<Self>) {
        if self.editor.set_ms(ms) {
            cx.notify();
        }
    }

    fn edit(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Editor)) {
        let before = self.editor.ms;
        edit(&mut self.editor);
        if self.editor.ms != before {
            cx.emit(TimeEdited);
        }
        cx.notify();
    }

    fn select_segment(&mut self, segment: Segment, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        self.editor.select(segment);
        cx.notify();
    }

    /// Record where a drag on `segment` starts, at the press so the threshold pixels count too.
    fn start_scrub(&mut self, segment: Segment, x: f32) {
        self.scrub = Some(Scrub {
            segment,
            from: self.editor.ms,
            x,
        });
    }

    /// Move the pressed segment one unit per pixel of horizontal pointer travel.
    fn scrub_to(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(scrub) = self.scrub else {
            return;
        };
        let delta = scrub_delta(x - scrub.x, self.drag_speed);
        self.edit(cx, |editor| editor.scrub(scrub.segment, scrub.from, delta));
    }

    fn on_increment(&mut self, _: &IncrementTimeSegment, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |editor| editor.step(1));
    }

    fn on_decrement(&mut self, _: &DecrementTimeSegment, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |editor| editor.step(-1));
    }

    fn on_next(&mut self, _: &NextTimeSegment, _: &mut Window, cx: &mut Context<Self>) {
        if self.editor.move_segment(1) {
            cx.notify();
        }
    }

    fn on_previous(&mut self, _: &PreviousTimeSegment, _: &mut Window, cx: &mut Context<Self>) {
        if self.editor.move_segment(-1) {
            cx.notify();
        }
    }

    fn on_clear(&mut self, _: &ClearTimeSegment, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, Editor::clear_segment);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.scrub = None;
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        let mut chars = keystroke.key.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            return;
        };
        let Some(digit) = ch.to_digit(10) else {
            return;
        };
        window.prevent_default();
        cx.stop_propagation();
        self.edit(cx, |editor| editor.input_digit(digit as u64));
    }
}

impl Focusable for TimeInputState {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Digits of equal width, so a segment keeps its width as it steps.
fn tabular_figures() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)]))
}

/// A `HH:MM:SS.mmm` field whose segments are selected and edited in place.
#[derive(IntoElement)]
pub struct TimeInput {
    id: &'static str,
    state: Entity<TimeInputState>,
    label: &'static str,
    disabled: bool,
}

impl TimeInput {
    pub fn new(state: &Entity<TimeInputState>, id: &'static str, label: &'static str) -> Self {
        Self {
            id,
            state: state.clone(),
            label,
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for TimeInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state.read(cx);
        let editor = state.editor;
        let focus_handle = state.focus_handle.clone();
        let field = self.id;
        let disabled = self.disabled;
        let focused = !disabled && focus_handle.is_focused(window);
        let theme = cx.theme();
        let selected = theme.selection;

        let mut root = div()
            .id(self.id)
            .test_support()
            .role(Role::TimeInput)
            .aria_label(self.label)
            .aria_value(SharedString::from(script::format_time(editor.ms)))
            .when(!disabled, |this| {
                this.track_focus(&focus_handle.clone().tab_stop(true))
                    .key_context(CONTEXT)
            })
            .flex()
            .w_full()
            .items_center()
            .h_8()
            .px_2p5()
            .text_sm()
            .font_family(STATUS_FONT)
            .font_features(tabular_figures())
            .bg(theme.input_background())
            .text_color(theme.foreground)
            .border_1()
            .border_color(theme.input)
            .rounded(theme.radius)
            .when(disabled, |this| this.opacity(0.5).cursor_default())
            .when(focused, |this| this.focus_ring_style(window, cx));
        if !disabled {
            root = root
                .on_action(window.listener_for(&self.state, TimeInputState::on_increment))
                .on_action(window.listener_for(&self.state, TimeInputState::on_decrement))
                .on_action(window.listener_for(&self.state, TimeInputState::on_next))
                .on_action(window.listener_for(&self.state, TimeInputState::on_previous))
                .on_action(window.listener_for(&self.state, TimeInputState::on_clear))
                .on_mouse_up(
                    MouseButton::Left,
                    window.listener_for(&self.state, TimeInputState::on_mouse_up),
                )
                .on_key_down(window.listener_for(&self.state, TimeInputState::on_key_down))
                .on_drag_move(window.listener_for(
                    &self.state,
                    move |state, event: &DragMoveEvent<ScrubDrag>, _, cx| {
                        if event.drag(cx).0 == field {
                            state.scrub_to(f32::from(event.event.position.x), cx);
                        }
                    },
                ))
                .on_mouse_down(MouseButton::Left, {
                    let state = self.state.clone();
                    let focus_handle = focus_handle.clone();
                    move |_: &MouseDownEvent, window, cx| {
                        focus_handle.focus(window, cx);
                        state.update(cx, |state, cx| {
                            state.select_segment(Segment::Hours, window, cx)
                        });
                    }
                });
        }

        for (ix, segment) in Segment::ALL.iter().copied().enumerate() {
            if ix > 0 {
                root = root.child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(if segment == Segment::Millis { "." } else { ":" }),
                );
            }
            let state = self.state.clone();
            let focus_handle = focus_handle.clone();
            let mut segment_el = div()
                .id(ElementId::Name(
                    format!("{}-{}", self.id, segment.name()).into(),
                ))
                .test_support()
                .px(px(1.))
                .rounded(theme.radius / 2.)
                .when(focused && editor.segment == segment, |this| {
                    this.bg(selected)
                })
                .child(format!(
                    "{:0width$}",
                    editor.value(segment),
                    width = segment.digits() as usize
                ));
            if !disabled {
                segment_el = segment_el
                    .cursor_ew_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        move |event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            focus_handle.focus(window, cx);
                            state.update(cx, |state, cx| {
                                state.select_segment(segment, window, cx);
                                state.start_scrub(segment, f32::from(event.position.x));
                            });
                        },
                    )
                    .on_drag(ScrubDrag(field), move |_, _, _, cx| {
                        cx.new(|_| ScrubDrag(field))
                    });
            }
            root = root.child(segment_el);
        }

        root.a11y_disabled(disabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Editor {
        let mut editor = Editor::new();
        editor.set_ms(ms);
        editor
    }

    #[test]
    fn stepping_a_segment_carries_into_its_neighbour() {
        let mut editor = at(59_999);

        editor.select(Segment::Seconds);
        editor.step(1);
        assert_eq!(editor.ms, 60_999, "59.999 + 1s rolls into the minute");

        editor.step(-1);
        assert_eq!(editor.ms, 59_999);
    }

    #[test]
    fn stepping_clamps_at_the_ends_of_the_field() {
        let mut editor = at(0);
        editor.select(Segment::Minutes);
        editor.step(-1);
        assert_eq!(editor.ms, 0, "a time cannot go below zero");

        let mut editor = at(MAX_MS);
        editor.select(Segment::Millis);
        editor.step(1);
        assert_eq!(editor.ms, MAX_MS, "the field stops at its largest time");
    }

    #[test]
    fn a_time_loaded_above_the_ceiling_clamps() {
        let mut editor = Editor::new();

        editor.set_ms(u64::MAX);

        assert_eq!(
            editor.ms, MAX_MS,
            "a saved time beyond 99 hours opens clamped"
        );
    }

    #[test]
    fn scrubbing_steps_the_pressed_segment_and_clamps() {
        let mut editor = at(59_999);

        editor.scrub(Segment::Seconds, 59_999, 1);
        assert_eq!(editor.ms, 60_999, "a scrub carries like a key step");

        editor.scrub(Segment::Seconds, 1_000, -5);
        assert_eq!(editor.ms, 0, "a scrub cannot go below zero");

        editor.scrub(Segment::Hours, MAX_MS, 1);
        assert_eq!(editor.ms, MAX_MS, "a scrub stops at the largest time");
    }

    #[test]
    fn typed_digits_fill_the_segment_and_advance() {
        let mut editor = Editor::new();

        for digit in [0, 1, 1, 2, 3, 0, 5, 0, 0] {
            editor.input_digit(digit);
        }

        assert_eq!(editor.ms, 3_600_000 + 12 * 60_000 + 30 * 1_000 + 500);
        assert_eq!(
            editor.segment,
            Segment::Millis,
            "the last segment stays selected once it is complete"
        );
    }

    #[test]
    fn a_digit_that_cannot_start_a_two_digit_value_completes_the_segment() {
        let mut editor = Editor::new();
        editor.select(Segment::Minutes);

        editor.input_digit(6);

        assert_eq!(editor.value(Segment::Minutes), 6);
        assert_eq!(
            editor.segment,
            Segment::Seconds,
            "typing 6 cannot become 60, so minutes is done"
        );
    }

    #[test]
    fn clearing_a_segment_zeroes_only_that_segment() {
        let mut editor = at(12 * 3_600_000 + 34 * 60_000 + 56 * 1_000 + 789);
        editor.select(Segment::Minutes);

        editor.clear_segment();

        assert_eq!(editor.ms, 12 * 3_600_000 + 56 * 1_000 + 789);
    }

    #[test]
    fn moving_stops_at_the_first_and_last_segments() {
        let mut editor = Editor::new();
        assert!(!editor.move_segment(-1), "hours is the first segment");

        editor.select(Segment::Millis);
        assert!(!editor.move_segment(1), "millis is the last segment");
        assert!(editor.move_segment(-1));
        assert_eq!(editor.segment, Segment::Seconds);
    }

    #[test]
    fn drag_speed_scales_whole_segment_units() {
        assert_eq!(scrub_delta(30., 0.25), 7);
        assert_eq!(scrub_delta(30., 0.5), 15);
        assert_eq!(scrub_delta(30., 1.), 30);
        assert_eq!(scrub_delta(30., 2.), 60);
        assert_eq!(scrub_delta(30., 4.), 120);
        assert_eq!(scrub_delta(-4., 0.25), -1);
        assert_eq!(
            scrub_delta(2., 0.25),
            0,
            "a short drag waits for a full unit"
        );
    }

    #[test]
    fn drag_speed_stops_default_and_snap() {
        assert_eq!(drag_speed_label(0.25), "0.25\u{00d7}");
        assert_eq!(drag_speed_label(0.5), "0.5\u{00d7}");
        assert_eq!(drag_speed_label(1.0), "1\u{00d7}");
        assert_eq!(drag_speed_label(2.0), "2\u{00d7}");
        assert_eq!(drag_speed_label(4.0), "4\u{00d7}");
        assert_eq!(normalize_drag_speed(0.0), 1.0);
        assert_eq!(normalize_drag_speed(f32::NAN), 1.0);
        assert_eq!(normalize_drag_speed(3.0), 2.0);
    }
}
