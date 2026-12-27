use chrono::{DateTime, Local};
use eframe::egui::Color32;

// Accent colours of the disk tool pages; the Explorer chrome uses `ui::style`.
pub const TEXT_MUTED: Color32 = Color32::from_rgb(128, 128, 128);
pub const ACCENT: Color32 = Color32::from_rgb(0, 120, 212);
pub const SUCCESS: Color32 = Color32::from_rgb(16, 137, 62);
pub const WARNING: Color32 = Color32::from_rgb(202, 118, 0);
pub const PURPLE: Color32 = Color32::from_rgb(134, 90, 214);
pub const CYAN: Color32 = Color32::from_rgb(0, 140, 158);
pub const PINK: Color32 = Color32::from_rgb(196, 72, 140);
pub const ORANGE: Color32 = Color32::from_rgb(214, 105, 36);

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn format_iso_short(iso: &Option<String>) -> String {
    match iso {
        Some(s) => {
            if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
                let local: DateTime<Local> = dt.into();
                local.format("%Y-%m-%d %H:%M").to_string()
            } else {
                s.clone()
            }
        }
        None => "-".to_string(),
    }
}

pub fn parse_hex_color(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return Color32::from_rgb(r, g, b);
        }
    }
    TEXT_MUTED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_cleanly() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.00 GB");
    }
}
