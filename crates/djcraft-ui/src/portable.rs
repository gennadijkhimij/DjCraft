//! Portable mode, adapted from PdfCraft (`crates/ui-egui/src/portable.rs`, MIT OR Apache-2.0).
//!
//! A marker file beside the executable ([`MARKERS`]) keeps the settings and the log in
//! `<exe dir>/DjCraftData`, so a copy on a USB stick writes nothing to `%APPDATA%`. The release
//! zip ships `portable.txt`, so DjCraft is portable out of the box: unzip and run.
//!
//! If that folder can't be written (read-only medium, Program Files), portable mode stays off,
//! the per-user folder is used and the log says why.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Files beside the executable that switch on portable mode (either one; contents are ignored).
pub const MARKERS: [&str; 2] = ["portable.txt", "DjCraft.portable"];
/// The data folder created beside the executable in portable mode.
pub const DATA_DIR: &str = "DjCraftData";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Portable {
    /// `<exe dir>/DjCraftData` when portable mode is on.
    pub dir: Option<PathBuf>,
    /// Why portable mode is off although a marker was found.
    pub unwritable: Option<String>,
}

/// Portable mode for this process, resolved once (the check probes the disk).
pub fn current() -> &'static Portable {
    static CURRENT: OnceLock<Portable> = OnceLock::new();
    CURRENT.get_or_init(|| {
        let exe = std::env::current_exe().ok();
        resolve(exe.as_deref().and_then(Path::parent))
    })
}

/// Look for a marker in `exe_dir` and, when one is there, create its data folder beside it.
pub fn resolve(exe_dir: Option<&Path>) -> Portable {
    let Some((exe_dir, marker)) = exe_dir.and_then(|d| find_marker(d).map(|m| (d, m))) else {
        return Portable::default();
    };
    let folder = exe_dir.join(DATA_DIR);
    match ensure_writable(&folder) {
        Ok(()) => Portable { dir: Some(folder), unwritable: None },
        Err(e) => Portable {
            dir: None,
            unwritable: Some(format!(
                "portable mode is off: {} was found, but {} can't be written ({e})",
                marker.display(),
                folder.display()
            )),
        },
    }
}

/// The first marker file in `exe_dir`. A folder with a marker's name is not a marker.
pub fn find_marker(exe_dir: &Path) -> Option<PathBuf> {
    MARKERS.iter().map(|m| exe_dir.join(m)).find(|p| p.is_file())
}

/// Create `dir` and prove a file can be written in it (a folder can exist yet be read-only).
fn ensure_writable(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(".write-test");
    std::fs::write(&probe, b"")?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// Where settings and logs live: the portable folder, else `%APPDATA%\DjCraft` (Windows) or
/// `$XDG_CONFIG_HOME/djcraft` / `~/.config/djcraft`, else the temp folder.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = &current().dir {
        return dir.clone();
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    let dir = base.unwrap_or_else(std::env::temp_dir).join(if cfg!(windows) { "DjCraft" } else { "djcraft" });
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp(tag: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "djcraft-portable-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn no_marker_leaves_portable_mode_off() {
        let exe = temp("off");
        assert_eq!(resolve(Some(&exe)), Portable::default());
        assert!(!exe.join(DATA_DIR).exists());
        let _ = std::fs::remove_dir_all(&exe);
    }

    #[test]
    fn either_marker_keeps_the_data_beside_the_exe() {
        for marker in MARKERS {
            let exe = temp("on");
            std::fs::write(exe.join(marker), b"").unwrap();
            let p = resolve(Some(&exe));
            assert_eq!(p.dir, Some(exe.join(DATA_DIR)), "{marker}");
            assert_eq!(std::fs::read_dir(exe.join(DATA_DIR)).unwrap().count(), 0, "the write probe is removed");
            let _ = std::fs::remove_dir_all(&exe);
        }
    }

    #[test]
    fn a_marker_folder_is_not_a_marker() {
        let exe = temp("dir-marker");
        std::fs::create_dir_all(exe.join("portable.txt")).unwrap();
        assert_eq!(resolve(Some(&exe)), Portable::default());
        let _ = std::fs::remove_dir_all(&exe);
    }
}
