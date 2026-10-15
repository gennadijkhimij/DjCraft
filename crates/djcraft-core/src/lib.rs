//! DjCraft document engine. Opens DjVu files (bundled, single-page and indirect) through the
//! pure-Rust [`djvu_rs`] decoder and exposes what a viewer needs: page sizes, rendering, the
//! text layer, search, hyperlinks and the outline. No UI types here: the egui shell lives in
//! `djcraft-ui`, so the engine can be tested headless and reused by a CLI.
//!
//! Every DjVu file is untrusted input. The engine never panics on a hostile file: sizes are
//! capped ([`limits`]), indirect components can't escape their folder ([`open`]), and every call
//! into the decoder runs under [`guard`], which turns a decoder panic into [`Error::Decoder`].

mod geom;
pub mod limits;
mod outline;
mod search;
mod text;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use djvu_rs::djvu_render::{self, RenderOptions, Resampling, UserRotation};
use djvu_rs::djvu_tile::{self, TileLayout};
use djvu_rs::pdf::PdfOptions;
use djvu_rs::{DjVuDocument, DocError, ExportObserver, ParseOptions, Rotation};

pub use geom::{NRect, Quarter};
pub use outline::OutlineItem;
pub use search::{SearchHit, SearchOptions};
pub use text::{Word, join as join_words};

/// Engine errors. Messages are English; the UI translates the kind, not the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("the file is larger than {limit_mib} MiB")]
    TooLarge { limit_mib: u64 },
    #[error("not a DjVu file")]
    NotDjVu,
    #[error("damaged or unsupported DjVu file: {0}")]
    Format(String),
    #[error("the DjVu decoder failed on this file")]
    Decoder,
    #[error("page {0} does not exist")]
    NoSuchPage(usize),
    #[error("cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<DocError> for Error {
    fn from(e: DocError) -> Self {
        Error::Format(e.to_string())
    }
}

/// Run decoder code, turning a panic inside it into [`Error::Decoder`] (the app keeps running and
/// the other open documents stay usable).
pub fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => {
            log::error!("the DjVu decoder panicked; the operation was refused");
            Err(Error::Decoder)
        }
    }
}

/// Size and orientation of one page, read once at open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageMeta {
    /// Native (unrotated) size in pixels.
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    /// Rotation stored in the file (INFO chunk).
    pub rotation: Quarter,
}

impl PageMeta {
    /// Physical size in inches, as displayed with `user` rotation on top of the file's own.
    pub fn display_inches(&self, user: Quarter) -> (f32, f32) {
        let dpi = self.dpi.clamp(25, 6000) as f32;
        self.rotation.then(user).apply_size((self.width as f32 / dpi, self.height as f32 / dpi))
    }
}

/// A rendered page: RGBA8, row-major.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Where a hyperlink or outline entry points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A page of this document (0-based).
    Page(usize),
    /// Relative to the page the link is on (`#+1`, `#-2`).
    Relative(i64),
    /// A web or mail address (only `http`, `https` and `mailto` are accepted).
    External(String),
}

/// A clickable area on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub rect: NRect,
    pub target: LinkTarget,
    pub tooltip: String,
}

/// Rendering quality (resampling filter for scaled pages).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Lanczos-3: sharp text when zoomed out. The default.
    #[default]
    High,
    /// Bilinear: faster, for thumbnails and quick previews.
    Fast,
}

/// An open DjVu document. Cheap to share between threads behind an `Arc`.
pub struct Document {
    path: PathBuf,
    inner: DjVuDocument,
    pages: Vec<PageMeta>,
    /// Component ids of the pages in order (for `#name` links).
    page_ids: Vec<String>,
    outline: Vec<OutlineItem>,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document").field("path", &self.path).field("pages", &self.pages.len()).finish_non_exhaustive()
    }
}

/// Open a DjVu file from disk. Indirect documents load their page files from the same folder.
pub fn open(path: &Path) -> Result<Document> {
    let data = limits::read_capped(path, limits::MAX_FILE_BYTES)?;
    let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
    Document::parse(path.to_path_buf(), &data, Some(base))
}

impl Document {
    /// Parse a document from memory. `base_dir` is where an indirect document's components live;
    /// `None` refuses indirect documents.
    pub fn parse(path: PathBuf, data: &[u8], base_dir: Option<PathBuf>) -> Result<Document> {
        if !data.starts_with(b"AT&TFORM") && !data.starts_with(b"FORM") {
            return Err(Error::NotDjVu);
        }
        let opts = ParseOptions { limits: Some(limits::resource_limits()) };
        let inner = guard(|| {
            let resolver = base_dir.map(|base| move |name: &str| limits::read_component(&base, name));
            Ok(DjVuDocument::parse_with_resolver_and_options(data, resolver, &opts)?)
        })?;
        let mut pages = Vec::with_capacity(inner.page_count());
        for i in 0..inner.page_count() {
            let p = inner.page(i)?;
            pages.push(PageMeta {
                width: u32::from(p.width()),
                height: u32::from(p.height()),
                dpi: u32::from(p.dpi()),
                rotation: quarter_of(p.rotation()),
            });
        }
        if pages.is_empty() {
            return Err(Error::Format("the document has no pages".into()));
        }
        let page_ids = guard(|| Ok(inner.component_directory()?))
            .map(|dir| dir.into_iter().filter(|c| c.kind == 'P').map(|c| c.id).collect())
            .unwrap_or_default();
        let mut doc = Document { path, inner, pages, page_ids, outline: Vec::new() };
        doc.outline = outline::build(&doc, doc.inner.bookmarks(), 0);
        Ok(doc)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn pages(&self) -> &[PageMeta] {
        &self.pages
    }

    pub fn page_meta(&self, index: usize) -> Result<PageMeta> {
        self.pages.get(index).copied().ok_or(Error::NoSuchPage(index))
    }

    pub fn outline(&self) -> &[OutlineItem] {
        &self.outline
    }

    /// Render page `index` so the displayed (rotated) page is `display_width` pixels wide.
    /// The result is rotated by the file's rotation plus `user`.
    pub fn render(&self, index: usize, display_width: u32, user: Quarter, quality: Quality) -> Result<Image> {
        let opts = render_options(self.page_meta(index)?, display_width, user, quality, limits::MAX_RENDER_PIXELS);
        guard(|| {
            let page = self.inner.page(index)?;
            let pm = djvu_render::render_pixmap(page, &opts).map_err(|e| Error::Format(e.to_string()))?;
            Ok(Image { width: pm.width, height: pm.height, rgba: pm.data })
        })
    }

    /// The tile grid of page `index` rendered `display_width` pixels wide: `(width, height, cols,
    /// rows)` of the whole rendered page, cut into `tile`-pixel squares (edge tiles are smaller).
    pub fn tile_grid(
        &self,
        index: usize,
        display_width: u32,
        user: Quarter,
        tile: u32,
    ) -> Result<(u32, u32, u32, u32)> {
        let opts = render_options(self.page_meta(index)?, display_width, user, Quality::High, limits::MAX_TILED_PIXELS);
        guard(|| {
            let page = self.inner.page(index)?;
            let layout = TileLayout::new(page, &opts, tile).map_err(|e| Error::Format(e.to_string()))?;
            Ok((layout.output_width(), layout.output_height(), layout.cols(), layout.rows()))
        })
    }

    /// One tile of page `index` rendered `display_width` pixels wide (see [`Document::tile_grid`]).
    /// Pixels match the same rectangle of a whole-page render; used for zooms too big for one
    /// texture.
    pub fn render_tile(
        &self,
        index: usize,
        display_width: u32,
        user: Quarter,
        tile: u32,
        col: u32,
        row: u32,
    ) -> Result<Image> {
        let opts = render_options(self.page_meta(index)?, display_width, user, Quality::High, limits::MAX_TILED_PIXELS);
        guard(|| {
            let page = self.inner.page(index)?;
            let pm =
                djvu_tile::render_tile_cached(page, &opts, tile, col, row).map_err(|e| Error::Format(e.to_string()))?;
            Ok(Image { width: pm.width, height: pm.height, rgba: pm.data })
        })
    }

    /// Free the decoder's cached tiles of page `index` (after it leaves the screen).
    pub fn forget_tiles(&self, index: usize) {
        let _ = guard(|| {
            djvu_tile::clear_tile_cache(self.inner.page(index)?);
            Ok(())
        });
    }

    /// Save the whole document as PDF (page images, invisible text, outline, links).
    /// `progress(done, total)` is called per page; setting `cancel` stops the export and deletes
    /// the partial file.
    pub fn export_pdf(&self, out: &Path, progress: &mut dyn FnMut(usize, usize), cancel: &AtomicBool) -> Result<()> {
        struct Obs<'a> {
            progress: &'a mut dyn FnMut(usize, usize),
            cancel: &'a AtomicBool,
        }
        impl ExportObserver for Obs<'_> {
            fn on_progress(&mut self, done: usize, total: usize) {
                (self.progress)(done, total);
            }
            fn cancelled(&self) -> bool {
                self.cancel.load(Ordering::Relaxed)
            }
        }
        let io = |source| Error::Io { path: out.to_path_buf(), source };
        let tmp = out.with_extension("pdf.part");
        let file = std::fs::File::create(&tmp).map_err(io)?;
        let mut obs = Obs { progress, cancel };
        let opts = PdfOptions { output_dpi: 300, jpeg_quality: Some(85), ..PdfOptions::default() };
        let result = guard(|| {
            let mut w = std::io::BufWriter::new(file);
            djvu_rs::pdf::djvu_to_pdf_to_writer_with_observer(&self.inner, &opts, &mut w, &mut obs)
                .map_err(|e| Error::Format(e.to_string()))?;
            std::io::Write::flush(&mut w).map_err(io)
        });
        if result.is_err() || cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&tmp);
            return result.and(Err(Error::Cancelled));
        }
        std::fs::rename(&tmp, out).map_err(io)
    }

    /// The words of page `index` with their boxes (empty when the page has no text layer).
    pub fn words(&self, index: usize) -> Result<Vec<Word>> {
        let meta = self.page_meta(index)?;
        guard(|| {
            let page = self.inner.page(index)?;
            Ok(page.text_layer()?.map(|layer| text::words(&layer, meta.width, meta.height)).unwrap_or_default())
        })
    }

    /// Plain text of page `index` (empty when the page has no text layer).
    pub fn page_text(&self, index: usize) -> Result<String> {
        guard(|| Ok(self.inner.page(index)?.text()?.unwrap_or_default()))
    }

    /// Hyperlinks of page `index`.
    pub fn links(&self, index: usize) -> Result<Vec<Link>> {
        let meta = self.page_meta(index)?;
        let areas = guard(|| Ok(self.inner.page(index)?.hyperlinks()?))?;
        Ok(areas
            .into_iter()
            .take(limits::MAX_LINKS_PER_PAGE)
            .filter_map(|a| {
                let target = self.resolve_url(&a.url)?;
                let rect = shape_bounds(&a.shape, meta.height)?;
                let rect = NRect::from_px(rect.0, rect.1, rect.2, rect.3, meta.width, meta.height);
                let tooltip = if a.description.is_empty() { a.url.clone() } else { a.description.clone() };
                Some(Link { rect, target, tooltip })
            })
            .collect())
    }

    /// Resolve a DjVu URL (`#12`, `#+1`, `#page_0012.djvu`, `https://…`).
    pub fn resolve_url(&self, url: &str) -> Option<LinkTarget> {
        let url = url.trim();
        if let Some(frag) = url.strip_prefix('#') {
            if let Some(rest) = frag.strip_prefix('+') {
                return rest.parse::<i64>().ok().map(LinkTarget::Relative);
            }
            if let Some(rest) = frag.strip_prefix('-') {
                return rest.parse::<i64>().ok().map(|n| LinkTarget::Relative(-n));
            }
            let frag = frag.strip_prefix("page=").unwrap_or(frag);
            if let Ok(n) = frag.parse::<usize>() {
                return (n >= 1 && n <= self.pages.len()).then(|| LinkTarget::Page(n - 1));
            }
            return self.page_ids.iter().position(|id| id == frag).map(LinkTarget::Page);
        }
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
            return Some(LinkTarget::External(url.to_string()));
        }
        None
    }

    /// Search the text layer of pages `range` (see [`search::search_page`]).
    pub fn search_page(&self, index: usize, opts: &SearchOptions) -> Result<Vec<SearchHit>> {
        Ok(search::search_page(index, &self.words(index)?, opts))
    }
}

/// Options that render the page `display_width` pixels wide after rotation, scaled down when the
/// whole page would exceed `max_pixels`.
fn render_options(
    meta: PageMeta,
    display_width: u32,
    user: Quarter,
    quality: Quality,
    max_pixels: u64,
) -> RenderOptions {
    let total = meta.rotation.then(user);
    let (dw, _) = total.apply_size((meta.width.max(1) as f64, meta.height.max(1) as f64));
    let mut scale = f64::from(display_width.max(1)) / dw;
    let area = meta.width as f64 * meta.height as f64 * scale * scale;
    if area > max_pixels as f64 {
        scale *= (max_pixels as f64 / area).sqrt();
    }
    RenderOptions {
        width: ((meta.width as f64 * scale).round() as u32).max(1),
        height: ((meta.height as f64 * scale).round() as u32).max(1),
        rotation: user_rotation(user),
        permissive: true,
        mask_aa: true,
        resampling: match quality {
            Quality::High => Resampling::Lanczos3,
            Quality::Fast => Resampling::Bilinear,
        },
        ..RenderOptions::default()
    }
}

fn quarter_of(r: Rotation) -> Quarter {
    match r {
        Rotation::None => Quarter::NONE,
        Rotation::Cw90 => Quarter::CW90,
        Rotation::Rot180 => Quarter::R180,
        Rotation::Ccw90 => Quarter::CCW90,
    }
}

fn user_rotation(q: Quarter) -> UserRotation {
    match q.turns() {
        1 => UserRotation::Cw90,
        2 => UserRotation::Rot180,
        3 => UserRotation::Ccw90,
        _ => UserRotation::None,
    }
}

/// Bounding box `(x, y, w, h)` of a map area, converted from DjVu's bottom-left origin.
fn shape_bounds(shape: &djvu_rs::annotation::Shape, page_h: u32) -> Option<(u32, u32, u32, u32)> {
    use djvu_rs::annotation::Shape;
    let (x0, y0, x1, y1) = match shape {
        Shape::Rect(r) | Shape::Oval(r) | Shape::Text(r) => {
            (r.x, r.y, r.x.saturating_add(r.width), r.y.saturating_add(r.height))
        }
        Shape::Poly(pts) => {
            let (mut a, mut b, mut c, mut d) = (u32::MAX, u32::MAX, 0, 0);
            for &(x, y) in pts.iter().take(4096) {
                a = a.min(x);
                b = b.min(y);
                c = c.max(x);
                d = d.max(y);
            }
            if pts.is_empty() {
                return None;
            }
            (a, b, c, d)
        }
        Shape::Line(..) => return None,
    };
    let top = page_h.saturating_sub(y1);
    Some((x0, top, x1.saturating_sub(x0), y1.saturating_sub(y0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_is_not_djvu() {
        let e = Document::parse("x".into(), b"%PDF-1.7 hello", None).unwrap_err();
        assert!(matches!(e, Error::NotDjVu));
    }

    #[test]
    fn truncated_header_is_an_error_not_a_panic() {
        for n in 0..64 {
            let mut data = b"AT&TFORM\0\0\0\x20DJVUINFO\0\0\0\x0a".to_vec();
            data.resize(n.max(8), 0xff);
            assert!(Document::parse("x".into(), &data, None).is_err());
        }
    }

    #[test]
    fn link_bounds_flip_to_top_left() {
        use djvu_rs::annotation::{Rect, Shape};
        let s = Shape::Rect(Rect { x: 10, y: 0, width: 20, height: 30 });
        assert_eq!(shape_bounds(&s, 100), Some((10, 70, 20, 30)));
    }
}
