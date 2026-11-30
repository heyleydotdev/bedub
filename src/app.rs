use gpui::{prelude::*, *};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use crate::{
    project::{now_millis, untitled_name, visible_projects, Project, Sort, Store},
    script,
};

const BG: u32 = 0x1e1e1e;
const PANEL: u32 = 0x252526;
const CARD: u32 = 0x2d2d30;
const CARD_HOVER: u32 = 0x37373d;
const FIELD_BG: u32 = 0x1b1b1b;
const LINE: u32 = 0x3c3c3c;
const TEXT: u32 = 0xd4d4d4;
const MUTED: u32 = 0x8a8a8a;
const ACCENT: u32 = 0x0d99ff;
const ERROR: u32 = 0xf14c4c;
const SCRIM: u32 = 0x00000099;

#[derive(Clone, PartialEq)]
enum Editing {
    Search,
    NewName,
    NewLocation,
    Rename(String),
    Line(usize),
}

pub struct BedubApp {
    store: Store,
    projects: Vec<Project>,
    sort: Sort,
    query: String,
    new_open: bool,
    new_name: String,
    new_location: String,
    sel_anchor: Option<usize>,
    dragging: bool,
    field_text: Rc<RefCell<HashMap<ElementId, (ShapedLine, Bounds<Pixels>)>>>,
    field_scroll: ScrollHandle,
    new_error: Option<String>,
    editing: Option<Editing>,
    rename_buf: String,
    cursor: usize,
    confirm_delete: Option<String>,
    menu: Option<(String, Point<Pixels>)>,
    open: Option<Project>,
    lines: Vec<String>,
    line_buf: String,
    error: Option<String>,
    focus: FocusHandle,
}

impl BedubApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let store = Store::new();
        Self {
            projects: store.list(),
            store,
            sort: Sort::Modified,
            query: String::new(),
            new_open: false,
            new_name: String::new(),
            new_location: String::new(),
            sel_anchor: None,
            dragging: false,
            field_text: Rc::new(RefCell::new(HashMap::new())),
            field_scroll: ScrollHandle::new(),
            new_error: None,
            editing: None,
            rename_buf: String::new(),
            cursor: 0,
            confirm_delete: None,
            menu: None,
            open: None,
            lines: Vec::new(),
            line_buf: String::new(),
            error: None,
            focus,
        }
    }

    fn reload(&mut self) {
        self.projects = self.store.list();
        self.menu = None;
    }

    fn buf(&mut self) -> Option<&mut String> {
        match self.editing.clone()? {
            Editing::Search => Some(&mut self.query),
            Editing::NewName => Some(&mut self.new_name),
            Editing::NewLocation => Some(&mut self.new_location),
            Editing::Rename(_) => Some(&mut self.rename_buf),
            Editing::Line(_) => Some(&mut self.line_buf),
        }
    }

    /// Opens the New Project dialog with a fresh default name, selected so typing replaces it.
    fn open_new_project(&mut self) {
        self.new_name = untitled_name(&self.projects);
        self.new_location = self.store.default_location().display().to_string();
        self.new_open = true;
        self.new_error = None;
        self.cursor = self.new_name.len();
        self.sel_anchor = Some(0);
        self.editing = Some(Editing::NewName);
    }

    fn close_new_project(&mut self) {
        self.new_open = false;
        self.new_error = None;
        self.sel_anchor = None;
        self.dragging = false;
        self.new_name.clear();
        self.new_location.clear();
        self.editing = None;
    }

    fn create_project(&mut self) {
        let name = self.new_name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let location = PathBuf::from(self.new_location.trim());
        match self.store.create(&name, &location) {
            Ok(project) => {
                self.projects.push(project);
                self.close_new_project();
                self.cursor = 0;
                self.error = None;
            }
            Err(e) => self.new_error = Some(e),
        }
    }

    fn open_project(&mut self, id: &str) {
        match self.store.touch(id) {
            Ok(project) => {
                self.lines = project.script.clone();
                self.open = Some(project);
                self.menu = None;
                self.error = None;
                self.focus_line(0);
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn back_to_browser(&mut self) {
        self.commit_line();
        self.open = None;
        self.lines.clear();
        self.reload();
    }

    /// The number of line rows to draw, including one for a Script with no lines yet.
    fn line_count(&self) -> usize {
        let editing = match &self.editing {
            Some(Editing::Line(index)) => index + 1,
            _ => 0,
        };
        self.lines.len().max(editing).max(1)
    }

    /// Makes line `index` the one being typed into, with the caret at its end.
    fn focus_line(&mut self, index: usize) {
        self.line_buf = self.lines.get(index).cloned().unwrap_or_default();
        self.cursor = self.line_buf.len();
        self.editing = Some(Editing::Line(index));
    }

    /// Clicking outside a field ends editing; a Script line keeps what was typed.
    fn unfocus(&mut self) {
        if self.editing_line().is_some() {
            self.commit_line();
        } else {
            self.editing = None;
        }
    }

    /// The index of the Script line being typed into, if any.
    fn editing_line(&self) -> Option<usize> {
        match &self.editing {
            Some(Editing::Line(index)) => Some(*index),
            _ => None,
        }
    }

    /// Writes the line being typed into the Script and saves it. Outside a line, does nothing.
    fn commit_line(&mut self) {
        let Some(index) = self.editing_line() else {
            return;
        };
        let text = self.line_buf.trim();
        self.editing = None;
        if index >= self.lines.len() && text.is_empty() {
            return;
        }
        if self.lines.get(index).map(String::as_str) != Some(text) {
            script::set_line(&mut self.lines, index, text);
            self.save_script();
        }
    }

    /// Saves the whole Script and refreshes the Browser so the modified age follows.
    fn save_script(&mut self) {
        let Some(project) = self.open.clone() else {
            return;
        };
        match self.store.save_script(&project.id, &self.lines) {
            Ok(saved) => {
                self.open = Some(saved);
                self.reload();
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn enter(&mut self) {
        let Some(index) = self.editing_line() else {
            self.commit();
            return;
        };
        // one write per Enter: the finished line and the blank line below it
        script::set_line(&mut self.lines, index, &self.line_buf);
        let next = script::advance_line(&mut self.lines, index);
        self.editing = None;
        self.save_script();
        self.focus_line(next);
    }

    /// Esc keeps what was typed in a Script line; in the Browser fields it still abandons.
    fn escape(&mut self) {
        if self.new_open {
            self.close_new_project();
            return;
        }
        if self.editing_line().is_some() {
            self.commit_line();
        } else {
            self.editing = None;
        }
    }

    /// Tab in the New Project dialog swaps name and location; elsewhere it steps between lines.
    fn tab(&mut self, back: bool) {
        if matches!(
            self.editing,
            Some(Editing::NewName) | Some(Editing::NewLocation)
        ) {
            self.editing = Some(if matches!(self.editing, Some(Editing::NewName)) {
                Editing::NewLocation
            } else {
                Editing::NewName
            });
            self.cursor = self.buf().map(|b| b.len()).unwrap_or(0);
            self.sel_anchor = None;
        } else {
            self.step_line(if back { -1 } else { 1 });
        }
    }

    /// The selected byte range, empty when nothing is selected.
    fn selection(&self) -> Range<usize> {
        let Some(anchor) = self.sel_anchor else {
            return self.cursor..self.cursor;
        };
        self.cursor.min(anchor)..self.cursor.max(anchor)
    }

    /// Removes the selected text, leaving the caret where it started.
    fn delete_selection(&mut self) {
        let range = self.selection();
        self.sel_anchor = None;
        if range.is_empty() {
            return;
        }
        let (start, end) = self
            .buf()
            .map(|b| (clamp_boundary(b, range.start), clamp_boundary(b, range.end)))
            .unwrap_or((0, 0));
        if let Some(buf) = self.buf() {
            buf.replace_range(start..end, "");
        }
        self.cursor = start;
    }

    /// Tab / Shift-Tab: leave the current line and edit the next or previous one.
    fn step_line(&mut self, direction: isize) {
        let Some(index) = self.editing_line() else {
            return;
        };
        self.commit_line();
        let target = if direction < 0 {
            index.saturating_sub(1)
        } else {
            (index + 1).min(self.lines.len().saturating_sub(1))
        };
        self.focus_line(target);
    }

    /// Pastes into the line being typed; text with line breaks becomes separate lines after it.
    fn paste(&mut self, text: &str) {
        let Some(index) = self.editing_line().filter(|_| text.contains(['\n', '\r'])) else {
            self.insert(&text.replace(['\n', '\r'], " "));
            return;
        };
        self.commit_line();
        let pasted = script::split_paste(text);
        let replace_blank = index < self.lines.len() && self.lines[index].trim().is_empty();
        let start = if replace_blank {
            index
        } else {
            (index + 1).min(self.lines.len())
        };
        let end = start + pasted.len().saturating_sub(1);
        if replace_blank {
            self.lines.splice(start..=start, pasted);
        } else {
            self.lines.splice(start..start, pasted);
        }
        self.save_script();
        self.focus_line(end);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_none() {
            // shortcut: Tab is the only way back into the Script after Esc
            if self.open.is_some() && event.keystroke.key == "tab" {
                let target = if event.keystroke.modifiers.shift {
                    self.lines.len().saturating_sub(1)
                } else {
                    0
                };
                self.focus_line(target);
                cx.notify();
            }
            return;
        }
        let ks = &event.keystroke;
        let mods = &ks.modifiers;

        if mods.control || mods.platform {
            match ks.key.as_str() {
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.paste(&text);
                    }
                }
                // shortcut: ctrl+a selects the whole field, caret at the end
                "a" => {
                    self.sel_anchor = Some(0);
                    self.cursor = self.buf().map(|b| b.len()).unwrap_or(0);
                }
                "c" => {
                    let range = self.selection();
                    if let Some(buf) = self.buf() {
                        if !range.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                buf[range.clone()].to_owned(),
                            ));
                        }
                    }
                }
                "x" => {
                    let range = self.selection();
                    if let Some(buf) = self.buf() {
                        if !range.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                buf[range.clone()].to_owned(),
                            ));
                        }
                    }
                    self.delete_selection();
                }
                _ => return,
            }
            cx.notify();
            return;
        }
        if mods.alt {
            return;
        }

        match ks.key.as_str() {
            "escape" => self.escape(),
            "enter" => self.enter(),
            "tab" => self.tab(mods.shift),
            "backspace" => self.backspace(),
            "delete" => self.delete_forward(),
            "left" => self.move_cursor(-1, mods.shift),
            "right" => self.move_cursor(1, mods.shift),
            "home" => self.move_to(0, mods.shift),
            "end" => {
                let end = self.buf().map(|b| b.len()).unwrap_or(0);
                self.move_to(end, mods.shift);
            }
            _ => {
                if let Some(ch) = ks.key_char.as_ref() {
                    if !ch.chars().any(char::is_control) {
                        self.insert(ch);
                    }
                }
            }
        }
        let _ = window;
        cx.notify();
    }

    fn insert(&mut self, text: &str) {
        self.delete_selection();
        let cursor = self.cursor;
        let mut next = None;
        if let Some(buf) = self.buf() {
            let at = clamp_boundary(buf, cursor);
            buf.insert_str(at, text);
            next = Some(at + text.len());
        }
        if let Some(at) = next {
            self.cursor = at;
        }
    }

    fn backspace(&mut self) {
        if !self.selection().is_empty() {
            self.delete_selection();
            return;
        }
        if let Some(index) = self.editing_line() {
            if self.cursor == 0 && self.line_buf.trim().is_empty() && index < self.lines.len() {
                script::set_line(&mut self.lines, index, "");
                if let Some((line, caret)) = script::remove_blank_line(&mut self.lines, index) {
                    self.save_script();
                    self.focus_line(line);
                    self.cursor = caret;
                    return;
                }
            }
        }
        let cursor = self.cursor;
        let mut next = None;
        if let Some(buf) = self.buf() {
            let at = clamp_boundary(buf, cursor);
            if at > 0 {
                let from = prev_boundary(buf, at);
                buf.replace_range(from..at, "");
                next = Some(from);
            }
        }
        if let Some(at) = next {
            self.cursor = at;
        }
    }

    fn delete_forward(&mut self) {
        if !self.selection().is_empty() {
            self.delete_selection();
            return;
        }
        let cursor = self.cursor;
        if let Some(buf) = self.buf() {
            let at = clamp_boundary(buf, cursor);
            if at < buf.len() {
                let to = next_boundary(buf, at);
                buf.replace_range(at..to, "");
            }
        }
    }

    fn move_cursor(&mut self, dir: isize, extend: bool) {
        let cursor = self.cursor;
        let to = self
            .buf()
            .map(|buf| {
                let at = clamp_boundary(buf, cursor);
                if dir < 0 {
                    prev_boundary(buf, at)
                } else {
                    next_boundary(buf, at)
                }
            })
            .unwrap_or(0);
        self.move_to(to, extend);
    }

    /// Moves the caret, growing the selection when `extend` is set.
    fn move_to(&mut self, offset: usize, extend: bool) {
        if extend {
            if self.sel_anchor.is_none() {
                self.sel_anchor = Some(self.cursor);
            }
        } else {
            self.sel_anchor = None;
        }
        let at = self.buf().map(|b| clamp_boundary(b, offset)).unwrap_or(0);
        self.cursor = at;
    }

    fn commit(&mut self) {
        match self.editing.clone() {
            Some(Editing::NewName) | Some(Editing::NewLocation) => self.create_project(),
            Some(Editing::Rename(id)) => {
                let name = self.rename_buf.trim().to_owned();
                if !name.is_empty() {
                    if let Err(e) = self.store.rename(&id, &name) {
                        self.error = Some(e);
                    }
                    self.reload();
                }
                self.editing = None;
            }
            Some(Editing::Search) => self.editing = None,
            Some(Editing::Line(_)) => self.commit_line(),
            None => {}
        }
    }

    fn field(
        &self,
        id: impl Into<ElementId>,
        target: Editing,
        text: &str,
        placeholder: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key: ElementId = id.into();
        let focused = self.editing.as_ref() == Some(&target);
        let selection = if focused { self.selection() } else { 0..0 };
        let cursor = if focused {
            clamp_boundary(text, self.cursor)
        } else {
            text.len()
        };
        let scroll = self.field_scroll.clone();
        let mut chunks: Vec<AnyElement> = Vec::new();
        // index of the chunk the field scrolls to keep in view
        let mut scroll_to = None;

        if focused && !selection.is_empty() {
            let start = clamp_boundary(text, selection.start);
            let end = clamp_boundary(text, selection.end);
            chunks.push(
                div()
                    .whitespace_nowrap()
                    .child(text[..start].to_owned())
                    .into_any_element(),
            );
            // an empty marker keeps the moving end of the selection in view
            let marker = || div().w(px(0.)).h(px(16.)).into_any_element();
            if cursor == start {
                scroll_to = Some(chunks.len());
                chunks.push(marker());
            }
            chunks.push(
                div()
                    .bg(rgb(ACCENT))
                    .text_color(rgb(0xffffff))
                    .whitespace_nowrap()
                    .child(text[start..end].to_owned())
                    .into_any_element(),
            );
            if cursor == end {
                scroll_to = Some(chunks.len());
                chunks.push(marker());
            }
            chunks.push(
                div()
                    .whitespace_nowrap()
                    .child(text[end..].to_owned())
                    .into_any_element(),
            );
        } else if focused {
            let (before, after) = text.split_at(cursor);
            chunks.push(
                div()
                    .whitespace_nowrap()
                    .child(before.to_owned())
                    .into_any_element(),
            );
            scroll_to = Some(chunks.len());
            chunks.push(
                div()
                    .flex()
                    .items_center()
                    .child(div().w(px(1.)).h(px(16.)).bg(rgb(ACCENT)))
                    .when(text.is_empty(), |this| {
                        this.child(
                            div()
                                .text_color(rgb(MUTED))
                                .whitespace_nowrap()
                                .child(placeholder.to_owned()),
                        )
                    })
                    .into_any_element(),
            );
            chunks.push(
                div()
                    .whitespace_nowrap()
                    .child(after.to_owned())
                    .into_any_element(),
            );
        } else if text.is_empty() {
            chunks.push(
                div()
                    .text_color(rgb(MUTED))
                    .whitespace_nowrap()
                    .child(placeholder.to_owned())
                    .into_any_element(),
            );
        } else {
            chunks.push(
                div()
                    .whitespace_nowrap()
                    .child(text.to_owned())
                    .into_any_element(),
            );
        }

        // Remembers where the text starts so clicks and drags can map x to a byte offset.
        let measure = {
            let measures = self.field_text.clone();
            let key = key.clone();
            let text = text.to_owned();
            move |bounds: Vec<Bounds<Pixels>>, window: &mut Window, _cx: &mut App| {
                let Some(bounds) = bounds.first().copied() else {
                    return;
                };
                let style = window.text_style();
                let font_size = style.font_size.to_pixels(window.rem_size());
                let runs = if text.is_empty() {
                    Vec::new()
                } else {
                    vec![TextRun {
                        len: text.len(),
                        font: style.font(),
                        color: style.color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    }]
                };
                let line =
                    window
                        .text_system()
                        .shape_line(text.clone().into(), font_size, &runs, None);
                measures.borrow_mut().insert(key.clone(), (line, bounds));
            }
        };

        let on_click = {
            let target = target.clone();
            let key = key.clone();
            let measures = self.field_text.clone();
            let scroll = scroll.clone();
            cx.listener(move |this: &mut Self, event: &MouseDownEvent, window, cx| {
                window.focus(&this.focus, cx);
                let was_focused = this.editing.as_ref() == Some(&target);
                match target.clone() {
                    Editing::Line(index) => {
                        this.commit_line();
                        this.focus_line(index);
                    }
                    other => this.editing = Some(other),
                }
                // an unfocused field is drawn unscrolled, so only a focused one is offset
                let scroll_x = if was_focused {
                    scroll.offset().x
                } else {
                    px(0.)
                };
                let index = measures.borrow().get(&key).map(|(line, bounds)| {
                    line.closest_index_for_x(event.position.x - bounds.left() - scroll_x)
                });
                let at = index.unwrap_or_else(|| this.buf().map(|b| b.len()).unwrap_or(0));
                let at = this.buf().map(|b| clamp_boundary(b, at)).unwrap_or(0);
                this.sel_anchor = if event.modifiers.shift && was_focused {
                    this.sel_anchor.or(Some(at))
                } else {
                    Some(at)
                };
                this.cursor = at;
                this.dragging = true;
                cx.notify();
                // this click is on the field, so it must not also count as a click outside
                cx.stop_propagation();
            })
        };

        let on_move = {
            let target = target.clone();
            let key = key.clone();
            let measures = self.field_text.clone();
            let scroll = scroll.clone();
            cx.listener(
                move |this: &mut Self, event: &MouseMoveEvent, _window, cx| {
                    if !this.dragging || this.editing.as_ref() != Some(&target) {
                        return;
                    }
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.dragging = false;
                        return;
                    }
                    let scroll_x = scroll.offset().x;
                    let Some(index) = measures.borrow().get(&key).map(|(line, bounds)| {
                        line.closest_index_for_x(event.position.x - bounds.left() - scroll_x)
                    }) else {
                        return;
                    };
                    let at = this.buf().map(|b| clamp_boundary(b, index)).unwrap_or(0);
                    if at != this.cursor {
                        this.cursor = at;
                        cx.notify();
                    }
                },
            )
        };

        let mut viewport =
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w(px(0.))
                .id(ElementId::NamedChild(
                    Arc::new(key.clone()),
                    "scroll".into(),
                ));
        if let Some(index) = scroll_to {
            // only the field being edited scrolls; the rest always show their start
            scroll.scroll_to_item(index);
            viewport = viewport.overflow_x_scroll().track_scroll(&scroll);
        }
        let viewport = viewport.children(chunks);

        div()
            .on_children_prepainted(measure)
            .id(key)
            .w_full()
            .flex()
            .items_center()
            .h(px(30.))
            .px_2()
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(FIELD_BG))
            .border_1()
            .border_color(rgb(if focused { ACCENT } else { LINE }))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, on_click)
            .on_mouse_move(on_move)
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this: &mut Self, _: &MouseUpEvent, _w, _cx| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this: &mut Self, _: &MouseUpEvent, _w, _cx| this.dragging = false),
            )
            .child(viewport)
            .into_any_element()
    }

    fn sort_pill(&self, label: &'static str, sort: Sort, cx: &mut Context<Self>) -> AnyElement {
        let active = self.sort == sort;
        div()
            .id(label)
            .flex()
            .items_center()
            .h(px(26.))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .text_xs()
            .bg(rgb(if active { 0x3c3c3c } else { FIELD_BG }))
            .text_color(rgb(if active { TEXT } else { MUTED }))
            .hover(|s| s.bg(rgb(0x3c3c3c)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this: &mut Self, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.sort = sort;
                    cx.notify();
                }),
            )
            .child(label)
            .into_any_element()
    }

    fn card(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        let id = project.id.clone();
        let renaming = matches!(&self.editing, Some(Editing::Rename(r)) if *r == id);
        let confirming = self.confirm_delete.as_deref() == Some(id.as_str());

        let title = if renaming {
            self.field(
                "rename",
                Editing::Rename(id.clone()),
                &self.rename_buf,
                "Name",
                cx,
            )
        } else {
            div()
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .overflow_hidden()
                .child(project.name.clone())
                .into_any_element()
        };

        let footer = if confirming {
            let cancel = div()
                .id("cancel-delete")
                .px_2()
                .py_1()
                .rounded_md()
                .bg(rgb(LINE))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this: &mut Self, _: &MouseDownEvent, _w, cx| {
                        this.confirm_delete = None;
                        cx.notify();
                    }),
                )
                .child("Cancel");
            let delete = div()
                .id("confirm-delete")
                .px_2()
                .py_1()
                .rounded_md()
                .bg(rgb(0xc42b1c))
                .text_color(rgb(0xffffff))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, {
                    let id = id.clone();
                    cx.listener(move |this: &mut Self, _: &MouseDownEvent, _w, cx| {
                        if let Err(e) = this.store.delete(&id) {
                            this.error = Some(e);
                        }
                        this.confirm_delete = None;
                        this.reload();
                        cx.notify();
                    })
                })
                .child("Delete");
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_xs().text_color(rgb(MUTED)).child("Delete this?"))
                .child(cancel)
                .child(delete)
                .into_any_element()
        } else {
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(format!("Updated {}", ago(project.updated_at)))
                .into_any_element()
        };

        div()
            .id(ElementId::NamedInteger(
                "card".into(),
                id.parse::<u64>().unwrap_or(0),
            ))
            .flex()
            .flex_col()
            .justify_between()
            .gap_2()
            .w(px(230.))
            .min_h(px(110.))
            .p_3()
            .rounded_md()
            .bg(rgb(CARD))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(CARD_HOVER)))
            .on_mouse_down(MouseButton::Left, {
                let id = id.clone();
                cx.listener(move |this: &mut Self, _: &MouseDownEvent, window, cx| {
                    let alive = this.projects.iter().any(|p| p.id == id);
                    if !alive || this.confirm_delete.is_some() {
                        return;
                    }
                    if matches!(&this.editing, Some(Editing::Rename(r)) if *r == id) {
                        return;
                    }
                    window.focus(&this.focus, cx);
                    this.open_project(&id);
                    cx.notify();
                })
            })
            .on_mouse_down(MouseButton::Right, {
                let id = id.clone();
                cx.listener(move |this: &mut Self, event: &MouseDownEvent, _w, cx| {
                    this.menu = Some((id.clone(), event.position));
                    cx.notify();
                })
            })
            .child(title)
            .child(footer)
            .into_any_element()
    }

    fn main_area(&self, cx: &mut Context<Self>) -> AnyElement {
        let visible = visible_projects(&self.projects, &self.query, self.sort);

        let empty = if self.projects.is_empty() {
            "No projects yet. Create one."
        } else {
            "No projects match your search."
        };

        let create = div()
            .id("create")
            .flex()
            .items_center()
            .justify_center()
            .h(px(30.))
            .px_3()
            .rounded_md()
            .bg(rgb(ACCENT))
            .text_color(rgb(0xffffff))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0x0a7acc)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this: &mut Self, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.open_new_project();
                    cx.notify();
                }),
            )
            .child("Create");

        let mut grid = div().flex().flex_wrap().gap_4();
        if visible.is_empty() {
            grid = grid.child(div().text_color(rgb(MUTED)).child(empty));
        } else {
            for project in visible {
                grid = grid.child(self.card(project, cx));
            }
        }

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .overflow_hidden()
            .child(
                // shortcut: header controls shrink instead of wrapping below ~700px; wrap them once narrow windows must work
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().text_xl().child("Projects"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(format!("{}", self.projects.len())),
                    )
                    .child(div().flex_1())
                    .child(div().w(px(240.)).child(self.field(
                        "search",
                        Editing::Search,
                        &self.query,
                        "Search names",
                        cx,
                    )))
                    .child(self.sort_pill("Last modified", Sort::Modified, cx))
                    .child(self.sort_pill("Name A-Z", Sort::Name, cx))
                    .child(create),
            )
            .when_some(self.error.clone(), |this, error| {
                this.child(div().text_xs().text_color(rgb(ERROR)).child(error))
            })
            .child(grid)
            .into_any_element()
    }

    fn new_project_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let can_create = !self.new_name.trim().is_empty();

        let browse = cx.listener(|_: &mut Self, _: &MouseDownEvent, window, cx| {
            let paths = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Choose project folder".into()),
            });
            let this = cx.entity().downgrade();
            window
                .spawn(cx, async move |cx| {
                    let Ok(Ok(Some(mut paths))) = paths.await else {
                        return;
                    };
                    let Some(path) = paths.pop() else {
                        return;
                    };
                    let _ = this.update(cx, |this, cx| {
                        this.new_location = path.display().to_string();
                        this.new_error = None;
                        if this.editing == Some(Editing::NewLocation) {
                            this.cursor = this.new_location.len();
                        }
                        cx.notify();
                    });
                })
                .detach();
            cx.stop_propagation();
        });

        let label = |text: &'static str| div().mt_4().text_xs().text_color(rgb(MUTED)).child(text);

        let cancel = div()
            .id("new-cancel")
            .px_3()
            .py_1()
            .rounded_md()
            .bg(rgb(LINE))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(CARD_HOVER)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this: &mut Self, _: &MouseDownEvent, _w, cx| {
                    this.close_new_project();
                    cx.notify();
                }),
            )
            .child("Cancel");

        let create = div()
            .id("new-create")
            .px_3()
            .py_1()
            .rounded_md()
            .bg(rgb(if can_create { ACCENT } else { LINE }))
            .text_color(rgb(0xffffff))
            .when(can_create, |this| this.cursor_pointer())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this: &mut Self, _: &MouseDownEvent, _w, cx| {
                    this.create_project();
                    cx.notify();
                }),
            )
            .child("Create");

        div()
            .id("new-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(SCRIM))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this: &mut Self, _: &MouseDownEvent, _w, cx| {
                    this.close_new_project();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("new-dialog")
                    .w(px(460.))
                    .p_5()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(PANEL))
                    .shadow_md()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_: &mut Self, _: &MouseDownEvent, _w, cx| {
                            cx.stop_propagation()
                        }),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("New Project"),
                    )
                    .child(label("NAME"))
                    .child(div().mt_1().child(self.field(
                        "new-name",
                        Editing::NewName,
                        &self.new_name,
                        "Project name",
                        cx,
                    )))
                    .child(label("LOCATION"))
                    .child(
                        div()
                            .mt_1()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().min_w(px(0.)).child(self.field(
                                "new-location",
                                Editing::NewLocation,
                                &self.new_location,
                                "Folder",
                                cx,
                            )))
                            .child(
                                div()
                                    .id("new-browse")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(30.))
                                    .px_3()
                                    .rounded_md()
                                    .bg(rgb(FIELD_BG))
                                    .border_1()
                                    .border_color(rgb(LINE))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(CARD_HOVER)))
                                    .on_mouse_down(MouseButton::Left, browse)
                                    .child("Browse\u{2026}"),
                            ),
                    )
                    .when_some(self.new_error.clone(), |this, error| {
                        this.child(div().mt_3().text_xs().text_color(rgb(ERROR)).child(error))
                    })
                    .child(
                        div()
                            .mt_5()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(cancel)
                            .child(create),
                    ),
            )
            .into_any_element()
    }

    fn context_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (project_id, point) = self.menu.clone()?;
        self.projects.iter().find(|p| p.id == project_id)?;

        let size = window.viewport_size();
        let x = point.x.as_f32().min(size.width.as_f32() - 170.).max(0.);
        let y = point.y.as_f32().min(size.height.as_f32() - 80.).max(0.);

        let rename = {
            let id = project_id.clone();
            cx.listener(move |this: &mut Self, _: &MouseDownEvent, window, cx| {
                if let Some(project) = this.projects.iter().find(|p| p.id == id).cloned() {
                    this.rename_buf = project.name;
                    this.cursor = this.rename_buf.len();
                    this.editing = Some(Editing::Rename(id.clone()));
                    window.focus(&this.focus, cx);
                }
                this.menu = None;
                cx.notify();
                // the field this opens must survive the click that opened it
                cx.stop_propagation();
            })
        };
        let delete = {
            let id = project_id.clone();
            cx.listener(move |this: &mut Self, _: &MouseDownEvent, _w, cx| {
                this.confirm_delete = Some(id.clone());
                this.menu = None;
                cx.notify();
            })
        };

        let item = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(CARD_HOVER)))
                .child(label)
        };

        Some(
            div()
                .id("menu-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this: &mut Self, _: &MouseDownEvent, _w, cx| {
                        this.menu = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("menu")
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(160.))
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(LINE))
                        .bg(rgb(PANEL))
                        .shadow_md()
                        .occlude()
                        .child(
                            item("menu-rename", "Rename").on_mouse_down(MouseButton::Left, rename),
                        )
                        .child(
                            item("menu-delete", "Delete")
                                .text_color(rgb(ERROR))
                                .on_mouse_down(MouseButton::Left, delete),
                        ),
                )
                .into_any_element(),
        )
    }

    fn line_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let active = matches!(&self.editing, Some(Editing::Line(editing)) if *editing == index);
        let text = if active {
            self.line_buf.as_str()
        } else {
            self.lines.get(index).map_or("", String::as_str)
        };
        let placeholder = if self.lines.is_empty() && index == 0 {
            "Type the first line, Enter for the next"
        } else {
            ""
        };

        div()
            .flex()
            .items_start()
            .gap_3()
            .child(
                div()
                    .id(("line-number", index))
                    .w(px(32.))
                    .pt(px(6.))
                    .text_xs()
                    .text_right()
                    .text_color(rgb(MUTED))
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this: &mut Self, _: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus, cx);
                            this.commit_line();
                            this.focus_line(index);
                            cx.notify();
                            cx.stop_propagation();
                        }),
                    )
                    .child(format!("{}", index + 1)),
            )
            .child(div().flex_1().child(self.field(
                ("line", index),
                Editing::Line(index),
                text,
                placeholder,
                cx,
            )))
            .into_any_element()
    }

    fn editor_view(&self, project: &Project, cx: &mut Context<Self>) -> AnyElement {
        let mut lines = div().flex().flex_col().gap_1();
        for index in 0..self.line_count() {
            lines = lines.child(self.line_row(index, cx));
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family("Geist")
            .text_sm()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(48.))
                    .px_4()
                    .bg(rgb(PANEL))
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this: &mut Self, _: &MouseDownEvent, _w, cx| {
                            this.commit_line();
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("back")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_color(rgb(MUTED))
                            .hover(|s| s.bg(rgb(CARD_HOVER)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this: &mut Self, _: &MouseDownEvent, _w, cx| {
                                    this.back_to_browser();
                                    cx.notify();
                                }),
                            )
                            .child("\u{2190} Projects"),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .child(project.name.clone()),
                    )
                    .child(div().flex_1())
                    .when_some(self.error.clone(), |this, error| {
                        this.child(div().text_xs().text_color(rgb(ERROR)).child(error))
                    }),
            )
            .child(
                div()
                    .id("script")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p_6()
                    .child(lines),
            )
            .into_any_element()
    }
}

impl Render for BedubApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(project) = self.open.clone() {
            return self.editor_view(&project, cx);
        }

        let mut root = div()
            .id("root")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this: &mut Self, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.unfocus();
                    cx.notify();
                }),
            )
            .flex()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family("Geist")
            .text_sm();
        root = root.child(self.main_area(cx));
        if let Some(menu) = self.context_menu(window, cx) {
            root = root.child(menu);
        }
        if self.new_open {
            root = root.child(self.new_project_dialog(cx));
        }
        root.into_any_element()
    }
}

fn ago(timestamp: u64) -> String {
    let secs = now_millis().saturating_sub(timestamp) / 1000;
    match secs {
        0..=59 => "just now".to_owned(),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86399 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86400),
    }
}

fn clamp_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn prev_boundary(text: &str, index: usize) -> usize {
    let index = clamp_boundary(text, index);
    let mut prev = index.saturating_sub(1);
    while !text.is_char_boundary(prev) {
        prev -= 1;
    }
    prev
}

fn next_boundary(text: &str, index: usize) -> usize {
    let index = clamp_boundary(text, index);
    let mut next = (index + 1).min(text.len());
    while !text.is_char_boundary(next) {
        next += 1;
    }
    next
}
