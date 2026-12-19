use crate::theme::Theme;
use gpui::{
    App, ClipboardItem, ElementId, HighlightStyle, InteractiveElement, KeyBinding, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, SharedString, Stateful, Styled,
    StyledText, TextLayout, actions, div,
};
use std::{cell::RefCell, ops::Range};

actions!(codial_selectable, [CopySelectedText, SelectAllBlock]);

struct SelectionState {
    id: String,
    text: String,
    anchor: usize,
    cursor: usize,
    dragging: bool,
}

thread_local! {
    static ACTIVE_SELECTION: RefCell<Option<SelectionState>> = const { RefCell::new(None) };
}

pub fn install(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-c", CopySelectedText, None),
        KeyBinding::new("cmd-c", CopySelectedText, None),
        KeyBinding::new("ctrl-a", SelectAllBlock, None),
        KeyBinding::new("cmd-a", SelectAllBlock, None),
    ]);

    cx.on_action(|_: &CopySelectedText, cx: &mut App| {
        if let Some(selected) = selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected));
        }
    });

    cx.on_action(|_: &SelectAllBlock, cx: &mut App| {
        let changed = ACTIVE_SELECTION.with(|cell| {
            let mut guard = cell.borrow_mut();
            if let Some(state) = guard.as_mut() {
                state.anchor = 0;
                state.cursor = state.text.len();
                state.dragging = false;
                true
            } else {
                false
            }
        });
        if changed {
            for win in cx.windows() {
                let _ = win.update(cx, |_, window, _| window.refresh());
            }
        }
    });
}

pub fn clear() {
    ACTIVE_SELECTION.with(|cell| *cell.borrow_mut() = None);
}

pub fn selected_text() -> Option<String> {
    ACTIVE_SELECTION.with(|cell| {
        let guard = cell.borrow();
        let state = guard.as_ref()?;
        let start = state.anchor.min(state.cursor).min(state.text.len());
        let end = state.anchor.max(state.cursor).min(state.text.len());
        if start >= end {
            return None;
        }
        let s = state.text.floor_char_boundary(start);
        let e = state.text.floor_char_boundary(end);
        (s < e).then(|| state.text[s..e].to_string())
    })
}

fn active_range_for(id: &str, text: &str) -> Option<Range<usize>> {
    ACTIVE_SELECTION.with(|cell| {
        let guard = cell.borrow();
        let state = guard.as_ref()?;
        if state.id != id {
            return None;
        }
        let start = text.floor_char_boundary(state.anchor.min(state.cursor).min(text.len()));
        let end = text.floor_char_boundary(state.anchor.max(state.cursor).min(text.len()));
        (start < end).then_some(start..end)
    })
}

fn hit_index(layout: &TextLayout, text: &str, pos: Point<Pixels>) -> usize {
    let idx = layout.index_for_position(pos).unwrap_or_else(|i| i);
    text.floor_char_boundary(idx.min(text.len()))
}

/// Merge a selection range highlight into a sorted, non-overlapping list of base highlights,
/// preserving base foreground/weight styling while applying selection background color.
pub fn merge_selection_highlights(
    base: Vec<(Range<usize>, HighlightStyle)>,
    sel: Range<usize>,
    sel_bg: HighlightStyle,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if sel.is_empty() {
        return base;
    }
    let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::with_capacity(base.len() + 2);
    let mut sel_pos = sel.start;

    for (r, style) in base {
        if r.is_empty() {
            continue;
        }
        if r.end <= sel_pos || r.start >= sel.end {
            if r.start >= sel.end && sel_pos < sel.end {
                out.push((sel_pos..sel.end, sel_bg));
                sel_pos = sel.end;
            }
            out.push((r, style));
            continue;
        }
        if r.start < sel_pos {
            out.push((r.start..sel_pos, style));
        } else if sel_pos < r.start {
            out.push((sel_pos..r.start, sel_bg));
            sel_pos = r.start;
        }
        let mid_end = r.end.min(sel.end);
        if sel_pos < mid_end {
            let mut combined = style;
            combined.background_color = sel_bg.background_color;
            out.push((sel_pos..mid_end, combined));
            sel_pos = mid_end;
        }
        if mid_end < r.end {
            out.push((mid_end..r.end, style));
        }
    }

    if sel_pos < sel.end {
        out.push((sel_pos..sel.end, sel_bg));
    }

    out
}

pub fn selectable_text(id: impl Into<String>, text: impl Into<String>) -> Stateful<gpui::Div> {
    selectable_styled_text(id, text, Vec::new())
}

pub fn selectable_styled_text(
    id: impl Into<String>,
    text: impl Into<String>,
    base_highlights: Vec<(Range<usize>, HighlightStyle)>,
) -> Stateful<gpui::Div> {
    let id = id.into();
    let text = text.into();
    let sel_range = active_range_for(&id, &text);
    let highlights = match sel_range {
        Some(sel) => merge_selection_highlights(
            base_highlights,
            sel,
            HighlightStyle {
                background_color: Some(Theme::border_active().into()),
                ..Default::default()
            },
        ),
        None => base_highlights,
    };

    let styled = if highlights.is_empty() {
        StyledText::new(text.clone())
    } else {
        StyledText::new(text.clone()).with_highlights(highlights)
    };
    let layout = styled.layout().clone();

    let id_down = id.clone();
    let text_down = text.clone();
    let layout_down = layout.clone();

    let id_move = id.clone();
    let text_move = text.clone();
    let layout_move = layout;

    let id_up = id.clone();

    div()
        .id(ElementId::Name(SharedString::from(id)))
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            window.blur(cx);
            let idx = hit_index(&layout_down, &text_down, e.position);
            ACTIVE_SELECTION.with(|cell| {
                let mut guard = cell.borrow_mut();
                if e.click_count >= 2 {
                    *guard = Some(SelectionState {
                        id: id_down.clone(),
                        text: text_down.clone(),
                        anchor: 0,
                        cursor: text_down.len(),
                        dragging: false,
                    });
                } else if e.modifiers.shift
                    && guard.as_ref().is_some_and(|s| s.id == id_down)
                {
                    if let Some(state) = guard.as_mut() {
                        state.cursor = idx;
                        state.dragging = true;
                    }
                } else {
                    *guard = Some(SelectionState {
                        id: id_down.clone(),
                        text: text_down.clone(),
                        anchor: idx,
                        cursor: idx,
                        dragging: true,
                    });
                }
            });
            window.refresh();
        })
        .on_mouse_move(move |e: &MouseMoveEvent, window, _cx| {
            if e.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let updated = ACTIVE_SELECTION.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(state) = guard.as_mut() else {
                    return false;
                };
                if state.id != id_move || !state.dragging {
                    return false;
                }
                let next = hit_index(&layout_move, &text_move, e.position);
                if next != state.cursor {
                    state.cursor = next;
                    true
                } else {
                    false
                }
            });
            if updated {
                window.refresh();
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, _, _| {
            ACTIVE_SELECTION.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut()
                    && state.id == id_up
                {
                    state.dragging = false;
                }
            });
        })
        .child(styled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::FontWeight;

    #[test]
    fn keybindings_parse_validly() {
        let _ = KeyBinding::new("ctrl-c", CopySelectedText, None);
        let _ = KeyBinding::new("cmd-c", CopySelectedText, None);
        let _ = KeyBinding::new("ctrl-a", SelectAllBlock, None);
        let _ = KeyBinding::new("cmd-a", SelectAllBlock, None);
    }

    #[test]
    fn merges_selection_into_base_highlights_without_overlap() {
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let sel_bg = HighlightStyle {
            background_color: Some(Theme::border_active().into()),
            ..Default::default()
        };
        let merged = merge_selection_highlights(vec![(2..6, bold)], 4..8, sel_bg);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].0, 2..4);
        assert!(merged[0].1.background_color.is_none());
        assert_eq!(merged[0].1.font_weight, Some(FontWeight::SEMIBOLD));
        assert_eq!(merged[1].0, 4..6);
        assert!(merged[1].1.background_color.is_some());
        assert_eq!(merged[1].1.font_weight, Some(FontWeight::SEMIBOLD));
        assert_eq!(merged[2].0, 6..8);
        assert!(merged[2].1.background_color.is_some());
        assert!(merged[2].1.font_weight.is_none());
    }
}
