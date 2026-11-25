//! One open document: continuous page layout (single or facing pages), zoom, rotation, the page
//! textures, text selection, hyperlinks and search highlights.
//!
//! Coordinates: the layout puts every page in *content* space (points, origin at the top-left of
//! the scrollable area). Engine geometry ([`NRect`]) is normalised native page space; it is turned
//! by the page's total rotation and scaled onto the page's content rectangle for drawing.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use djcraft_core::{Document, Link, LinkTarget, NRect, Quarter, SearchHit, SearchOptions, Word};
use egui::{
    Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};

use crate::settings::{Position, ZoomMode};
use crate::worker::{Done, Job, Kind, Pool, TILE};

pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 16.0;
/// Zoom steps for Zoom in / Zoom out (1.0 = actual size).
pub const ZOOM_STEPS: [f32; 15] = [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 16.0];
const MARGIN: f32 = 12.0;
const GAP: f32 = 10.0;
/// Points per inch at 100% (egui points are 1/96 inch at the system's nominal scale).
const PT_PER_INCH: f32 = 96.0;
pub const THUMB_WIDTH: f32 = 120.0;
/// Pages bigger than this on screen (pixels, either side) are drawn in tiles over a preview.
const TILED_ABOVE: f32 = 4096.0;
/// Long side of the preview under the tiles.
const PREVIEW_SIDE: f32 = 2048.0;
const MAX_THUMBS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Drag to scroll (the default).
    Hand,
    /// Drag to select text.
    Select,
}

/// What the view asks the app to do.
pub enum Action {
    OpenExternal(String),
    ExportPage(usize),
    Message(String),
}

struct PageTex {
    tex: TextureHandle,
    /// The display width requested (not necessarily the image width: huge pages are capped).
    width: u32,
    rotation: Quarter,
}

#[derive(Clone, Copy, PartialEq)]
struct LayoutKey {
    avail: Vec2,
    mode: ZoomMode,
    zoom: f32,
    rotation: Quarter,
    facing: bool,
    cover: bool,
}

#[derive(Default)]
struct Layout {
    key: Option<LayoutKey>,
    /// Page rectangles in content space.
    rects: Vec<Rect>,
    size: Vec2,
    /// Zoom of each page (1.0 = actual size); fit modes size rows separately.
    zooms: Vec<f32>,
}

#[derive(Default)]
pub struct Search {
    pub options: SearchOptions,
    /// Hits sorted by page.
    pub hits: Vec<SearchHit>,
    pub current: Option<usize>,
    pub running: bool,
    generation: u64,
    cancel: Option<Arc<AtomicBool>>,
    /// The query the hits belong to (the field may have changed since).
    pub searched: SearchOptions,
}

pub struct DocView {
    pub id: u64,
    pub doc: Arc<Document>,
    pub title: String,
    pub rotation: Quarter,
    pub zoom_mode: ZoomMode,
    pub zoom: f32,
    pub facing: bool,
    pub cover: bool,
    pub tool: Tool,
    pub current_page: usize,
    pub search: Search,
    /// The link under the pointer (shown in the status bar).
    pub hover_link: Option<String>,
    layout: Layout,
    textures: HashMap<usize, PageTex>,
    /// Tiles of pages drawn in pieces: key (page, display width, rotation, col, row).
    tiles: HashMap<(usize, u32, Quarter, u32, u32), TextureHandle>,
    tiles_pending: HashSet<(usize, u32, Quarter, u32, u32)>,
    /// Pages whose decoder tile cache may hold memory.
    tiled_pages: HashSet<usize>,
    pending: HashSet<(usize, u32, Quarter)>,
    thumbs: HashMap<usize, (TextureHandle, Quarter)>,
    thumbs_pending: HashSet<(usize, Quarter)>,
    words: HashMap<usize, Arc<Vec<Word>>>,
    links: HashMap<usize, Vec<Link>>,
    text_pending: HashSet<usize>,
    /// Scroll offset to apply next frame.
    pending_offset: Option<Vec2>,
    /// Page to scroll to once the layout exists.
    pending_page: Option<usize>,
    offset: Vec2,
    viewport: Rect,
    inner_rect: Rect,
    selection: Option<(Pos2, Pos2)>,
    context_page: Option<usize>,
    back: Vec<usize>,
    forward: Vec<usize>,
    pub failed_pages: HashSet<usize>,
    /// The page the thumbnails last followed, and the rows they showed.
    thumbs_followed: Option<usize>,
    thumbs_rows: std::ops::Range<usize>,
}

impl DocView {
    pub fn new(id: u64, doc: Arc<Document>, pos: Option<&Position>, defaults: (ZoomMode, f32, bool, bool)) -> DocView {
        let title = doc.path().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "DjVu".into());
        let (zoom_mode, zoom, facing, cover) = defaults;
        let mut v = DocView {
            id,
            doc,
            title,
            rotation: Quarter::NONE,
            zoom_mode,
            zoom,
            facing,
            cover,
            tool: Tool::Hand,
            current_page: 0,
            search: Search::default(),
            hover_link: None,
            layout: Layout::default(),
            textures: HashMap::new(),
            tiles: HashMap::new(),
            tiles_pending: HashSet::new(),
            tiled_pages: HashSet::new(),
            pending: HashSet::new(),
            thumbs: HashMap::new(),
            thumbs_pending: HashSet::new(),
            words: HashMap::new(),
            links: HashMap::new(),
            text_pending: HashSet::new(),
            pending_offset: None,
            pending_page: None,
            offset: Vec2::ZERO,
            viewport: Rect::NOTHING,
            inner_rect: Rect::NOTHING,
            selection: None,
            context_page: None,
            back: Vec::new(),
            forward: Vec::new(),
            failed_pages: HashSet::new(),
            thumbs_followed: None,
            thumbs_rows: 0..0,
        };
        if let Some(p) = pos {
            v.zoom_mode = p.zoom_mode;
            v.zoom = p.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
            v.rotation = Quarter::from_turns(i32::from(p.rotation));
            v.pending_page = Some(p.page.min(v.page_count().saturating_sub(1)));
        }
        v
    }

    pub fn path(&self) -> PathBuf {
        self.doc.path().to_path_buf()
    }

    pub fn page_count(&self) -> usize {
        self.doc.page_count()
    }

    pub fn position(&self) -> Position {
        Position {
            path: self.path(),
            page: self.current_page,
            zoom_mode: self.zoom_mode,
            zoom: self.zoom,
            rotation: self.rotation.turns(),
        }
    }

    /// The zoom in effect (1.0 = actual size), whatever the mode.
    pub fn effective_zoom(&self) -> f32 {
        self.layout.zooms.get(self.current_page).copied().unwrap_or(self.zoom)
    }

    // ---- navigation -------------------------------------------------------------------------

    /// Scroll so `page` is at the top. Records history when `remember` is set.
    pub fn go_to(&mut self, page: usize, remember: bool) {
        let page = page.min(self.page_count().saturating_sub(1));
        if remember && page != self.current_page {
            self.back.push(self.current_page);
            self.forward.clear();
            if self.back.len() > 100 {
                self.back.remove(0);
            }
        }
        match self.layout.rects.get(page) {
            Some(r) => {
                self.pending_offset = Some(vec2(self.offset.x, (r.min.y - MARGIN).max(0.0)));
                self.current_page = page;
            }
            None => self.pending_page = Some(page),
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn go_back(&mut self) {
        if let Some(p) = self.back.pop() {
            self.forward.push(self.current_page);
            self.go_to(p, false);
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(p) = self.forward.pop() {
            self.back.push(self.current_page);
            self.go_to(p, false);
        }
    }

    /// Pages per step for Next/Previous page (2 in facing mode).
    fn step(&self) -> usize {
        if self.facing { 2 } else { 1 }
    }

    pub fn next_page(&mut self) {
        let p = if self.facing && self.cover && self.current_page == 0 { 1 } else { self.current_page + self.step() };
        self.go_to(p.min(self.page_count().saturating_sub(1)), false);
    }

    pub fn prev_page(&mut self) {
        let p = if self.facing && self.cover && self.current_page <= 2 {
            0
        } else {
            self.current_page.saturating_sub(self.step())
        };
        self.go_to(p, false);
    }

    /// Scroll by a fraction of the viewport height (negative = up).
    pub fn scroll_screens(&mut self, screens: f32) {
        let y = (self.offset.y + screens * self.viewport.height().max(1.0)).max(0.0);
        self.pending_offset = Some(vec2(self.offset.x, y));
    }

    pub fn scroll_by(&mut self, delta: Vec2) {
        self.pending_offset = Some((self.offset + delta).max(Vec2::ZERO));
    }

    // ---- zoom and rotation ------------------------------------------------------------------

    pub fn set_zoom_mode(&mut self, mode: ZoomMode) {
        let page = self.current_page;
        self.zoom_mode = mode;
        self.relayout_keeping(page);
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        let page = self.current_page;
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom_mode = ZoomMode::Fixed;
        self.relayout_keeping(page);
    }

    pub fn zoom_in(&mut self) {
        let z = self.effective_zoom();
        let next = ZOOM_STEPS.iter().copied().find(|&s| s > z * 1.01).unwrap_or(MAX_ZOOM);
        self.set_zoom(next);
    }

    pub fn zoom_out(&mut self) {
        let z = self.effective_zoom();
        let prev = ZOOM_STEPS.iter().rev().copied().find(|&s| s < z * 0.99).unwrap_or(MIN_ZOOM);
        self.set_zoom(prev);
    }

    pub fn rotate(&mut self, cw: bool) {
        let page = self.current_page;
        self.rotation = if cw { self.rotation.cw() } else { self.rotation.ccw() };
        self.thumbs.clear();
        self.relayout_keeping(page);
    }

    pub fn set_facing(&mut self, facing: bool, cover: bool) {
        let page = self.current_page;
        self.facing = facing;
        self.cover = cover;
        self.relayout_keeping(page);
    }

    fn relayout_keeping(&mut self, page: usize) {
        self.layout.key = None;
        self.pending_page = Some(page);
        self.selection = None;
    }

    // ---- layout -----------------------------------------------------------------------------

    fn rows(&self) -> Vec<Vec<usize>> {
        let n = self.page_count();
        if !self.facing {
            return (0..n).map(|i| vec![i]).collect();
        }
        let mut rows = Vec::with_capacity(n / 2 + 1);
        let mut i = 0;
        if self.cover && n > 0 {
            rows.push(vec![0]);
            i = 1;
        }
        while i < n {
            rows.push(if i + 1 < n { vec![i, i + 1] } else { vec![i] });
            i += 2;
        }
        rows
    }

    fn ensure_layout(&mut self, avail: Vec2) {
        let key = LayoutKey {
            avail: vec2(avail.x.round(), avail.y.round()),
            mode: self.zoom_mode,
            zoom: self.zoom,
            rotation: self.rotation,
            facing: self.facing,
            cover: self.cover,
        };
        if self.layout.key == Some(key) {
            return;
        }
        let rows = self.rows();
        let inches: Vec<(f32, f32)> = self.doc.pages().iter().map(|m| m.display_inches(self.rotation)).collect();
        let size_in = |i: usize| inches.get(i).copied().unwrap_or((8.5, 11.0));
        // Fit modes size every row on its own (a wide plate between book pages doesn't shrink
        // the book), like WinDjView; a fixed zoom applies to all pages.
        let row_zoom = |r: &Vec<usize>| -> f32 {
            let w: f32 = r.iter().map(|&i| size_in(i).0).sum();
            let gaps = GAP * r.len().saturating_sub(1) as f32;
            let fit_w = (avail.x - 2.0 * MARGIN - gaps).max(50.0) / (w.max(0.01) * PT_PER_INCH);
            let z = match self.zoom_mode {
                ZoomMode::FitWidth => fit_w,
                ZoomMode::FitPage => {
                    let h = r.iter().map(|&i| size_in(i).1).fold(0.0, f32::max);
                    fit_w.min((avail.y - 2.0 * MARGIN).max(50.0) / (h.max(0.01) * PT_PER_INCH))
                }
                ZoomMode::Fixed => self.zoom,
            };
            if z.is_finite() { z.clamp(MIN_ZOOM, MAX_ZOOM) } else { 1.0 }
        };
        let zooms: Vec<f32> = rows.iter().map(row_zoom).collect();
        let row_w = |r: &Vec<usize>, z: f32| {
            r.iter().map(|&i| size_in(i).0 * z * PT_PER_INCH).sum::<f32>() + GAP * r.len().saturating_sub(1) as f32
        };
        let content_w = rows.iter().zip(&zooms).map(|(r, &z)| row_w(r, z)).fold(0.0, f32::max) + 2.0 * MARGIN;
        let content_w = content_w.max(avail.x);
        let mut rects = vec![Rect::NOTHING; self.page_count()];
        let mut page_zoom = vec![1.0; self.page_count()];
        let mut y = MARGIN;
        for (r, &z) in rows.iter().zip(&zooms) {
            let scale = z * PT_PER_INCH;
            let h = r.iter().map(|&i| size_in(i).1 * scale).fold(0.0, f32::max);
            let mut x = ((content_w - row_w(r, z)) / 2.0).max(MARGIN);
            for &i in r {
                let (w_in, h_in) = size_in(i);
                let (w, ph) = (w_in * scale, h_in * scale);
                if let Some(slot) = rects.get_mut(i) {
                    *slot = Rect::from_min_size(pos2(x, y + (h - ph) / 2.0), vec2(w, ph));
                }
                if let Some(slot) = page_zoom.get_mut(i) {
                    *slot = z;
                }
                x += w + GAP;
            }
            y += h + GAP;
        }
        self.layout = Layout { key: Some(key), rects, size: vec2(content_w, y - GAP + MARGIN), zooms: page_zoom };
        if let Some(p) = self.pending_page.take() {
            self.go_to(p, false);
        }
    }

    /// Pages whose content rectangles meet `area`.
    fn pages_in(&self, area: Rect) -> Vec<usize> {
        let rects = &self.layout.rects;
        // Rows are stacked top to bottom, so the first candidate can be found by bisection.
        let start = rects.partition_point(|r| r.max.y < area.min.y).saturating_sub(1);
        let mut out = Vec::new();
        for (i, r) in rects.iter().enumerate().skip(start) {
            if r.min.y > area.max.y {
                break;
            }
            if r.intersects(area) {
                out.push(i);
            }
        }
        out
    }

    fn total_rotation(&self, page: usize) -> Quarter {
        self.doc.pages().get(page).map_or(Quarter::NONE, |m| m.rotation).then(self.rotation)
    }

    /// An engine rectangle of `page` in content space.
    fn to_content(&self, page: usize, r: NRect) -> Option<Rect> {
        let pr = self.layout.rects.get(page)?;
        let d = r.rotated(self.total_rotation(page));
        Some(Rect::from_min_size(
            pr.min + vec2(d.x * pr.width(), d.y * pr.height()),
            vec2(d.w * pr.width(), d.h * pr.height()),
        ))
    }

    // ---- results from the workers -----------------------------------------------------------

    pub fn on_done(&mut self, done: Done, ctx: &egui::Context) {
        match done {
            Done::Render { page, width, rotation, kind, image, .. } => match image {
                Ok(img) => {
                    let ci =
                        egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
                    match kind {
                        Kind::Page => {
                            self.pending.remove(&(page, width, rotation));
                            let tex = ctx.load_texture(format!("p{}-{page}", self.id), ci, TextureOptions::LINEAR);
                            self.textures.insert(page, PageTex { tex, width, rotation });
                            self.failed_pages.remove(&page);
                        }
                        Kind::Thumb => {
                            self.thumbs_pending.remove(&(page, rotation));
                            if rotation == self.rotation {
                                let tex = ctx.load_texture(format!("t{}-{page}", self.id), ci, TextureOptions::LINEAR);
                                self.thumbs.insert(page, (tex, rotation));
                            }
                        }
                    }
                }
                Err(e) => {
                    log::warn!("{}: page {}: {e}", self.title, page + 1);
                    self.failed_pages.insert(page);
                }
            },
            Done::Tile { page, width, rotation, col, row, image, .. } => {
                let key = (page, width, rotation, col, row);
                self.tiles_pending.remove(&key);
                match image {
                    Ok(img) => {
                        let ci = egui::ColorImage::from_rgba_unmultiplied(
                            [img.width as usize, img.height as usize],
                            &img.rgba,
                        );
                        let tex =
                            ctx.load_texture(format!("tile{}-{page}-{col}-{row}", self.id), ci, TextureOptions::LINEAR);
                        self.tiles.insert(key, tex);
                    }
                    Err(e) => log::warn!("{}: page {} tile {col},{row}: {e}", self.title, page + 1),
                }
            }
            Done::Text { page, words, links, .. } => {
                self.text_pending.remove(&page);
                self.words.insert(page, Arc::new(words));
                self.links.insert(page, links);
            }
            Done::SearchHits { generation, page, hits, .. } if generation == self.search.generation => {
                let at = self.search.hits.partition_point(|h| h.page < page);
                let n = hits.len();
                self.search.hits.splice(at..at, hits);
                match self.search.current {
                    Some(c) if c >= at => self.search.current = Some(c + n),
                    None => {
                        // The first hits found start at the current page: show them.
                        self.search.current = Some(at);
                        self.reveal_hit(at);
                    }
                    _ => {}
                }
            }
            Done::SearchFinished { generation, .. } if generation == self.search.generation => {
                self.search.running = false;
            }
            _ => {}
        }
    }

    // ---- search -----------------------------------------------------------------------------

    pub fn start_search(&mut self, pool: &Pool) {
        self.stop_search();
        self.search.hits.clear();
        self.search.current = None;
        self.search.generation += 1;
        self.search.searched = self.search.options.clone();
        if self.search.options.query.trim().is_empty() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.search.cancel = Some(cancel.clone());
        self.search.running = true;
        pool.search(
            self.id,
            self.search.generation,
            self.doc.clone(),
            self.search.options.clone(),
            self.current_page,
            cancel,
        );
    }

    pub fn stop_search(&mut self) {
        if let Some(c) = self.search.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.search.running = false;
    }

    pub fn clear_search(&mut self) {
        self.stop_search();
        self.search.hits.clear();
        self.search.current = None;
        self.search.generation += 1;
    }

    pub fn next_hit(&mut self, forward: bool) {
        let n = self.search.hits.len();
        if n == 0 {
            return;
        }
        let i = match self.search.current {
            Some(c) if forward => (c + 1) % n,
            Some(c) => (c + n - 1) % n,
            None => 0,
        };
        self.search.current = Some(i);
        self.reveal_hit(i);
    }

    pub fn reveal_hit(&mut self, i: usize) {
        let Some(hit) = self.search.hits.get(i) else { return };
        let page = hit.page;
        let first = hit.rects.first().copied();
        if self.layout.rects.get(page).is_none() {
            self.pending_page = Some(page);
            return;
        }
        let y = first.and_then(|r| self.to_content(page, r)).map_or_else(
            || self.layout.rects.get(page).map_or(0.0, |r| r.min.y),
            |r| r.min.y - self.viewport.height() / 3.0,
        );
        self.pending_offset = Some(vec2(self.offset.x, y.max(0.0)));
        self.current_page = page;
    }

    // ---- selection --------------------------------------------------------------------------

    /// The selected words, page by page.
    fn selected_words(&self) -> Vec<(usize, Vec<&Word>)> {
        let Some((a, b)) = self.selection else { return Vec::new() };
        let sel = Rect::from_two_pos(a, b);
        let mut out = Vec::new();
        for page in self.pages_in(sel) {
            let Some(words) = self.words.get(&page) else { continue };
            let picked: Vec<&Word> =
                words.iter().filter(|w| self.to_content(page, w.rect).is_some_and(|r| r.intersects(sel))).collect();
            if !picked.is_empty() {
                out.push((page, picked));
            }
        }
        out
    }

    pub fn selected_text(&self) -> String {
        let mut s = String::new();
        for (_, words) in self.selected_words() {
            let owned: Vec<Word> = words.into_iter().cloned().collect();
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(&djcraft_core::join_words(&owned));
        }
        s
    }

    pub fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
    }

    // ---- drawing ----------------------------------------------------------------------------

    pub fn show(&mut self, ui: &mut Ui, pool: &Pool, actions: &mut Vec<Action>) {
        let avail = ui.available_size();
        self.ensure_layout(avail);
        let ppp = ui.ctx().pixels_per_point();
        let max_side = ui.input(|i| i.max_texture_side).clamp(1024, 8192) as f32;

        // Ctrl + wheel / pinch: zoom around the pointer.
        let zoom_delta = ui.input(|i| i.zoom_delta());
        let pointer = ui.input(|i| i.pointer.hover_pos());
        if (zoom_delta - 1.0).abs() > 1e-4
            && let Some(p) = pointer.filter(|p| self.inner_rect.contains(*p))
        {
            self.zoom_around(p, self.effective_zoom() * zoom_delta, avail);
        }

        let hand = self.tool == Tool::Hand;
        let mut area = egui::ScrollArea::both().id_salt(("doc", self.id)).auto_shrink(false).scroll_source(
            egui::scroll_area::ScrollSource {
                scroll_bar: true,
                drag: if hand { egui::scroll_area::DragScroll::Always } else { egui::scroll_area::DragScroll::Never },
                mouse_wheel: true,
            },
        );
        if let Some(off) = self.pending_offset.take() {
            area = area.scroll_offset(off);
        }
        let dark = ui.visuals().dark_mode;
        self.hover_link = None;
        let out = area.show_viewport(ui, |ui, viewport| {
            let origin = ui.max_rect().min;
            let content = Rect::from_min_size(origin, self.layout.size);
            let sense = if hand { Sense::click() } else { Sense::click_and_drag() };
            let resp = ui.allocate_rect(content, sense);
            let painter = ui.painter_at(ui.clip_rect());
            let prefetch = viewport.expand2(vec2(0.0, viewport.height() * 0.75));
            let visible = self.pages_in(viewport);
            let near = self.pages_in(prefetch);

            // Ask for what's missing: visible pages first (the queue is LIFO, so push them last).
            let mut wanted = HashSet::new();
            let mut wanted_tiles = HashSet::new();
            let mut tiled: HashMap<usize, u32> = HashMap::new();
            for &page in near.iter().filter(|p| !visible.contains(p)).chain(visible.iter()) {
                let Some(r) = self.layout.rects.get(page).copied() else { continue };
                let w = (r.width() * ppp).round().max(1.0);
                let h = (r.height() * ppp).round().max(1.0);
                // A texture can't exceed the GPU limit. Big pages get a preview texture and, where
                // the window shows them, sharp tiles on top.
                let limit = TILED_ABOVE.min(max_side);
                let is_tiled = w > limit || h > limit;
                let side = if is_tiled { PREVIEW_SIDE } else { max_side };
                let fit = (side / w).min(side / h).min(1.0);
                let width = (w * fit).floor().max(1.0) as u32;
                if is_tiled && visible.contains(&page) {
                    let full = w as u32;
                    tiled.insert(page, full);
                    self.tiled_pages.insert(page);
                    let k = w / r.width();
                    let vis = r.intersect(viewport);
                    let cols = (w / TILE as f32).ceil() as u32;
                    let rows = (h / TILE as f32).ceil() as u32;
                    let cell =
                        |v: f32, n: u32| ((v * k / TILE as f32).floor().max(0.0) as u32).min(n.saturating_sub(1));
                    let (c0, c1) = (cell(vis.min.x - r.min.x, cols), cell(vis.max.x - r.min.x - 0.5, cols));
                    let (r0, r1) = (cell(vis.min.y - r.min.y, rows), cell(vis.max.y - r.min.y - 0.5, rows));
                    for row in r0..=r1 {
                        for col in c0..=c1 {
                            let key = (page, full, self.rotation, col, row);
                            wanted_tiles.insert(key);
                            if !self.tiles.contains_key(&key) && self.tiles_pending.insert(key) {
                                pool.submit(Job::Tile {
                                    view: self.id,
                                    doc: self.doc.clone(),
                                    page,
                                    width: full,
                                    rotation: self.rotation,
                                    col,
                                    row,
                                });
                            }
                        }
                    }
                }
                let key = (page, width, self.rotation);
                wanted.insert(key);
                let fresh = self.textures.get(&page).is_some_and(|t| t.width == width && t.rotation == self.rotation);
                if !fresh && !self.pending.contains(&key) && !self.failed_pages.contains(&page) {
                    self.pending.insert(key);
                    pool.submit(Job::Render {
                        view: self.id,
                        doc: self.doc.clone(),
                        page,
                        width,
                        rotation: self.rotation,
                        kind: Kind::Page,
                    });
                }
            }
            let id = self.id;
            pool.retain(|j| match j {
                Job::Render { view, page, width, rotation, kind: Kind::Page, .. } if *view == id => {
                    wanted.contains(&(*page, *width, *rotation))
                }
                _ => true,
            });
            self.pending.retain(|k| wanted.contains(k));
            self.textures.retain(|p, _| near.contains(p));
            pool.retain(|j| match j {
                Job::Tile { view, page, width, rotation, col, row, .. } if *view == id => {
                    wanted_tiles.contains(&(*page, *width, *rotation, *col, *row))
                }
                _ => true,
            });
            self.tiles_pending.retain(|k| wanted_tiles.contains(k));
            // Keep the tiles of the zoom on screen; others go once their page is untiled or away.
            let rot = self.rotation;
            self.tiles.retain(|k, _| tiled.get(&k.0) == Some(&k.1) && k.2 == rot);
            let gone: Vec<usize> = self.tiled_pages.iter().copied().filter(|p| !tiled.contains_key(p)).collect();
            for p in gone {
                self.tiled_pages.remove(&p);
                self.doc.forget_tiles(p);
            }
            for &page in &visible {
                if !self.words.contains_key(&page) && self.text_pending.insert(page) {
                    pool.submit(Job::Text { view: self.id, doc: self.doc.clone(), page });
                }
            }

            // Pages.
            let shadow = if dark { Color32::from_black_alpha(160) } else { Color32::from_black_alpha(60) };
            for &page in &visible {
                let Some(r) = self.layout.rects.get(page) else { continue };
                let screen = r.translate(origin.to_vec2());
                painter.rect_filled(screen.translate(vec2(2.0, 3.0)), 0.0, shadow);
                painter.rect_filled(screen, 0.0, Color32::WHITE);
                match self.textures.get(&page) {
                    Some(t) => {
                        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                        painter.image(t.tex.id(), screen, uv, Color32::WHITE);
                        if let Some(&full) = tiled.get(&page) {
                            let k = screen.width() / full.max(1) as f32;
                            for ((p, w, rot, col, row), tex) in &self.tiles {
                                if *p != page || *w != full || *rot != self.rotation {
                                    continue;
                                }
                                let size = tex.size_vec2() * k;
                                let min = screen.min + vec2((*col * TILE) as f32, (*row * TILE) as f32) * k;
                                painter.image(tex.id(), Rect::from_min_size(min, size), uv, Color32::WHITE);
                            }
                        }
                    }
                    None if self.failed_pages.contains(&page) => {
                        painter.text(
                            screen.center(),
                            egui::Align2::CENTER_CENTER,
                            crate::tl!("This page could not be decoded"),
                            egui::FontId::proportional(14.0),
                            Color32::DARK_RED,
                        );
                    }
                    None => {
                        painter.text(
                            screen.center(),
                            egui::Align2::CENTER_CENTER,
                            "…",
                            egui::FontId::proportional(24.0),
                            Color32::GRAY,
                        );
                    }
                }
            }

            // Search hits.
            let current_hit = self.search.current;
            let from = self.search.hits.partition_point(|h| visible.first().is_some_and(|&f| h.page < f));
            for (i, hit) in self.search.hits.iter().enumerate().skip(from) {
                if visible.last().is_some_and(|&l| hit.page > l) {
                    break;
                }
                let color = if Some(i) == current_hit {
                    Color32::from_rgba_unmultiplied(255, 140, 0, 110)
                } else {
                    Color32::from_rgba_unmultiplied(255, 230, 0, 90)
                };
                for r in &hit.rects {
                    if let Some(c) = self.to_content(hit.page, *r) {
                        painter.rect_filled(c.translate(origin.to_vec2()).expand(1.0), 1.0, color);
                    }
                }
            }

            // Selection.
            if !hand {
                if resp.drag_started()
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    let c = p - origin.to_vec2();
                    self.selection = Some((c, c));
                }
                if resp.dragged()
                    && let (Some(p), Some((a, _))) = (resp.interact_pointer_pos(), self.selection)
                {
                    self.selection = Some((a, p - origin.to_vec2()));
                    // Scroll when dragging past the edge.
                    let edge = 24.0;
                    let mut d = Vec2::ZERO;
                    if p.y > viewport.max.y + origin.y - edge {
                        d.y = 12.0;
                    } else if p.y < viewport.min.y + origin.y + edge {
                        d.y = -12.0;
                    }
                    if d != Vec2::ZERO {
                        ui.scroll_with_delta(-d);
                    }
                }
                if self.selection.is_some() {
                    let fill = Color32::from_rgba_unmultiplied(40, 110, 255, 70);
                    for (page, words) in self.selected_words() {
                        for w in words {
                            if let Some(c) = self.to_content(page, w.rect) {
                                painter.rect_filled(c.translate(origin.to_vec2()), 0.0, fill);
                            }
                        }
                    }
                    if resp.dragged()
                        && let Some((a, b)) = self.selection
                    {
                        let r = Rect::from_two_pos(a, b).translate(origin.to_vec2());
                        painter.rect_stroke(
                            r,
                            0.0,
                            Stroke::new(1.0, Color32::from_rgb(40, 110, 255)),
                            StrokeKind::Inside,
                        );
                    }
                }
            }

            // Links.
            let mut clicked_link = None;
            if let Some(p) = resp.hover_pos() {
                let c = p - origin.to_vec2();
                'pages: for &page in &visible {
                    let Some(links) = self.links.get(&page) else { continue };
                    for l in links {
                        if self.to_content(page, l.rect).is_some_and(|r| r.contains(c)) {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            self.hover_link = Some(l.tooltip.clone());
                            if resp.clicked() {
                                clicked_link = Some((page, l.target.clone()));
                            }
                            break 'pages;
                        }
                    }
                }
                if self.hover_link.is_none() && !hand {
                    ui.ctx().set_cursor_icon(CursorIcon::Text);
                }
            }
            if resp.clicked() && clicked_link.is_none() && !hand {
                self.selection = None;
            }
            if let Some((page, target)) = clicked_link {
                match target {
                    LinkTarget::Page(p) => self.go_to(p, true),
                    LinkTarget::Relative(d) => {
                        let p = (page as i64 + d).clamp(0, self.page_count() as i64 - 1);
                        self.go_to(usize::try_from(p).unwrap_or(0), true);
                    }
                    LinkTarget::External(url) => actions.push(Action::OpenExternal(url)),
                }
            }

            // Context menu.
            if resp.secondary_clicked()
                && let Some(p) = resp.interact_pointer_pos()
            {
                self.context_page =
                    self.pages_in(Rect::from_center_size(p - origin.to_vec2(), Vec2::splat(1.0))).first().copied();
            }
            resp.context_menu(|ui| {
                if ui
                    .add_enabled(self.selection.is_some(), egui::Button::new(crate::tl!("Copy selected text")))
                    .clicked()
                {
                    ui.ctx().copy_text(self.selected_text());
                    ui.close();
                }
                if let Some(page) = self.context_page {
                    if ui.button(crate::tl!("Copy page text")).clicked() {
                        match self.doc.page_text(page) {
                            Ok(t) if !t.is_empty() => ui.ctx().copy_text(t),
                            _ => actions.push(Action::Message(crate::tl!("This page has no text layer").to_string())),
                        }
                        ui.close();
                    }
                    if ui.button(crate::tl!("Export page as PNG…")).clicked() {
                        actions.push(Action::ExportPage(page));
                        ui.close();
                    }
                }
            });
            (visible, viewport)
        });
        let (visible, viewport) = out.inner;
        self.offset = out.state.offset;
        self.viewport = viewport;
        self.inner_rect = out.inner_rect;
        // The current page: the one at a third of the way down the window.
        let probe = viewport.min.y + viewport.height() / 3.0;
        if let Some(&p) = visible.iter().find(|&&p| self.layout.rects.get(p).is_some_and(|r| r.max.y >= probe)) {
            self.current_page = p;
        }
    }

    /// Change the zoom so the page point under `pointer` stays put.
    fn zoom_around(&mut self, pointer: Pos2, zoom: f32, avail: Vec2) {
        let local = pointer - self.inner_rect.min;
        let c = self.offset + local;
        let anchor = self
            .pages_in(Rect::from_center_size(pos2(c.x, c.y), Vec2::splat(1.0)))
            .first()
            .copied()
            .or(Some(self.current_page));
        let frac = anchor.and_then(|p| self.layout.rects.get(p).map(|r| (p, (c - r.min.to_vec2()) / r.size())));
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom_mode = ZoomMode::Fixed;
        self.layout.key = None;
        self.ensure_layout(avail);
        if let Some((p, f)) = frac
            && let Some(r) = self.layout.rects.get(p)
        {
            let new_c = r.min.to_vec2() + f * r.size();
            self.pending_offset = Some((new_c - local).max(Vec2::ZERO));
        }
    }

    /// The thumbnails panel.
    pub fn thumbnails(&mut self, ui: &mut Ui, pool: &Pool) {
        let n = self.page_count();
        let aspect = |i: usize| {
            self.doc.pages().get(i).map_or(1.3, |m| {
                let (w, h) = m.display_inches(self.rotation);
                (h / w.max(0.01)).clamp(0.2, 5.0)
            })
        };
        let pal = crate::theme::palette(ui);
        let width = (ui.available_width() - 70.0).clamp(40.0, THUMB_WIDTH);
        // Rows have one height (the tallest page sets it) so the list can be virtualised.
        let tallest = (0..n.min(2000)).map(aspect).fold(0.0, f32::max).max(0.5);
        let row_h = width * tallest.min(1.6) + 40.0;
        let ppp = ui.ctx().pixels_per_point();
        let mut clicked = None;
        let mut wanted = HashSet::new();
        let current = self.current_page;
        let mut area = egui::ScrollArea::vertical().id_salt(("thumbs", self.id)).auto_shrink(false);
        // Follow the page being read, unless its thumbnail is already in view.
        if self.thumbs_followed != Some(current) {
            self.thumbs_followed = Some(current);
            let rows = &self.thumbs_rows;
            let inside = current > rows.start && current + 1 < rows.end;
            if !inside {
                let spacing = ui.spacing().item_spacing.y;
                area = area.vertical_scroll_offset((current as f32 * (row_h + spacing) - row_h).max(0.0));
            }
        }
        let mut shown = 0..0;
        area.show_rows(ui, row_h, n, |ui, range| {
            shown = range.clone();
            for i in range {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let a = aspect(i).min(1.6);
                let w = if aspect(i) > 1.6 { width * 1.6 / aspect(i) } else { width };
                let img =
                    Rect::from_center_size(pos2(rect.center().x, rect.min.y + 10.0 + w * a / 2.0), vec2(w, w * a));
                let selected = i == current;
                let cell = Rect::from_min_max(
                    pos2(img.min.x - 10.0, rect.min.y + 3.0),
                    pos2(img.max.x + 10.0, rect.max.y - 3.0),
                );
                if selected {
                    let soft = if pal.dark { pal.panel } else { pal.accent_soft };
                    ui.painter().rect(cell, 6.0, soft, Stroke::new(2.0, pal.accent), StrokeKind::Inside);
                } else if resp.hovered() {
                    ui.painter().rect_filled(cell, 6.0, pal.hover);
                }
                ui.painter().rect_filled(img, 0.0, Color32::WHITE);
                match self.thumbs.get(&i) {
                    Some((tex, _)) => {
                        ui.painter().image(
                            tex.id(),
                            img,
                            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        let key = (i, self.rotation);
                        wanted.insert(key);
                        if self.thumbs_pending.insert(key) {
                            let px = (img.width() * ppp).round().max(16.0) as u32;
                            pool.submit(Job::Render {
                                view: self.id,
                                doc: self.doc.clone(),
                                page: i,
                                width: px,
                                rotation: self.rotation,
                                kind: Kind::Thumb,
                            });
                        }
                    }
                }
                ui.painter().rect_stroke(img, 0.0, Stroke::new(1.0, pal.border), StrokeKind::Outside);
                let label_y = rect.max.y - 15.0;
                if selected {
                    let pill = Rect::from_center_size(pos2(rect.center().x, label_y), vec2(36.0, 18.0));
                    ui.painter().rect_filled(pill, 4.0, pal.accent);
                }
                ui.painter().text(
                    pos2(rect.center().x, label_y),
                    egui::Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    egui::FontId::proportional(12.5),
                    if selected { pal.on_accent } else { pal.text },
                );
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
        self.thumbs_rows = shown;
        let id = self.id;
        pool.retain(|j| match j {
            Job::Render { view, page, rotation, kind: Kind::Thumb, .. } if *view == id => {
                wanted.contains(&(*page, *rotation))
            }
            _ => true,
        });
        self.thumbs_pending.retain(|k| wanted.contains(k));
        if self.thumbs.len() > MAX_THUMBS {
            let c = current as i64;
            self.thumbs.retain(|&p, _| (p as i64 - c).abs() < (MAX_THUMBS / 2) as i64);
        }
        if let Some(p) = clicked {
            self.go_to(p, true);
        }
    }

    /// Forget GPU textures (after a theme or scale change nothing is lost: they are re-rendered).
    pub fn drop_textures(&mut self) {
        self.textures.clear();
        self.tiles.clear();
        self.tiles_pending.clear();
        self.thumbs.clear();
        self.pending.clear();
        self.thumbs_pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_are_sorted_and_in_range() {
        assert!(ZOOM_STEPS.windows(2).all(|w| w[0] < w[1]));
        assert!(ZOOM_STEPS.iter().all(|&z| (MIN_ZOOM..=MAX_ZOOM).contains(&z)));
    }
}
