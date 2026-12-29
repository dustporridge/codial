use crate::ui::components::{Icon, labeled};
use super::session::{TerminalSession, TerminalSnapshot, resolve_color};
use crate::theme::Theme;
use alacritty_terminal::{
    term::cell::Flags,
    vte::ansi::CursorShape,
};
use gpui::{
    App, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, FocusHandle,
    Font, FontFeatures, FontStyle, FontWeight, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, Render, Rgba, ScrollDelta, ScrollEvent, SharedString,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, canvas, div, fill, point,
    prelude::*, px, size,
};
use std::{
    cell::Cell,
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, mpsc},
    time::Duration,
};

const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 6.0;
const FONT_SIZE: f32 = 12.5;
const LINE_HEIGHT: f32 = 18.0;

fn terminal_font_family() -> SharedString {
    #[cfg(windows)]
    {
        SharedString::from("Consolas")
    }
    #[cfg(target_os = "macos")]
    {
        SharedString::from("Menlo")
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        SharedString::from("monospace")
    }
}

fn rgb_to_hsla(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
    .into()
}

#[derive(Clone, Copy, Debug)]
struct GridMetrics {
    origin_x: f32,
    origin_y: f32,
    cell_w: f32,
    line_h: f32,
    cols: usize,
    rows: usize,
}

impl Default for GridMetrics {
    fn default() -> Self {
        Self {
            origin_x: 0.0,
            origin_y: 0.0,
            cell_w: 7.5,
            line_h: LINE_HEIGHT,
            cols: 80,
            rows: 24,
        }
    }
}

pub struct TerminalView {
    pub id: u64,
    pub label: super::TerminalLabel,
    session: Option<Arc<TerminalSession>>,
    spawn_error: Option<String>,
    focus: FocusHandle,
    metrics: Rc<Cell<GridMetrics>>,
    selection: Option<((usize, usize), (usize, usize))>,
    selecting: bool,
    marked_text: String,
    last_app_cursor: bool,
    last_bracketed_paste: bool,
}

impl TerminalView {
    pub fn new(id: u64, label: super::TerminalLabel, cwd: PathBuf, cx: &mut Context<Self>) -> Self {
        let (wakeup_tx, wakeup_rx) = mpsc::channel::<()>();
        let (session, spawn_error) = match TerminalSession::spawn(cwd, 100, 18, wakeup_tx) {
            Ok(s) => (Some(Arc::new(s)), None),
            Err(err) => (None, Some(err.to_string())),
        };

        // Event-driven wakeup task: polls the non-blocking channel on a gentle cadence
        // and triggers cx.notify() only when PTY output or exit events arrive.
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let mut woke = false;
                while wakeup_rx.try_recv().is_ok() {
                    woke = true;
                }
                if woke {
                    if weak
                        .update(cx, |_, cx| {
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                } else if weak.upgrade().is_none() {
                    break;
                }
            }
        })
        .detach();

        Self {
            id,
            label,
            session,
            spawn_error,
            focus: cx.focus_handle(),
            metrics: Rc::new(Cell::new(GridMetrics::default())),
            selection: None,
            selecting: false,
            marked_text: String::new(),
            last_app_cursor: false,
            last_bracketed_paste: false,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    pub fn is_exited(&self) -> bool {
        self.session
            .as_ref()
            .map(|s| s.is_exited())
            .unwrap_or(true)
    }

    pub fn cwd_display(&self) -> String {
        self.session
            .as_ref()
            .map(|s| s.cwd().to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Some(s) = &self.session {
            s.clear_screen();
        }
    }

    #[allow(dead_code)]
    pub fn write_text(&self, text: &str) {
        if let Some(s) = &self.session {
            s.scroll_to_bottom();
            s.write_bytes(text.as_bytes());
        }
    }

    fn paste_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        session.scroll_to_bottom();
        let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.last_bracketed_paste {
            let mut buf = Vec::with_capacity(normalized.len() + 12);
            buf.extend_from_slice(b"\x1b[200~");
            buf.extend_from_slice(normalized.as_bytes());
            buf.extend_from_slice(b"\x1b[201~");
            session.write_bytes(&buf);
        } else {
            session.write_bytes(normalized.as_bytes());
        }
        self.selection = None;
        cx.notify();
    }

    fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((start, end)) = self.selection else {
            return false;
        };
        if start == end {
            return false;
        }
        let Some(session) = &self.session else {
            return false;
        };
        let text = session.extract_text(start, end);
        if text.is_empty() {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.selection = None;
        cx.notify();
        true
    }

    fn hit_cell(&self, pos: Point<Pixels>) -> (usize, usize) {
        let m = self.metrics.get();
        let x = (f32::from(pos.x) - m.origin_x).max(0.0);
        let y = (f32::from(pos.y) - m.origin_y).max(0.0);
        let col = ((x / m.cell_w.max(1.0)).floor() as usize).min(m.cols.saturating_sub(1));
        let row = ((y / m.line_h.max(1.0)).floor() as usize).min(m.rows.saturating_sub(1));
        (row, col)
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if !self.marked_text.is_empty() {
            return;
        }
        let k = &ev.keystroke;
        let ctrl = k.modifiers.control;
        let shift = k.modifiers.shift;
        let alt = k.modifiers.alt;
        let cmd = k.modifiers.platform;
        let primary = ctrl || cmd;

        // Let global toggle shortcut (Ctrl+Shift+` / Cmd+Shift+`) bubble up to CodialApp.
        if primary && !alt && (k.key == "~" || (shift && k.key == "`")) {
            return;
        }

        // Copy: Ctrl+Shift+C, Cmd+C (macOS), or Ctrl+C when text is selected.
        if (primary && shift && k.key.eq_ignore_ascii_case("c"))
            || (cmd && k.key.eq_ignore_ascii_case("c"))
        {
            if self.copy_selection(cx) {
                cx.stop_propagation();
            }
            return;
        }
        if ctrl && !shift && !alt && k.key.eq_ignore_ascii_case("c") && self.selection.is_some() {
            if self.copy_selection(cx) {
                cx.stop_propagation();
                return;
            }
        }

        // Paste: Ctrl+Shift+V, Ctrl+V, or Cmd+V.
        if (primary && shift && k.key.eq_ignore_ascii_case("v"))
            || (primary && !alt && k.key.eq_ignore_ascii_case("v"))
        {
            self.paste_from_clipboard(cx);
            cx.stop_propagation();
            return;
        }

        // Scrollback shortcuts: Shift+PageUp / Shift+PageDown.
        if shift && !ctrl && !alt {
            match k.key.as_str() {
                "pageup" => {
                    if let Some(s) = &self.session {
                        s.scroll((self.metrics.get().rows as i32).max(1) / 2);
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                "pagedown" => {
                    if let Some(s) = &self.session {
                        s.scroll(-((self.metrics.get().rows as i32).max(1) / 2));
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        let Some(session) = &self.session else {
            return;
        };

        // Ctrl+key control codes (Ctrl+A..Z, Ctrl+[, Ctrl+\, Ctrl+], Ctrl+^, Ctrl+_).
        if ctrl && !alt && !cmd && k.key.len() == 1 {
            let ch = k.key.as_bytes()[0].to_ascii_lowercase();
            let code = match ch {
                b'a'..=b'z' => Some(ch - b'a' + 1),
                b'[' => Some(0x1b),
                b'\\' => Some(0x1c),
                b']' => Some(0x1d),
                b'^' | b'6' => Some(0x1e),
                b'_' | b'-' => Some(0x1f),
                b' ' => Some(0x00),
                _ => None,
            };
            if let Some(byte) = code {
                session.scroll_to_bottom();
                session.write_bytes(&[byte]);
                self.selection = None;
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }

        // Alt+char sends ESC followed by char.
        if alt && !ctrl && !cmd {
            if let Some(kc) = &k.key_char {
                if !kc.is_empty() {
                    let mut seq = Vec::with_capacity(1 + kc.len());
                    seq.push(0x1b);
                    seq.extend_from_slice(kc.as_bytes());
                    session.scroll_to_bottom();
                    session.write_bytes(&seq);
                    self.selection = None;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
            }
        }

        let app_cursor = self.last_app_cursor;
        let bytes: Option<&[u8]> = match k.key.as_str() {
            "enter" => Some(b"\r"),
            "backspace" => Some(b"\x7f"),
            "tab" => Some(if shift { b"\x1b[Z" } else { b"\t" }),
            "escape" => Some(b"\x1b"),
            "up" => Some(if app_cursor { b"\x1bOA" } else { b"\x1b[A" }),
            "down" => Some(if app_cursor { b"\x1bOB" } else { b"\x1b[B" }),
            "right" => Some(if app_cursor { b"\x1bOC" } else { b"\x1b[C" }),
            "left" => Some(if app_cursor { b"\x1bOD" } else { b"\x1b[D" }),
            "home" => Some(if app_cursor { b"\x1bOH" } else { b"\x1b[H" }),
            "end" => Some(if app_cursor { b"\x1bOF" } else { b"\x1b[F" }),
            "insert" => Some(b"\x1b[2~"),
            "delete" => Some(b"\x1b[3~"),
            "pageup" => Some(b"\x1b[5~"),
            "pagedown" => Some(b"\x1b[6~"),
            "f1" => Some(b"\x1bOP"),
            "f2" => Some(b"\x1bOQ"),
            "f3" => Some(b"\x1bOR"),
            "f4" => Some(b"\x1bOS"),
            "f5" => Some(b"\x1b[15~"),
            "f6" => Some(b"\x1b[17~"),
            "f7" => Some(b"\x1b[18~"),
            "f8" => Some(b"\x1b[19~"),
            "f9" => Some(b"\x1b[20~"),
            "f10" => Some(b"\x1b[21~"),
            "f11" => Some(b"\x1b[23~"),
            "f12" => Some(b"\x1b[24~"),
            _ => None,
        };

        if let Some(seq) = bytes {
            session.scroll_to_bottom();
            session.write_bytes(seq);
            self.selection = None;
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn on_scroll_wheel(&mut self, ev: &ScrollEvent, _w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else {
            return;
        };
        let lines = match ev.delta {
            ScrollDelta::Lines(delta) => (delta.y * 3.0).round() as i32,
            ScrollDelta::Pixels(delta) => (f32::from(delta.y) / LINE_HEIGHT).round() as i32,
        };
        if lines != 0 {
            session.scroll(lines);
            cx.stop_propagation();
            cx.notify();
        }
    }
}

impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        _range: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let len = self.marked_text.encode_utf16().count();
        *actual_range = Some(0..len);
        Some(self.marked_text.clone())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let len = self.marked_text.encode_utf16().count();
        Some(UTF16Selection {
            range: len..len,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        if self.marked_text.is_empty() {
            None
        } else {
            Some(0..self.marked_text.encode_utf16().count())
        }
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.marked_text.is_empty() {
            self.marked_text.clear();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text.clear();
        if text.is_empty() {
            cx.notify();
            return;
        }
        if let Some(session) = &self.session {
            session.scroll_to_bottom();
            let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
            session.write_bytes(normalized.as_bytes());
            self.selection = None;
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text = new_text.to_string();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let m = self.metrics.get();
        let (cursor_col, cursor_row) = self
            .session
            .as_ref()
            .map(|s| {
                let snap = s.snapshot();
                (snap.cursor_col, snap.cursor_row)
            })
            .unwrap_or((0, 0));
        let x = m.origin_x + cursor_col as f32 * m.cell_w;
        let y = m.origin_y + cursor_row as f32 * m.line_h;
        Some(Bounds::new(
            point(px(x.max(f32::from(bounds.origin.x))), px(y.max(f32::from(bounds.origin.y)))),
            size(px(m.cell_w), px(m.line_h)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }
}

fn is_cell_selected(
    row: usize,
    col: usize,
    selection: Option<((usize, usize), (usize, usize))>,
) -> bool {
    let Some((a, b)) = selection else {
        return false;
    };
    if a == b {
        return false;
    }
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    if row < start.0 || row > end.0 {
        return false;
    }
    if start.0 == end.0 {
        col >= start.1 && col <= end.1
    } else if row == start.0 {
        col >= start.1
    } else if row == end.0 {
        col <= end.1
    } else {
        true
    }
}

fn paint_snapshot(
    snap: &TerminalSnapshot,
    bounds: Bounds<Pixels>,
    cell_w: f32,
    line_h: f32,
    focused: bool,
    selection: Option<((usize, usize), (usize, usize))>,
    marked_text: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let is_dark = Theme::dark();
    let default_fg: Hsla = Theme::text_primary().into();
    let default_bg: Hsla = Theme::bg_panel().into();
    let selection_bg: Hsla = Theme::bg_selected().into();
    let font_family = terminal_font_family();
    let ox = f32::from(bounds.origin.x) + PAD_X;
    let oy = f32::from(bounds.origin.y) + PAD_Y;

    // 1. Paint non-default cell backgrounds and selection quads.
    for (row_idx, row_cells) in snap.cells.iter().enumerate() {
        let y = oy + row_idx as f32 * line_h;
        let mut span_start: Option<(usize, Hsla)> = None;

        for cell in row_cells {
            let selected = is_cell_selected(row_idx, cell.col, selection);
            let inverse = cell.flags.contains(Flags::INVERSE);
            let cell_bg = if selected {
                Some(selection_bg)
            } else if inverse {
                let fg_color = resolve_color(cell.fg, is_dark, true)
                    .map(|c| rgb_to_hsla(c.r, c.g, c.b, 1.0))
                    .unwrap_or(default_fg);
                Some(fg_color)
            } else {
                resolve_color(cell.bg, is_dark, false).map(|c| rgb_to_hsla(c.r, c.g, c.b, 1.0))
            };

            match (span_start, cell_bg) {
                (Some((s_col, s_color)), Some(c)) if s_color == c => {
                    // Extend current background span.
                    let _ = s_col;
                }
                (Some((s_col, s_color)), next) => {
                    let width = (cell.col - s_col) as f32 * cell_w;
                    window.paint_quad(fill(
                        Bounds::new(point(px(ox + s_col as f32 * cell_w), px(y)), size(px(width), px(line_h))),
                        s_color,
                    ));
                    span_start = next.map(|c| (cell.col, c));
                }
                (None, Some(c)) => {
                    span_start = Some((cell.col, c));
                }
                (None, None) => {}
            }
        }
        if let Some((s_col, s_color)) = span_start {
            let last_col = row_cells.last().map(|c| c.col + 1).unwrap_or(s_col);
            let width = (last_col.saturating_sub(s_col)) as f32 * cell_w;
            if width > 0.0 {
                window.paint_quad(fill(
                    Bounds::new(point(px(ox + s_col as f32 * cell_w), px(y)), size(px(width), px(line_h))),
                    s_color,
                ));
            }
        }
    }

    // 2. Paint text runs per row. Split segments on wide chars so grid alignment stays exact.
    for (row_idx, row_cells) in snap.cells.iter().enumerate() {
        let y = oy + row_idx as f32 * line_h;
        let mut seg_start_col: Option<usize> = None;
        let mut seg_text = String::new();
        let mut seg_runs: Vec<TextRun> = Vec::new();
        let mut expected_col: usize = 0;

        let flush_segment = |start_col: usize,
                             text: &mut String,
                             runs: &mut Vec<TextRun>,
                             window: &mut Window,
                             cx: &mut App| {
            if text.is_empty() {
                runs.clear();
                return;
            }
            let shaped = window.text_system().shape_line(
                SharedString::from(std::mem::take(text)),
                px(FONT_SIZE),
                runs,
                None,
            );
            let _ = shaped.paint(
                point(px(ox + start_col as f32 * cell_w), px(y)),
                px(line_h),
                TextAlign::Left,
                None,
                window,
                cx,
            );
            runs.clear();
        };

        for cell in row_cells {
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let ch = if cell.c == '\0' { ' ' } else { cell.c };
            let is_wide = cell.flags.contains(Flags::WIDE_CHAR);
            let is_space = ch == ' ' && !cell.flags.contains(Flags::UNDERLINE);

            // Skip leading/isolated unstyled spaces to save shaping work.
            if is_space && seg_start_col.is_none() {
                continue;
            }

            if let Some(sc) = seg_start_col {
                if cell.col != expected_col {
                    flush_segment(sc, &mut seg_text, &mut seg_runs, window, cx);
                    seg_start_col = None;
                }
            }

            if seg_start_col.is_none() {
                if is_space {
                    continue;
                }
                seg_start_col = Some(cell.col);
            }

            let inverse = cell.flags.contains(Flags::INVERSE);
            let dim = cell.flags.contains(Flags::DIM);
            let mut fg = if inverse {
                resolve_color(cell.bg, is_dark, false)
                    .map(|c| rgb_to_hsla(c.r, c.g, c.b, 1.0))
                    .unwrap_or(default_bg)
            } else {
                resolve_color(cell.fg, is_dark, true)
                    .map(|c| rgb_to_hsla(c.r, c.g, c.b, 1.0))
                    .unwrap_or(default_fg)
            };
            if dim {
                fg.a *= 0.65;
            }

            let weight = if cell.flags.contains(Flags::BOLD) {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            };
            let style = if cell.flags.contains(Flags::ITALIC) {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            };
            let underline = cell.flags.contains(Flags::UNDERLINE).then(|| UnderlineStyle {
                thickness: px(1.0),
                color: Some(fg),
                wavy: false,
            });
            let font = Font {
                family: font_family.clone(),
                features: FontFeatures::default(),
                fallbacks: None,
                weight,
                style,
            };

            let byte_len = ch.len_utf8();
            seg_text.push(ch);
            if let Some(last) = seg_runs.last_mut()
                && last.color == fg
                && last.font == font
                && last.underline == underline
            {
                last.len += byte_len;
            } else {
                seg_runs.push(TextRun {
                    len: byte_len,
                    font,
                    color: fg,
                    background_color: None,
                    underline,
                    strikethrough: None,
                });
            }

            expected_col = cell.col + if is_wide { 2 } else { 1 };

            // Flush immediately after a wide char so the next cell starts at its exact column.
            if is_wide {
                if let Some(sc) = seg_start_col.take() {
                    flush_segment(sc, &mut seg_text, &mut seg_runs, window, cx);
                }
            }
        }

        if let Some(sc) = seg_start_col {
            flush_segment(sc, &mut seg_text, &mut seg_runs, window, cx);
        }
    }

    // 3. Paint cursor.
    if snap.cursor_visible {
        let cx_pos = ox + snap.cursor_col as f32 * cell_w;
        let cy_pos = oy + snap.cursor_row as f32 * line_h;
        let mut cursor_color: Rgba = Theme::accent_blue();
        if focused {
            match snap.cursor_shape {
                CursorShape::Beam => {
                    window.paint_quad(fill(
                        Bounds::new(point(px(cx_pos), px(cy_pos + 1.0)), size(px(2.0), px(line_h - 2.0))),
                        cursor_color,
                    ));
                }
                CursorShape::Underline => {
                    window.paint_quad(fill(
                        Bounds::new(point(px(cx_pos), px(cy_pos + line_h - 2.5)), size(px(cell_w), px(2.0))),
                        cursor_color,
                    ));
                }
                _ => {
                    cursor_color.a = 0.52;
                    window.paint_quad(fill(
                        Bounds::new(point(px(cx_pos), px(cy_pos + 1.0)), size(px(cell_w), px(line_h - 2.0))),
                        cursor_color,
                    ));
                }
            }
        } else {
            // Hollow cursor outline when unfocused.
            cursor_color.a = 0.55;
            let b = Bounds::new(point(px(cx_pos), px(cy_pos + 1.0)), size(px(cell_w), px(line_h - 2.0)));
            window.paint_quad(gpui::outline(b, cursor_color, gpui::BorderStyle::Solid));
        }
    }

    // 4. Paint IME marked composition text at cursor position.
    if !marked_text.is_empty() {
        let mx = ox + snap.cursor_col as f32 * cell_w;
        let my = oy + snap.cursor_row as f32 * line_h;
        let fg: Hsla = Theme::text_primary().into();
        let bg: Hsla = Theme::bg_selected().into();
        let font = Font {
            family: font_family,
            features: FontFeatures::default(),
            fallbacks: None,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        };
        let run = TextRun {
            len: marked_text.len(),
            font,
            color: fg,
            background_color: Some(bg),
            underline: Some(UnderlineStyle {
                thickness: px(1.5),
                color: Some(Theme::accent_blue().into()),
                wavy: false,
            }),
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(
            SharedString::from(marked_text.to_string()),
            px(FONT_SIZE),
            &[run],
            None,
        );
        window.paint_quad(fill(
            Bounds::new(point(px(mx), px(my)), size(shaped.width, px(line_h))),
            bg,
        ));
        let _ = shaped.paint(
            point(px(mx), px(my)),
            px(line_h),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(err) = &self.spawn_error {
            return div()
                .size_full()
                .bg(Theme::bg_panel())
                .p(px(12.0))
                .text_size(px(12.0))
                .text_color(Theme::accent_red())
                .child(crate::i18n::t_with("panel-start-error", &[("error", err.to_string())]))
                .into_any_element();
        }

        let Some(session) = self.session.clone() else {
            return div().size_full().bg(Theme::bg_panel()).into_any_element();
        };

        let snapshot = session.snapshot();
        self.last_app_cursor = snapshot.app_cursor;
        self.last_bracketed_paste = snapshot.bracketed_paste;

        let focused = self.focus.is_focused(window);
        let focus_handle = self.focus.clone();
        let entity = cx.entity();
        let metrics_cell = self.metrics.clone();
        let selection = self.selection;
        let marked_text = self.marked_text.clone();
        let display_offset = snapshot.display_offset;
        let exited = snapshot.exited;
        let session_for_canvas = session.clone();

        div()
            .id(("terminal-view", self.id))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(Theme::bg_panel())
            .overflow_hidden()
            .cursor_text()
            .on_key_down(cx.listener(Self::on_key_down))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, w, cx| {
                    crate::ui::selectable::clear();
                    w.focus(&this.focus, cx);
                    let cell = this.hit_cell(ev.position);
                    this.selection = Some((cell, cell));
                    this.selecting = true;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.selecting && ev.pressed_button == Some(MouseButton::Left) {
                    let cell = this.hit_cell(ev.position);
                    if let Some((start, _)) = this.selection {
                        this.selection = Some((start, cell));
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.selecting {
                        this.selecting = false;
                        if let Some((a, b)) = this.selection
                            && a == b
                        {
                            this.selection = None;
                        }
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, w, cx| {
                    w.focus(&this.focus, cx);
                    if !this.copy_selection(cx) {
                        this.paste_from_clipboard(cx);
                    }
                    cx.stop_propagation();
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus_handle,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );

                        // Measure exact monospace cell width using "M".
                        let probe_font = Font {
                            family: terminal_font_family(),
                            features: FontFeatures::default(),
                            fallbacks: None,
                            weight: FontWeight::NORMAL,
                            style: FontStyle::Normal,
                        };
                        let probe_run = TextRun {
                            len: 1,
                            font: probe_font,
                            color: Theme::text_primary().into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let probe = window.text_system().shape_line(
                            SharedString::from("M"),
                            px(FONT_SIZE),
                            &[probe_run],
                            None,
                        );
                        let cell_w = f32::from(probe.width).max(6.0);
                        let inner_w = (f32::from(bounds.size.width) - PAD_X * 2.0).max(cell_w * 20.0);
                        let inner_h = (f32::from(bounds.size.height) - PAD_Y * 2.0).max(LINE_HEIGHT * 4.0);
                        let target_cols = ((inner_w / cell_w).floor() as u16).max(20);
                        let target_rows = ((inner_h / LINE_HEIGHT).floor() as u16).max(4);

                        metrics_cell.set(GridMetrics {
                            origin_x: f32::from(bounds.origin.x) + PAD_X,
                            origin_y: f32::from(bounds.origin.y) + PAD_Y,
                            cell_w,
                            line_h: LINE_HEIGHT,
                            cols: target_cols as usize,
                            rows: target_rows as usize,
                        });

                        if target_cols as usize != snapshot.cols
                            || target_rows as usize != snapshot.rows
                        {
                            session_for_canvas.resize(target_cols, target_rows);
                        }

                        paint_snapshot(
                            &snapshot,
                            bounds,
                            cell_w,
                            LINE_HEIGHT,
                            focused,
                            selection,
                            &marked_text,
                            window,
                            cx,
                        );
                    },
                )
                .size_full(),
            )
            .when(display_offset > 0, |d| {
                d.child(
                    div()
                        .id(("term-scroll-bottom", self.id))
                        .absolute()
                        .top(px(6.0))
                        .right(px(10.0))
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(Theme::bg_popover())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .text_size(px(11.0))
                        .text_color(Theme::accent_blue())
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = &this.session {
                                s.scroll_to_bottom();
                                cx.notify();
                            }
                        }))
                        .child(labeled(Icon::Down,crate::i18n::t_with("panel-bottom", &[("offset", display_offset.to_string())]))),
                )
            })
            .when(exited, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(6.0))
                        .right(px(10.0))
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(Theme::bg_popover())
                        .border_1()
                        .border_color(Theme::border())
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .child(crate::i18n::t("panel-exited")),
                )
            })
            .into_any_element()
    }
}
