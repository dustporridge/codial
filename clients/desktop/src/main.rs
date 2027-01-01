#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod domain;
mod foundation;
use foundation::{i18n, theme};
mod layout;
mod ui;

use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use ui::app::CodialApp;

struct ManagedServerGuard;

impl Drop for ManagedServerGuard {
    fn drop(&mut self) {
        api::shutdown_managed_server();
    }
}

fn main() {
    let _server_guard = ManagedServerGuard;
    api::ensure_local_server_running();

    gpui_platform::application()
        .with_assets(foundation::icons::Assets)
        .run(|cx: &mut App| {
            #[cfg(feature = "devtools")]
            ui::devtools::install(cx);
            ui::selectable::install(cx);
            ui::terminal::install(cx);
            cx.on_app_quit(|_cx| {
                api::shutdown_managed_server();
                async {}
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    api::shutdown_managed_server();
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
