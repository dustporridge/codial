use crate::ui::components::{Icon, icon, labeled};
use crate::{api::netlog, theme::Theme, ui::selectable::selectable_text};
use gpui::{
    App, Context, DivInspectorState, ElementId, FontWeight, Inspector, InspectorElementId,
    InteractiveElement, IntoElement, KeyBinding, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, actions, div, prelude::FluentBuilder, px,
};
use std::cell::{Cell, RefCell};
use std::time::Instant;

actions!(codial_devtools, [ToggleDevTools, DevToolsF12]);

thread_local! {
    /// 0 = Elements (GPUI layout inspector), 1 = Network (HTTP & ACP request log)
    static ACTIVE_TAB: Cell<usize> = const { Cell::new(0) };
    static SELECTED_SEQ: RefCell<Option<u64>> = const { RefCell::new(None) };
    static INSPECTOR_OPEN: Cell<bool> = const { Cell::new(false) };
    static PENDING_START_PICK: Cell<bool> = const { Cell::new(false) };
    static LAST_F12: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

pub fn toggle(window: &mut Window, cx: &mut App) {
    let next = !INSPECTOR_OPEN.get();
    INSPECTOR_OPEN.set(next);
    PENDING_START_PICK.set(false);
    window.toggle_inspector(cx);
}

pub fn handle_f12(window: &mut Window, cx: &mut App) {
    let outcome = LAST_F12.with(|cell| {
        let now = Instant::now();
        let mut guard = cell.borrow_mut();
        if let Some(prev) = *guard {
            let elapsed = now.duration_since(prev).as_millis();
            if elapsed < 30 {
                // Ignore duplicate bubble within the same keystroke dispatch.
                return 0u8;
            }
            if elapsed <= 450 {
                *guard = None;
                return 2u8;
            }
        }
        *guard = Some(now);
        1u8
    });

    match outcome {
        0 => {}
        2 => {
            toggle(window, cx);
        }
        _ => {
            if INSPECTOR_OPEN.get() {
                ACTIVE_TAB.set(0);
                if !window.is_inspector_picking(cx) {
                    PENDING_START_PICK.set(true);
                }
                window.refresh();
            }
        }
    }
}

pub fn install(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("f12", DevToolsF12, None)]);

    cx.register_inspector_element::<DivInspectorState, _, _>(|_window, _cx| {
        |_id: InspectorElementId,
         state: &DivInspectorState,
         _window: &mut Window,
         _cx: &mut App| {
            let b = state.bounds;
            let c = state.content_size;
            let x: f32 = b.origin.x.into();
            let y: f32 = b.origin.y.into();
            let w: f32 = b.size.width.into();
            let h: f32 = b.size.height.into();
            let cw: f32 = c.width.into();
            let ch: f32 = c.height.into();
            let bounds_text = format!(
                "origin: ({x:.1}, {y:.1})\nsize: {w:.1} × {h:.1} px\ncontent: {cw:.1} × {ch:.1} px"
            );
            let style_debug = format!("{:#?}", state.base_style);

            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(Theme::bg_card())
                        .border_1()
                        .border_color(Theme::border())
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::accent_blue())
                                .child("几何尺寸 (Bounds)"),
                        )
                        .child(
                            selectable_text("devtools-bounds-text", bounds_text)
                                .text_size(px(11.0))
                                .line_height(px(16.0))
                                .text_color(Theme::text_primary()),
                        ),
                )
                .child(
                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(Theme::bg_card())
                        .border_1()
                        .border_color(Theme::border())
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::accent_blue())
                                .child("样式属性 (StyleRefinement)"),
                        )
                        .child(
                            selectable_text("devtools-style-text", style_debug)
                                .text_size(px(10.0))
                                .line_height(px(15.0))
                                .text_color(Theme::text_secondary()),
                        ),
                )
        }
    });

    cx.set_inspector_renderer(Box::new(render_devtools));
}

fn render_devtools(
    inspector: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) -> gpui::AnyElement {
    INSPECTOR_OPEN.set(true);
    if PENDING_START_PICK.replace(false) && !inspector.is_picking() {
        inspector.start_picking();
    }

    let tab = ACTIVE_TAB.get();
    let is_picking = inspector.is_picking();
    let active_id_raw = inspector.active_element_id().map(|id| format!("{id:?}"));
    let active_id_text = active_id_raw.unwrap_or_else(|| {
        "尚未选中元素（单击 F12 或点「拾取元素」并在界面上点选，拖选文本后 Ctrl+C 复制）"
            .to_string()
    });

    let mut header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(6.0))
        .bg(Theme::bg_panel_header())
        .border_b_1()
        .border_color(Theme::border())
        .flex_none();

    let tab_btn = |idx: usize, label: &'static str| {
        let active = tab == idx;
        div()
            .id(ElementId::Name(SharedString::from(format!(
                "devtools-tab-{idx}"
            ))))
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .bg(if active {
                Theme::bg_selected()
            } else {
                Theme::bg_card()
            })
            .border_1()
            .border_color(if active {
                Theme::border_active()
            } else {
                Theme::border()
            })
            .text_size(px(11.0))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(if active {
                Theme::accent_blue()
            } else {
                Theme::text_secondary()
            })
            .hover(|s| s.bg(Theme::bg_hover()))
            .on_click(cx.listener(move |_, _, window, cx| {
                ACTIVE_TAB.set(idx);
                window.refresh();
                cx.notify();
            }))
            .child(label)
    };

    header = header
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(tab_btn(0, "布局检查"))
                .child(tab_btn(1, "网络请求")),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .when(tab == 0, |d| {
                    d.child(
                        div()
                            .id("devtools-pick-btn")
                            .px(px(7.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .bg(if is_picking {
                                Theme::accent_blue()
                            } else {
                                Theme::bg_card()
                            })
                            .border_1()
                            .border_color(Theme::border())
                            .text_size(px(11.0))
                            .text_color(if is_picking {
                                Theme::primary_fg()
                            } else {
                                Theme::text_primary()
                            })
                            .on_click(cx.listener(|ins, _, window, cx| {
                                ins.start_picking();
                                window.refresh();
                                cx.notify();
                            }))
                            .child(labeled(
                                Icon::Locate,
                                if is_picking {
                                    "拾取中…(点选锁定)"
                                } else {
                                    "拾取 (F12)"
                                },
                            )),
                    )
                })
                .when(tab == 1, |d| {
                    d.child(
                        div()
                            .id("devtools-clear-net")
                            .px(px(7.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .bg(Theme::bg_card())
                            .border_1()
                            .border_color(Theme::border())
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|_, _, window, cx| {
                                netlog::clear();
                                SELECTED_SEQ.with(|s| *s.borrow_mut() = None);
                                window.refresh();
                                cx.notify();
                            }))
                            .child("清空"),
                    )
                })
                .child(
                    div()
                        .id("devtools-close-btn")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(Theme::text_muted())
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .on_click(cx.listener(|_, _, window, cx| {
                            toggle(window, cx);
                        }))
                        .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-close")))
                        .child(icon(Icon::Close)),
                ),
        );

    let body = if tab == 0 {
        let states = inspector.render_inspector_states(window, cx);
        let mut col = div()
            .id("devtools-elements-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .p(px(7.0))
                    .rounded(px(5.0))
                    .bg(Theme::bg_card())
                    .border_1()
                    .border_color(Theme::border())
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::accent_blue())
                            .child("元素标识 (ElementId)"),
                    )
                    .child(
                        selectable_text("devtools-element-id-text", active_id_text)
                            .text_size(px(10.5))
                            .line_height(px(15.0))
                            .text_color(Theme::text_secondary()),
                    ),
            );
        for el in states {
            col = col.child(el);
        }
        col
    } else {
        let entries = netlog::snapshot();
        let selected_seq = SELECTED_SEQ.with(|s| *s.borrow());
        let mut col = div()
            .id("devtools-network-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap(px(4.0));

        if entries.is_empty() {
            col = col.child(
                div()
                    .p(px(12.0))
                    .text_size(px(11.5))
                    .text_color(Theme::text_muted())
                    .child("暂无请求记录，操作界面或发送 Agent 消息后将实时显示 HTTP / ACP 请求。"),
            );
        } else {
            for entry in entries {
                let seq = entry.seq;
                let expanded = selected_seq == Some(seq);
                let status_str = entry
                    .status
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "ERR".to_string());
                let status_color = if entry.ok {
                    Theme::accent_green()
                } else {
                    Theme::accent_red()
                };
                let method_color = match entry.method.as_str() {
                    "POST" => Theme::accent_blue(),
                    "DELETE" => Theme::accent_red(),
                    _ => Theme::accent_purple(),
                };
                let mut item = div()
                    .id(("net-item", seq as usize))
                    .p(px(7.0))
                    .rounded(px(5.0))
                    .bg(if expanded {
                        Theme::bg_selected()
                    } else {
                        Theme::bg_card()
                    })
                    .border_1()
                    .border_color(if expanded {
                        Theme::border_active()
                    } else {
                        Theme::border()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        SELECTED_SEQ.with(|s| {
                            let mut cur = s.borrow_mut();
                            *cur = if *cur == Some(seq) { None } else { Some(seq) };
                        });
                        window.refresh();
                        cx.notify();
                    }))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(method_color)
                                            .child(SharedString::from(entry.method.clone())),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_primary())
                                            .child(SharedString::from(entry.path.clone())),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(status_color)
                                            .child(SharedString::from(status_str)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(Theme::text_muted())
                                            .child(format!("{}ms", entry.duration_ms)),
                                    ),
                            ),
                    );

                if expanded {
                    let mut detail = div()
                        .pt(px(4.0))
                        .border_t_1()
                        .border_color(Theme::border())
                        .flex()
                        .flex_col()
                        .gap(px(4.0));
                    if let Some(req_body) = &entry.req_body {
                        detail = detail.child(
                            selectable_text(
                                format!("net-req-{seq}"),
                                format!("Request: {req_body}"),
                            )
                            .text_size(px(10.0))
                            .line_height(px(15.0))
                            .text_color(Theme::text_muted()),
                        );
                    }
                    detail = detail.child(
                        selectable_text(
                            format!("net-resp-{seq}"),
                            format!("Response: {}", entry.resp_preview),
                        )
                        .text_size(px(10.0))
                        .line_height(px(15.0))
                        .text_color(Theme::text_secondary()),
                    );
                    item = item.child(detail);
                }
                col = col.child(item);
            }
        }
        col
    };

    div()
        .w(px(380.0))
        .h_full()
        .flex()
        .flex_col()
        .bg(Theme::bg_panel())
        .border_l_1()
        .border_color(Theme::border_strong())
        .text_color(Theme::text_primary())
        .on_action(cx.listener(|_, _: &ToggleDevTools, window, cx| {
            cx.stop_propagation();
            toggle(window, cx);
        }))
        .on_action(cx.listener(|_, _: &DevToolsF12, window, cx| {
            cx.stop_propagation();
            handle_f12(window, cx);
        }))
        .child(header)
        .child(body)
        .into_any_element()
}
