//! DjCraft — portable DjVu viewer. `djcraft [file.djvu …]`

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod dll_hardening;
mod logging;
#[cfg(windows)]
mod print;
mod renderer;
#[cfg(test)]
mod windows_manifest;

use std::path::PathBuf;

const ICON_PNG: &[u8] = include_bytes!("../../../assets/app-icon/djcraft.png");

fn main() {
    dll_hardening::harden();
    let data_dir = djcraft_ui::portable::data_dir();
    logging::init(&data_dir);
    log::info!("{} {} starting; data folder {}", djcraft_ui::APP_NAME, djcraft_ui::VERSION, data_dir.display());

    let mut files = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--version" | "-V") => {
                println!("{} {}", djcraft_ui::APP_NAME, djcraft_ui::VERSION);
                return;
            }
            Some(s) if s.starts_with("--") => log::warn!("unknown option {s}"),
            _ => files.push(PathBuf::from(arg)),
        }
    }

    // wgpu first (Direct3D 12 only on Windows, see renderer::limit_wgpu_backends); OpenGL when it can't start (old drivers, VMs,
    // remote desktop), when a previous wgpu run crashed the process, or when DJCRAFT_RENDERER=gl.
    let selector = renderer::Selector::new(&data_dir);
    let (first, reason) = selector.pick();
    log::info!("renderer {first:?} ({reason:?})");
    let marker = (first == renderer::Backend::Wgpu).then(|| selector.arm());
    let result = run(first.eframe(), files.clone(), marker);
    if let Err(e) = result {
        log::error!("{first:?} renderer failed: {e}");
        if first == renderer::Backend::Wgpu {
            log::info!("retrying with OpenGL");
            if reason != renderer::Reason::Env {
                selector.remember_gl();
            }
            if let Err(e) = run(eframe::Renderer::Glow, files, None) {
                log::error!("OpenGL renderer failed too: {e}");
                std::process::exit(1);
            }
        } else {
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
fn printer() -> Option<djcraft_ui::Printer> {
    Some(print::printer())
}

#[cfg(not(windows))]
fn printer() -> Option<djcraft_ui::Printer> {
    None
}

/// Frames that must be drawn before the GPU start counts as survived.
const FRAMES_TO_TRUST_GPU: u32 = 3;

/// Wraps the app to drop the wgpu crash marker once the first frames are on screen: a later
/// kill (Task Manager, Windows shutdown) must not be mistaken for a driver crash at start-up.
struct Watched {
    app: djcraft_ui::DjCraftApp,
    marker: Option<renderer::MarkerGuard>,
    frames: u32,
}

impl eframe::App for Watched {
    fn logic(&mut self, ctx: &eframe::egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut eframe::egui::Ui, frame: &mut eframe::Frame) {
        if self.marker.is_some() {
            self.frames += 1;
            if self.frames > FRAMES_TO_TRUST_GPU {
                self.marker = None;
                log::info!("GPU renderer is up");
            } else {
                ui.ctx().request_repaint();
            }
        }
        self.app.ui(ui, frame);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.app.save(storage);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.app.on_exit(gl);
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        self.app.auto_save_interval()
    }

    fn clear_color(&self, visuals: &eframe::egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }

    fn persist_egui_memory(&self) -> bool {
        self.app.persist_egui_memory()
    }

    fn raw_input_hook(&mut self, ctx: &eframe::egui::Context, raw_input: &mut eframe::egui::RawInput) {
        self.app.raw_input_hook(ctx, raw_input);
    }
}

/// `marker` (wgpu runs only) is dropped — removing the crash marker — after the first frames, or
/// whenever `run_native` returns, so only a hard crash during start-up leaves it behind.
fn run(renderer: eframe::Renderer, files: Vec<PathBuf>, marker: Option<renderer::MarkerGuard>) -> eframe::Result {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(djcraft_ui::APP_NAME)
        .with_app_id("djcraft")
        .with_inner_size([1100.0, 800.0])
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }
    let mut options = eframe::NativeOptions { viewport, renderer, centered: true, ..Default::default() };
    renderer::limit_wgpu_backends(&mut options.wgpu_options);
    eframe::run_native(
        djcraft_ui::APP_NAME,
        options,
        Box::new(move |cc| {
            let app = djcraft_ui::DjCraftApp::new(cc, files, printer());
            Ok(Box::new(Watched { app, marker, frames: 0 }))
        }),
    )
}
