//! Small string helpers shared across the app.

/// Append a diagnostic line to `%TEMP%\wbm-diag.txt` when `WBM_DIAG=1`.
///
/// Only used while tracking down devices that hang a HID transfer; the check is
/// a cheap environment lookup, so leaving the call sites in costs nothing.
pub fn diag_log(msg: &str) {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    if std::env::var_os("WBM_DIAG").is_none() {
        return;
    }
    let start = START.get_or_init(Instant::now);
    let line = format!("[{:>8.3}s] {}\n", start.elapsed().as_secs_f64(), msg);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::temp_dir().join("wbm-diag.txt"))
    {
        use std::io::Write;
        let _ = file.write_all(line.as_bytes());
    }
}

/// Turn a Rust string into a NUL terminated UTF-16 buffer for the Win32 APIs.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Read a NUL terminated UTF-16 buffer back into a Rust string.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Copy a string into a fixed size wide buffer, always NUL terminated.
pub fn copy_to_wbuf(dst: &mut [u16], s: &str) {
    if dst.is_empty() {
        return;
    }
    let max = dst.len() - 1;
    let mut i = 0;
    for ch in s.encode_utf16() {
        if i >= max {
            break;
        }
        dst[i] = ch;
        i += 1;
    }
    dst[i] = 0;
}

/// Collapse whitespace, strip control characters and trim the ends.
pub fn sanitize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars() {
        if ch.is_control() || ch == '\u{200b}' || ch == '\u{feff}' {
            continue;
        }
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_string()
}

/// Lowercased alphanumeric fingerprint used to fuzzy match device names.
pub fn fingerprint(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Truncate a string to `max` characters, appending an ellipsis when cut.
pub fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}
