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
    Changed,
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

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.read(cx).focus_handle(cx)
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle(cx).is_focused(window)
    }

    pub fn is_disabled(&self, cx: &App) -> bool {
        self.text.read(cx).presentation().is_disabled()
    }

    /// The field's text area, ready for the caller's layout.
    pub fn textarea(&self) -> Textarea {
        Textarea::new(&self.text)
            .aria_label("Text")
            .w_full()
            .font_family(SINHALA_FONT)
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
