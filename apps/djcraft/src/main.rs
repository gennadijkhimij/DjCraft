//! DjCraft — portable DjVu viewer. `djcraft [file.djvu …]`

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod dll_hardening;
mod logging;
#[cfg(windows)]
mod print;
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

    // wgpu (Direct3D 12 / Vulkan / Metal) first; OpenGL when it can't start (old drivers, VMs,
    // remote desktop) or when DJCRAFT_RENDERER=gl asks for it.
    let want_gl = std::env::var("DJCRAFT_RENDERER").is_ok_and(|v| v.eq_ignore_ascii_case("gl"));
    let first = if want_gl { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu };
    let result = run(first, files.clone());
    if let Err(e) = result {
        log::error!("{first:?} renderer failed: {e}");
        if first == eframe::Renderer::Wgpu {
            log::info!("retrying with OpenGL");
            if let Err(e) = run(eframe::Renderer::Glow, files) {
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

fn run(renderer: eframe::Renderer, files: Vec<PathBuf>) -> eframe::Result {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(djcraft_ui::APP_NAME)
        .with_app_id("djcraft")
        .with_inner_size([1100.0, 800.0])
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, renderer, centered: true, ..Default::default() };
    eframe::run_native(
        djcraft_ui::APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(djcraft_ui::DjCraftApp::new(cc, files, printer())))),
    )
}
