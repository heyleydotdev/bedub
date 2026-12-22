//! The shared Script line draft: its text, Start, End and Voice.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    component::{
        button::Button,
        input::Textarea,
        menu::{DropdownMenu as _, PopupMenuItem},
        Disableable as _,
    },
    prelude::*,
    *,
};

use crate::{
    app::{voice_menu_item, voice_select_label, BedubApp},
    script::{self, ScriptLine},
    sinhala_field::{self, SinhalaField, SinhalaFieldEvent},
    time_input::{TimeEdited, TimeInput, TimeInputState},
};

const VOICE_MIN_WIDTH: f32 = 160.;

/// A change to the draft, or a request to submit its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptLineDraftEvent {
    TextChanged,
    TimeChanged,
    VoiceChanged,
    Submitted,
}

impl EventEmitter<ScriptLineDraftEvent> for ScriptLineDraft {}

/// The values a Line dialog opened with, so an untouched legacy line is not rewritten.
struct InitialDraft {
    text: String,
    start_ms: u64,
    end_ms: u64,
    timed: bool,
    voice: Option<String>,
}

/// The unsaved text, Start, End and Voice of one Script line.
pub struct ScriptLineDraft {
    app: WeakEntity<BedubApp>,
    text: Entity<SinhalaField>,
    start: Entity<TimeInputState>,
    end: Entity<TimeInputState>,
    voice: Option<String>,
    initial: Option<InitialDraft>,
    /// Last measured width of the Voice selector, so its menu matches the input.
    voice_width: Rc<Cell<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl ScriptLineDraft {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        app: WeakEntity<BedubApp>,
        drag_speed: f32,
    ) -> Self {
        let start = cx.new(|cx| TimeInputState::new(window, cx).with_drag_speed(drag_speed));
        let end = cx.new(|cx| TimeInputState::new(window, cx).with_drag_speed(drag_speed));
        let text =
            cx.new(|cx| SinhalaField::new(window, cx, app.clone(), "Type the line", Some(3), true));

        let mut subscriptions = Vec::new();
        subscriptions.push(
            cx.subscribe_in(&start, window, |this, _, _: &TimeEdited, _, cx| {
                let start_ms = this.start.read(cx).ms();
                this.end
                    .update(cx, |state, cx| state.set_min_ms(start_ms, cx));
                cx.emit(ScriptLineDraftEvent::TimeChanged);
                cx.notify();
            }),
        );
        subscriptions.push(
            cx.subscribe_in(&end, window, |_, _, _: &TimeEdited, _, cx| {
                cx.emit(ScriptLineDraftEvent::TimeChanged);
                cx.notify();
            }),
        );
        subscriptions.push(cx.subscribe_in(
            &text,
            window,
            |_, _, event: &SinhalaFieldEvent, window, cx| match event {
                SinhalaFieldEvent::Changed => {
                    cx.emit(ScriptLineDraftEvent::TextChanged);
                    cx.notify();
                }
                SinhalaFieldEvent::Submitted => {
                    cx.defer_in(window, |_, _, cx| cx.emit(ScriptLineDraftEvent::Submitted));
                }
            },
        ));

        Self {
            app,
            text,
            start,
            end,
            voice: None,
            initial: None,
            voice_width: Rc::new(Cell::new(px(0.))),
            _subscriptions: subscriptions,
        }
    }

    /// Loads a saved line and remembers it as the draft's starting values.
    pub fn load_line(&mut self, line: &ScriptLine, window: &mut Window, cx: &mut Context<Self>) {
        let (start_ms, end_ms) = script::editable_times(line);
        let timed = script::timeframe(line).is_some();
        self.apply_fields(start_ms, end_ms, &line.text, line.voice.clone(), window, cx);
        // The fields clamp malformed times; an untouched clamped line is not an edit.
        self.initial = Some(InitialDraft {
            text: line.text.clone(),
            start_ms: self.start_ms(cx),
            end_ms: self.end_ms(cx),
            timed,
            voice: line.voice.clone(),
        });
        cx.notify();
    }

    /// Replaces the draft with new-line defaults.
    pub fn set_fields(
        &mut self,
        start_ms: u64,
        end_ms: u64,
        text: &str,
        voice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.initial = None;
        self.apply_fields(start_ms, end_ms, text, voice, window, cx);
        cx.notify();
    }

    fn apply_fields(
        &mut self,
        start_ms: u64,
        end_ms: u64,
        text: &str,
        voice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start
            .update(cx, |state, cx| state.set_ms(start_ms, cx));
        let start_ms = self.start.read(cx).ms();
        self.end.update(cx, |state, cx| {
            state.set_min_ms(start_ms, cx);
            state.set_ms(end_ms, cx);
        });
        self.text
            .update(cx, |field, cx| field.set_value(text, window, cx));
        self.voice = voice;
    }

    /// Replaces only the draft's text, without transliterating it.
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.text
            .update(cx, |field, cx| field.set_value(text, window, cx));
        cx.notify();
    }

    /// Chooses the draft's Voice.
    pub fn set_voice(&mut self, voice: Option<String>, cx: &mut Context<Self>) {
        if self.voice != voice {
            self.voice = voice;
            cx.emit(ScriptLineDraftEvent::VoiceChanged);
            cx.notify();
        }
    }

    pub fn voice(&self) -> Option<&str> {
        self.voice.as_deref()
    }

    pub fn text(&self, cx: &App) -> String {
        self.text.read(cx).value(cx)
    }

    pub fn start_ms(&self, cx: &App) -> u64 {
        self.start.read(cx).ms()
    }

    pub fn end_ms(&self, cx: &App) -> u64 {
        self.end.read(cx).ms()
    }

    /// Whether the draft differs from the line it was loaded from.
    pub fn edited(&self, cx: &App) -> bool {
        let Some(initial) = &self.initial else {
            return false;
        };
        self.text(cx) != initial.text
            || self.start_ms(cx) != initial.start_ms
            || self.end_ms(cx) != initial.end_ms
            || self.voice != initial.voice
    }

    /// The draft's Start-to-End span, when the line is timed or its times were edited.
    pub fn timeframe(&self, cx: &App) -> Option<Duration> {
        let start = self.start_ms(cx);
        let end = self.end_ms(cx);
        if let Some(initial) = &self.initial {
            if !initial.timed && start == initial.start_ms && end == initial.end_ms {
                return None;
            }
        }
        (end > start).then(|| Duration::from_millis(end - start))
    }

    /// The Script line this draft describes, or why it cannot be saved.
    pub fn line(&self, cx: &App) -> Result<ScriptLine, String> {
        script::line_from_fields(
            self.start_ms(cx),
            self.end_ms(cx),
            &self.text(cx),
            self.voice.clone(),
        )
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.read(cx).focus_handle(cx)
    }

    /// Whether the text field or either time field owns the keyboard.
    pub fn is_typing(&self, window: &Window, cx: &App) -> bool {
        self.text.read(cx).is_focused(window, cx)
            || self.start.read(cx).is_focused(window)
            || self.end.read(cx).is_focused(window)
    }

    pub fn reset_text_typing(&mut self, cx: &mut Context<Self>) {
        self.text.update(cx, |field, cx| field.reset_typing(cx));
    }

    pub fn set_drag_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        self.start
            .update(cx, |state, cx| state.set_drag_speed(speed, cx));
        self.end
            .update(cx, |state, cx| state.set_drag_speed(speed, cx));
    }

    /// The draft's text area, ready for the caller's layout.
    pub fn textarea(&self, cx: &App) -> Textarea {
        self.text.read(cx).textarea()
    }

    /// Sets the draft's End, keeping the minimum Start floor.
    pub fn set_end_ms(&mut self, ms: u64, cx: &mut Context<Self>) {
        self.end.update(cx, |state, cx| state.set_ms(ms, cx));
        cx.notify();
    }

    #[cfg(test)]
    pub fn set_start_ms(&mut self, ms: u64, cx: &mut Context<Self>) {
        self.start.update(cx, |state, cx| state.set_ms(ms, cx));
        cx.notify();
    }

    #[cfg(test)]
    pub fn replace_text_in_range(
        &mut self,
        range: Option<std::ops::Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text.update(cx, |field, cx| {
            field.replace_text_in_range(range, text, window, cx)
        });
    }
}

/// The ids and layout choices a shell gives the shared Start, End, Voice and Input mode row.
pub struct ControlsOptions<'a> {
    pub start_id: &'static str,
    pub end_id: &'static str,
    pub voice_id: &'static str,
    pub voice_dot_id: &'static str,
    pub input_mode_id: &'static str,
    pub disabled: bool,
    pub voice_anchor: Anchor,
    /// Fill the row and measure the selector; otherwise keep a fixed-width column.
    pub fill_voice: bool,
    pub sinhala_input: bool,
    pub downloaded: &'a [&'static str],
}

/// The shared Start, End, Voice and Input mode controls for a Script line draft.
pub fn controls(draft: &Entity<ScriptLineDraft>, options: ControlsOptions<'_>, cx: &App) -> Div {
    let ControlsOptions {
        start_id,
        end_id,
        voice_id,
        voice_dot_id,
        input_mode_id,
        disabled,
        voice_anchor,
        fill_voice,
        sinhala_input,
        downloaded,
    } = options;
    let (app, start, end, text_field, voice_width) = {
        let draft = draft.read(cx);
        (
            draft.app.clone(),
            draft.start.clone(),
            draft.end.clone(),
            draft.text.clone(),
            draft.voice_width.clone(),
        )
    };
    let voice = voice_select_label(voice_dot_id, draft.read(cx).voice(), downloaded);
    let menu_view = draft.clone();
    let menu_width = voice_width.clone();
    let measure_width = voice_width;

    let voice_button = Button::new(voice_id)
        .child(voice)
        .w_full()
        .justify_start()
        .dropdown_caret(true)
        .tooltip("Voice")
        .accessibility_label("Voice")
        .disabled(disabled)
        .dropdown_menu_with_anchor(voice_anchor, move |menu, _, cx| {
            let names = app
                .read_with(cx, |app, _| app.downloaded_voice_names())
                .unwrap_or_default();
            let width = if fill_voice {
                px(menu_width.get().as_f32().max(VOICE_MIN_WIDTH))
            } else {
                px(VOICE_MIN_WIDTH)
            };
            let mut menu = menu.min_w(width);
            if fill_voice {
                menu = menu.max_w(width);
            }
            if names.is_empty() {
                return menu.item(PopupMenuItem::new("No downloaded voices").disabled(true));
            }
            for name in names {
                let chosen = name.to_owned();
                let view = menu_view.clone();
                menu = menu.item(voice_menu_item(name).on_click(move |_, _, cx| {
                    view.update(cx, |draft, cx| draft.set_voice(Some(chosen.clone()), cx));
                }));
            }
            menu
        });

    let voice_box = if fill_voice {
        div()
            .flex_1()
            .min_w(px(0.))
            .on_prepaint(move |bounds, _, _| {
                measure_width.set(bounds.size.width);
            })
            .child(voice_button)
    } else {
        div().w(px(VOICE_MIN_WIDTH)).flex_none().child(voice_button)
    };

    div()
        .flex()
        .items_center()
        .child(
            div()
                .flex_none()
                .child(TimeInput::new(&start, start_id, "Start").disabled(disabled)),
        )
        .child(
            div()
                .flex_none()
                .child(TimeInput::new(&end, end_id, "End").disabled(disabled)),
        )
        .child(voice_box)
        .child(sinhala_field::input_mode_button(
            &text_field,
            input_mode_id,
            disabled,
            sinhala_input,
        ))
}
