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
    /// The draft's text changed.
    TextChanged,
    /// The draft's Start or End changed.
    TimeChanged,
    /// The draft's Voice was chosen or changed.
    VoiceChanged,
    /// The user pressed Enter in the draft's text field.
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
    /// An empty draft with new-line defaults, using `drag_speed` for its time fields.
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
        self.remember_initial(timed, cx);
        cx.notify();
    }

    /// Replaces the draft with new-line defaults and remembers them as its starting values.
    pub fn set_fields(
        &mut self,
        start_ms: u64,
        end_ms: u64,
        text: &str,
        voice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_fields(start_ms, end_ms, text, voice, window, cx);
        let timed = self.end_ms(cx) > self.start_ms(cx);
        self.remember_initial(timed, cx);
        cx.notify();
    }

    fn remember_initial(&mut self, timed: bool, cx: &App) {
        let start_ms = self.start_ms(cx);
        let end_ms = self.end_ms(cx);
        self.initial = Some(InitialDraft {
            text: self.text(cx),
            start_ms,
            end_ms,
            timed,
            voice: self.voice.clone(),
        });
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
    #[cfg(test)]
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.text
            .update(cx, |field, cx| field.set_value(text, window, cx));
        cx.notify();
    }

    /// Chooses the draft's Voice, emitting only when it changes, for tests.
    #[cfg(test)]
    pub fn set_voice(&mut self, voice: Option<String>, cx: &mut Context<Self>) {
        if self.voice != voice {
            self.choose_voice(voice, cx);
        }
    }

    /// Records a Voice choice from a selector, emitting even when it is already current.
    pub fn choose_voice(&mut self, voice: Option<String>, cx: &mut Context<Self>) {
        self.voice = voice;
        cx.emit(ScriptLineDraftEvent::VoiceChanged);
        cx.notify();
    }

    /// The draft's selected Voice name.
    pub fn voice(&self) -> Option<&str> {
        self.voice.as_deref()
    }

    /// The draft's current text.
    pub fn text(&self, cx: &App) -> String {
        self.text.read(cx).value(cx)
    }

    /// The draft's Start in milliseconds.
    pub fn start_ms(&self, cx: &App) -> u64 {
        self.start.read(cx).ms()
    }

    /// The draft's End in milliseconds.
    pub fn end_ms(&self, cx: &App) -> u64 {
        self.end.read(cx).ms()
    }

    /// Whether the draft differs from the line or defaults it was loaded with.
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

    /// The focus handle of the draft's text field.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.read(cx).focus_handle(cx)
    }

    /// Whether the text field or either time field owns the keyboard.
    pub fn is_typing(&self, window: &Window, cx: &App) -> bool {
        self.text.read(cx).is_focused(window, cx)
            || self.start.read(cx).is_focused(window)
            || self.end.read(cx).is_focused(window)
    }

    /// Drops the in-progress Latin word in the draft's text field.
    pub fn reset_text_typing(&mut self, cx: &mut Context<Self>) {
        self.text.update(cx, |field, cx| field.reset_typing(cx));
    }

    /// Sets the Time field drag speed for both Start and End.
    pub fn set_drag_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        self.start
            .update(cx, |state, cx| state.set_drag_speed(speed, cx));
        self.end
            .update(cx, |state, cx| state.set_drag_speed(speed, cx));
    }

    /// The draft's text area, ready for the caller's layout.
    pub fn textarea(&self, cx: &App) -> Textarea {
        self.text.read(cx).textarea().aria_label("Text").w_full()
    }

    /// Sets the draft's End, keeping the minimum Start floor.
    pub fn set_end_ms(&mut self, ms: u64, cx: &mut Context<Self>) {
        self.end.update(cx, |state, cx| state.set_ms(ms, cx));
        cx.notify();
    }

    /// Sets the draft's Start to `ms`, for tests.
    #[cfg(test)]
    pub fn set_start_ms(&mut self, ms: u64, cx: &mut Context<Self>) {
        self.start.update(cx, |state, cx| state.set_ms(ms, cx));
        cx.notify();
    }

    /// Replaces a range of the draft's text as if typed, for tests.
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
    /// Element id for the Start time field.
    pub start_id: &'static str,
    /// Element id for the End time field.
    pub end_id: &'static str,
    /// Element id for the Voice selector button.
    pub voice_id: &'static str,
    /// Element id for the Voice selector's Model dot.
    pub voice_dot_id: &'static str,
    /// Element id for the Input mode toggle.
    pub input_mode_id: &'static str,
    /// Whether the whole control row is disabled.
    pub disabled: bool,
    /// Where the Voice menu opens relative to its selector.
    pub voice_anchor: Anchor,
    /// Fill the row and measure the selector; otherwise keep a fixed-width column.
    pub fill_voice: bool,
    /// Whether Sinhala Input mode is on, for the Input mode toggle.
    pub sinhala_input: bool,
    /// Names of downloaded Voices offered by the Voice menu.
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
                    view.update(cx, |draft, cx| draft.choose_voice(Some(chosen.clone()), cx));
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

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::{
        div, prelude::*, px, test::TestWindowExt as _, Anchor, AnyWindowHandle, Context, Entity,
        IntoElement, Render, TestAppContext, Window, WindowOptions,
    };

    use super::{controls, ControlsOptions, ScriptLineDraft, ScriptLineDraftEvent};
    use crate::{
        app::BedubApp,
        script::{self, ScriptLine},
    };

    struct DraftHarness {
        app: Entity<BedubApp>,
        draft: Entity<ScriptLineDraft>,
    }

    impl Render for DraftHarness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let sinhala = self.app.read(cx).sinhala_input();
            let controls = controls(
                &self.draft,
                ControlsOptions {
                    start_id: "draft-start",
                    end_id: "draft-end",
                    voice_id: "draft-voice",
                    voice_dot_id: "draft-voice-dot",
                    input_mode_id: "draft-input-mode",
                    disabled: false,
                    voice_anchor: Anchor::TopLeft,
                    fill_voice: true,
                    sinhala_input: sinhala,
                    downloaded: &[],
                },
                cx,
            );
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(self.draft.read(cx).textarea(cx).h(px(96.)))
                .child(controls)
        }
    }

    fn open_draft(
        cx: &mut TestAppContext,
    ) -> (
        AnyWindowHandle,
        Entity<BedubApp>,
        Entity<ScriptLineDraft>,
        Entity<DraftHarness>,
    ) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::app::bind_keys(cx);
            crate::theme::init(cx);
        });
        let mut handles = None;
        let (window, _root) = cx
            .update(|cx| {
                gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                    let app = cx.new(|cx| BedubApp::new(window, cx));
                    let settings = std::env::temp_dir().join(format!(
                        "bedub-draft-{}-{}.json",
                        std::process::id(),
                        crate::project::now_millis()
                    ));
                    app.update(cx, |app, cx| {
                        app.test_set_settings_path(settings);
                        app.set_sinhala_input(true, cx);
                    });
                    let draft = cx.new(|cx| ScriptLineDraft::new(window, cx, app.downgrade(), 1.0));
                    let app_handle = app.clone();
                    let draft_handle = draft.clone();
                    let harness = cx.new(|_| DraftHarness { app, draft });
                    let harness_handle = harness.clone();
                    handles = Some((app_handle, draft_handle, harness_handle));
                    harness
                })
            })
            .expect("open the test window");
        let (app, draft, harness) = handles.unwrap();
        (window, app, draft, harness)
    }

    #[gpui_kit::test]
    fn setting_fields_validates_the_draft_and_tracks_timeframe_and_edits(cx: &mut TestAppContext) {
        let (window, _app, draft, _harness) = open_draft(cx);
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| {
                draft.set_fields(
                    1_000,
                    3_000,
                    "  Hello \n world  ",
                    Some("Sanjaya".into()),
                    window,
                    cx,
                )
            });
        })
        .unwrap();
        cx.read(|cx| {
            let draft = draft.read(cx);
            assert_eq!(draft.text(cx), "  Hello \n world  ");
            assert_eq!(draft.start_ms(cx), 1_000);
            assert_eq!(draft.end_ms(cx), 3_000);
            assert_eq!(draft.voice(), Some("Sanjaya"));
            assert!(!draft.edited(cx));
            assert_eq!(draft.timeframe(cx), Some(Duration::from_millis(2_000)));
            let line = draft.line(cx).expect("a valid draft describes a line");
            assert_eq!(line.text, "Hello world");
            assert_eq!(line.start_ms, Some(1_000));
            assert_eq!(line.end_ms, Some(3_000));
            assert_eq!(line.voice.as_deref(), Some("Sanjaya"));
            assert_eq!(
                draft.text(cx),
                "  Hello \n world  ",
                "validation does not rewrite the draft text"
            );
        });

        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| {
                draft.set_fields(1_000, 1_000, "Hello", None, window, cx);
            });
        })
        .unwrap();
        cx.read(|cx| {
            assert_eq!(
                draft.read(cx).line(cx),
                Err(script::END_AFTER_START_ERROR.to_owned())
            );
        });
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| {
                draft.set_fields(1_000, 2_000, "   ", None, window, cx);
            });
        })
        .unwrap();
        cx.read(|cx| {
            assert_eq!(
                draft.read(cx).line(cx),
                Err("Type the line's text.".to_owned())
            );
        });

        let saved = ScriptLine {
            text: "Saved".to_owned(),
            start_ms: Some(1_000),
            end_ms: Some(3_000),
            voice: Some("Sanjaya".to_owned()),
        };
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.load_line(&saved, window, cx));
        })
        .unwrap();
        cx.read(|cx| {
            assert!(!draft.read(cx).edited(cx));
            assert_eq!(
                draft.read(cx).timeframe(cx),
                Some(Duration::from_millis(2_000))
            );
        });
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.set_text("Changed", window, cx));
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                draft.read(cx).edited(cx),
                "changing text marks the draft dirty"
            )
        });
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.set_text("Saved", window, cx));
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                !draft.read(cx).edited(cx),
                "changing text back to its starting value makes the draft clean"
            )
        });

        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.load_line(&saved, window, cx));
            draft.update(cx, |draft, cx| draft.set_voice(Some("Other".into()), cx));
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                draft.read(cx).edited(cx),
                "changing Voice marks the draft dirty"
            )
        });
        cx.update(|cx| {
            draft.update(cx, |draft, cx| draft.set_voice(Some("Sanjaya".into()), cx));
        });
        cx.read(|cx| {
            assert!(
                !draft.read(cx).edited(cx),
                "changing Voice back to its starting value makes the draft clean"
            )
        });

        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.load_line(&saved, window, cx));
            draft.update(cx, |draft, cx| draft.set_end_ms(4_000, cx));
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                draft.read(cx).edited(cx),
                "changing a time marks the draft dirty"
            );
            assert_eq!(
                draft.read(cx).timeframe(cx),
                Some(Duration::from_millis(3_000))
            );
        });
        cx.update(|cx| {
            draft.update(cx, |draft, cx| draft.set_end_ms(3_000, cx));
        });
        cx.read(|cx| {
            assert!(
                !draft.read(cx).edited(cx),
                "changing End back to its starting value makes the draft clean"
            )
        });
        cx.update(|cx| {
            draft.update(cx, |draft, cx| draft.set_start_ms(500, cx));
        });
        cx.read(|cx| {
            assert!(
                draft.read(cx).edited(cx),
                "changing Start marks the draft as an Unsaved draft"
            )
        });
        cx.update(|cx| {
            draft.update(cx, |draft, cx| draft.set_start_ms(1_000, cx));
        });
        cx.read(|cx| {
            assert!(
                !draft.read(cx).edited(cx),
                "changing Start back to its starting value makes the draft clean"
            )
        });
    }

    #[gpui_kit::test]
    fn a_new_line_draft_tracks_changes_from_its_defaults(cx: &mut TestAppContext) {
        let (window, _app, draft, _harness) = open_draft(cx);
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| {
                draft.set_fields(0, 2_000, "", Some("Sanjaya".into()), window, cx);
            });
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                !draft.read(cx).edited(cx),
                "fresh defaults are not an Unsaved draft"
            );
        });

        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.set_text("Hello", window, cx));
        })
        .unwrap();
        cx.read(|cx| assert!(draft.read(cx).edited(cx)));
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.set_text("", window, cx));
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                !draft.read(cx).edited(cx),
                "changing text back to the new-line default makes the draft clean"
            )
        });

        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| {
                draft.set_fields(0, 2_000, "", Some("Sanjaya".into()), window, cx);
                draft.set_voice(Some("Other".into()), cx);
            });
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                draft.read(cx).edited(cx),
                "changing Voice marks a new line draft as an Unsaved draft"
            );
            assert!(
                draft.read(cx).line(cx).is_err(),
                "a blank line with a changed Voice still counts as edited"
            );
        });
        cx.update(|cx| {
            draft.update(cx, |draft, cx| draft.set_voice(Some("Sanjaya".into()), cx));
        });
        cx.read(|cx| {
            assert!(
                !draft.read(cx).edited(cx),
                "changing Voice back to the new-line default makes the draft clean"
            )
        });

        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| {
                draft.set_fields(0, 2_000, "", Some("Sanjaya".into()), window, cx);
                draft.set_end_ms(3_000, cx);
            });
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                draft.read(cx).edited(cx),
                "changing a time marks a new line draft as an Unsaved draft"
            );
            assert!(
                draft.read(cx).line(cx).is_err(),
                "a blank line with a changed time still counts as edited"
            );
        });
        cx.update(|cx| {
            draft.update(cx, |draft, cx| draft.set_end_ms(2_000, cx));
        });
        cx.read(|cx| {
            assert!(
                !draft.read(cx).edited(cx),
                "changing End back to the new-line default makes the draft clean"
            )
        });
    }

    #[gpui_kit::test]
    fn malformed_and_untimed_lines_open_clean_and_stay_untimed(cx: &mut TestAppContext) {
        let (window, _app, draft, _harness) = open_draft(cx);
        let malformed = ScriptLine {
            text: "Backwards".to_owned(),
            start_ms: Some(5_000),
            end_ms: Some(1_000),
            voice: None,
        };
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.load_line(&malformed, window, cx));
        })
        .unwrap();
        cx.read(|cx| {
            let draft = draft.read(cx);
            assert_eq!(draft.start_ms(cx), 5_000);
            assert_eq!(draft.end_ms(cx), 5_000, "End clamps to Start");
            assert!(
                !draft.edited(cx),
                "a clamped malformed line is not dirty on open"
            );
            assert_eq!(draft.timeframe(cx), None);
        });

        let untimed = ScriptLine {
            text: "Legacy".to_owned(),
            start_ms: None,
            end_ms: None,
            voice: None,
        };
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| draft.load_line(&untimed, window, cx));
        })
        .unwrap();
        cx.read(|cx| {
            let draft = draft.read(cx);
            assert_eq!(draft.start_ms(cx), 0);
            assert_eq!(draft.end_ms(cx), script::DEFAULT_LINE_MS);
            assert!(!draft.edited(cx));
            assert_eq!(
                draft.timeframe(cx),
                None,
                "an untouched untimed line stays untimed"
            );
        });
        cx.update_window(window, |_, _, cx| {
            draft.update(cx, |draft, cx| draft.set_end_ms(5_000, cx));
        })
        .unwrap();
        cx.read(|cx| {
            let draft = draft.read(cx);
            assert!(draft.edited(cx), "editing the times marks the draft dirty");
            assert_eq!(draft.timeframe(cx), Some(Duration::from_millis(5_000)));
        });
    }

    #[gpui_kit::test]
    fn start_minimum_moves_end_and_emits_time_change(cx: &mut TestAppContext) {
        let (window, _app, draft, _harness) = open_draft(cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&events);
        let _subscription = cx.update(|cx| {
            cx.subscribe(&draft, move |_, event: &ScriptLineDraftEvent, _| {
                sink.borrow_mut().push(*event);
            })
        });
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| {
                draft.set_fields(0, 2_000, "Hello", None, window, cx);
            });
            window.render_frame(cx);
            window.click("draft-start-seconds", cx);
            for _ in 0..3 {
                window.press("up", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.read(|cx| {
            let draft = draft.read(cx);
            assert_eq!(draft.start_ms(cx), 3_000);
            assert_eq!(
                draft.end_ms(cx),
                3_000,
                "raising Start past End moves End up"
            );
        });
        assert!(
            events.borrow().contains(&ScriptLineDraftEvent::TimeChanged),
            "editing Start emits TimeChanged"
        );
    }

    #[gpui_kit::test]
    fn typing_and_enter_emit_events_and_voice_changes_emit_only_on_change(cx: &mut TestAppContext) {
        let (window, _app, draft, _harness) = open_draft(cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&events);
        let _subscription = cx.update(|cx| {
            cx.subscribe(&draft, move |_, event: &ScriptLineDraftEvent, _| {
                sink.borrow_mut().push(*event);
            })
        });
        cx.update_window(window, |_, window, cx| {
            draft.update(cx, |draft, cx| {
                draft.set_fields(0, 2_000, "", None, window, cx);
            });
            window.render_frame(cx);
            window.focus(&draft.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
            window.input("a", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(
            events.borrow().contains(&ScriptLineDraftEvent::TextChanged),
            "typing emits TextChanged"
        );

        cx.update_window(window, |_, window, cx| window.press("enter", cx))
            .unwrap();
        cx.run_until_parked();
        assert!(
            events.borrow().contains(&ScriptLineDraftEvent::Submitted),
            "Enter in the draft text field emits Submitted"
        );

        events.borrow_mut().clear();
        cx.update(|cx| {
            draft.update(cx, |draft, cx| draft.set_voice(Some("Sanjaya".into()), cx));
            draft.update(cx, |draft, cx| draft.set_voice(Some("Sanjaya".into()), cx));
            draft.update(cx, |draft, cx| draft.set_voice(None, cx));
        });
        cx.run_until_parked();
        assert_eq!(
            *events.borrow(),
            vec![
                ScriptLineDraftEvent::VoiceChanged,
                ScriptLineDraftEvent::VoiceChanged
            ],
            "VoiceChanged fires only when the Voice changes"
        );
    }
}
