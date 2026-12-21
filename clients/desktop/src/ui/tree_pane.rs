use crate::{domain::project_tree::TreeInterfaceRef, theme::Theme};
use gpui::{
    AnyView, App, AppContext, Context, Div, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, Render, Rgba, SharedString, Styled, Window, canvas, div, point, px,
};

struct LabelTooltip(SharedString);

impl Render for LabelTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .max_w(px(360.0))
            .rounded(px(5.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .shadow_md()
            .text_size(px(11.5))
            .text_color(Theme::text_primary())
            .child(self.0.clone())
    }
}

/// Reusable hover tooltip showing the full text for truncated tree/catalog rows.
pub(super) fn tooltip(
    label: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = label.into();
    move |_window, cx| cx.new(|_| LabelTooltip(text.clone())).into()
}

const LEFT: f32 = 8.;
const STEP: f32 = 16.;
const SLOT: f32 = 14.;
const GAP: f32 = 4.;

fn indent(depth: usize) -> f32 {
    LEFT + depth as f32 * STEP
}
pub(super) fn label_left(depth: usize) -> f32 {
    indent(depth) + SLOT + GAP
}

/// Each depth shares a leading slot for either a disclosure or a leaf icon.
/// Guide lines run through the centers of the ancestor slots.
pub(super) fn row(depth: usize) -> Div {
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(if depth == 0 { 24. } else { 22. }))
        .flex()
        .items_center()
        .pl(px(indent(depth)))
        .pr(px(8.))
        .gap(px(GAP))
        .text_size(px(12.))
        .hover(|s| s.bg(Theme::bg_hover()))
        .children((0..depth).map(|ancestor| {
            div()
                .absolute()
                .left(px(indent(ancestor) + SLOT / 2. - 0.5))
                .top_0()
                .bottom_0()
                .w(px(1.))
                .bg(Theme::border())
                .opacity(0.45)
        }))
}

fn slot() -> Div {
    div()
        .w(px(SLOT))
        .h(px(SLOT))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
}
pub(super) fn icon(label: &'static str, color: Rgba) -> Div {
    slot().text_size(px(11.)).text_color(color).child(label)
}
pub(super) fn chevron(open: bool, color: Rgba) -> Div {
    slot().child(
        canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let mut path = PathBuilder::stroke(px(1.45));
                let pos = |x, y| b.origin + point(px(x), px(y));
                if open {
                    path.move_to(pos(3., 5.));
                    path.line_to(pos(7., 9.));
                    path.line_to(pos(11., 5.));
                } else {
                    path.move_to(pos(5., 3.));
                    path.line_to(pos(9., 7.));
                    path.line_to(pos(5., 11.));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color)
                }
            },
        )
        .size_full(),
    )
}

/// Active interface navigation popover state shown in the project tree pane.
#[derive(Debug, Clone)]
pub struct InterfacePopoverState {
    pub owner_unit_id: String,
    pub interfaces: Vec<TreeInterfaceRef>,
    pub active_index: usize,
}

impl InterfacePopoverState {
    pub fn active(&self) -> Option<&TreeInterfaceRef> {
        self.interfaces.get(self.active_index)
    }
}
