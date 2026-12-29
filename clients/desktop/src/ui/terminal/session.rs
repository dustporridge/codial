use alacritty_terminal::{
    event::{Event, EventListener},
    grid::Dimensions,
    index::{Column, Line, Point},
    term::{Config as TermConfig, Term, TermMode, cell::Flags},
    vte::ansi::{Color, CursorShape, NamedColor, Processor, Rgb},
};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

#[derive(Clone, Debug)]
pub struct TerminalCell {
    pub col: usize,
    pub c: char,
    pub fg: Color,
    pub bg: Color,
    pub flags: Flags,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct TerminalSnapshot {
    pub cols: usize,
    pub rows: usize,
    pub display_offset: usize,
    pub history_size: usize,
    pub cells: Vec<Vec<TerminalCell>>,
    pub cursor_col: usize,
    pub cursor_row: usize,
    pub cursor_visible: bool,
    pub cursor_shape: CursorShape,
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub exited: bool,
    pub title: String,
}

struct GridSize {
    cols: usize,
    rows: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone)]
struct EventProxy {
    pty_write_tx: mpsc::Sender<Vec<u8>>,
    title: Arc<Mutex<String>>,
    wakeup_tx: mpsc::Sender<()>,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                let _ = self.pty_write_tx.send(text.into_bytes());
            }
            Event::Title(title) => {
                if let Ok(mut guard) = self.title.lock() {
                    *guard = title;
                }
                let _ = self.wakeup_tx.send(());
            }
            Event::ResetTitle => {
                if let Ok(mut guard) = self.title.lock() {
                    guard.clear();
                }
                let _ = self.wakeup_tx.send(());
            }
            Event::Wakeup => {
                let _ = self.wakeup_tx.send(());
            }
            _ => {}
        }
    }
}

pub struct TerminalSession {
    term: Arc<Mutex<Term<EventProxy>>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    exited: Arc<AtomicBool>,
    title: Arc<Mutex<String>>,
    cwd: PathBuf,
    shell_name: String,
    cols: Mutex<u16>,
    rows: Mutex<u16>,
}

impl TerminalSession {
    pub fn spawn(
        cwd: PathBuf,
        cols: u16,
        rows: u16,
        wakeup_tx: mpsc::Sender<()>,
    ) -> anyhow::Result<Self> {
        let cols = cols.max(20);
        let rows = rows.max(4);

        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let (shell_cmd, shell_name) = default_shell();
        let mut cmd = CommandBuilder::new(&shell_cmd);
        #[cfg(windows)]
        {
            let lower = shell_name.to_ascii_lowercase();
            if lower.contains("pwsh") || lower.contains("powershell") {
                cmd.arg("-NoLogo");
            }
        }
        if cwd.is_dir() {
            cmd.cwd(&cwd);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");

        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);

        let reader = pair.master.try_clone_reader()?;
        let writer = Arc::new(Mutex::new(pair.master.take_writer()?));
        let title = Arc::new(Mutex::new(shell_name.clone()));
        let exited = Arc::new(AtomicBool::new(false));

        let (pty_write_tx, pty_write_rx) = mpsc::channel::<Vec<u8>>();
        {
            let writer_clone = writer.clone();
            thread::spawn(move || {
                while let Ok(bytes) = pty_write_rx.recv() {
                    if let Ok(mut w) = writer_clone.lock() {
                        let _ = w.write_all(&bytes);
                        let _ = w.flush();
                    }
                }
            });
        }

        let proxy = EventProxy {
            pty_write_tx,
            title: title.clone(),
            wakeup_tx: wakeup_tx.clone(),
        };

        let config = TermConfig {
            scrolling_history: 5000,
            ..TermConfig::default()
        };
        let term = Arc::new(Mutex::new(Term::new(
            config,
            &GridSize {
                cols: cols as usize,
                rows: rows as usize,
            },
            proxy,
        )));

        {
            let term_clone = term.clone();
            let exited_clone = exited.clone();
            let wakeup_clone = wakeup_tx.clone();
            thread::spawn(move || {
                let mut reader = reader;
                let mut processor: Processor = Processor::new();
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if let Ok(mut t) = term_clone.lock() {
                                processor.advance(&mut *t, &buf[..n]);
                            }
                            let _ = wakeup_clone.send(());
                        }
                        Err(_) => break,
                    }
                }
                exited_clone.store(true, Ordering::SeqCst);
                let _ = wakeup_clone.send(());
            });
        }

        Ok(Self {
            term,
            master: Mutex::new(pair.master),
            writer,
            child: Mutex::new(Some(child)),
            exited,
            title,
            cwd,
            shell_name,
            cols: Mutex::new(cols),
            rows: Mutex::new(rows),
        })
    }

    pub fn cwd(&self) -> &PathBuf {
        &self.cwd
    }

    #[allow(dead_code)]
    pub fn shell_name(&self) -> &str {
        &self.shell_name
    }

    pub fn is_exited(&self) -> bool {
        self.exited.load(Ordering::SeqCst)
    }

    pub fn write_bytes(&self, data: &[u8]) {
        if data.is_empty() || self.is_exited() {
            return;
        }
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(data);
            let _ = w.flush();
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let cols = cols.max(20);
        let rows = rows.max(4);
        {
            let Ok(mut cur_cols) = self.cols.lock() else {
                return;
            };
            let Ok(mut cur_rows) = self.rows.lock() else {
                return;
            };
            if *cur_cols == cols && *cur_rows == rows {
                return;
            }
            *cur_cols = cols;
            *cur_rows = rows;
        }
        if let Ok(master) = self.master.lock() {
            let _ = master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
        if let Ok(mut term) = self.term.lock() {
            term.resize(GridSize {
                cols: cols as usize,
                rows: rows as usize,
            });
        }
    }

    pub fn scroll(&self, delta: i32) {
        if let Ok(mut term) = self.term.lock() {
            term.scroll_display(alacritty_terminal::grid::Scroll::Delta(delta));
        }
    }

    pub fn scroll_to_bottom(&self) {
        if let Ok(mut term) = self.term.lock() {
            term.scroll_display(alacritty_terminal::grid::Scroll::Bottom);
        }
    }

    pub fn clear_screen(&self) {
        self.write_bytes(b"\x0c");
    }

    pub fn snapshot(&self) -> TerminalSnapshot {
        let exited = self.is_exited();
        let title = self
            .title
            .lock()
            .ok()
            .map(|t| t.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| self.shell_name.clone());

        let Ok(term) = self.term.lock() else {
            return TerminalSnapshot {
                cols: 80,
                rows: 24,
                display_offset: 0,
                history_size: 0,
                cells: Vec::new(),
                cursor_col: 0,
                cursor_row: 0,
                cursor_visible: false,
                cursor_shape: CursorShape::Block,
                app_cursor: false,
                bracketed_paste: false,
                exited,
                title,
            };
        };

        let content = term.renderable_content();
        let cols = term.columns();
        let rows = term.screen_lines();
        let display_offset = content.display_offset;
        let history_size = term.grid().history_size();
        let mode = content.mode;
        let cursor = content.cursor;

        let mut grid_rows: Vec<Vec<TerminalCell>> = (0..rows)
            .map(|_| Vec::with_capacity(cols))
            .collect();

        for indexed in content.display_iter {
            let screen_row = indexed.point.line.0 + display_offset as i32;
            if screen_row < 0 || screen_row >= rows as i32 {
                continue;
            }
            let row_idx = screen_row as usize;
            let col_idx = indexed.point.column.0;
            if col_idx >= cols {
                continue;
            }
            let cell = indexed.cell;
            grid_rows[row_idx].push(TerminalCell {
                col: col_idx,
                c: cell.c,
                fg: cell.fg,
                bg: cell.bg,
                flags: cell.flags,
            });
        }

        let cursor_screen_row = cursor.point.line.0 + display_offset as i32;
        let cursor_in_view = cursor_screen_row >= 0 && cursor_screen_row < rows as i32;
        let cursor_visible = cursor_in_view
            && !exited
            && mode.contains(TermMode::SHOW_CURSOR)
            && cursor.shape != CursorShape::Hidden;

        TerminalSnapshot {
            cols,
            rows,
            display_offset,
            history_size,
            cells: grid_rows,
            cursor_col: cursor.point.column.0,
            cursor_row: cursor_screen_row.max(0) as usize,
            cursor_visible,
            cursor_shape: cursor.shape,
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            exited,
            title,
        }
    }

    /// Extract plain text between two viewport grid coordinates `(row, col)` (inclusive).
    pub fn extract_text(&self, start: (usize, usize), end: (usize, usize)) -> String {
        let Ok(term) = self.term.lock() else {
            return String::new();
        };
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let display_offset = term.grid().display_offset() as i32;
        let cols = term.columns();
        let rows = term.screen_lines();
        let mut out = String::new();

        for r in start.0..=end.0.min(rows.saturating_sub(1)) {
            let line = Line(r as i32 - display_offset);
            let c_start = if r == start.0 { start.1 } else { 0 };
            let c_end = if r == end.0 {
                end.1.min(cols.saturating_sub(1))
            } else {
                cols.saturating_sub(1)
            };
            let mut line_str = String::new();
            for c in c_start..=c_end {
                let cell = &term.grid()[Point::new(line, Column(c))];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                line_str.push(cell.c);
            }
            let trimmed = line_str.trim_end_matches(' ');
            out.push_str(trimmed);
            if r < end.0 {
                out.push('\n');
            }
        }
        out
    }

    pub fn kill(&self) {
        if let Ok(mut child) = self.child.lock() {
            if let Some(mut c) = child.take() {
                let _ = c.kill();
            }
        }
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.kill();
    }
}

fn default_shell() -> (String, String) {
    #[cfg(windows)]
    {
        if find_in_path("pwsh.exe") {
            return ("pwsh.exe".into(), "pwsh".into());
        }
        if find_in_path("powershell.exe") {
            return ("powershell.exe".into(), "PowerShell".into());
        }
        ("cmd.exe".into(), "cmd".into())
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/zsh".into());
        let name = std::path::Path::new(&shell)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("shell")
            .to_string();
        (shell, name)
    }
}

#[cfg(windows)]
fn find_in_path(exe: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(exe).is_file())
}

/// Convert `alacritty_terminal` color to an `Rgb` value tailored for light/dark themes.
pub fn resolve_color(color: Color, is_dark: bool, is_fg: bool) -> Option<Rgb> {
    match color {
        Color::Spec(rgb) => Some(rgb),
        Color::Named(named) => match named {
            NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::DimForeground => {
                if is_fg {
                    None
                } else {
                    Some(if is_dark {
                        Rgb { r: 0xe8, g: 0xed, b: 0xf7 }
                    } else {
                        Rgb { r: 0x18, g: 0x22, b: 0x35 }
                    })
                }
            }
            NamedColor::Background => {
                if !is_fg {
                    None
                } else {
                    Some(if is_dark {
                        Rgb { r: 0x0e, g: 0x13, b: 0x1e }
                    } else {
                        Rgb { r: 0xed, g: 0xf1, b: 0xf7 }
                    })
                }
            }
            NamedColor::Cursor => Some(if is_dark {
                Rgb { r: 0x5b, g: 0x8c, b: 0xff }
            } else {
                Rgb { r: 0x25, g: 0x63, b: 0xeb }
            }),
            _ => Some(named_ansi_rgb(named, is_dark)),
        },
        Color::Indexed(idx) => Some(indexed_ansi_rgb(idx, is_dark)),
    }
}

fn named_ansi_rgb(named: NamedColor, is_dark: bool) -> Rgb {
    let idx = match named {
        NamedColor::Black | NamedColor::DimBlack => 0,
        NamedColor::Red | NamedColor::DimRed => 1,
        NamedColor::Green | NamedColor::DimGreen => 2,
        NamedColor::Yellow | NamedColor::DimYellow => 3,
        NamedColor::Blue | NamedColor::DimBlue => 4,
        NamedColor::Magenta | NamedColor::DimMagenta => 5,
        NamedColor::Cyan | NamedColor::DimCyan => 6,
        NamedColor::White | NamedColor::DimWhite => 7,
        NamedColor::BrightBlack => 8,
        NamedColor::BrightRed => 9,
        NamedColor::BrightGreen => 10,
        NamedColor::BrightYellow => 11,
        NamedColor::BrightBlue => 12,
        NamedColor::BrightMagenta => 13,
        NamedColor::BrightCyan => 14,
        NamedColor::BrightWhite => 15,
        _ => 7,
    };
    indexed_ansi_rgb(idx, is_dark)
}

fn indexed_ansi_rgb(idx: u8, is_dark: bool) -> Rgb {
    const DARK_16: [(u8, u8, u8); 16] = [
        (0x1e, 0x29, 0x3b), // black
        (0xf8, 0x71, 0x71), // red
        (0x4a, 0xde, 0x80), // green
        (0xfa, 0xcc, 0x15), // yellow
        (0x60, 0xa5, 0xfa), // blue
        (0xc0, 0x84, 0xfc), // magenta
        (0x22, 0xd3, 0xee), // cyan
        (0xe2, 0xe8, 0xf0), // white
        (0x64, 0x74, 0x8b), // bright black
        (0xfc, 0xa5, 0xa5), // bright red
        (0x86, 0xef, 0xac), // bright green
        (0xfd, 0xe0, 0x47), // bright yellow
        (0x93, 0xc5, 0xfd), // bright blue
        (0xd8, 0xb4, 0xfe), // bright magenta
        (0x67, 0xe8, 0xf9), // bright cyan
        (0xf8, 0xfa, 0xfc), // bright white
    ];
    const LIGHT_16: [(u8, u8, u8); 16] = [
        (0x1e, 0x29, 0x3b), // black
        (0xdc, 0x26, 0x26), // red
        (0x05, 0x96, 0x69), // green
        (0xb4, 0x53, 0x09), // yellow
        (0x25, 0x63, 0xeb), // blue
        (0x7c, 0x3a, 0xed), // magenta
        (0x02, 0x84, 0xc7), // cyan
        (0x47, 0x55, 0x69), // white
        (0x64, 0x74, 0x8b), // bright black
        (0xef, 0x44, 0x44), // bright red
        (0x10, 0xb9, 0x81), // bright green
        (0xd9, 0x77, 0x06), // bright yellow
        (0x3b, 0x82, 0xf6), // bright blue
        (0x8b, 0x5c, 0xf6), // bright magenta
        (0x06, 0xb6, 0xd4), // bright cyan
        (0x0f, 0x17, 0x2a), // bright white
    ];
    if idx < 16 {
        let (r, g, b) = if is_dark {
            DARK_16[idx as usize]
        } else {
            LIGHT_16[idx as usize]
        };
        return Rgb { r, g, b };
    }
    if idx < 232 {
        let n = idx - 16;
        let r = n / 36;
        let g = (n % 36) / 6;
        let b = n % 6;
        let to_u8 = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        return Rgb {
            r: to_u8(r),
            g: to_u8(g),
            b: to_u8(b),
        };
    }
    let gray = 8 + (idx - 232) * 10;
    Rgb {
        r: gray,
        g: gray,
        b: gray,
    }
}
