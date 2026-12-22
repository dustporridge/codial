use std::fmt;
use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// 轻量级、零额外依赖的 tracing 订阅器，严格输出到 stderr（避免污染 MCP/OpenAPI stdout）。
struct StderrSubscriber {
    max_level: Level,
    next_span_id: AtomicU64,
}

impl StderrSubscriber {
    fn from_env() -> Self {
        let max_level = parse_level(std::env::var("RUST_LOG").ok().as_deref());
        Self {
            max_level,
            next_span_id: AtomicU64::new(1),
        }
    }
}

fn parse_level(raw: Option<&str>) -> Level {
    let Some(raw) = raw else {
        return Level::INFO;
    };
    let lower = raw.trim().to_ascii_lowercase();
    // 支持 "debug" 或 "codial=debug,tower_http=info" 形式，取最宽的显式级别
    if lower.contains("trace") {
        Level::TRACE
    } else if lower.contains("debug") {
        Level::DEBUG
    } else if lower.contains("info") {
        Level::INFO
    } else if lower.contains("warn") {
        Level::WARN
    } else if lower.contains("error") {
        Level::ERROR
    } else {
        Level::INFO
    }
}

struct FieldVisitor {
    message: Option<String>,
    fields: Vec<(String, String)>,
}

impl FieldVisitor {
    fn new() -> Self {
        Self {
            message: None,
            fields: Vec::new(),
        }
    }
}

impl Visit for FieldVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.message = Some(format!("{value:?}"));
        } else {
            self.fields
                .push((field.name().to_owned(), format!("{value:?}")));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_owned());
        } else {
            self.fields
                .push((field.name().to_owned(), value.to_owned()));
        }
    }
}

impl Subscriber for StderrSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= self.max_level
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(self.next_span_id.fetch_add(1, Ordering::Relaxed))
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        let mut visitor = FieldVisitor::new();
        event.record(&mut visitor);

        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let h = (secs / 3600) % 24;
        let m = (secs / 60) % 60;
        let s = secs % 60;

        let mut line = format!("{h:02}:{m:02}:{s:02} {:<5} {}", meta.level(), meta.target());
        if let Some(msg) = visitor.message {
            line.push_str(": ");
            line.push_str(&msg);
        }
        for (k, v) in visitor.fields {
            line.push(' ');
            line.push_str(&k);
            line.push('=');
            line.push_str(&v);
        }
        line.push('\n');
        let _ = io::stderr().write_all(line.as_bytes());
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

pub fn init() {
    let _ = tracing::subscriber::set_global_default(StderrSubscriber::from_env());
}

#[cfg(test)]
mod tests {
    use super::parse_level;
    use tracing::Level;

    #[test]
    fn parses_rust_log_levels() {
        assert_eq!(parse_level(None), Level::INFO);
        assert_eq!(parse_level(Some("debug")), Level::DEBUG);
        assert_eq!(parse_level(Some("codial=warn")), Level::WARN);
        assert_eq!(parse_level(Some("error")), Level::ERROR);
    }
}
