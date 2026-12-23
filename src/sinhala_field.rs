//! The shared Sinhala text field: text area, Input mode toggle and transliteration.

use gpui_kit::{
    component::{
        button::Button,
        input::{InputEditsEvent, InputEvent, Textarea, TextareaState},
        Disableable as _,
    },
    prelude::*,
    *,
};

use crate::{
    app::{BedubApp, SINHALA_FONT},
    transliterate::LatinTyping,
};

/// Fixed width the compact `සිං`/`EN` Input mode toggle keeps between labels.
const INPUT_MODE_WIDTH: f32 = 41.;

/// A Sinhala text field changed or submitted its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinhalaFieldEvent {
    /// The user edited the field's text.
    Changed,
    /// The user pressed Enter without Shift in the field.
    Submitted,
}

impl EventEmitter<SinhalaFieldEvent> for SinhalaField {}

/// One Sinhala text field: its text area, Input mode toggle and transliteration.
pub struct SinhalaField {
    text: Entity<TextareaState>,
    typing: LatinTyping,
    app: WeakEntity<BedubApp>,
    _subscriptions: Vec<Subscription>,
}

impl SinhalaField {
    /// A field with `placeholder`; `rows` fixes its height and `submit_on_enter` makes Enter submit.
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        app: WeakEntity<BedubApp>,
        placeholder: &'static str,
        rows: Option<usize>,
        submit_on_enter: bool,
    ) -> Self {
        let text = cx.new(|cx| {
            let state = TextareaState::new(window, cx)
                .placeholder(placeholder)
                .submit_on_enter(submit_on_enter);
            match rows {
                Some(rows) => state.rows(rows),
                None => state,
            }
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &text,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    cx.emit(SinhalaFieldEvent::Changed);
                    cx.notify();
                }
                InputEvent::PressEnter { shift: false, .. } => {
                    // Deferred so the owner's submit can replace the field text safely.
                    cx.defer_in(window, |_, _, cx| cx.emit(SinhalaFieldEvent::Submitted));
                }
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
                    // A reset (submit, Escape, another field) makes this rewrite stale.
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

        Self {
            text,
            typing: LatinTyping::default(),
            app,
            _subscriptions: subscriptions,
        }
    }

    /// The field's current text.
    pub fn value(&self, cx: &App) -> String {
        self.text.read(cx).value().to_string()
    }

    /// Replaces the text without transliterating it.
    pub fn set_value(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.typing.reset();
        self.text
            .update(cx, |state, cx| state.set_value(value, window, cx));
        cx.notify();
    }

    /// Stops composing the current Latin word; the field keeps its Sinhala.
    pub fn reset_typing(&mut self, cx: &mut Context<Self>) {
        self.typing.reset();
        cx.notify();
    }

    /// The focus handle of the field's text area.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.read(cx).focus_handle(cx)
    }

    /// Whether the field's text area currently contains focus.
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle(cx).is_focused(window)
    }

    /// Whether the field's text area is disabled.
    #[cfg(test)]
    pub fn is_disabled(&self, cx: &App) -> bool {
        self.text.read(cx).presentation().is_disabled()
    }

    /// The field's text area, ready for the caller's layout.
    pub fn textarea(&self) -> Textarea {
        Textarea::new(&self.text).font_family(SINHALA_FONT)
    }

    fn toggle_input_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        app.update(cx, |app, cx| {
            let enabled = !app.sinhala_input();
            app.set_sinhala_input(enabled, cx);
        });
        self.typing.reset();
        window.focus(&self.text.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    /// Replaces a text range as if typed, for tests.
    #[cfg(test)]
    pub fn replace_text_in_range(
        &mut self,
        range: Option<std::ops::Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::EntityInputHandler as _;
        self.text.update(cx, |state, cx| {
            state.replace_text_in_range(range, text, window, cx)
        });
    }
}

/// The `සිං`/`EN` Input mode toggle's label, tooltip and accessible name.
fn input_mode_toggle(sinhala_input: bool) -> (&'static str, &'static str, &'static str) {
    let (label, tooltip) = if sinhala_input {
        ("සිං", "Typing Sinhala from Singlish")
    } else {
        ("EN", "Typing English")
    };
    (label, tooltip, "Input mode")
}

/// The field's compact Input mode button; clicking it toggles and keeps focus in the field.
pub fn input_mode_button(
    field: &Entity<SinhalaField>,
    id: impl Into<ElementId>,
    disabled: bool,
    sinhala_input: bool,
) -> Button {
    let (label, tooltip, accessibility) = input_mode_toggle(sinhala_input);
    let field = field.clone();
    Button::new(id)
        .compact()
        .w(px(INPUT_MODE_WIDTH))
        .font_family(SINHALA_FONT)
        .label(label)
        .tooltip(tooltip)
        .accessibility_label(accessibility)
        .disabled(disabled)
        .on_click(move |_, window, cx| {
            field.update(cx, |field, cx| field.toggle_input_mode(window, cx));
        })
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        component::input::{Textarea, TextareaState},
        div,
        prelude::*,
        px,
        test::TestWindowExt as _,
        AnyWindowHandle, Context, Entity, Focusable, IntoElement, Render, TestAppContext, Window,
        WindowOptions,
    };

    use super::{input_mode_button, SinhalaField, SinhalaFieldEvent};
    use crate::app::BedubApp;

    struct FieldHarness {
        app: Entity<BedubApp>,
        field: Entity<SinhalaField>,
        disabled: bool,
        other: Entity<TextareaState>,
    }

    /// The toggle's visible label; Button label text is not in test_support texts.
    fn input_mode_label(sinhala_input: bool) -> &'static str {
        super::input_mode_toggle(sinhala_input).0
    }

    impl Render for FieldHarness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let sinhala = self.app.read(cx).sinhala_input();
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(self.field.read(cx).textarea().disabled(self.disabled))
                .child(input_mode_button(
                    &self.field,
                    "test-input-mode",
                    self.disabled,
                    sinhala,
                ))
                .child(Textarea::new(&self.other).h(px(24.)))
        }
    }

    fn open_field(
        cx: &mut TestAppContext,
    ) -> (
        AnyWindowHandle,
        Entity<BedubApp>,
        Entity<SinhalaField>,
        Entity<FieldHarness>,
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
                    let settings = std::env::temp_dir()
                        .join(format!("bedub-field-{}.json", crate::project::now_millis()));
                    app.update(cx, |app, cx| {
                        app.test_set_settings_path(settings);
                        app.set_sinhala_input(true, cx);
                    });
                    let field = cx.new(|cx| {
                        SinhalaField::new(
                            window,
                            cx,
                            app.downgrade(),
                            "Type the line",
                            Some(3),
                            true,
                        )
                    });
                    let app_handle = app.clone();
                    let field_handle = field.clone();
                    let other = cx.new(|cx| TextareaState::new(window, cx));
                    let harness = cx.new(|_| FieldHarness {
                        app,
                        field,
                        disabled: false,
                        other,
                    });
                    let harness_handle = harness.clone();
                    handles = Some((app_handle, field_handle, harness_handle));
                    harness
                })
            })
            .expect("open the test window");
        let (app, field, harness) = handles.unwrap();
        cx.update_window(window, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.update(|cx| harness.update(cx, |_, cx| cx.notify()));
        (window, app, field, harness)
    }

    #[gpui_kit::test]
    fn set_value_preserves_text_and_editing_emits_events(cx: &mut TestAppContext) {
        let (window, _app, field, _harness) = open_field(cx);
        cx.update_window(window, |_, window, cx| {
            field.update(cx, |field, cx| field.set_value("සිංහල hello", window, cx));
        })
        .unwrap();
        assert_eq!(
            cx.read(|cx| field.read(cx).value(cx)),
            "සිංහල hello",
            "programmatic set preserves text without transliterating it"
        );

        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&events);
        let _subscription = cx.update(|cx| {
            cx.subscribe(&field, move |_, event: &SinhalaFieldEvent, _| {
                sink.borrow_mut().push(*event);
            })
        });

        cx.update_window(window, |_, window, cx| {
            field.update(cx, |field, cx| {
                field.set_value("", window, cx);
                field.replace_text_in_range(None, "a", window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.read(|cx| field.read(cx).value(cx)),
            "අ",
            "typing Latin in Sinhala mode transliterates"
        );
        assert!(
            events.borrow().contains(&SinhalaFieldEvent::Changed),
            "typing emits Changed"
        );

        cx.update_window(window, |_, window, cx| {
            window.focus(&field.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(
            events.borrow().contains(&SinhalaFieldEvent::Submitted),
            "Enter emits Submitted"
        );

        events.borrow_mut().clear();
        cx.update_window(window, |_, window, cx| window.press("shift-enter", cx))
            .unwrap();
        cx.run_until_parked();
        assert!(
            cx.read(|cx| field.read(cx).value(cx)).contains('\n'),
            "Shift+Enter inserts a newline"
        );
        assert!(
            !events.borrow().contains(&SinhalaFieldEvent::Submitted),
            "Shift+Enter does not submit"
        );
    }

    #[gpui_kit::test]
    fn input_mode_toggle_switches_mode_and_returns_focus(cx: &mut TestAppContext) {
        let (window, app, field, harness) = open_field(cx);
        cx.update_window(window, |_, window, cx| {
            harness.update(cx, |_, cx| cx.notify());
            window.focus(&field.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
            let button = window.find("test-input-mode");
            assert_eq!(button.label(), Some("Input mode"));
            assert_eq!(button.description(), Some("Typing Sinhala from Singlish"));
            assert_eq!(
                input_mode_label(true),
                "සිං",
                "the toggle shows the Sinhala label in Sinhala mode"
            );
            window.input("a", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| field.read(cx).value(cx)), "අ");

        cx.update_window(window, |_, window, cx| {
            window.click("test-input-mode", cx);
            window.render_frame(cx);
            assert!(
                !app.read(cx).sinhala_input(),
                "the toggle switches to English"
            );
            assert!(
                field.read(cx).is_focused(window, cx),
                "the click returns focus to the field"
            );
            let button = window.find("test-input-mode");
            assert_eq!(button.label(), Some("Input mode"));
            assert_eq!(button.description(), Some("Typing English"));
            assert_eq!(
                input_mode_label(false),
                "EN",
                "the toggle shows the EN label in English mode"
            );
            window.input("b", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.read(|cx| field.read(cx).value(cx)),
            "අb",
            "EN mode inserts Latin as typed"
        );
    }

    #[gpui_kit::test]
    fn disabling_the_field_disables_the_toggle_and_blocks_switching(cx: &mut TestAppContext) {
        let (window, app, field, harness) = open_field(cx);
        cx.update_window(window, |_, window, cx| {
            harness.update(cx, |harness, cx| {
                harness.disabled = true;
                cx.notify();
            });
            window.render_frame(cx);
            assert!(field.read(cx).is_disabled(cx));
            assert_eq!(window.find("test-input-mode").disabled(), Some(true));
            let before = app.read(cx).sinhala_input();
            window.click("test-input-mode", cx);
            assert_eq!(
                app.read(cx).sinhala_input(),
                before,
                "a disabled toggle does not change Input mode"
            );

            harness.update(cx, |harness, cx| {
                harness.disabled = false;
                cx.notify();
            });
            window.render_frame(cx);
            assert!(!field.read(cx).is_disabled(cx));
            assert_ne!(window.find("test-input-mode").disabled(), Some(true));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn stale_deferred_rewrite_is_ignored_after_reset_or_set_value(cx: &mut TestAppContext) {
        let (window, _app, field, _harness) = open_field(cx);
        cx.update_window(window, |_, window, cx| {
            field.update(cx, |field, cx| {
                field.replace_text_in_range(None, "m", window, cx);
            });
            let weak = field.downgrade();
            cx.defer(move |cx| {
                let _ = weak.update(cx, |field, cx| field.reset_typing(cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.read(|cx| field.read(cx).value(cx)),
            "m",
            "a rewrite queued before reset is ignored"
        );

        cx.update_window(window, |_, window, cx| {
            field.update(cx, |field, cx| {
                field.replace_text_in_range(None, "a", window, cx);
            });
            let weak = field.downgrade();
            window.defer(cx, move |window, cx| {
                let _ = weak.update(cx, |field, cx| field.set_value("Saved text", window, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.read(|cx| field.read(cx).value(cx)),
            "Saved text",
            "set_value cancels a pending rewrite"
        );
    }

    #[gpui_kit::test]
    fn blur_resets_the_in_progress_latin_word(cx: &mut TestAppContext) {
        let (window, _app, field, harness) = open_field(cx);
        cx.update_window(window, |_, window, cx| {
            window.focus(&field.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
            window.input("m", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| field.read(cx).value(cx)), "ම්");

        cx.update_window(window, |_, window, cx| {
            let other = harness.read(cx).other.read(cx).focus_handle(cx);
            window.focus(&other, cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            assert!(
                !field.read(cx).is_focused(window, cx),
                "moving focus away blurs the field"
            );
            window.focus(&field.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(window, |_, window, cx| window.input("a", cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.read(|cx| field.read(cx).value(cx)),
            "ම්අ",
            "blur keeps the Sinhala and starts the next letter as a new word"
        );
    }

    #[gpui_kit::test]
    fn active_render_blocks_transliteration(cx: &mut TestAppContext) {
        let (window, app, field, _harness) = open_field(cx);
        app.update(cx, |app, _| app.test_set_render_active(true));
        cx.update_window(window, |_, window, cx| {
            window.focus(&field.read(cx).focus_handle(cx), cx);
            window.render_frame(cx);
        })
        .unwrap();
        for letter in ["m", "a"] {
            cx.update_window(window, |_, window, cx| window.input(letter, cx))
                .unwrap();
            cx.run_until_parked();
        }
        assert_eq!(
            cx.read(|cx| field.read(cx).value(cx)),
            "ma",
            "typing stays Latin while a Render is active"
        );

        app.update(cx, |app, _| app.test_set_render_active(false));
        cx.update_window(window, |_, window, cx| window.input("b", cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| field.read(cx).value(cx)), "maබ්");
    }
}
