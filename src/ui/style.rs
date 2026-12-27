//! Windows 11 colours, fonts and glyphs.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
};

#[derive(Clone, Copy)]
pub struct Palette {
    /// Tab strip (the Mica area behind the tabs).
    pub mica: Color32,
    /// Active tab and the navigation / command rows.
    pub bar: Color32,
    /// File list, navigation pane, status bar.
    pub content: Color32,
    pub field: Color32,
    pub flyout: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub disabled: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub selected: Color32,
    pub selected_hover: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
}

const LIGHT: Palette = Palette {
    mica: Color32::from_rgb(232, 232, 232),
    bar: Color32::from_rgb(249, 249, 249),
    content: Color32::from_rgb(255, 255, 255),
    field: Color32::from_rgb(255, 255, 255),
    flyout: Color32::from_rgb(249, 249, 249),
    line: Color32::from_rgb(229, 229, 229),
    text: Color32::from_rgb(27, 27, 27),
    dim: Color32::from_rgb(96, 96, 96),
    disabled: Color32::from_rgb(170, 170, 170),
    hover: Color32::from_black_alpha(10),
    pressed: Color32::from_black_alpha(18),
    selected: Color32::from_rgb(204, 232, 255),
    selected_hover: Color32::from_rgb(190, 222, 252),
    accent: Color32::from_rgb(0, 103, 192),
    on_accent: Color32::WHITE,
};

const DARK: Palette = Palette {
    mica: Color32::from_rgb(32, 32, 32),
    bar: Color32::from_rgb(44, 44, 44),
    content: Color32::from_rgb(25, 25, 25),
    field: Color32::from_rgb(56, 56, 56),
    flyout: Color32::from_rgb(44, 44, 44),
    line: Color32::from_rgb(58, 58, 58),
    text: Color32::from_rgb(255, 255, 255),
    dim: Color32::from_rgb(197, 197, 197),
    disabled: Color32::from_rgb(110, 110, 110),
    hover: Color32::from_rgba_premultiplied(13, 13, 13, 13),
    pressed: Color32::from_rgba_premultiplied(9, 9, 9, 9),
    selected: Color32::from_rgb(77, 77, 77),
    selected_hover: Color32::from_rgb(90, 90, 90),
    accent: Color32::from_rgb(76, 194, 255),
    on_accent: Color32::BLACK,
};

pub fn pal(ui: &egui::Ui) -> Palette {
    if ui.visuals().dark_mode {
        DARK
    } else {
        LIGHT
    }
}

pub fn tool_glyph(tool: crate::models::Tool) -> &'static str {
    use crate::models::Tool;
    match tool {
        Tool::CleanUp => glyph::CLEAN,
        Tool::Duplicates => glyph::COPY,
        Tool::LargeFiles => glyph::DOCUMENT,
        Tool::StorageMap => glyph::DRIVE,
        Tool::History => glyph::UNDO,
        Tool::Settings => glyph::SETTINGS,
    }
}

/// Segoe Fluent Icons code points (Segoe MDL2 Assets shares them).
pub mod glyph {
    pub const BACK: &str = "\u{E72B}";
    pub const FORWARD: &str = "\u{E72A}";
    pub const UP: &str = "\u{E74A}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const NEW: &str = "\u{ECC8}";
    pub const ADD: &str = "\u{E710}";
    pub const CUT: &str = "\u{E8C6}";
    pub const COPY: &str = "\u{E8C8}";
    pub const PASTE: &str = "\u{E77F}";
    pub const RENAME: &str = "\u{E8AC}";
    pub const SHARE: &str = "\u{E72D}";
    pub const DELETE: &str = "\u{E74D}";
    pub const SORT: &str = "\u{E8CB}";
    pub const VIEW: &str = "\u{E8FD}";
    pub const MORE: &str = "\u{E712}";
    pub const SEARCH: &str = "\u{E721}";
    pub const CHEVRON_RIGHT: &str = "\u{E76C}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const CHEVRON_UP: &str = "\u{E70E}";
    pub const CLOSE: &str = "\u{E711}";
    pub const MINIMIZE: &str = "\u{E921}";
    pub const MAXIMIZE: &str = "\u{E922}";
    pub const RESTORE: &str = "\u{E923}";
    pub const CAPTION_CLOSE: &str = "\u{E8BB}";
    pub const HOME: &str = "\u{E80F}";
    pub const GALLERY: &str = "\u{EB9F}";
    pub const PC: &str = "\u{E7F4}";
    pub const CLOUD: &str = "\u{E753}";
    pub const NETWORK: &str = "\u{E968}";
    pub const PINNED: &str = "\u{E840}";
    pub const PIN: &str = "\u{E718}";
    pub const UNPIN: &str = "\u{E77A}";
    pub const PANE: &str = "\u{E8A0}";
    pub const CHECK: &str = "\u{E73E}";
    pub const INFO: &str = "\u{E946}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const DRIVE: &str = "\u{EDA2}";
    pub const DOCUMENT: &str = "\u{E8A5}";
    pub const TERMINAL: &str = "\u{E756}";
    pub const NEW_TAB: &str = "\u{E8A7}";
    pub const NEW_WINDOW: &str = "\u{E78B}";
    pub const OPEN: &str = "\u{E8E5}";
    pub const OPEN_WITH: &str = "\u{E7AC}";
    pub const ZIP: &str = "\u{F012}";
    pub const PICTURE: &str = "\u{E8B9}";
    pub const LINK: &str = "\u{E71B}";
    pub const DETAILS: &str = "\u{EA37}";
    pub const TILES: &str = "\u{E80A}";
    pub const CLEAN: &str = "\u{EA99}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const UNDO: &str = "\u{E7A7}";
}

pub const ICONS: &str = "icons";
pub const SEMIBOLD: &str = "semibold";

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(d) = std::env::var_os("FWE_FONT_DIR") {
        dirs.push(PathBuf::from(d));
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(w).join("Fonts"));
    }
    dirs
}

/// Load the fonts Explorer itself uses from the running system.
fn fonts() -> FontDefinitions {
    let dirs = font_dirs();
    let mut defs = FontDefinitions::default();
    let mut load = |name: &str, files: &[&str]| -> bool {
        for file in files {
            for dir in &dirs {
                if let Ok(bytes) = std::fs::read(dir.join(file)) {
                    defs.font_data
                        .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
                    return true;
                }
            }
        }
        false
    };
    let ui = load("segoe", &["segoeui.ttf"]);
    let bold = load("segoe-sb", &["seguisb.ttf"]);
    let icons = load(
        "fluent",
        &["SegoeIcons.ttf", "Segoe Fluent Icons.ttf", "segmdl2.ttf"],
    );
    // CJK and symbol coverage for file names.
    let extra: Vec<String> = [
        ("jp", &["meiryo.ttc", "YuGothR.ttc", "msgothic.ttc"][..]),
        ("sc", &["msyh.ttc", "simsun.ttc"][..]),
        ("kr", &["malgun.ttf"][..]),
        ("sym", &["seguisym.ttf"][..]),
    ]
    .into_iter()
    .filter(|(n, files)| load(n, files))
    .map(|(n, _)| n.to_string())
    .collect();

    let mut base = defs.families[&FontFamily::Proportional].clone();
    if ui {
        base.insert(0, "segoe".into());
    }
    base.extend(extra);
    defs.families.insert(FontFamily::Proportional, base.clone());

    let mut sb = base.clone();
    if bold {
        sb.insert(0, "segoe-sb".into());
    }
    defs.families.insert(FontFamily::Name(SEMIBOLD.into()), sb);

    let mut ic = base;
    if icons {
        ic.insert(0, "fluent".into());
    }
    defs.families.insert(FontFamily::Name(ICONS.into()), ic);
    defs
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    ctx.set_fonts(fonts());
    ctx.set_theme(if dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    ctx.options_mut(|o| o.zoom_with_keyboard = false);

    let p = if dark { DARK } else { LIGHT };
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.6;
        for (_, id) in style.text_styles.iter_mut() {
            id.size = id.size.max(12.5);
        }

        let v = &mut style.visuals;
        v.panel_fill = p.content;
        v.window_fill = p.flyout;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = p.field;
        v.faint_bg_color = p.bar;
        v.override_text_color = Some(p.text);
        v.selection.bg_fill = if dark {
            Color32::from_rgb(0, 95, 160)
        } else {
            Color32::from_rgb(173, 214, 255)
        };
        v.selection.stroke = Stroke::new(1.0, p.accent);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = CornerRadius::same(4);
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
        v.widgets.inactive.weak_bg_fill = p.field;
        v.widgets.inactive.bg_fill = p.field;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.line);
        v.widgets.hovered.weak_bg_fill = p.hover;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.open.weak_bg_fill = p.hover;
        v.widgets.active.weak_bg_fill = p.pressed;
    });
}
