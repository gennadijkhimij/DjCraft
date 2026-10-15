//! Background work: a small pool renders pages and reads text layers; opening a file and searching
//! a document run on their own threads. Results come back over a channel and wake the UI.
//!
//! The render queue is LIFO: while the reader scrolls, the newest request (the page now on
//! screen) is served first, and [`Pool::retain`] drops requests for pages that scrolled away.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use djcraft_core::{Document, Image, Link, Quality, Quarter, SearchHit, SearchOptions, Word};

/// Which cache a render fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Page,
    Thumb,
}

pub enum Job {
    Render {
        view: u64,
        doc: Arc<Document>,
        page: usize,
        width: u32,
        rotation: Quarter,
        kind: Kind,
    },
    Text {
        view: u64,
        doc: Arc<Document>,
        page: usize,
    },
    /// One square of a page too big for one texture (see `Document::render_tile`).
    Tile {
        view: u64,
        doc: Arc<Document>,
        page: usize,
        width: u32,
        rotation: Quarter,
        col: u32,
        row: u32,
    },
}

impl Job {
    pub fn view(&self) -> u64 {
        match self {
            Job::Render { view, .. } | Job::Text { view, .. } | Job::Tile { view, .. } => *view,
        }
    }
}

/// Side length of render tiles, in pixels.
pub const TILE: u32 = 1024;

/// Reports `(done, total, note)` from a long task.
pub type Report<'a> = &'a dyn Fn(usize, usize, String);

pub enum Done {
    Render {
        view: u64,
        page: usize,
        width: u32,
        rotation: Quarter,
        kind: Kind,
        image: Result<Image, String>,
    },
    Text {
        view: u64,
        page: usize,
        words: Vec<Word>,
        links: Vec<Link>,
    },
    Opened {
        path: PathBuf,
        result: Result<Arc<Document>, String>,
    },
    SearchHits {
        view: u64,
        generation: u64,
        page: usize,
        hits: Vec<SearchHit>,
    },
    SearchFinished {
        view: u64,
        generation: u64,
    },
    Exported {
        path: PathBuf,
        result: Result<(), String>,
    },
    Tile {
        view: u64,
        page: usize,
        width: u32,
        rotation: Quarter,
        col: u32,
        row: u32,
        image: Result<Image, String>,
    },
    /// A long task (create, PDF, extract) moved on.
    TaskProgress {
        id: u64,
        done: usize,
        total: usize,
        note: String,
    },
    /// A long task ended: `Ok(file it made)`.
    TaskFinished {
        id: u64,
        result: Result<PathBuf, String>,
    },
}

fn export(doc: &Document, page: usize, rotation: Quarter, out: &std::path::Path) -> Result<(), String> {
    let meta = doc.page_meta(page).map_err(|e| e.to_string())?;
    let (w, _) = meta.rotation.then(rotation).apply_size((meta.width, meta.height));
    let img = doc.render(page, w, rotation, Quality::High).map_err(|e| e.to_string())?;
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let dpi_m = (f64::from(meta.dpi) / 0.0254).round() as u32;
    enc.set_pixel_dims(Some(png::PixelDimensions { xppu: dpi_m, yppu: dpi_m, unit: png::Unit::Meter }));
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&img.rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}

type Queue = Arc<(Mutex<VecDeque<Job>>, Condvar)>;

pub struct Pool {
    queue: Queue,
    tx: Sender<Done>,
    pub rx: Receiver<Done>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Pool {
    /// Start the workers. `wake` asks the UI for a repaint (called after every result).
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Pool {
        let (tx, rx) = channel();
        let queue: Queue = Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
        // The decoder parallelises inside a page too; a few workers keep the UI thread free.
        let n = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 4) - 1;
        for i in 0..n.max(1) {
            let (queue, tx, wake) = (queue.clone(), tx.clone(), wake.clone());
            let spawned =
                std::thread::Builder::new().name(format!("djcraft-render-{i}")).spawn(move || run(queue, tx, wake));
            if let Err(e) = spawned {
                log::error!("cannot start a render thread: {e}");
            }
        }
        Pool { queue, tx, rx, wake }
    }

    pub fn submit(&self, job: Job) {
        let (lock, cv) = &*self.queue;
        lock.lock().unwrap_or_else(PoisonError::into_inner).push_back(job);
        cv.notify_one();
    }

    /// Keep only the queued jobs `keep` accepts (drop renders that scrolled away, closed tabs).
    pub fn retain(&self, keep: impl FnMut(&Job) -> bool) {
        self.queue.0.lock().unwrap_or_else(PoisonError::into_inner).retain(keep);
    }

    /// Open `path` on its own thread.
    pub fn open(&self, path: PathBuf) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        let spawned = std::thread::Builder::new().name("djcraft-open".into()).spawn(move || {
            let result = djcraft_core::open(&path).map(Arc::new).map_err(|e| e.to_string());
            let _ = tx.send(Done::Opened { path, result });
            wake();
        });
        if let Err(e) = spawned {
            log::error!("cannot start the open thread: {e}");
        }
    }

    /// Render `page` at its native resolution and save it as PNG at `out`.
    pub fn export_png(&self, doc: Arc<Document>, page: usize, rotation: Quarter, out: PathBuf) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        let spawned = std::thread::Builder::new().name("djcraft-export".into()).spawn(move || {
            let result = export(&doc, page, rotation, &out);
            let _ = tx.send(Done::Exported { path: out, result });
            wake();
        });
        if let Err(e) = spawned {
            log::error!("cannot start the export thread: {e}");
        }
    }

    /// Run a long task on its own thread. `work` reports progress through its argument and
    /// returns the file it made; it should watch its own cancel flag.
    pub fn task(&self, id: u64, work: impl FnOnce(Report<'_>) -> Result<PathBuf, String> + Send + 'static) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        let spawned = std::thread::Builder::new().name("djcraft-task".into()).spawn(move || {
            let report = |done, total, note| {
                let _ = tx.send(Done::TaskProgress { id, done, total, note });
                wake();
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&report)))
                .unwrap_or_else(|_| Err("the task failed unexpectedly".to_string()));
            let _ = tx.send(Done::TaskFinished { id, result });
            wake();
        });
        if let Err(e) = spawned {
            log::error!("cannot start a task thread: {e}");
        }
    }

    /// Search the whole document from `start` (wrapping round), reporting hits page by page.
    /// Setting `cancel` stops it.
    pub fn search(
        &self,
        view: u64,
        generation: u64,
        doc: Arc<Document>,
        opts: SearchOptions,
        start: usize,
        cancel: Arc<AtomicBool>,
    ) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        let spawned = std::thread::Builder::new().name("djcraft-search".into()).spawn(move || {
            let n = doc.page_count();
            for k in 0..n {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let page = (start + k) % n;
                let hits = doc.search_page(page, &opts).unwrap_or_default();
                if !hits.is_empty() {
                    if tx.send(Done::SearchHits { view, generation, page, hits }).is_err() {
                        return;
                    }
                    wake();
                }
            }
            let _ = tx.send(Done::SearchFinished { view, generation });
            wake();
        });
        if let Err(e) = spawned {
            log::error!("cannot start the search thread: {e}");
        }
    }
}

fn run(queue: Queue, tx: Sender<Done>, wake: Arc<dyn Fn() + Send + Sync>) {
    loop {
        let job = {
            let (lock, cv) = &*queue;
            let mut q = lock.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(job) = q.pop_back() {
                    break job;
                }
                q = cv.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let done = match job {
            Job::Render { view, doc, page, width, rotation, kind } => {
                let quality = if kind == Kind::Thumb { Quality::Fast } else { Quality::High };
                let image = doc.render(page, width, rotation, quality).map_err(|e| e.to_string());
                Done::Render { view, page, width, rotation, kind, image }
            }
            Job::Text { view, doc, page } => {
                let words = doc.words(page).unwrap_or_default();
                let links = doc.links(page).unwrap_or_default();
                Done::Text { view, page, words, links }
            }
            Job::Tile { view, doc, page, width, rotation, col, row } => {
                let image = doc.render_tile(page, width, rotation, TILE, col, row).map_err(|e| e.to_string());
                Done::Tile { view, page, width, rotation, col, row, image }
            }
        };
        if tx.send(done).is_err() {
            return; // the UI is gone
        }
        wake();
    }
}
