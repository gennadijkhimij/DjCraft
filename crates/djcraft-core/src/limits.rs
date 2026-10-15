//! Resource limits for untrusted DjVu files, and safe file access for indirect documents.

use std::io::Read;
use std::path::{Path, PathBuf};

use djvu_rs::{DocError, ResourceLimits};

use crate::{Error, Result};

/// Largest file DjCraft opens (bundled document or one component of an indirect one).
pub const MAX_FILE_BYTES: u64 = 2 << 30;
/// Largest page area accepted at parse time (a 600 dpi A0 scan is ~ 0.5 Gpx).
pub const MAX_PAGE_PIXELS: u64 = 1 << 30;
/// Largest image rendered in one piece (RGBA ≈ 4 bytes per pixel → 256 MiB).
pub const MAX_RENDER_PIXELS: u64 = 64 << 20;
/// Largest whole-page size when rendering in tiles (only the visible tiles are ever in memory).
pub const MAX_TILED_PIXELS: u64 = 2 << 30;
pub const MAX_PAGES: u64 = 100_000;
pub const MAX_LINKS_PER_PAGE: usize = 10_000;
/// Deepest outline nesting kept (deeper entries are flattened away).
pub const MAX_OUTLINE_DEPTH: usize = 32;

pub fn resource_limits() -> ResourceLimits {
    ResourceLimits {
        max_file_bytes: Some(MAX_FILE_BYTES),
        max_pages: Some(MAX_PAGES),
        max_page_pixels: Some(MAX_PAGE_PIXELS),
        max_render_pixels: Some(MAX_TILED_PIXELS),
        ..ResourceLimits::default()
    }
}

/// Read a whole file, refusing anything over `limit` bytes.
pub fn read_capped(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let io = |source| Error::Io { path: path.to_path_buf(), source };
    let file = std::fs::File::open(path).map_err(io)?;
    let len = file.metadata().map_err(io)?.len();
    if len > limit {
        return Err(Error::TooLarge { limit_mib: limit >> 20 });
    }
    let mut data = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    file.take(limit + 1).read_to_end(&mut data).map_err(io)?;
    if data.len() as u64 > limit {
        return Err(Error::TooLarge { limit_mib: limit >> 20 });
    }
    Ok(data)
}

/// The path of component `name` of an indirect document in `base`, or `None` when the name could
/// leave that folder. A hostile index must not make DjCraft read `C:\…`, `..\…`, a UNC share or an
/// alternate data stream: only a plain file name is accepted.
pub fn component_path(base: &Path, name: &str) -> Option<PathBuf> {
    let name = name.strip_prefix("file://").unwrap_or(name);
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 255
        || name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '\0') || c.is_control());
    (!bad).then(|| base.join(name))
}

pub(crate) fn read_component(base: &Path, name: &str) -> std::result::Result<Vec<u8>, DocError> {
    let Some(path) = component_path(base, name) else {
        log::warn!("refused indirect component outside the document folder: {name:?}");
        return Err(DocError::IndirectResolve(name.to_string()));
    };
    read_capped(&path, MAX_FILE_BYTES).map_err(|_| DocError::IndirectResolve(name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_resolve_inside_the_folder() {
        let base = Path::new("books");
        assert_eq!(component_path(base, "p0001.djvu"), Some(base.join("p0001.djvu")));
        assert_eq!(component_path(base, "file://p0002.djvu"), Some(base.join("p0002.djvu")));
    }

    #[test]
    fn escaping_names_are_refused() {
        let base = Path::new("books");
        for name in [
            "",
            ".",
            "..",
            "../x.djvu",
            "..\\x.djvu",
            "C:\\Windows\\win.ini",
            "/etc/passwd",
            "\\\\srv\\share\\a",
            "a.djvu:ads",
            "a\0b",
        ] {
            assert_eq!(component_path(base, name), None, "{name:?}");
        }
    }

    #[test]
    fn read_capped_refuses_big_files() {
        let dir = std::env::temp_dir().join(format!("djcraft-limits-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("big.bin");
        std::fs::write(&f, vec![0u8; 100]).unwrap();
        assert!(matches!(read_capped(&f, 10), Err(Error::TooLarge { .. })));
        assert_eq!(read_capped(&f, 100).unwrap().len(), 100);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
