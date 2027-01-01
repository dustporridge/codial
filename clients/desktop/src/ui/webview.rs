use gpui::{Bounds, Pixels, Window};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc::Sender,
};
use wry::{
    Rect, WebContext, WebView, WebViewBuilder,
    dpi::{LogicalPosition, LogicalSize},
};

/// Re-entrancy guard around synchronous Win32/WebView2 calls (especially `build_as_child`,
/// which pumps a nested Win32 message loop while GPUI's `window.draw` still holds a mutable
/// borrow of `App`). Background UI timers check `is_webview_busy()` to avoid re-entering
/// `WeakEntity::update` and panicking with `RefCell already borrowed`.
static WEBVIEW_BUSY_DEPTH: AtomicUsize = AtomicUsize::new(0);

struct WebViewBusyGuard;
impl WebViewBusyGuard {
    fn enter() -> Self {
        WEBVIEW_BUSY_DEPTH.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for WebViewBusyGuard {
    fn drop(&mut self) {
        WEBVIEW_BUSY_DEPTH.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn is_webview_busy() -> bool {
    WEBVIEW_BUSY_DEPTH.load(Ordering::SeqCst) > 0
}

/// Native child WebView host (Edge WebView2 on Windows, WKWebView on macOS)
/// embedded directly inside Codial's Design Pane main stage.
pub struct DesignWebView {
    context: Option<WebContext>,
    webview: Option<WebView>,
    current_url: String,
    visible: bool,
    last_bounds: (i32, i32, u32, u32),
    last_cutout: Option<(i32, i32, i32, i32)>,
    init_error: Option<String>,
    ipc_tx: Option<Sender<String>>,
    zoom: f64,
}

impl Default for DesignWebView {
    fn default() -> Self {
        Self {
            context: None,
            webview: None,
            current_url: String::new(),
            visible: false,
            last_bounds: (0, 0, 0, 0),
            last_cutout: None,
            init_error: None,
            ipc_tx: None,
            zoom: 1.0,
        }
    }
}

#[cfg(target_os = "windows")]
mod win_rgn {
    use std::ffi::c_void;
    use wry::{WebView, WebViewExtWindows};

    const RGN_DIFF: i32 = 4;

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> *mut c_void;
        fn CombineRgn(
            hrgn_dst: *mut c_void,
            hrgn_src1: *mut c_void,
            hrgn_src2: *mut c_void,
            mode: i32,
        ) -> i32;
        fn DeleteObject(ho: *mut c_void) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowRgn(hwnd: *mut c_void, hrgn: *mut c_void, redraw: i32) -> i32;
    }

    /// Punch a rectangular hole out of the WebView2 container HWND so GPUI dropdowns
    /// anchored directly above the WebView remain visible & interactive without hiding
    /// or resizing the rest of the preview.
    pub fn apply_cutout(
        wv: &WebView,
        phys_w: i32,
        phys_h: i32,
        hole: Option<(i32, i32, i32, i32)>,
    ) {
        let controller = wv.controller();
        let mut parent = Default::default();
        let ok = unsafe { controller.ParentWindow(&mut parent).is_ok() };
        if !ok || parent.0.is_null() {
            return;
        }
        let hwnd = parent.0 as *mut c_void;
        unsafe {
            match hole {
                Some((x1, y1, x2, y2)) if x2 > x1 && y2 > y1 && phys_w > 0 && phys_h > 0 => {
                    let full = CreateRectRgn(0, 0, phys_w, phys_h);
                    let cut = CreateRectRgn(x1, y1, x2, y2);
                    if !full.is_null() && !cut.is_null() {
                        CombineRgn(full, full, cut, RGN_DIFF);
                        DeleteObject(cut);
                        if SetWindowRgn(hwnd, full, 1) == 0 {
                            DeleteObject(full);
                        }
                    } else {
                        if !full.is_null() {
                            DeleteObject(full);
                        }
                        if !cut.is_null() {
                            DeleteObject(cut);
                        }
                    }
                }
                _ => {
                    SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
                }
            }
        }
    }
}

impl DesignWebView {
    pub fn set_ipc_sender(&mut self, tx: Sender<String>) {
        self.ipc_tx = Some(tx);
    }

    pub fn error(&self) -> Option<&str> {
        self.init_error.as_deref()
    }

    pub fn hide(&mut self) {
        if self.visible {
            let _guard = WebViewBusyGuard::enter();
            if let Some(wv) = &self.webview {
                let _ = wv.set_visible(false);
            }
            self.visible = false;
        }
    }

    pub fn reload(&self) {
        if let Some(wv) = &self.webview {
            if !self.current_url.is_empty() {
                let _ = wv.evaluate_script("location.reload()");
            }
        }
    }

    pub fn eval(&self, script: &str) {
        if let Some(wv) = &self.webview {
            let _ = wv.evaluate_script(script);
        }
    }

    pub fn open_devtools(&self) {
        if let Some(wv) = &self.webview {
            wv.open_devtools();
        }
    }

    pub fn set_zoom(&mut self, scale: f64) {
        let clamped = scale.clamp(0.5, 2.0);
        if (self.zoom - clamped).abs() < 0.001 {
            return;
        }
        self.zoom = clamped;
        if let Some(wv) = &self.webview {
            let _ = wv.zoom(clamped);
        }
    }

    /// Return native OS keyboard focus from the embedded WebView2 child HWND back
    /// to the host GPUI window so typing in Agent / Composer inputs works reliably.
    pub fn focus_parent(&self) {
        if self.visible {
            if let Some(wv) = &self.webview {
                let _ = wv.focus_parent();
                let _ = wv.evaluate_script(
                    "if (document.activeElement && document.activeElement.blur) { document.activeElement.blur(); }",
                );
            }
        }
    }

    pub fn sync(
        &mut self,
        window: &Window,
        url: &str,
        bounds: Bounds<Pixels>,
        cutout: Option<Bounds<Pixels>>,
    ) {
        let _guard = WebViewBusyGuard::enter();
        let x = f32::from(bounds.origin.x).round() as i32;
        let y = f32::from(bounds.origin.y).round() as i32;
        let w = f32::from(bounds.size.width).round().max(0.0) as u32;
        let h = f32::from(bounds.size.height).round().max(0.0) as u32;

        if w < 40 || h < 40 || url.is_empty() {
            self.hide();
            return;
        }

        let scale = window.scale_factor();
        let phys_w = (f32::from(bounds.size.width) * scale).round() as i32;
        let phys_h = (f32::from(bounds.size.height) * scale).round() as i32;
        let next_cutout = cutout.and_then(|c| {
            let rx1 = ((f32::from(c.origin.x - bounds.origin.x)) * scale).floor() as i32 - 1;
            let ry1 = ((f32::from(c.origin.y - bounds.origin.y)) * scale).floor() as i32 - 1;
            let rx2 = ((f32::from(c.origin.x + c.size.width - bounds.origin.x)) * scale).ceil()
                as i32
                + 1;
            let ry2 = ((f32::from(c.origin.y + c.size.height - bounds.origin.y)) * scale).ceil()
                as i32
                + 1;
            let x1 = rx1.clamp(0, phys_w);
            let y1 = ry1.clamp(0, phys_h);
            let x2 = rx2.clamp(0, phys_w);
            let y2 = ry2.clamp(0, phys_h);
            if x2 > x1 && y2 > y1 {
                Some((x1, y1, x2, y2))
            } else {
                None
            }
        });

        let rect = Rect {
            position: LogicalPosition::new(x as f64, y as f64).into(),
            size: LogicalSize::new(w as f64, h as f64).into(),
        };

        if self.webview.is_none() {
            if self.init_error.is_some() {
                return;
            }
            let data_dir = std::env::temp_dir().join("codial-webview2");
            let _ = std::fs::create_dir_all(&data_dir);
            let ctx = self
                .context
                .get_or_insert_with(|| WebContext::new(Some(data_dir)));
            let mut builder = WebViewBuilder::with_web_context(ctx)
                .with_url(url)
                .with_bounds(rect)
                .with_devtools(true)
                .with_focused(false)
                .with_visible(true);
            if let Some(ipc_tx) = self.ipc_tx.clone() {
                builder = builder.with_ipc_handler(move |req| {
                    let _ = ipc_tx.send(req.into_body());
                });
            }
            match builder.build_as_child(window) {
                Ok(wv) => {
                    if (self.zoom - 1.0).abs() >= 0.001 {
                        let _ = wv.zoom(self.zoom);
                    }
                    #[cfg(target_os = "windows")]
                    if next_cutout.is_some() {
                        win_rgn::apply_cutout(&wv, phys_w, phys_h, next_cutout);
                    }
                    self.webview = Some(wv);
                    self.current_url = url.to_string();
                    self.last_bounds = (x, y, w, h);
                    self.last_cutout = next_cutout;
                    self.visible = true;
                }
                Err(err) => {
                    self.init_error = Some(format!("初始化内嵌 WebView 失败：{err}"));
                }
            }
            return;
        }

        let Some(wv) = &self.webview else {
            return;
        };
        if self.current_url != url {
            if wv.load_url(url).is_ok() {
                self.current_url = url.to_string();
            }
        }
        let bounds_changed = self.last_bounds != (x, y, w, h);
        if bounds_changed {
            let _ = wv.set_bounds(rect);
            self.last_bounds = (x, y, w, h);
        }
        if bounds_changed || self.last_cutout != next_cutout {
            #[cfg(target_os = "windows")]
            win_rgn::apply_cutout(wv, phys_w, phys_h, next_cutout);
            self.last_cutout = next_cutout;
        }
        if !self.visible {
            let _ = wv.set_visible(true);
            self.visible = true;
        }
    }
}
