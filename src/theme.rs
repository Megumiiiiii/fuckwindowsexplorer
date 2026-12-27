use chrono::{DateTime, Local, TimeZone, Utc};
use eframe::egui::{self, Color32, CornerRadius, Stroke};

// Windows 11 Fluent Dark Explorer palette
pub const BG_BASE: Color32 = Color32::from_rgb(25, 25, 25);
pub const BG_CHROME: Color32 = Color32::from_rgb(32, 32, 32);
pub const BG_PANEL: Color32 = Color32::from_rgb(36, 36, 36);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(45, 45, 45);
pub const BG_HOVER: Color32 = Color32::from_rgb(53, 53, 53);
pub const BORDER: Color32 = Color32::from_rgb(51, 51, 51);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(240, 240, 240);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(160, 160, 160);
pub const ACCENT: Color32 = Color32::from_rgb(76, 194, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(42, 63, 89);
pub const SUCCESS: Color32 = Color32::from_rgb(108, 203, 95);
pub const WARNING: Color32 = Color32::from_rgb(252, 225, 0);
pub const DANGER: Color32 = Color32::from_rgb(255, 107, 107);
pub const PURPLE: Color32 = Color32::from_rgb(163, 113, 247);
pub const CYAN: Color32 = Color32::from_rgb(57, 197, 207);
pub const PINK: Color32 = Color32::from_rgb(219, 97, 162);
pub const ORANGE: Color32 = Color32::from_rgb(240, 136, 62);

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_BASE;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = BG_BASE;
    visuals.faint_bg_color = BG_CHROME;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(80, 80, 80));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);

    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);

    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = egui::Margin::same(10);
    ctx.set_style(style);
}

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

pub fn format_timestamp(secs: i64) -> String {
    if secs <= 0 {
        return "-".to_string();
    }
    match Utc.timestamp_opt(secs, 0).single() {
        Some(dt) => {
            let local: DateTime<Local> = dt.into();
            local.format("%Y-%m-%d %H:%M").to_string()
        }
        None => "-".to_string(),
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
