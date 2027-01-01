use crate::theme::Theme;
use gpui::{
    App, Bounds, ClipboardItem, DispatchPhase, ElementId, HighlightStyle, InteractiveElement,
    KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, ScrollHandle, SharedString, Stateful, Styled, StyledText, TextLayout, Window, actions,
    canvas, div, point, px,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
};

actions!(codial_selectable, [CopySelectedText, SelectAllBlock]);

#[derive(Clone, Debug)]
pub struct BlockFormat {
    pub sep_before: &'static str,
    pub copy_prefix: String,
}

impl Default for BlockFormat {
    fn default() -> Self {
        Self {
            sep_before: "\n",
            copy_prefix: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SelectionEndpoint {
    idx: usize,
    id: String,
    offset: usize,
}

struct BlockEntry {
    id: String,
    group_id: Option<String>,
    text: String,
    sep_before: &'static str,
    copy_prefix: String,
    layout: TextLayout,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

#[derive(Default)]
struct ScopeRegistry {
    blocks: Vec<BlockEntry>,
    id_to_idx: HashMap<String, usize>,
    scroll_handle: Option<ScrollHandle>,
}

struct SelectionState {
    scope: String,
    anchor: SelectionEndpoint,
    cursor: SelectionEndpoint,
    dragging: bool,
}

#[derive(Default)]
struct SelectionStore {
    current_scope: Option<String>,
    current_group: Option<String>,
    scopes: HashMap<String, ScopeRegistry>,
    active: Option<SelectionState>,
}

thread_local! {
    static STORE: RefCell<SelectionStore> = RefCell::new(SelectionStore::default());
}

fn ordered_endpoints<'a>(
    a: &'a SelectionEndpoint,
    b: &'a SelectionEndpoint,
) -> (&'a SelectionEndpoint, &'a SelectionEndpoint) {
    if (a.idx, a.offset) <= (b.idx, b.offset) {
        (a, b)
    } else {
        (b, a)
    }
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
        } else {
            cx.propagate();
        }
    });

    cx.on_action(|_: &SelectAllBlock, cx: &mut App| {
        if expand_select_all() {
            for win in cx.windows() {
                let _ = win.update(cx, |_, window, _| window.refresh());
            }
        } else {
            cx.propagate();
        }
    });
}

/// Progressive `Ctrl+A`:
/// 1st press -> select entire current block
/// 2nd press -> select entire current message/group (e.g. full Agent reply)
/// 3rd press -> select all blocks in the current scope (e.g. entire conversation)
fn expand_select_all() -> bool {
    STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let Some(sel) = store.active.as_ref() else {
            return false;
        };
        let scope_name = sel.scope.clone();
        let Some(reg) = store.scopes.get(&scope_name) else {
            return false;
        };
        if reg.blocks.is_empty() {
            return false;
        }

        let (lo, hi) = ordered_endpoints(&sel.anchor, &sel.cursor);
        let lo_idx = lo.idx.min(reg.blocks.len() - 1);
        let hi_idx = hi.idx.min(reg.blocks.len() - 1);
        let lo_len = reg.blocks[lo_idx].text.len();

        // Level 1: expand to full current block
        let (next_start, next_end) = if lo_idx == hi_idx && (lo.offset > 0 || hi.offset < lo_len) {
            (
                SelectionEndpoint {
                    idx: lo_idx,
                    id: reg.blocks[lo_idx].id.clone(),
                    offset: 0,
                },
                SelectionEndpoint {
                    idx: lo_idx,
                    id: reg.blocks[lo_idx].id.clone(),
                    offset: lo_len,
                },
            )
        } else if let Some(gid) = reg.blocks[lo_idx].group_id.as_ref()
            && reg.blocks[lo_idx..=hi_idx]
                .iter()
                .all(|b| b.group_id.as_ref() == Some(gid))
        {
            // Check group span (Level 2: entire message / Agent reply)
            let g_first = reg
                .blocks
                .iter()
                .position(|b| b.group_id.as_ref() == Some(gid))
                .unwrap_or(lo_idx);
            let g_last = reg
                .blocks
                .iter()
                .rposition(|b| b.group_id.as_ref() == Some(gid))
                .unwrap_or(hi_idx);
            let g_last_len = reg.blocks[g_last].text.len();
            if lo_idx > g_first
                || hi_idx < g_last
                || lo.offset > 0
                || hi.offset < g_last_len
            {
                (
                    SelectionEndpoint {
                        idx: g_first,
                        id: reg.blocks[g_first].id.clone(),
                        offset: 0,
                    },
                    SelectionEndpoint {
                        idx: g_last,
                        id: reg.blocks[g_last].id.clone(),
                        offset: g_last_len,
                    },
                )
            } else {
                // Level 3: entire scope / conversation
                let last = reg.blocks.len() - 1;
                (
                    SelectionEndpoint {
                        idx: 0,
                        id: reg.blocks[0].id.clone(),
                        offset: 0,
                    },
                    SelectionEndpoint {
                        idx: last,
                        id: reg.blocks[last].id.clone(),
                        offset: reg.blocks[last].text.len(),
                    },
                )
            }
        } else {
            // Level 3: entire scope / conversation
            let last = reg.blocks.len() - 1;
            (
                SelectionEndpoint {
                    idx: 0,
                    id: reg.blocks[0].id.clone(),
                    offset: 0,
                },
                SelectionEndpoint {
                    idx: last,
                    id: reg.blocks[last].id.clone(),
                    offset: reg.blocks[last].text.len(),
                },
            )
        };

        if let Some(active) = store.active.as_mut() {
            active.anchor = next_start;
            active.cursor = next_end;
            active.dragging = false;
        }
        true
    })
}

pub fn clear() {
    STORE.with(|cell| cell.borrow_mut().active = None);
}

pub fn selected_text() -> Option<String> {
    STORE.with(|cell| {
        let store = cell.borrow();
        let state = store.active.as_ref()?;
        let reg = store.scopes.get(&state.scope)?;
        if reg.blocks.is_empty() {
            return None;
        }
        assemble_selected_text(&reg.blocks, &state.anchor, &state.cursor)
    })
}

fn assemble_selected_text(
    blocks: &[BlockEntry],
    anchor: &SelectionEndpoint,
    cursor: &SelectionEndpoint,
) -> Option<String> {
    if blocks.is_empty() {
        return None;
    }
    let (lo, hi) = ordered_endpoints(anchor, cursor);
    let lo_idx = lo.idx.min(blocks.len() - 1);
    let hi_idx = hi.idx.min(blocks.len() - 1);

    if lo_idx == hi_idx {
        let b = &blocks[lo_idx];
        let s = b.text.floor_char_boundary(lo.offset.min(b.text.len()));
        let e = b.text.floor_char_boundary(hi.offset.min(b.text.len()));
        return (s < e).then(|| b.text[s..e].to_string());
    }

    let mut out = String::new();
    for (idx, b) in blocks.iter().enumerate().take(hi_idx + 1).skip(lo_idx) {
        let raw_s = if idx == lo_idx { lo.offset } else { 0 };
        let raw_e = if idx == hi_idx {
            hi.offset
        } else {
            b.text.len()
        };
        let s = b.text.floor_char_boundary(raw_s.min(b.text.len()));
        let e = b.text.floor_char_boundary(raw_e.min(b.text.len()));
        if s >= e {
            continue;
        }
        if !out.is_empty() {
            out.push_str(b.sep_before);
        }
        if s == 0 && !b.copy_prefix.is_empty() {
            out.push_str(&b.copy_prefix);
        }
        out.push_str(&b.text[s..e]);
    }

    (!out.is_empty()).then_some(out)
}

/// Group multiple blocks into one logical unit (e.g. a single Agent reply message)
/// so triple-click and progressive `Ctrl+A` can select the entire message at once.
pub fn with_selection_group<R>(group_id: impl Into<String>, f: impl FnOnce() -> R) -> R {
    let prev = STORE.with(|cell| {
        cell.borrow_mut()
            .current_group
            .replace(group_id.into())
    });
    let out = f();
    STORE.with(|cell| {
        cell.borrow_mut().current_group = prev;
    });
    out
}

/// Wrap a scrollable document/chat container in a continuous multi-block selection scope.
pub fn selectable_scope(
    scope: impl Into<String>,
    scroll_handle: Option<ScrollHandle>,
    build: impl FnOnce() -> gpui::Div,
) -> gpui::Div {
    let scope = scope.into();
    let prev_scope = STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        // Sync previous frame's selection indices before rebuilding block list
        {
            let SelectionStore { active, scopes, .. } = &mut *store;
            if let Some(active) = active.as_mut()
                && active.scope == scope
                && let Some(reg) = scopes.get(&scope)
            {
                if let Some(&idx) = reg.id_to_idx.get(&active.anchor.id) {
                    active.anchor.idx = idx;
                }
                if let Some(&idx) = reg.id_to_idx.get(&active.cursor.id) {
                    active.cursor.idx = idx;
                }
            }
        }
        let reg = store.scopes.entry(scope.clone()).or_default();
        reg.blocks.clear();
        reg.id_to_idx.clear();
        reg.scroll_handle = scroll_handle.clone();
        store.current_scope.replace(scope.clone())
    });

    let content = build();

    STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.current_scope = prev_scope;
        // Re-sync indices immediately against the freshly rendered block order
        {
            let SelectionStore { active, scopes, .. } = &mut *store;
            if let Some(active) = active.as_mut()
                && active.scope == scope
                && let Some(reg) = scopes.get(&scope)
            {
                if let Some(&idx) = reg.id_to_idx.get(&active.anchor.id) {
                    active.anchor.idx = idx;
                }
                if let Some(&idx) = reg.id_to_idx.get(&active.cursor.id) {
                    active.cursor.idx = idx;
                }
            }
        }
    });

    let scope_down = scope.clone();
    let scope_paint = scope;

    content
        .relative()
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            if handle_mouse_down_in_scope(&scope_down, None, e, window, cx) {
                window.refresh();
            }
        })
        .child(
            canvas(
                |_, _, _| (),
                move |_, _, window, _cx| {
                    let s_move = scope_paint.clone();
                    window.on_mouse_event(
                        move |e: &MouseMoveEvent, phase, window, _cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            if e.pressed_button != Some(MouseButton::Left) {
                                stop_dragging_in_scope(&s_move);
                                return;
                            }
                            if update_drag_in_scope(&s_move, e.position) {
                                window.refresh();
                            }
                        },
                    );

                    let s_up = scope_paint.clone();
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _window, _cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            stop_dragging_in_scope(&s_up);
                        }
                    });

                    // Continuous 60fps edge auto-scroll while dragging near/past top or bottom edge
                    if is_dragging_in_scope(&scope_paint)
                        && let Some(sh) = scroll_handle.as_ref()
                    {
                        let vp = sh.bounds();
                        if vp.size.height > px(40.0) {
                            let pos = window.mouse_position();
                            let edge = 28.0_f32;
                            let top = f32::from(vp.top());
                            let bottom = f32::from(vp.bottom());
                            let py = f32::from(pos.y);
                            let dy = if py < top + edge && py >= top - 220.0 {
                                ((top + edge - py) * 0.45).clamp(3.0, 26.0)
                            } else if py > bottom - edge && py <= bottom + 220.0 {
                                -((py - (bottom - edge)) * 0.45).clamp(3.0, 26.0)
                            } else {
                                0.0
                            };

                            if dy.abs() > 0.1 {
                                let cur = sh.offset();
                                let max_y = f32::from(sh.max_offset().y).max(0.0);
                                let next_y = (f32::from(cur.y) + dy).clamp(-max_y, 0.0);
                                if (next_y - f32::from(cur.y)).abs() > 0.1 {
                                    sh.set_offset(point(cur.x, px(next_y)));
                                    let s_frame = scope_paint.clone();
                                    window.on_next_frame(move |window, _cx| {
                                        let _ = update_drag_in_scope(
                                            &s_frame,
                                            window.mouse_position(),
                                        );
                                        window.refresh();
                                    });
                                }
                            }
                        }
                    }
                },
            )
            .w(px(0.0))
            .h(px(0.0)),
        )
}

fn is_dragging_in_scope(scope: &str) -> bool {
    STORE.with(|cell| {
        cell.borrow()
            .active
            .as_ref()
            .is_some_and(|s| s.scope == scope && s.dragging)
    })
}

fn stop_dragging_in_scope(scope: &str) {
    STORE.with(|cell| {
        if let Some(active) = cell.borrow_mut().active.as_mut()
            && active.scope == scope
        {
            active.dragging = false;
        }
    });
}

fn update_drag_in_scope(scope: &str, pos: Point<Pixels>) -> bool {
    STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let is_active = store
            .active
            .as_ref()
            .is_some_and(|s| s.scope == scope && s.dragging);
        if !is_active {
            return false;
        }
        let Some(reg) = store.scopes.get(scope) else {
            return false;
        };
        let Some(next) = hit_test_registry(reg, pos) else {
            return false;
        };
        let Some(active) = store.active.as_mut() else {
            return false;
        };
        if active.cursor != next {
            active.cursor = next;
            true
        } else {
            false
        }
    })
}

fn handle_mouse_down_in_scope(
    scope: &str,
    direct_idx: Option<usize>,
    e: &MouseDownEvent,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let Some(reg) = store.scopes.get(scope) else {
            return false;
        };
        if reg.blocks.is_empty() {
            return false;
        }

        let hit = if let Some(idx) = direct_idx
            && let Some(b) = reg.blocks.get(idx)
            && b.bounds.get().is_some()
        {
            Some(SelectionEndpoint {
                idx,
                id: b.id.clone(),
                offset: hit_index(&b.layout, &b.text, e.position),
            })
        } else {
            hit_test_registry(reg, e.position)
        };

        let Some(hit) = hit else {
            return false;
        };

        cx.stop_propagation();
        window.blur(cx);

        if e.click_count >= 3 {
            // Triple-click: select entire message / group (or full block if ungrouped)
            let (first_idx, last_idx) = if let Some(gid) = reg.blocks[hit.idx].group_id.as_ref() {
                let first = reg
                    .blocks
                    .iter()
                    .position(|b| b.group_id.as_ref() == Some(gid))
                    .unwrap_or(hit.idx);
                let last = reg
                    .blocks
                    .iter()
                    .rposition(|b| b.group_id.as_ref() == Some(gid))
                    .unwrap_or(hit.idx);
                (first, last)
            } else {
                (hit.idx, hit.idx)
            };
            store.active = Some(SelectionState {
                scope: scope.to_string(),
                anchor: SelectionEndpoint {
                    idx: first_idx,
                    id: reg.blocks[first_idx].id.clone(),
                    offset: 0,
                },
                cursor: SelectionEndpoint {
                    idx: last_idx,
                    id: reg.blocks[last_idx].id.clone(),
                    offset: reg.blocks[last_idx].text.len(),
                },
                dragging: false,
            });
        } else if e.click_count == 2 {
            // Double-click: select full current block
            let b = &reg.blocks[hit.idx];
            store.active = Some(SelectionState {
                scope: scope.to_string(),
                anchor: SelectionEndpoint {
                    idx: hit.idx,
                    id: b.id.clone(),
                    offset: 0,
                },
                cursor: SelectionEndpoint {
                    idx: hit.idx,
                    id: b.id.clone(),
                    offset: b.text.len(),
                },
                dragging: false,
            });
        } else if e.modifiers.shift
            && store
                .active
                .as_ref()
                .is_some_and(|s| s.scope == scope)
        {
            // Shift+click: extend selection across blocks from existing anchor
            if let Some(active) = store.active.as_mut() {
                active.cursor = hit;
                active.dragging = true;
            }
        } else {
            store.active = Some(SelectionState {
                scope: scope.to_string(),
                anchor: hit.clone(),
                cursor: hit,
                dragging: true,
            });
        }
        true
    })
}

fn hit_test_registry(reg: &ScopeRegistry, raw_pos: Point<Pixels>) -> Option<SelectionEndpoint> {
    let vp = reg
        .scroll_handle
        .as_ref()
        .map(ScrollHandle::bounds)
        .filter(|b| b.size.height > px(4.0));

    let test_y = if let Some(v) = vp {
        let min_y = f32::from(v.top()) + 1.0;
        let max_y = (f32::from(v.bottom()) - 1.0).max(min_y);
        px(f32::from(raw_pos.y).clamp(min_y, max_y))
    } else {
        raw_pos.y
    };
    let pos = point(raw_pos.x, test_y);

    let mut same_row_best: Option<(usize, f32)> = None;
    let mut above_best: Option<(usize, Pixels, Pixels)> = None; // (idx, bottom, right)
    let mut below_best: Option<(usize, Pixels, Pixels)> = None; // (idx, top, left)

    for (idx, b) in reg.blocks.iter().enumerate() {
        let Some(bounds) = b.bounds.get() else {
            continue;
        };
        if let Some(v) = vp
            && (bounds.bottom() <= v.top() || bounds.top() >= v.bottom())
        {
            continue;
        }

        if pos.y >= bounds.top() && pos.y <= bounds.bottom() {
            let dx = if pos.x < bounds.left() {
                f32::from(bounds.left() - pos.x)
            } else if pos.x > bounds.right() {
                f32::from(pos.x - bounds.right())
            } else {
                0.0
            };
            if same_row_best.is_none_or(|(_, best_dx)| dx < best_dx) {
                same_row_best = Some((idx, dx));
            }
        } else if bounds.bottom() < pos.y {
            let replace = match above_best {
                None => true,
                Some((_, best_bot, best_right)) => {
                    bounds.bottom() > best_bot
                        || (f32::from(bounds.bottom() - best_bot).abs() < 1.0
                            && bounds.right() > best_right)
                }
            };
            if replace {
                above_best = Some((idx, bounds.bottom(), bounds.right()));
            }
        } else if bounds.top() > pos.y {
            let replace = match below_best {
                None => true,
                Some((_, best_top, best_left)) => {
                    bounds.top() < best_top
                        || (f32::from(bounds.top() - best_top).abs() < 1.0
                            && bounds.left() < best_left)
                }
            };
            if replace {
                below_best = Some((idx, bounds.top(), bounds.left()));
            }
        }
    }

    if let Some((idx, _)) = same_row_best {
        let b = &reg.blocks[idx];
        return Some(SelectionEndpoint {
            idx,
            id: b.id.clone(),
            offset: hit_index(&b.layout, &b.text, pos),
        });
    }

    match (above_best, below_best) {
        (Some((a_idx, a_bot, _)), Some((b_idx, b_top, _))) => {
            if (pos.y - a_bot) <= (b_top - pos.y) {
                let b = &reg.blocks[a_idx];
                Some(SelectionEndpoint {
                    idx: a_idx,
                    id: b.id.clone(),
                    offset: b.text.len(),
                })
            } else {
                let b = &reg.blocks[b_idx];
                Some(SelectionEndpoint {
                    idx: b_idx,
                    id: b.id.clone(),
                    offset: 0,
                })
            }
        }
        (Some((a_idx, _, _)), None) => {
            let b = &reg.blocks[a_idx];
            Some(SelectionEndpoint {
                idx: a_idx,
                id: b.id.clone(),
                offset: b.text.len(),
            })
        }
        (None, Some((b_idx, _, _))) => {
            let b = &reg.blocks[b_idx];
            Some(SelectionEndpoint {
                idx: b_idx,
                id: b.id.clone(),
                offset: 0,
            })
        }
        (None, None) => None,
    }
}

fn active_range_for_block(
    scope: &str,
    block_idx: usize,
    id: &str,
    text: &str,
) -> Option<Range<usize>> {
    STORE.with(|cell| {
        let store = cell.borrow();
        let state = store.active.as_ref()?;
        if state.scope != scope {
            return None;
        }
        let (lo, hi) = ordered_endpoints(&state.anchor, &state.cursor);
        if lo.id == hi.id {
            if lo.id != id {
                return None;
            }
            let s = text.floor_char_boundary(lo.offset.min(text.len()));
            let e = text.floor_char_boundary(hi.offset.min(text.len()));
            return (s < e).then_some(s..e);
        }
        if block_idx < lo.idx || block_idx > hi.idx {
            return None;
        }
        let raw_s = if block_idx == lo.idx { lo.offset } else { 0 };
        let raw_e = if block_idx == hi.idx {
            hi.offset
        } else {
            text.len()
        };
        let s = text.floor_char_boundary(raw_s.min(text.len()));
        let e = text.floor_char_boundary(raw_e.min(text.len()));
        (s < e).then_some(s..e)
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

#[cfg(feature = "devtools")]
pub fn selectable_text(id: impl Into<String>, text: impl Into<String>) -> Stateful<gpui::Div> {
    selectable_styled_text_with_format(id, text, Vec::new(), BlockFormat::default())
}

pub fn selectable_styled_text_with_format(
    id: impl Into<String>,
    text: impl Into<String>,
    base_highlights: Vec<(Range<usize>, HighlightStyle)>,
    format: BlockFormat,
) -> Stateful<gpui::Div> {
    let id = id.into();
    let text = text.into();

    let (scope, block_idx, is_standalone) = STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        if let Some(sc) = store.current_scope.clone() {
            let idx = store.scopes.entry(sc.clone()).or_default().blocks.len();
            (sc, idx, false)
        } else {
            let sc = format!("__single:{id}");
            let reg = store.scopes.entry(sc.clone()).or_default();
            reg.blocks.clear();
            reg.id_to_idx.clear();
            reg.scroll_handle = None;
            (sc, 0, true)
        }
    });

    let sel_range = active_range_for_block(&scope, block_idx, &id, &text);
    let highlights = match sel_range {
        Some(sel) => {
            let mut sel_color = Theme::accent_blue();
            sel_color.a = if Theme::dark() { 0.30 } else { 0.18 };
            merge_selection_highlights(
                base_highlights,
                sel,
                HighlightStyle {
                    background_color: Some(sel_color.into()),
                    ..Default::default()
                },
            )
        }
        None => base_highlights,
    };

    let styled = if highlights.is_empty() {
        StyledText::new(text.clone())
    } else {
        StyledText::new(text.clone()).with_highlights(highlights)
    };
    let layout = styled.layout().clone();
    let bounds_cell: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));

    STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let group_id = store.current_group.clone();
        let reg = store.scopes.entry(scope.clone()).or_default();
        reg.id_to_idx.insert(id.clone(), block_idx);
        reg.blocks.push(BlockEntry {
            id: id.clone(),
            group_id,
            text: text.clone(),
            sep_before: format.sep_before,
            copy_prefix: format.copy_prefix,
            layout,
            bounds: bounds_cell.clone(),
        });
    });

    let bounds_prepaint = bounds_cell;
    let scope_down = scope.clone();

    let mut el = div()
        .on_children_prepainted(move |children_bounds, _window, _cx| {
            bounds_prepaint.set(children_bounds.first().copied());
        })
        .id(ElementId::Name(SharedString::from(id)))
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            if handle_mouse_down_in_scope(&scope_down, Some(block_idx), e, window, cx) {
                window.refresh();
            }
        });

    // For standalone (unscoped) elements, keep local drag/up listeners active
    if is_standalone {
        let scope_move = scope.clone();
        let scope_up = scope;
        el = el
            .on_mouse_move(move |e: &MouseMoveEvent, window, _cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if update_drag_in_scope(&scope_move, e.position) {
                    window.refresh();
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, _| {
                stop_dragging_in_scope(&scope_up);
            });
    }

    el.child(styled)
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
        assert_eq!(merged[2].1.font_weight, None);
    }

    fn dummy_block(id: &str, group: Option<&str>, text: &str, sep: &'static str, prefix: &str) -> BlockEntry {
        BlockEntry {
            id: id.into(),
            group_id: group.map(str::to_string),
            text: text.into(),
            sep_before: sep,
            copy_prefix: prefix.into(),
            layout: StyledText::new(text.to_string()).layout().clone(),
            bounds: Rc::new(Cell::new(None)),
        }
    }

    #[test]
    fn assembles_cross_block_list_and_table_text_cleanly() {
        let blocks = vec![
            dummy_block("h1", Some("m1"), "业务域清单", "\n\n", ""),
            dummy_block("li1", Some("m1"), "domain:quant — 量化域", "\n", "• "),
            dummy_block("li2", Some("m1"), "domain:agent — 智能体域", "\n", "• "),
            dummy_block("th0", Some("m1"), "模块", "\n\n", ""),
            dummy_block("th1", Some("m1"), "链路数", "\t", ""),
            dummy_block("td0", Some("m1"), "auth", "\n", ""),
            dummy_block("td1", Some("m1"), "53", "\t", ""),
        ];

        // 1. Single-block partial copy omits list prefix
        let single = assemble_selected_text(
            &blocks,
            &SelectionEndpoint { idx: 1, id: "li1".into(), offset: 0 },
            &SelectionEndpoint { idx: 1, id: "li1".into(), offset: 12 },
        )
        .unwrap();
        assert_eq!(single, "domain:quant");

        // 2. Multi-block copy preserves headings, list bullets, and TSV table layout
        let full = assemble_selected_text(
            &blocks,
            &SelectionEndpoint { idx: 0, id: "h1".into(), offset: 0 },
            &SelectionEndpoint { idx: 6, id: "td1".into(), offset: 2 },
        )
        .unwrap();
        assert_eq!(
            full,
            "业务域清单\n• domain:quant — 量化域\n• domain:agent — 智能体域\n\n模块\t链路数\nauth\t53"
        );
    }

    #[test]
    fn progressive_ctrl_a_expands_block_then_message_then_conversation() {
        STORE.with(|cell| {
            let mut store = cell.borrow_mut();
            store.scopes.clear();
            let mut reg = ScopeRegistry::default();
            reg.blocks.push(dummy_block("u0", Some("msg-0"), "请分析业务域", "\n\n", ""));
            reg.blocks.push(dummy_block("a1", Some("msg-1"), "结论如下", "\n\n", ""));
            reg.blocks.push(dummy_block("a2", Some("msg-1"), "第一条结论", "\n", "• "));
            for (i, b) in reg.blocks.iter().enumerate() {
                reg.id_to_idx.insert(b.id.clone(), i);
            }
            store.scopes.insert("agent-chat".into(), reg);
            store.active = Some(SelectionState {
                scope: "agent-chat".into(),
                anchor: SelectionEndpoint { idx: 1, id: "a1".into(), offset: 0 },
                cursor: SelectionEndpoint { idx: 1, id: "a1".into(), offset: 6 },
                dragging: false,
            });
        });

        // 1st Ctrl+A -> full current block ("结论如下")
        assert!(expand_select_all());
        assert_eq!(selected_text().as_deref(), Some("结论如下"));

        // 2nd Ctrl+A -> full current message ("msg-1": "结论如下\n• 第一条结论")
        assert!(expand_select_all());
        assert_eq!(selected_text().as_deref(), Some("结论如下\n• 第一条结论"));

        // 3rd Ctrl+A -> full conversation ("msg-0" + "msg-1")
        assert!(expand_select_all());
        assert_eq!(
            selected_text().as_deref(),
            Some("请分析业务域\n\n结论如下\n• 第一条结论")
        );
        clear();
    }
}
