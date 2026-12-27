//! Where the window was and how big, so the next one opens the same way.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Screen rectangle in physical pixels of the restored (not maximised) window.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

pub fn file() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("fuckwindowsexplorer").join("window.txt")
}

pub fn parse(text: &str) -> Option<Placement> {
    let n: Vec<i32> = text
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [x, y, width, height, maximized] = n[..] else {
        return None;
    };
    (width >= 200 && height >= 150).then_some(Placement {
        x,
        y,
        width,
        height,
        maximized: maximized != 0,
    })
}

pub fn load(file: &Path) -> Option<Placement> {
    parse(&std::fs::read_to_string(file).ok()?)
}

pub fn save(file: &Path, p: Placement) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let max = i32::from(p.maximized);
    std::fs::write(
        file,
        format!("{} {} {} {} {max}", p.x, p.y, p.width, p.height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_round_trips_including_other_monitors() {
        let file = std::env::temp_dir().join(format!("fwe-window-{}.txt", std::process::id()));
        let p = Placement {
            x: -1920,
            y: 40,
            width: 1200,
            height: 900,
            maximized: true,
        };
        save(&file, p).unwrap();
        assert_eq!(load(&file), Some(p));
        assert_eq!(parse("0 0 10 10 0"), None);
        assert_eq!(parse("garbage"), None);
        std::fs::remove_file(file).unwrap();
    }
}
