//! Number formatting helpers.

pub fn bytes(b: u64) -> String {
    let b = b as f64;
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        if b >= 100.0 * MB {
            format!("{:.0} MB", b / MB)
        } else {
            format!("{:.1} MB", b / MB)
        }
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{:.0} B", b)
    }
}

/// Bytes per second; empty rates show as a dash so the table stays calm.
pub fn rate(b: f64) -> String {
    if b < 1.0 {
        return "0 MB/s".to_string();
    }
    let mb = b / (1024.0 * 1024.0);
    if mb >= 100.0 {
        format!("{:.0} MB/s", mb)
    } else if mb >= 0.1 {
        format!("{:.1} MB/s", mb)
    } else {
        format!("{:.0} KB/s", b / 1024.0)
    }
}

pub fn rate_cell(b: f64) -> String {
    if b < 1024.0 { String::new() } else { rate(b) }
}

pub fn percent_cell(p: f32) -> String {
    if p < 0.05 {
        String::new()
    } else if p < 10.0 {
        format!("{:.1}%", p)
    } else {
        format!("{:.0}%", p)
    }
}

pub fn duration(secs: u64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m {s}s")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}
