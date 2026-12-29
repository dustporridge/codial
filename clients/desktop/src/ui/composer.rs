use crate::theme::Theme;
use gpui::{
    Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, HighlightStyle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels,
    Point, ScrollHandle, StyledText, TextLayout, UTF16Selection, Window, canvas, div, fill,
    prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

const MAX_HISTORY: usize = 100;
const COALESCE_WINDOW: Duration = Duration::from_millis(600);

#[derive(Clone, Debug, PartialEq, Eq)]
struct EditSnapshot {
    text: String,
    cursor: usize,
    anchor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditKind {
    Insert,
    Delete,
    Atomic,
}

pub struct Submit;
pub struct Composer {
    height: f32,
    multiline_field: bool,
    borderless: bool,
    auto_grow: bool,
    min_height: f32,
    max_height: f32,
    measured_height: Rc<Cell<f32>>,
    hint: String,
    hint_key: Option<&'static str>,
    focus: FocusHandle,
    pub text: String,
    pub cursor: usize,
    anchor: usize,
    marked: Option<Range<usize>>,
    layout: Rc<RefCell<Option<TextLayout>>>,
    scroll: ScrollHandle,
    undo_stack: Vec<EditSnapshot>,
    redo_stack: Vec<EditSnapshot>,
    last_edit: Option<(EditKind, Instant)>,
}
impl EventEmitter<Submit> for Composer {}
fn byte_at(s: &str, n: usize) -> usize {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        if units >= n {
            return i;
        }
        units += c.len_utf16();
    }
    s.len()
}
impl Composer {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            height: 82.,
            multiline_field: false,
            borderless: false,
            auto_grow: false,
            min_height: 82.,
            max_height: 82.,
            measured_height: Rc::new(Cell::new(82.)),
            hint: String::new(),
            hint_key: Some("agent-input-placeholder"),
            focus: cx.focus_handle(),
            text: String::new(),
            cursor: 0,
            anchor: 0,
            marked: None,
            layout: Default::default(),
            scroll: ScrollHandle::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit: None,
        }
    }
    pub fn chat(cx: &mut Context<Self>) -> Self {
        let mut c = Self::new(cx);
        c.height = 24.;
        c.min_height = 24.;
        c.max_height = 160.;
        c.measured_height.set(24.);
        c.borderless = true;
        c.auto_grow = true;
        c
    }
    pub fn document(text: String, hint: &str, height: f32, cx: &mut Context<Self>) -> Self {
        let mut input = Self::field(text, hint, height, cx);
        input.multiline_field = height > 42.;
        input
    }
    pub fn localized_field(text: String, key: &'static str, height: f32, cx: &mut Context<Self>) -> Self {
        let mut input = Self::field(text, "", height, cx);
        input.hint_key = Some(key);
        input
    }

    pub fn field(text: String, hint: &str, height: f32, cx: &mut Context<Self>) -> Self {
        let mut input = Self::new(cx);
        input.set(text, cx);
        input.height = height;
        input.hint_key = None;
        input.hint = hint.into();
        input
    }
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }
    /// Reset composer content and clear undo/redo history (e.g. after sending a message).
    pub fn set(&mut self, text: String, cx: &mut Context<Self>) {
        self.text = text;
        self.cursor = self.text.len();
        self.anchor = self.cursor;
        self.marked = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_edit = None;
        self.scroll.set_offset(Default::default());
        if self.auto_grow {
            self.measured_height.set(self.estimated_auto_height());
        }
        cx.notify();
    }
    /// Overwrite draft content while recording the previous draft in the undo stack.
    pub fn replace_with_undo(&mut self, text: String, cx: &mut Context<Self>) {
        if self.text == text {
            return;
        }
        self.push_undo(EditKind::Atomic);
        self.text = text;
        self.cursor = self.text.len();
        self.anchor = self.cursor;
        self.marked = None;
        self.scroll.set_offset(Default::default());
        if self.auto_grow {
            self.measured_height.set(self.estimated_auto_height());
        }
        cx.notify();
    }
    fn snapshot(&self) -> EditSnapshot {
        EditSnapshot {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }
    fn push_undo(&mut self, kind: EditKind) {
        let now = Instant::now();
        let coalesce = kind != EditKind::Atomic
            && self
                .last_edit
                .is_some_and(|(prev_kind, prev_at)| {
                    prev_kind == kind && now.duration_since(prev_at) < COALESCE_WINDOW
                });
        if !coalesce {
            let snap = self.snapshot();
            if self.undo_stack.last() != Some(&snap) {
                if self.undo_stack.len() >= MAX_HISTORY {
                    self.undo_stack.remove(0);
                }
                self.undo_stack.push(snap);
            }
        }
        self.redo_stack.clear();
        self.last_edit = Some((kind, now));
    }
    fn apply_undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_HISTORY {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.text = prev.text;
        self.cursor = prev.cursor.min(self.text.len());
        self.anchor = prev.anchor.min(self.text.len());
        self.marked = None;
        self.last_edit = None;
        true
    }
    fn apply_redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.text = next.text;
        self.cursor = next.cursor.min(self.text.len());
        self.anchor = next.anchor.min(self.text.len());
        self.marked = None;
        self.last_edit = None;
        true
    }
    fn selected(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        byte_at(&self.text, r.start)..byte_at(&self.text, r.end)
    }
    fn units(&self, r: Range<usize>) -> Range<usize> {
        self.text[..r.start].encode_utf16().count()..self.text[..r.end].encode_utf16().count()
    }
    fn insert_with_kind(
        &mut self,
        range: Option<Range<usize>>,
        s: &str,
        kind: EditKind,
        record_undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let r = range
            .map(|r| self.bytes(r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selected());
        if record_undo && (!r.is_empty() || !s.is_empty()) {
            self.push_undo(kind);
        }
        let start = r.start;
        self.text.replace_range(r, s);
        self.cursor = start + s.len();
        self.anchor = self.cursor;
        if self.cursor == self.text.len() {
            self.scroll.scroll_to_bottom();
        }
        w.notify_text_input_changed(&self.focus);
        cx.notify();
        start
    }
    fn estimated_auto_height(&self) -> f32 {
        if self.text.is_empty() {
            return self.min_height;
        }
        let logical_lines = self.text.split('\n').count().max(1) as f32;
        (logical_lines * 20.0 + 4.0).clamp(self.min_height, self.max_height)
    }

    fn effective_height(&self) -> f32 {
        if !self.auto_grow {
            return self.height;
        }
        if self.text.is_empty() {
            return self.min_height;
        }
        self.measured_height
            .get()
            .max(self.estimated_auto_height())
            .clamp(self.min_height, self.max_height)
    }

    fn move_vertical_logical(&self, delta_lines: i32) -> usize {
        let mut line_starts = vec![0usize];
        for (i, b) in self.text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        let cur_line = line_starts
            .partition_point(|&start| start <= self.cursor)
            .saturating_sub(1);
        let target_line = if delta_lines < 0 {
            if cur_line == 0 {
                return 0;
            }
            cur_line - 1
        } else if cur_line + 1 >= line_starts.len() {
            return self.text.len();
        } else {
            cur_line + 1
        };
        let cur_start = line_starts[cur_line];
        let col_graphemes = self.text[cur_start..self.cursor].graphemes(true).count();
        let tgt_start = line_starts[target_line];
        let tgt_end = line_starts
            .get(target_line + 1)
            .map_or(self.text.len(), |&next_start| next_start.saturating_sub(1));
        let tgt_slice = &self.text[tgt_start..tgt_end];
        let mut offset = 0usize;
        for (idx, g) in tgt_slice.graphemes(true).enumerate() {
            if idx == col_graphemes {
                break;
            }
            offset += g.len();
        }
        tgt_start + offset
    }

    fn move_vertical(&self, delta_lines: i32) -> usize {
        let layout = self.layout.borrow();
        if let Some(l) = layout.as_ref()
            && !self.text.is_empty()
        {
            // Group every character boundary (plus end-of-text) into exact visual lines by y.
            let mut rows: Vec<(f32, Vec<(usize, f32)>)> = Vec::new();
            let mut cur_row: Option<usize> = None;
            let mut cur_x: f32 = 0.0;
            let boundaries = self
                .text
                .char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(self.text.len()));
            for idx in boundaries {
                let Some(p) = l.position_for_index(idx) else {
                    continue;
                };
                let y = f32::from(p.y);
                let x = f32::from(p.x);
                let row_idx = if let Some(pos) = rows.iter().position(|(ry, _)| (ry - y).abs() < 2.0)
                {
                    rows[pos].1.push((idx, x));
                    pos
                } else {
                    rows.push((y, vec![(idx, x)]));
                    rows.len() - 1
                };
                if idx == self.cursor {
                    cur_row = Some(row_idx);
                    cur_x = x;
                }
            }
            if !rows.is_empty() {
                rows.sort_by(|a, b| a.0.total_cmp(&b.0));
                // Re-find cur_row after sorting by y.
                if let Some(ci) = rows
                    .iter()
                    .position(|(_, cols)| cols.iter().any(|(i, _)| *i == self.cursor))
                {
                    cur_row = Some(ci);
                }
                if let Some(ci) = cur_row {
                    let target_row = if delta_lines < 0 {
                        if ci == 0 {
                            return 0;
                        }
                        ci - 1
                    } else if ci + 1 >= rows.len() {
                        return self.text.len();
                    } else {
                        ci + 1
                    };
                    if let Some(&(best_idx, _)) = rows[target_row]
                        .1
                        .iter()
                        .min_by(|a, b| (a.1 - cur_x).abs().total_cmp(&(b.1 - cur_x).abs()))
                    {
                        return best_idx;
                    }
                }
            }
        }
        drop(layout);
        self.move_vertical_logical(delta_lines)
    }

    fn hit(&self, p: Point<Pixels>) -> usize {
        let layout = self.layout.borrow();
        let Some(l) = layout.as_ref() else {
            return self.text.len();
        };
        let i = l.index_for_position(p).unwrap_or_else(|i| i);
        self.text.floor_char_boundary(i.min(self.text.len()))
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_some() {
            return;
        }
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let previous = self.text[..self.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.cursor
            + self.text[self.cursor..]
                .graphemes(true)
                .next()
                .map_or(0, str::len);
        let shift = k.modifiers.shift;
        match (ctrl, shift, k.key.as_str()) {
            (false, _, "enter")
                if self.multiline_field || (shift && (self.auto_grow || self.height > 42.)) =>
            {
                self.insert_with_kind(None, "\n", EditKind::Atomic, true, w, cx);
            }
            (_, false, "enter") => cx.emit(Submit),
            (true, false, "z") => {
                if self.apply_undo() {
                    w.notify_text_input_changed(&self.focus);
                }
            }
            (true, true, "z") | (true, false, "y") => {
                if self.apply_redo() {
                    w.notify_text_input_changed(&self.focus);
                }
            }
            (true, _, "a") => {
                self.anchor = 0;
                self.cursor = self.text.len();
            }
            (true, _, "v") => {
                if let Some(s) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.insert_with_kind(None, &s, EditKind::Atomic, true, w, cx);
                }
            }
            (true, _, "c" | "x") => {
                if self.anchor != self.cursor {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.text[self.selected()].to_owned(),
                    ));
                    if k.key == "x" {
                        self.insert_with_kind(None, "", EditKind::Atomic, true, w, cx);
                    }
                }
            }
            (_, _, "backspace" | "delete") => {
                if self.cursor == self.anchor {
                    self.anchor = if k.key == "delete" { next } else { previous };
                }
                self.insert_with_kind(None, "", EditKind::Delete, true, w, cx);
            }
            (_, _, "left" | "right" | "up" | "down" | "home" | "end") => {
                let sel = self.selected();
                self.cursor = match k.key.as_str() {
                    "home" => 0,
                    "end" => self.text.len(),
                    "left" => {
                        if !shift && !sel.is_empty() {
                            sel.start
                        } else {
                            previous
                        }
                    }
                    "right" => {
                        if !shift && !sel.is_empty() {
                            sel.end
                        } else {
                            next
                        }
                    }
                    "up" => self.move_vertical(-1),
                    "down" => self.move_vertical(1),
                    _ => self.cursor,
                };
                if !shift {
                    self.anchor = self.cursor
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
}

impl EntityInputHandler for Composer {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.bytes(r);
        *actual = Some(self.units(r.clone()));
        Some(self.text[r].to_string())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.units(self.selected()),
            reversed: self.cursor < self.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|r| self.units(r))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = if s.chars().count() > 1 || s.contains('\n') {
            EditKind::Atomic
        } else {
            EditKind::Insert
        };
        self.insert_with_kind(r, s, kind, true, w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = self.insert_with_kind(r, s, EditKind::Atomic, false, w, cx);
        self.marked = (!s.is_empty()).then_some(start..start + s.len());
        if let Some(sel) = sel {
            self.anchor = start + byte_at(s, sel.start);
            self.cursor = start + byte_at(s, sel.end);
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let p = self
            .layout
            .borrow()
            .as_ref()
            .and_then(|l| l.position_for_index(self.bytes(r).start))
            .unwrap_or(bounds.origin);
        Some(Bounds::new(p, size(px(1.), px(20.))))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.text[..self.hit(p)].encode_utf16().count())
    }
}
impl Render for Composer {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(w);
        let mut text = StyledText::new(if self.text.is_empty() {
            self.hint_key.map(crate::i18n::t).unwrap_or_else(|| self.hint.clone())
        } else {
            format!("{} ", self.text)
        });
        let highlight = self.marked.clone().unwrap_or_else(|| self.selected());
        if !highlight.is_empty() {
            text = text.with_default_highlights(
                &w.text_style(),
                [(
                    highlight,
                    HighlightStyle {
                        background_color: Some(Theme::border_active().into()),
                        ..Default::default()
                    },
                )],
            );
        }
        let layout = text.layout().clone();
        let last = self.layout.clone();
        let entity = cx.entity();
        let focus = self.focus.clone();
        let cursor = self.cursor;
        let render_height = self.effective_height();
        let auto_grow = self.auto_grow;
        let min_h = self.min_height;
        let max_h = self.max_height;
        let has_text = !self.text.is_empty();
        let measured_cell = self.measured_height.clone();
        let base = div()
            .id("composer")
            .track_focus(&self.focus)
            .cursor_text()
            .relative()
            .w_full()
            .h(px(render_height))
            .flex_none();
        let base = if self.borderless {
            base.px(px(4.)).py(px(2.))
        } else {
            base.p(px(8.))
                .bg(Theme::bg_canvas())
                .rounded(px(6.))
                .border_1()
                .border_color(if focused {
                    Theme::accent_blue()
                } else {
                    Theme::border_strong()
                })
        };
        base
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(if self.text.is_empty() {
                Theme::text_muted()
            } else {
                Theme::text_primary()
            })
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    crate::ui::selectable::clear();
                    w.focus(&this.focus, cx);
                    this.cursor = this.hit(e.position);
                    this.anchor = this.cursor;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, w, cx| {
                if e.pressed_button == Some(MouseButton::Left) && this.focus.is_focused(w) {
                    this.cursor = this.hit(e.position);
                    cx.notify();
                }
            }))
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .child(
                div().relative().w_full().child(text).child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, w, cx| {
                            let entity_for_grow = entity.clone();
                            w.handle_input(&focus, ElementInputHandler::new(b, entity), cx);
                            if auto_grow {
                                let desired = if has_text {
                                    (f32::from(b.size.height) + 4.0).clamp(min_h, max_h)
                                } else {
                                    min_h
                                };
                                if (desired - measured_cell.get()).abs() > 1.0 {
                                    measured_cell.set(desired);
                                    w.on_next_frame(move |_, cx| {
                                        entity_for_grow.update(cx, |_, cx| cx.notify());
                                    });
                                }
                            }
                            if focused && let Some(p) = layout.position_for_index(cursor) {
                                w.paint_quad(fill(
                                    Bounds::new(p, size(px(1.5), px(18.))),
                                    Theme::accent_blue(),
                                ));
                            }
                            *last.borrow_mut() = Some(layout);
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
            )
    }
}

#[test]
fn utf16_offsets_for_chinese_and_supplementary_characters() {
    let s = "查📈询";
    assert_eq!(byte_at(s, 1), 3);
    assert_eq!(byte_at(s, 3), 7);
    assert_eq!(byte_at(s, 4), 10);
}
