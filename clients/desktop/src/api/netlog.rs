use std::{
    collections::VecDeque,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

const MAX_ENTRIES: usize = 200;

#[derive(Debug, Clone)]
pub struct NetLogEntry {
    pub seq: u64,
    pub method: String,
    pub path: String,
    pub status: Option<u16>,
    pub ok: bool,
    pub duration_ms: u64,
    pub req_body: Option<String>,
    pub resp_preview: String,
}

static SEQ: AtomicU64 = AtomicU64::new(1);
static LOG: OnceLock<Mutex<VecDeque<NetLogEntry>>> = OnceLock::new();

fn store() -> &'static Mutex<VecDeque<NetLogEntry>> {
    LOG.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_ENTRIES)))
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str(&format!("… ({count} chars)"));
        out
    }
}

pub fn record(
    method: &str,
    path: &str,
    status: Option<u16>,
    ok: bool,
    duration_ms: u64,
    req_body: Option<&str>,
    resp_preview: &str,
) {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let entry = NetLogEntry {
        seq,
        method: method.to_string(),
        path: path.to_string(),
        status,
        ok,
        duration_ms,
        req_body: req_body.map(|s| truncate_preview(s, 1200)),
        resp_preview: truncate_preview(resp_preview, 2000),
    };
    if let Ok(mut guard) = store().lock() {
        if guard.len() >= MAX_ENTRIES {
            guard.pop_front();
        }
        guard.push_back(entry);
    }
}

pub fn snapshot() -> Vec<NetLogEntry> {
    store()
        .lock()
        .map(|g| g.iter().rev().cloned().collect())
        .unwrap_or_default()
}

pub fn clear() {
    if let Ok(mut guard) = store().lock() {
        guard.clear();
    }
}
