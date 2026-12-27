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
    init_error: Option<String>,
    ipc_tx: Option<Sender<String>>,
}

impl Default for DesignWebView {
    fn default() -> Self {
        Self {
            context: None,
            webview: None,
            current_url: String::new(),
            visible: false,
            last_bounds: (0, 0, 0, 0),
            init_error: None,
            ipc_tx: None,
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

    pub fn sync(&mut self, window: &Window, url: &str, bounds: Bounds<Pixels>) {
        let _guard = WebViewBusyGuard::enter();
        let x = f32::from(bounds.origin.x).round() as i32;
        let y = f32::from(bounds.origin.y).round() as i32;
        let w = f32::from(bounds.size.width).round().max(0.0) as u32;
        let h = f32::from(bounds.size.height).round().max(0.0) as u32;

        if w < 40 || h < 40 || url.is_empty() {
            self.hide();
            return;
        }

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
                    self.webview = Some(wv);
                    self.current_url = url.to_string();
                    self.last_bounds = (x, y, w, h);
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
        if self.last_bounds != (x, y, w, h) {
            let _ = wv.set_bounds(rect);
            self.last_bounds = (x, y, w, h);
        }
        if !self.visible {
            let _ = wv.set_visible(true);
            self.visible = true;
        }
    }
}
