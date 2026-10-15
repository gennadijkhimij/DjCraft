//! User settings: `settings.json` in [`crate::portable::data_dir`]. Written atomically (temp file
//! + rename); a missing or damaged file gives the defaults, never an error dialog.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "settings.json";
const MAX_RECENT: usize = 20;
const MAX_POSITIONS: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoomMode {
    #[default]
    FitWidth,
    FitPage,
    /// A fixed zoom (`Settings::zoom`, 1.0 = actual size).
    Fixed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SidePanel {
    #[default]
    Thumbnails,
    Outline,
    Search,
}

/// Where the reader left a document.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub path: PathBuf,
    pub page: usize,
    pub zoom_mode: ZoomMode,
    pub zoom: f32,
    pub rotation: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `auto` or a language code (`uk`, `en`).
    pub language: String,
    pub theme: Theme,
    pub zoom_mode: ZoomMode,
    pub zoom: f32,
    /// Two pages side by side.
    pub facing: bool,
    /// In facing mode the first page stands alone (like a book cover).
    pub cover_page: bool,
    pub show_side_panel: bool,
    pub side_panel: SidePanel,
    pub side_panel_width: f32,
    /// Remember and restore the last page of each document.
    pub restore_position: bool,
    pub recent: Vec<PathBuf>,
    pub positions: Vec<Position>,
    /// Ask before opening a web link from a document.
    pub confirm_external_links: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: crate::i18n::AUTO.to_string(),
            theme: Theme::System,
            zoom_mode: ZoomMode::FitWidth,
            zoom: 1.0,
            facing: false,
            cover_page: true,
            show_side_panel: true,
            side_panel: SidePanel::Thumbnails,
            side_panel_width: 200.0,
            restore_position: true,
            recent: Vec::new(),
            positions: Vec::new(),
            confirm_external_links: true,
        }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Settings {
        let path = dir.join(FILE_NAME);
        let Ok(bytes) = std::fs::read(&path) else { return Settings::default() };
        // Notepad and PowerShell add a byte-order mark when the file is edited by hand.
        let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        match serde_json::from_slice::<Settings>(json) {
            Ok(mut s) => {
                s.sanitize();
                s
            }
            Err(e) => {
                log::warn!("{} is damaged ({e}); using defaults", path.display());
                Settings::default()
            }
        }
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let tmp = dir.join(format!("{FILE_NAME}.tmp"));
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, dir.join(FILE_NAME))
    }

    fn sanitize(&mut self) {
        if !self.zoom.is_finite() {
            self.zoom = 1.0;
        }
        self.zoom = self.zoom.clamp(crate::view::MIN_ZOOM, crate::view::MAX_ZOOM);
        self.side_panel_width =
            if self.side_panel_width.is_finite() { self.side_panel_width.clamp(100.0, 800.0) } else { 200.0 };
        self.recent.truncate(MAX_RECENT);
        self.positions.truncate(MAX_POSITIONS);
    }

    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }

    pub fn position(&self, path: &Path) -> Option<&Position> {
        self.positions.iter().find(|p| p.path == path)
    }

    pub fn remember(&mut self, pos: Position) {
        self.positions.retain(|p| p.path != pos.path);
        self.positions.insert(0, pos);
        self.positions.truncate(MAX_POSITIONS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_damaged_file() {
        let dir = std::env::temp_dir().join(format!("djcraft-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::default();
        s.add_recent(Path::new("a.djvu"));
        s.facing = true;
        s.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), s);
        std::fs::write(dir.join(FILE_NAME), b"{ not json").unwrap();
        assert_eq!(Settings::load(&dir), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hostile_values_are_clamped() {
        let mut s: Settings = serde_json::from_str(r#"{"zoom": 1e30, "side_panel_width": -5}"#).unwrap();
        s.sanitize();
        assert!(s.zoom <= crate::view::MAX_ZOOM);
        assert!(s.side_panel_width >= 100.0);
    }

    #[test]
    fn recent_is_unique_and_newest_first() {
        let mut s = Settings::default();
        s.add_recent(Path::new("a"));
        s.add_recent(Path::new("b"));
        s.add_recent(Path::new("a"));
        assert_eq!(s.recent, vec![PathBuf::from("a"), PathBuf::from("b")]);
    }
}
