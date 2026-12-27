use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind};

pub fn draw_folder_icon(painter: &egui::Painter, rect: Rect) {
    let w = rect.width();
    let h = rect.height();
    let r = (w * 0.08).clamp(1.0, 4.0) as u8;

    // Back tab
    let tab = Rect::from_min_size(
        Pos2::new(rect.left() + w * 0.04, rect.top() + h * 0.14),
        egui::vec2(w * 0.42, h * 0.24),
    );
    painter.rect_filled(tab, CornerRadius::same(r), Color32::from_rgb(218, 165, 32));

    // Back body
    let back = Rect::from_min_size(
        Pos2::new(rect.left() + w * 0.04, rect.top() + h * 0.24),
        egui::vec2(w * 0.92, h * 0.64),
    );
    painter.rect_filled(back, CornerRadius::same(r), Color32::from_rgb(228, 178, 42));

    // Front flap (brighter warm Windows 11 yellow)
    let front = Rect::from_min_size(
        Pos2::new(rect.left() + w * 0.04, rect.top() + h * 0.34),
        egui::vec2(w * 0.92, h * 0.56),
    );
    painter.rect_filled(front, CornerRadius::same(r), Color32::from_rgb(255, 213, 92));
    painter.line_segment(
        [
            Pos2::new(front.left() + 1.0, front.top() + 0.5),
            Pos2::new(front.right() - 1.0, front.top() + 0.5),
        ],
        Stroke::new(1.0_f32, Color32::from_rgb(255, 232, 150)),
    );
}

pub fn draw_file_icon(painter: &egui::Painter, rect: Rect, ext: &str) {
    let w = rect.width();
    let h = rect.height();
    let sheet = Rect::from_min_size(
        Pos2::new(rect.left() + w * 0.14, rect.top() + h * 0.08),
        egui::vec2(w * 0.72, h * 0.84),
    );
    let r = (w * 0.06).clamp(1.0, 3.0) as u8;

    let accent = match ext {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "psd" | "bmp" | "ico" => {
            Color32::from_rgb(219, 97, 162)
        }
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" => Color32::from_rgb(163, 113, 247),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" => Color32::from_rgb(227, 179, 65),
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "cs" | "java" | "json" | "toml"
        | "html" | "css" | "yaml" | "yml" | "xml" => Color32::from_rgb(63, 185, 80),
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" => Color32::from_rgb(240, 136, 62),
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv" => {
            Color32::from_rgb(57, 197, 207)
        }
        "exe" | "msi" | "msix" | "bat" | "cmd" | "ps1" => Color32::from_rgb(76, 194, 255),
        _ => Color32::from_rgb(139, 148, 158),
    };

    painter.rect_filled(sheet, CornerRadius::same(r), Color32::from_rgb(44, 44, 44));
    painter.rect_stroke(
        sheet,
        CornerRadius::same(r),
        Stroke::new(1.0_f32, Color32::from_rgb(90, 90, 90)),
        StrokeKind::Inside,
    );

    // Top colored strip
    let strip = Rect::from_min_size(
        Pos2::new(sheet.left() + 1.0, sheet.top() + 1.0),
        egui::vec2((sheet.width() - 2.0).max(2.0), (sheet.height() * 0.22).max(2.0)),
    );
    painter.rect_filled(strip, CornerRadius::same(1), accent);

    // Inner motif lines
    if sheet.width() >= 12.0 {
        let lx = sheet.left() + sheet.width() * 0.18;
        let rx = sheet.right() - sheet.width() * 0.18;
        for frac in [0.46, 0.62, 0.78] {
            let y = sheet.top() + sheet.height() * frac;
            painter.line_segment(
                [Pos2::new(lx, y), Pos2::new(rx, y)],
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 180)),
            );
        }
    }
}

pub fn draw_drive_icon(painter: &egui::Painter, rect: Rect) {
    let w = rect.width();
    let h = rect.height();
    let body = Rect::from_min_size(
        Pos2::new(rect.left() + w * 0.08, rect.top() + h * 0.24),
        egui::vec2(w * 0.84, h * 0.54),
    );
    let r = (w * 0.08).clamp(1.0, 4.0) as u8;
    painter.rect_filled(body, CornerRadius::same(r), Color32::from_rgb(105, 110, 118));
    painter.rect_stroke(
        body,
        CornerRadius::same(r),
        Stroke::new(1.0_f32, Color32::from_rgb(155, 160, 170)),
        StrokeKind::Inside,
    );
    let front = Rect::from_min_size(
        Pos2::new(body.left() + 1.0, body.bottom() - body.height() * 0.36),
        egui::vec2((body.width() - 2.0).max(2.0), (body.height() * 0.34).max(2.0)),
    );
    painter.rect_filled(front, CornerRadius::same(1), Color32::from_rgb(65, 70, 78));
    let led_pos = Pos2::new(front.right() - front.width() * 0.22, front.center().y);
    painter.circle_filled(led_pos, (w * 0.07).max(1.2), Color32::from_rgb(76, 194, 255));
}

pub fn draw_quick_access_icon(painter: &egui::Painter, rect: Rect, kind: &str) {
    match kind {
        "This PC" => {
            let screen = Rect::from_min_size(
                Pos2::new(rect.left() + rect.width() * 0.1, rect.top() + rect.height() * 0.12),
                egui::vec2(rect.width() * 0.8, rect.height() * 0.56),
            );
            painter.rect_filled(screen, CornerRadius::same(2), Color32::from_rgb(76, 194, 255));
            painter.rect_stroke(
                screen,
                CornerRadius::same(2),
                Stroke::new(1.0_f32, Color32::from_rgb(180, 225, 255)),
                StrokeKind::Inside,
            );
            let stand = Rect::from_center_size(
                Pos2::new(rect.center().x, screen.bottom() + rect.height() * 0.12),
                egui::vec2(rect.width() * 0.42, rect.height() * 0.12),
            );
            painter.rect_filled(stand, CornerRadius::same(1), Color32::from_rgb(150, 155, 165));
        }
        "Desktop" | "Home" => {
            let color = if kind == "Home" {
                Color32::from_rgb(76, 194, 255)
            } else {
                Color32::from_rgb(90, 200, 250)
            };
            let box_r = rect.shrink(rect.width() * 0.15);
            painter.rect_filled(box_r, CornerRadius::same(2), color);
        }
        "Downloads" => {
            let c = rect.center();
            let col = Color32::from_rgb(76, 194, 255);
            painter.line_segment(
                [Pos2::new(c.x, rect.top() + 2.0), Pos2::new(c.x, rect.bottom() - 4.0)],
                Stroke::new(2.0_f32, col),
            );
            painter.line_segment(
                [Pos2::new(c.x - 4.0, rect.bottom() - 7.0), Pos2::new(c.x, rect.bottom() - 3.0)],
                Stroke::new(2.0_f32, col),
            );
            painter.line_segment(
                [Pos2::new(c.x + 4.0, rect.bottom() - 7.0), Pos2::new(c.x, rect.bottom() - 3.0)],
                Stroke::new(2.0_f32, col),
            );
        }
        "Documents" => draw_file_icon(painter, rect, "txt"),
        "Pictures" => draw_file_icon(painter, rect, "png"),
        "Videos" => draw_file_icon(painter, rect, "mp4"),
        "Music" => draw_file_icon(painter, rect, "mp3"),
        _ => draw_folder_icon(painter, rect),
    }
}
