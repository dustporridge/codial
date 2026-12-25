mod api;
mod domain;
mod i18n;
mod layout;
mod theme;
mod ui;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use ui::app::CodialApp;

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        ui::devtools::install(cx);
        ui::selectable::install(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let mut initial = size(px(1440.), px(900.));
        if let Some(display) = cx.primary_display() {
            let area = display.visible_bounds().size;
            initial.width = initial.width.min(area.width * 0.96);
            initial.height = initial.height.min(area.height * 0.92);
        }
        let bounds = Bounds::centered(None, initial, cx);
        let options = WindowOptions {
            titlebar: Some(gpui::TitlebarOptions {
                title: Some(tr!("app-title").into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };

        cx.spawn(async move |cx| {
            cx.open_window(options, |_window, cx| cx.new(CodialApp::new))
                .await
                .expect("failed to open Codial GPUI window");
        })
        .detach();
        cx.activate(true);
    });
}
