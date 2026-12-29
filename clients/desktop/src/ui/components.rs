pub(crate) use crate::foundation::icons::IconName as Icon;
use gpui::{
    Div, ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Svg, div, px, svg,
};

use crate::theme::icon_size;

pub(crate) fn glyph(name: Icon, color: Rgba) -> Svg {
    let size = match name {
        Icon::Send => icon_size::PRIMARY,
        Icon::ZoomIn
        | Icon::ZoomOut
        | Icon::FitView
        | Icon::Vertical
        | Icon::Horizontal
        | Icon::Mobile
        | Icon::Desktop
        | Icon::Sun
        | Icon::Moon
        | Icon::LeftOpen
        | Icon::LeftClose
        | Icon::RightOpen
        | Icon::RightClose
        | Icon::History
        | Icon::Stop
        | Icon::Copy
        | Icon::CopyPath
        | Icon::Refresh => icon_size::TOOLBAR,
        _ => icon_size::INLINE,
    };
    svg()
        .path(name.path())
        .size(px(size))
        .flex_none()
        .text_color(color)
}

pub(crate) fn icon(name: Icon) -> Svg {
    // GPUI's SVG painter requires an explicit tint, even inside a colored Div.
    glyph(name, crate::theme::Theme::text_secondary())
}

pub(crate) fn labeled(name: Icon, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(icon(name))
        .child(text.into())
}

pub(crate) enum UiAction {
    CopyPath,
    CopySource,
    CopyId,
    Rename,
    Back,
    Refresh,
}
impl UiAction {
    fn details(self) -> (Icon, String) {
        match self {
            Self::CopyPath => (Icon::CopyPath, crate::tr!("code-copy-path")),
            Self::CopySource => (Icon::Copy, crate::tr!("code-copy-source")),
            Self::CopyId => (Icon::Copy, crate::tr!("agent-copy-id")),
            Self::Rename => (Icon::Edit, crate::tr!("agent-rename")),
            Self::Back => (Icon::Back, crate::tr!("common-back")),
            Self::Refresh => (Icon::Refresh, crate::tr!("common-refresh")),
        }
    }
}

pub(crate) fn icon_button(button: gpui::Stateful<Div>, action: UiAction) -> gpui::Stateful<Div> {
    let (name, label) = action.details();
    button
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(icon_size::BUTTON))
        .min_h(px(icon_size::BUTTON))
        .tooltip(super::tree_pane::tooltip(label))
        .child(icon(name))
}

pub(crate) enum ButtonContent {
    Text(SharedString),
    Labeled(Icon, SharedString),
    Action(UiAction),
}

impl From<UiAction> for ButtonContent {
    fn from(action: UiAction) -> Self {
        Self::Action(action)
    }
}
impl From<String> for ButtonContent {
    fn from(text: String) -> Self {
        Self::Text(text.into())
    }
}
impl From<&'static str> for ButtonContent {
    fn from(text: &'static str) -> Self {
        Self::Text(text.into())
    }
}
impl From<SharedString> for ButtonContent {
    fn from(text: SharedString) -> Self {
        Self::Text(text)
    }
}
impl<T: Into<SharedString>> From<(Icon, T)> for ButtonContent {
    fn from((name, text): (Icon, T)) -> Self {
        Self::Labeled(name, text.into())
    }
}

impl ButtonContent {
    pub(crate) fn render(self, button: gpui::Stateful<Div>) -> gpui::Stateful<Div> {
        match self {
            Self::Text(text) => button.child(text),
            Self::Labeled(name, text) => button.child(labeled(name, text)),
            Self::Action(action) => icon_button(button, action),
        }
    }
}
