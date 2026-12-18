use crate::api::types::UnitDetail;
use crate::theme::Theme;
use gpui::{
    InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, px,
};

pub fn render_inspector_body(
    selected_id: Option<&str>,
    detail: Option<&UnitDetail>,
) -> impl IntoElement {
    let mut container = div()
        .id("inspector-scroll")
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .size_full()
        .p(px(12.0))
        .gap(px(10.0))
        .bg(Theme::bg_panel())
        .text_color(Theme::text_primary());

    let Some(detail) = detail else {
        let hint = match selected_id {
            Some(id) => format!("正在加载节点详情: {id}"),
            None => "在工程目录或画布中选择一个类/接口以查看详情".to_string(),
        };
        return container.child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child(hint),
        );
    };

    if let Some(unit) = &detail.unit {
        let layer = unit.tree_category();
        let layer_color = Theme::layer_color(layer);
        let layer_label = Theme::layer_label(layer);

        container = container
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_card_header())
                            .text_size(px(11.0))
                            .text_color(layer_color)
                            .child(layer_label),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(SharedString::from(unit.display_name().to_string())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(Theme::bg_card())
                    .border_1()
                    .border_color(Theme::border())
                    .text_size(px(11.0))
                    .child(
                        div()
                            .text_color(Theme::text_secondary())
                            .child(format!("ID: {}", unit.id)),
                    )
                    .child(
                        div()
                            .text_color(Theme::text_muted())
                            .child(format!("文件: {}", unit.file)),
                    )
                    .child(
                        div()
                            .text_color(Theme::text_muted())
                            .child(format!("技术栈: {} · 类型: {}", unit.stack, unit.kind)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .text_size(px(11.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_card())
                            .text_color(Theme::accent_cyan())
                            .child(format!("上游引用: {}", detail.upstream.len())),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_card())
                            .text_color(Theme::accent_green())
                            .child(format!("下游依赖: {}", detail.downstream.len())),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_card())
                            .text_color(Theme::accent_blue())
                            .child(format!("方法数: {}", unit.methods.len())),
                    ),
            );

        if !unit.methods.is_empty() {
            let mut methods_box = div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(Theme::bg_card())
                .border_1()
                .border_color(Theme::border())
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_secondary())
                        .mb(px(4.0))
                        .child("方法清单"),
                );

            for m in &unit.methods {
                methods_box = methods_box.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(11.0))
                        .text_color(if m.helper {
                            Theme::text_muted()
                        } else {
                            Theme::text_primary()
                        })
                        .child(div().text_color(Theme::accent_green()).child("ƒ"))
                        .child(format!("{}()", m.method_key())),
                );
            }
            container = container.child(methods_box);
        }
    }

    container
}
