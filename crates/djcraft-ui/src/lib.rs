//! DjCraft desktop shell (egui). The engine is `djcraft-core`; nothing below this crate knows egui.

/// A UI string in the current language (`tl!("Open…")`). The English text is the catalog key.
#[macro_export]
macro_rules! tl {
    ($s:expr) => {
        $crate::i18n::t($s)
    };
}

mod app;
mod create_ui;
mod home;
pub mod i18n;
pub mod icons;
pub mod portable;
pub mod settings;
pub mod theme;
pub mod view;
mod worker;

pub use app::DjCraftApp;
pub use worker::Report;

/// What the platform printer gets when the reader asks to print.
pub struct PrintRequest {
    pub doc: std::sync::Arc<djcraft_core::Document>,
    pub title: String,
    /// 0-based, for "current page" printing.
    pub current_page: usize,
    pub rotation: djcraft_core::Quarter,
}

/// Printing after the dialog: reports progress, watches the cancel flag.
pub type PrintJob = Box<dyn FnOnce(Report<'_>, &std::sync::atomic::AtomicBool) -> Result<(), String> + Send>;

/// The platform's print dialog. Runs on the UI thread; `None` when the reader cancelled it.
pub type Printer = std::sync::Arc<dyn Fn(&PrintRequest) -> Option<PrintJob> + Send + Sync>;

/// Product name and version, for titles and the About box.
pub const APP_NAME: &str = "DjCraft";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HOMEPAGE: &str = "https://github.com/gennadijkhimij/DjCraft";
