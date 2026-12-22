//! Floating model / effort / speed and permission popovers for the Agent dock.
use super::*;

impl CodialApp {
    pub(super) fn render_model_popover(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let opts = a.effective_config_options();

        let find_opt = |preds: &[&str]| -> Option<&Value> {
            opts.iter().find(|o| {
                let id = field(o, "id").to_ascii_lowercase();
                let cat = field(o, "category").to_ascii_lowercase();
                let name = field(o, "name").to_ascii_lowercase();
                preds
                    .iter()
                    .any(|p| id.contains(p) || cat.contains(p) || name.contains(p))
            })
        };
        fn flatten_opts(opt: &Value) -> Vec<&Value> {
            rows(opt, "options")
                .iter()
                .flat_map(|o| {
                    if o["options"].is_array() {
                        rows(o, "options")
                    } else {
                        std::slice::from_ref(o)
                    }
                })
                .collect()
        }

        let model_opt = find_opt(&["model", "模型"]);
        let effort_opt = find_opt(&["effort", "reason", "think", "思考"]);
        let speed_opt = find_opt(&["speed", "fast", "速度"]);

        let mut main_panel = div()
            .w(px(230.0))
            .max_h(px(280.0))
            .id("model-popover-main")
            .overflow_y_scroll()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .p(px(6.0))
            .rounded(px(8.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .px(px(6.0))
                    .py(px(3.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_muted())
                    .child("Model"),
            );

        if opts.is_empty() && a.sid().is_none() {
            let mut start = a.scope.clone();
            start["agentId"] = json!(a.agent);
            start["chatId"] = json!(a.chat_id);
            main_panel = main_panel.child(
                div()
                    .p(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(caption(if a.loading {
                        "正在读取模型参数…"
                    } else if a.agent.is_empty() {
                        "请先选择已登录的 Agent"
                    } else {
                        "暂无本地模型缓存，发送消息后自动记录，或手动读取"
                    }))
                    .when(!a.agent.is_empty() && !a.loading, |d| {
                        d.child(button(
                            "prepare-model-session",
                            "读取可选模型",
                            true,
                            cx,
                            move |s, _| {
                                s.agent_request(
                                    Request::Prepare,
                                    "POST",
                                    "sessions".into(),
                                    start.clone(),
                                )
                            },
                        ))
                    }),
            );
            return div().flex().items_end().gap(px(6.0)).child(main_panel);
        }

        let has_effort = effort_opt.is_some();

        if let Some(mopt) = model_opt {
            let mkey = field(mopt, "id").to_owned();
            let cur_model = field(mopt, "currentValue");
            let cur_effort_name = effort_opt
                .and_then(|eo| {
                    let cv = field(eo, "currentValue");
                    flatten_opts(eo)
                        .into_iter()
                        .find(|o| field(o, "value") == cv)
                        .map(|o| field(o, "name"))
                })
                .unwrap_or_default();

            for (mi, item) in flatten_opts(mopt).into_iter().enumerate() {
                let val = field(item, "value").to_owned();
                let label = field(item, "name").to_owned();
                let selected = cur_model == val;
                let hovered_active = a.active_model_hover.as_deref() == Some(val.as_str());
                let val_for_hover = val.clone();
                let val_for_click = val.clone();
                let key_for_click = mkey.clone();

                main_panel = main_panel.child(
                    div()
                        .id(("model-opt", mi))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(if hovered_active || selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_popover()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_hover(cx.listener(move |s, hovered: &bool, _, cx| {
                            if *hovered
                                && s.agent.active_model_hover.as_deref()
                                    != Some(val_for_hover.as_str())
                            {
                                s.agent.active_model_hover = Some(val_for_hover.clone());
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.agent.active_model_hover = Some(val_for_click.clone());
                            s.apply_config_choice(key_for_click.clone(), val_for_click.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .font_weight(if selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(label)),
                                )
                                .when(selected && !cur_effort_name.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(Theme::text_muted())
                                            .child(SharedString::from(cur_effort_name.to_owned())),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(if selected {
                                    Theme::accent_blue()
                                } else {
                                    Theme::text_muted()
                                })
                                .child(if selected {
                                    "✓"
                                } else if has_effort {
                                    "›"
                                } else {
                                    ""
                                }),
                        ),
                );
            }
        } else if opts.is_empty() {
            main_panel = main_panel.child(
                div()
                    .p(px(8.0))
                    .text_size(px(11.0))
                    .text_color(Theme::text_muted())
                    .child("当前 Agent 未提供可切换的模型参数"),
            );
        }

        // Speed selector rendered as a separate container below the model list card
        // (only shown when the active Agent actually exposes a speed option).
        let mut left_col = div().flex().flex_col().gap(px(6.0)).child(main_panel);
        if let Some(sopt) = speed_opt {
            let skey = field(sopt, "id").to_owned();
            let cur = field(sopt, "currentValue");
            let mut speed_row = div().flex().items_center().gap(px(4.0)).flex_wrap();
            for (si, item) in flatten_opts(sopt).into_iter().enumerate() {
                let val = field(item, "value").to_owned();
                let label = field(item, "name").to_owned();
                let selected = cur == val;
                let key_c = skey.clone();
                let val_c = val.clone();
                speed_row = speed_row.child(
                    div()
                        .id(("speed-opt", si))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .bg(if selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_panel_header()
                        })
                        .border_1()
                        .border_color(if selected {
                            Theme::border_active()
                        } else {
                            Theme::border()
                        })
                        .text_color(if selected {
                            Theme::accent_blue()
                        } else {
                            Theme::text_secondary()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.apply_config_choice(key_c.clone(), val_c.clone());
                            cx.notify();
                        }))
                        .child(SharedString::from(label)),
                );
            }
            let speed_panel = div()
                .w(px(236.0))
                .p(px(8.0))
                .rounded(px(8.0))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_muted())
                        .child("Speed"),
                )
                .child(speed_row);
            left_col = left_col.child(speed_panel);
        }

        // Secondary Thinking effort panel appears beside left_col ONLY when hovering a model.
        let mut wrapper = div().flex().items_end().gap(px(6.0)).child(left_col);
        if let Some(eopt) = effort_opt
            && a.active_model_hover.is_some()
        {
            let mut sub = div()
                .w(px(138.0))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .flex()
                .flex_col()
                .gap(px(3.0));

            let ekey = field(eopt, "id").to_owned();
            let cur = field(eopt, "currentValue");
            sub = sub.child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_muted())
                    .child("Thinking effort"),
            );
            for (ei, item) in flatten_opts(eopt).into_iter().enumerate() {
                let val = field(item, "value").to_owned();
                let label = field(item, "name").to_owned();
                let selected = cur == val;
                let key_c = ekey.clone();
                let val_c = val.clone();
                sub = sub.child(
                    div()
                        .id(("effort-opt", ei))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_popover()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.apply_config_choice(key_c.clone(), val_c.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_primary())
                                .child(SharedString::from(label)),
                        )
                        .when(selected, |d| {
                            d.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Theme::accent_blue())
                                    .child("✓"),
                            )
                        }),
                );
            }
            wrapper = wrapper.child(sub);
        }
        wrapper
    }

    pub(super) fn render_permission_popover(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let current = a.effective_permission_mode();

        let mut pop = div()
            .w(px(276.0))
            .p(px(8.0))
            .rounded(px(8.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_muted())
                    .child("Local Permissions"),
            );

        for (id, title, desc, glyph) in [
            (
                "review",
                "Request Review",
                "敏感或受限操作前询问确认",
                "🔒",
            ),
            ("auto", "Auto", "只读自动放行，写入与命令前询问", "🛡"),
            ("turbo", "Turbo", "无限制自动执行全部命令", "⚡"),
        ] {
            let selected = current == id;
            pop = pop.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "perm-mode-{id}"
                    ))))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(if selected {
                        Theme::bg_selected()
                    } else {
                        Theme::bg_popover()
                    })
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.agent.perm_menu_open = false;
                        s.change_mode(id);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(8.0))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(if selected {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(glyph),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::text_primary())
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(Theme::text_muted())
                                            .child(desc),
                                    ),
                            ),
                    )
                    .when(selected, |d| {
                        d.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(Theme::accent_blue())
                                .child("✓"),
                        )
                    }),
            );
        }
        pop
    }
}
