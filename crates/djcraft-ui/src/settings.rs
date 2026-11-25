//! User settings: `settings.json` in [`crate::portable::data_dir`]. Written atomically (temp file
//! + rename); a missing or damaged file gives the defaults, never an error dialog.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "settings.json";
const MAX_RECENT: usize = 20;
const MAX_POSITIONS: usize = 500;
const MAX_BOOKMARKS: usize = 1000;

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

/// A recently opened file and when (Unix seconds; 0 = unknown, from older settings files).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "RecentRepr")]
pub struct Recent {
    pub path: PathBuf,
    pub opened: u64,
}

/// Settings written by 0.1 kept plain paths; both forms load.
#[derive(Deserialize)]
#[serde(untagged)]
enum RecentRepr {
    Path(PathBuf),
    Full {
        path: PathBuf,
        #[serde(default)]
        opened: u64,
    },
}

impl From<RecentRepr> for Recent {
    fn from(r: RecentRepr) -> Self {
        match r {
            RecentRepr::Path(path) => Recent { path, opened: 0 },
            RecentRepr::Full { path, opened } => Recent { path, opened },
        }
    }
}

/// A page the reader marked (Ctrl+D), kept outside the document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserBookmark {
    pub path: PathBuf,
    /// 0-based.
    pub page: usize,
    pub label: String,
    pub created: u64,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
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
    pub recent: Vec<Recent>,
    pub positions: Vec<Position>,
    pub bookmarks: Vec<UserBookmark>,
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
            bookmarks: Vec::new(),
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
        self.bookmarks.truncate(MAX_BOOKMARKS);
        for b in &mut self.bookmarks {
            b.label = b.label.chars().filter(|c| !c.is_control()).take(200).collect();
        }
    }

    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|r| r.path != path);
        self.recent.insert(0, Recent { path: path.to_path_buf(), opened: now() });
        self.recent.truncate(MAX_RECENT);
    }

    /// Add a bookmark, or remove it when the page is already marked. Returns whether it is set now.
    pub fn toggle_bookmark(&mut self, path: &Path, page: usize, label: String) -> bool {
        let before = self.bookmarks.len();
        self.bookmarks.retain(|b| !(b.path == path && b.page == page));
        if self.bookmarks.len() != before {
            return false;
        }
        self.bookmarks.insert(0, UserBookmark { path: path.to_path_buf(), page, label, created: now() });
        self.bookmarks.truncate(MAX_BOOKMARKS);
        true
    }

    pub fn is_bookmarked(&self, path: &Path, page: usize) -> bool {
        self.bookmarks.iter().any(|b| b.path == path && b.page == page)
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
        let paths: Vec<_> = s.recent.iter().map(|r| r.path.clone()).collect();
        assert_eq!(paths, vec![PathBuf::from("a"), PathBuf::from("b")]);
        assert!(s.recent[0].opened > 0);
    }

    #[test]
    fn old_recent_lists_still_load() {
        let s: Settings = serde_json::from_str(r#"{"recent": ["a.djvu", {"path": "b.djvu", "opened": 5}]}"#).unwrap();
        assert_eq!(s.recent[0], Recent { path: "a.djvu".into(), opened: 0 });
        assert_eq!(s.recent[1].opened, 5);
    }

    #[test]
    fn bookmarks_toggle() {
        let mut s = Settings::default();
        assert!(s.toggle_bookmark(Path::new("a"), 3, "p. 4".into()));
        assert!(s.is_bookmarked(Path::new("a"), 3));
        assert!(!s.toggle_bookmark(Path::new("a"), 3, String::new()));
        assert!(s.bookmarks.is_empty());
    }
}
