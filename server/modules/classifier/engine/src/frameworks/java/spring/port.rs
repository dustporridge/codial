/// Recognize only the root server.port scalar and its literal environment fallback.
pub(crate) fn spring_port(src: &str) -> Option<u16> {
    let mut server = false;
    let mut depth = None;
    let mut port = None;
    for line in src.lines() {
        let line = line.split('#').next()?.trim_end();
        if line.is_empty() {
            continue;
        }
        if line == "---" {
            return None;
        }
        if !line.starts_with(' ') {
            server = line == "server:";
            depth = None;
        }
        let indent = line.len() - line.trim_start().len();
        let value = if server && indent > 0 && *depth.get_or_insert(indent) == indent {
            line.trim_start().strip_prefix("port:")
        } else {
            line.strip_prefix("server.port=")
                .or_else(|| line.strip_prefix("server.port:"))
        };
        if let Some(value) = value {
            if port.is_some() {
                return None;
            }
            let value = value.trim().trim_matches(['\'', '"']);
            let number =
                if let Some(expr) = value.strip_prefix("${").and_then(|v| v.strip_suffix('}')) {
                    expr.split_once(':')?.1
                } else {
                    value
                };
            port = Some(number.parse::<u16>().ok()?);
        }
    }
    port.filter(|&p| p != 0)
}
