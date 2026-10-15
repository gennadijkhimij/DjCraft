//! DjCraft document builder: makes one DjVu file from scans and photos (PNG, JPEG, TIFF, BMP,
//! GIF, WebP), PDF files and other DjVu files, in the order given. No UI here: the GUI and the
//! command line both call [`create`].
//!
//! Inputs are untrusted like any document: image decoding runs with size limits, the PDF
//! renderer and the DjVu encoder run under `catch_unwind`, and the result is written to a
//! temporary file that replaces the target only when everything succeeded.

mod binarize;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use djvu_rs::djvu_encode::{EncodeQuality, PageEncoder, classify_content};
use djvu_rs::djvu_mut::DjVuDocumentMut;
use djvu_rs::metadata::DjVuMetadata;
use djvu_rs::{DjVuBookmark, DjVuDocument, Pixmap};

/// Largest input file read (an image, a PDF or a DjVu file).
pub const MAX_INPUT_BYTES: u64 = 2 << 30;
/// Largest page raster encoded (pixels). A 600 dpi A3 scan is ~ 70 Mpx.
pub const MAX_PAGE_PIXELS: u64 = 200_000_000;
/// Most pages in one created document.
pub const MAX_PAGES: usize = 20_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {msg}")]
    Input { path: PathBuf, msg: String },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: std::io::Error },
    #[error("nothing to put in the document")]
    Empty,
    #[error("more than {MAX_PAGES} pages")]
    TooManyPages,
    #[error("DjVu encoder: {0}")]
    Encode(String),
    #[error("cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

/// How page images are compressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// Pick per page: black-and-white text, layered colour or photo.
    #[default]
    Auto,
    /// Black and white (JB2): the smallest files, for text scans.
    BlackWhite,
    /// Layered colour: text kept sharp over a compressed background.
    Color,
    /// Like `Color` with a denser background (larger, more faithful).
    Archival,
    /// Continuous tone (IW44 only): photographs and grey scans.
    Photo,
}

/// What the created document's table of contents holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outline {
    None,
    /// One entry per input file (named after the file), with the outlines of DjVu inputs
    /// nested under it.
    #[default]
    FileNames,
    /// Only the outlines that DjVu inputs already had.
    Keep,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub profile: Profile,
    /// Resolution written for image inputs (images carry no reliable DPI).
    pub dpi: u16,
    /// Resolution PDF pages are rendered at.
    pub pdf_dpi: u16,
    pub outline: Outline,
    pub title: String,
    pub author: String,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            profile: Profile::Auto,
            dpi: 300,
            pdf_dpi: 300,
            outline: Outline::FileNames,
            title: String::new(),
            author: String::new(),
        }
    }
}

/// What was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub pages: usize,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Pdf,
    Djvu,
}

/// The input kind, by file extension.
pub fn kind_of(path: &Path) -> Kind {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("djvu" | "djv") => Kind::Djvu,
        Some("pdf") => Kind::Pdf,
        _ => Kind::Image,
    }
}

/// File extensions accepted as inputs (for file dialogs).
pub const INPUT_EXTENSIONS: [&str; 12] =
    ["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp", "pdf", "djvu", "djv", "jpe"];

/// Progress reporting: `(pages done, pages total, file being read)`.
pub type Progress<'a> = &'a mut dyn FnMut(usize, usize, &Path);

/// Build one DjVu document from `inputs` (in order) and write it to `out`.
pub fn create(
    inputs: &[PathBuf],
    out: &Path,
    opts: &Options,
    progress: Progress<'_>,
    cancel: &AtomicBool,
) -> Result<Summary> {
    if inputs.is_empty() {
        return Err(Error::Empty);
    }
    // Read the cheap facts first, so progress has a total.
    let mut sources = Vec::with_capacity(inputs.len());
    let mut total = 0usize;
    for path in inputs {
        let src = Source::open(path)?;
        total = total.saturating_add(src.pages);
        if total > MAX_PAGES {
            return Err(Error::TooManyPages);
        }
        sources.push(src);
    }
    if total == 0 {
        return Err(Error::Empty);
    }

    let mut parts: Vec<Vec<u8>> = Vec::with_capacity(total);
    let mut outline: Vec<DjVuBookmark> = Vec::new();
    let mut done = 0usize;
    for src in &sources {
        let first_page = done;
        progress(done, total, &src.path);
        let mut kept = Vec::new();
        match src.kind {
            Kind::Image => {
                check_cancel(cancel)?;
                let pm = load_image(&src.path, &src.data)?;
                parts.push(encode_page(&pm, opts.dpi, opts.profile).map_err(|e| input_err(&src.path, e))?);
                done += 1;
            }
            Kind::Pdf => {
                for i in 0..src.pages {
                    check_cancel(cancel)?;
                    let (pm, dpi) = render_pdf_page(&src.path, &src.data, i, opts.pdf_dpi)?;
                    parts.push(encode_page(&pm, dpi, opts.profile).map_err(|e| input_err(&src.path, e))?);
                    done += 1;
                    progress(done, total, &src.path);
                }
            }
            Kind::Djvu => {
                check_cancel(cancel)?;
                parts.push(src.data.clone());
                if let Some(doc) = &src.djvu {
                    kept = shift_outline(doc.bookmarks(), first_page, 0);
                }
                done += src.pages;
            }
        }
        match opts.outline {
            Outline::None => {}
            Outline::Keep => outline.extend(kept),
            Outline::FileNames => outline.push(DjVuBookmark {
                title: src.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                url: format!("#{}", first_page + 1),
                children: kept,
            }),
        }
        progress(done, total, &src.path);
    }

    check_cancel(cancel)?;
    let bundle = if parts.len() == 1 {
        parts.pop().unwrap_or_default()
    } else {
        let refs: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
        guarded(|| djvu_rs::djvm::merge(&refs).map_err(|e| Error::Encode(e.to_string())))?
    };
    drop(parts);

    let finished = finish(bundle, &outline, opts)?;
    write_atomic(out, &finished)?;
    Ok(Summary { pages: total, bytes: finished.len() as u64 })
}

/// Copy pages `first..=last` (0-based) of a DjVu file into a new document.
pub fn extract_pages(input: &Path, out: &Path, first: usize, last: usize) -> Result<Summary> {
    let data = read_capped(input)?;
    let doc = guarded(|| DjVuDocument::parse(&data).map_err(|e| input_err(input, e)))?;
    let n = doc.page_count();
    if first > last || last >= n {
        return Err(input_err(input, format!("pages {}–{} are outside 1–{n}", first + 1, last + 1)));
    }
    let bytes = guarded(|| djvu_rs::djvm::split(&data, first, last + 1).map_err(|e| Error::Encode(e.to_string())))?;
    // Keep the outline entries that point into the range, renumbered.
    let marks = keep_range(doc.bookmarks(), first, last);
    let bytes = if marks.is_empty() { bytes } else { set_outline(bytes, &marks)? };
    write_atomic(out, &bytes)?;
    Ok(Summary { pages: last - first + 1, bytes: bytes.len() as u64 })
}

// ---- inputs ---------------------------------------------------------------------------------

struct Source {
    path: PathBuf,
    kind: Kind,
    data: Vec<u8>,
    pages: usize,
    djvu: Option<DjVuDocument>,
}

impl Source {
    fn open(path: &Path) -> Result<Source> {
        let data = read_capped(path)?;
        let kind = kind_of(path);
        let (pages, djvu) = match kind {
            Kind::Image => (1, None),
            Kind::Pdf => (pdf_page_count(path, &data)?, None),
            Kind::Djvu => {
                // A bundled file only: an indirect index alone has no page data to copy.
                let doc = guarded(|| DjVuDocument::parse(&data).map_err(|e| input_err(path, e)))?;
                (doc.page_count(), Some(doc))
            }
        };
        Ok(Source { path: path.to_path_buf(), kind, data, pages, djvu })
    }
}

fn read_capped(path: &Path) -> Result<Vec<u8>> {
    let meta = std::fs::metadata(path).map_err(|e| input_err(path, e))?;
    if meta.len() > MAX_INPUT_BYTES {
        return Err(input_err(path, format!("larger than {} MiB", MAX_INPUT_BYTES >> 20)));
    }
    std::fs::read(path).map_err(|e| input_err(path, e))
}

fn load_image(path: &Path, data: &[u8]) -> Result<Pixmap> {
    let mut reader =
        image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().map_err(|e| input_err(path, e))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(65_000);
    limits.max_image_height = Some(65_000);
    limits.max_alloc = Some(MAX_PAGE_PIXELS * 4);
    reader.limits(limits);
    let img = guarded(|| reader.decode().map_err(|e| input_err(path, e)))?;
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PAGE_PIXELS {
        return Err(input_err(path, "the image is too large"));
    }
    let mut data = rgba.into_raw();
    // DjVu pages are opaque: put transparent areas on white paper.
    for px in data.as_chunks_mut::<4>().0 {
        if let [r, g, b, a] = px
            && *a < 255
        {
            let blend = |c: u8| ((u32::from(c) * u32::from(*a) + 255 * (255 - u32::from(*a))) / 255) as u8;
            (*r, *g, *b, *a) = (blend(*r), blend(*g), blend(*b), 255);
        }
    }
    Ok(Pixmap { width, height, data })
}

fn pdf_page_count(path: &Path, data: &[u8]) -> Result<usize> {
    guarded(|| {
        let pdf = hayro::hayro_syntax::Pdf::new(data.to_vec()).map_err(|e| input_err(path, format!("{e:?}")))?;
        Ok(pdf.pages().len())
    })
}

/// Render page `index` of a PDF at `dpi` (lowered for pages that would be too large).
fn render_pdf_page(path: &Path, data: &[u8], index: usize, dpi: u16) -> Result<(Pixmap, u16)> {
    use hayro::vello_cpu::color::palette::css::WHITE;
    guarded(|| {
        let pdf = hayro::hayro_syntax::Pdf::new(data.to_vec()).map_err(|e| input_err(path, format!("{e:?}")))?;
        let pages = pdf.pages();
        let page = pages.get(index).ok_or_else(|| input_err(path, format!("page {} is missing", index + 1)))?;
        let (w_pt, h_pt) = page.render_dimensions();
        let mut dpi = f32::from(dpi.clamp(50, 1200));
        let fit = |dpi: f32| (w_pt * dpi / 72.0, h_pt * dpi / 72.0);
        let (w, h) = fit(dpi);
        if !(w.is_finite() && h.is_finite()) || w < 1.0 || h < 1.0 {
            return Err(input_err(path, format!("page {} has no size", index + 1)));
        }
        let max_side = 60_000.0f32;
        let shrink = (max_side / w.max(h)).min(((MAX_PAGE_PIXELS as f32) / (w * h)).sqrt()).min(1.0);
        dpi *= shrink;
        let scale = dpi / 72.0;
        let settings = hayro::PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
        let cache = hayro::RenderCache::new();
        let pm = hayro::render(
            page,
            &cache,
            &hayro::hayro_interpret::InterpreterSettings::default(),
            &hayro::RenderSettings::default(),
            &settings,
        );
        let (width, height) = (u32::from(pm.width()), u32::from(pm.height()));
        // The white background makes every pixel opaque, so premultiplied = straight RGBA.
        let data = pm.data_as_u8_slice().to_vec();
        Ok((Pixmap { width, height, data }, dpi.round().clamp(25.0, 1200.0) as u16))
    })
}

// ---- encoding -------------------------------------------------------------------------------

fn encode_page(pm: &Pixmap, dpi: u16, profile: Profile) -> std::result::Result<Vec<u8>, String> {
    let quality = match profile {
        Profile::Auto => classify_content(pm),
        Profile::BlackWhite => EncodeQuality::Lossless,
        Profile::Color => EncodeQuality::Quality,
        Profile::Archival => EncodeQuality::Archival,
        Profile::Photo => EncodeQuality::Photo,
    };
    let dpi = dpi.clamp(25, 6000);
    guarded(|| {
        let r = if quality == EncodeQuality::Lossless {
            let bitmap = binarize::otsu(pm);
            PageEncoder::from_bitmap(&bitmap).with_dpi(dpi).with_quality(EncodeQuality::Lossless).encode()
        } else {
            PageEncoder::from_pixmap(pm).with_dpi(dpi).with_quality(quality).encode()
        };
        r.map_err(|e| Error::Encode(e.to_string()))
    })
    .map_err(|e| e.to_string())
}

/// Write the outline and the title/author into the bundled document.
fn finish(bundle: Vec<u8>, outline: &[DjVuBookmark], opts: &Options) -> Result<Vec<u8>> {
    let has_meta = !opts.title.trim().is_empty() || !opts.author.trim().is_empty();
    if outline.is_empty() && !has_meta {
        return Ok(bundle);
    }
    guarded(|| {
        let mut doc = DjVuDocumentMut::from_bytes(&bundle).map_err(|e| Error::Encode(e.to_string()))?;
        if !outline.is_empty() {
            doc.set_bookmarks(outline).map_err(|e| Error::Encode(e.to_string()))?;
        }
        if has_meta {
            let nonempty = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
            let meta = DjVuMetadata {
                title: nonempty(&opts.title),
                author: nonempty(&opts.author),
                ..DjVuMetadata::default()
            };
            doc.set_metadata(&meta).map_err(|e| Error::Encode(e.to_string()))?;
        }
        doc.try_into_bytes().map_err(|e| Error::Encode(e.to_string()))
    })
}

fn set_outline(bytes: Vec<u8>, outline: &[DjVuBookmark]) -> Result<Vec<u8>> {
    let opts = Options { title: String::new(), author: String::new(), ..Options::default() };
    finish(bytes, outline, &opts)
}

/// Shift `#N` targets by `offset` pages (outlines of merged DjVu inputs).
fn shift_outline(marks: &[DjVuBookmark], offset: usize, depth: usize) -> Vec<DjVuBookmark> {
    if depth > 32 {
        return Vec::new();
    }
    marks
        .iter()
        .map(|m| DjVuBookmark {
            title: m.title.clone(),
            url: match page_of(&m.url) {
                Some(p) => format!("#{}", p + offset + 1),
                None => m.url.clone(),
            },
            children: shift_outline(&m.children, offset, depth + 1),
        })
        .collect()
}

/// Entries pointing into `first..=last`, renumbered from 1 (entries outside are dropped, their
/// children kept).
fn keep_range(marks: &[DjVuBookmark], first: usize, last: usize) -> Vec<DjVuBookmark> {
    let mut out = Vec::new();
    for m in marks {
        let children = keep_range(&m.children, first, last);
        match page_of(&m.url) {
            Some(p) if (first..=last).contains(&p) => {
                out.push(DjVuBookmark { title: m.title.clone(), url: format!("#{}", p - first + 1), children });
            }
            _ => out.extend(children),
        }
    }
    out
}

/// The 0-based page of a `#N` / `#page=N` URL.
fn page_of(url: &str) -> Option<usize> {
    let frag = url.trim().strip_prefix('#')?;
    let frag = frag.strip_prefix("page=").unwrap_or(frag);
    frag.parse::<usize>().ok().filter(|&n| n >= 1).map(|n| n - 1)
}

// ---- plumbing -------------------------------------------------------------------------------

fn input_err(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Input { path: path.to_path_buf(), msg: e.to_string() }
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { Err(Error::Cancelled) } else { Ok(()) }
}

/// Run third-party decoder/encoder code, turning a panic into an error.
fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(Error::Encode("the encoder failed on this input".into())))
}

fn write_atomic(out: &Path, bytes: &[u8]) -> Result<()> {
    let err = |source| Error::Write { path: out.to_path_buf(), source };
    let tmp = out.with_extension("djvu.part");
    std::fs::write(&tmp, bytes).map_err(err)?;
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        err(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_urls() {
        assert_eq!(page_of("#3"), Some(2));
        assert_eq!(page_of("#page=1"), Some(0));
        assert_eq!(page_of("#0"), None);
        assert_eq!(page_of("http://x"), None);
    }

    #[test]
    fn outline_ranges_renumber() {
        let m = |t: &str, p: usize, c: Vec<DjVuBookmark>| DjVuBookmark {
            title: t.into(),
            url: format!("#{p}"),
            children: c,
        };
        let marks = vec![m("a", 1, vec![]), m("b", 5, vec![m("b1", 6, vec![])]), m("c", 9, vec![])];
        let kept = keep_range(&marks, 4, 7);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].url, "#1");
        assert_eq!(kept[0].children[0].url, "#2");
        let shifted = shift_outline(&marks, 10, 0);
        assert_eq!(shifted[2].url, "#19");
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(kind_of(Path::new("a.DjVu")), Kind::Djvu);
        assert_eq!(kind_of(Path::new("a.PDF")), Kind::Pdf);
        assert_eq!(kind_of(Path::new("a.jpg")), Kind::Image);
    }
}
