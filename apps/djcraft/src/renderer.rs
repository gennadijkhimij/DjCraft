//! Picks the rendering backend and survives GPU drivers that kill the process.
//!
//! wgpu (Direct3D 12 / Vulkan / Metal) is tried first. Some drivers (seen with Intel UHD Vulkan,
//! `igvk64.dll`) crash the whole process with an access violation instead of returning an error,
//! so the `Err` fallback in `main` never runs. To survive that, a marker file is written to the
//! data folder before wgpu starts and removed once the first frames are drawn (or the run returns).
//! A marker left behind means the previous wgpu start died; from then on OpenGL is used and
//! remembered in `renderer.txt` (delete it, or set `DJCRAFT_RENDERER=wgpu`, to try wgpu again).
//!
//! `DJCRAFT_RENDERER=gl|wgpu` overrides everything for one run.
//!
//! On Windows wgpu is limited to Direct3D 12: by default it prefers Vulkan, and the Intel HD/UHD
//! Vulkan driver (`igvk64.dll`) kills the process on the very first start (seen on Intel HD 630,
//! driver 31.0.101.2140, and Intel UHD, 26.20.100.7926). Direct3D 12 is the native API there;
//! with no usable DX12 adapter wgpu returns an error and `main` falls back to OpenGL.
//! `WGPU_BACKEND` (e.g. `vulkan`) still overrides this for diagnostics.

use std::path::{Path, PathBuf};

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, wgpu::Backends};

/// wgpu backends DjCraft lets wgpu pick from; `env` is `WGPU_BACKEND`, already parsed.
pub fn wgpu_backends(env: Option<Backends>, windows: bool) -> Option<Backends> {
    match env {
        Some(b) => Some(b),
        None if windows => Some(Backends::DX12),
        None => None,
    }
}

/// Applies [`wgpu_backends`] to eframe's wgpu setup (no-op off Windows without `WGPU_BACKEND`).
pub fn limit_wgpu_backends(config: &mut WgpuConfiguration) {
    if let (Some(backends), WgpuSetup::CreateNew(setup)) =
        (wgpu_backends(Backends::from_env(), cfg!(windows)), &mut config.wgpu_setup)
    {
        setup.instance_descriptor.backends = backends;
    }
}

/// Left in the data folder while a wgpu run is in progress.
const MARKER: &str = "renderer-wgpu-running";
/// Remembered choice: contains `gl` once wgpu has crashed or failed on this machine.
const SAVED: &str = "renderer.txt";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Wgpu,
    Gl,
}

impl Backend {
    pub fn eframe(self) -> eframe::Renderer {
        match self {
            Self::Wgpu => eframe::Renderer::Wgpu,
            Self::Gl => eframe::Renderer::Glow,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// `DJCRAFT_RENDERER` asked for it.
    Env,
    /// `renderer.txt` says so (wgpu failed here before).
    Saved,
    /// The previous wgpu run left its marker: the process crashed.
    PreviousCrash,
    Default,
}

/// Parses the `DJCRAFT_RENDERER` override; unknown values are ignored.
pub fn parse_env(value: &str) -> Option<Backend> {
    match value.trim().to_ascii_lowercase().as_str() {
        "gl" | "glow" | "opengl" => Some(Backend::Gl),
        "wgpu" | "gpu" => Some(Backend::Wgpu),
        _ => None,
    }
}

/// The decision itself, without touching the file system.
pub fn choose(env: Option<Backend>, saved_gl: bool, marker_left: bool) -> (Backend, Reason) {
    if let Some(b) = env {
        (b, Reason::Env)
    } else if saved_gl {
        (Backend::Gl, Reason::Saved)
    } else if marker_left {
        (Backend::Gl, Reason::PreviousCrash)
    } else {
        (Backend::Wgpu, Reason::Default)
    }
}

pub struct Selector {
    dir: PathBuf,
}

impl Selector {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.to_path_buf() }
    }

    fn marker(&self) -> PathBuf {
        self.dir.join(MARKER)
    }

    fn saved(&self) -> PathBuf {
        self.dir.join(SAVED)
    }

    /// Reads the environment and the data folder and picks a backend. A crash marker is turned
    /// into a saved `gl` choice so the decision sticks.
    pub fn pick(&self) -> (Backend, Reason) {
        let env = std::env::var("DJCRAFT_RENDERER").ok().and_then(|v| parse_env(&v));
        let saved_gl = std::fs::read_to_string(self.saved()).is_ok_and(|s| parse_env(&s) == Some(Backend::Gl));
        let marker_left = self.marker().exists();
        let (backend, reason) = choose(env, saved_gl, marker_left);
        if marker_left {
            log::warn!("the previous wgpu run did not finish (GPU driver crash?); switching to OpenGL");
            self.remember_gl();
            let _ = std::fs::remove_file(self.marker());
        }
        (backend, reason)
    }

    /// Stores `gl` as this machine's renderer.
    pub fn remember_gl(&self) {
        if let Err(e) = std::fs::write(self.saved(), "gl\n") {
            log::warn!("cannot save renderer choice: {e}");
        }
    }

    /// Call right before a wgpu run; the marker is removed when the guard drops (after the first
    /// frames, on return or on unwinding). Only a hard crash leaves it behind.
    pub fn arm(&self) -> MarkerGuard {
        let path = self.marker();
        if let Err(e) = std::fs::write(&path, "wgpu run in progress\n") {
            log::warn!("cannot write renderer marker: {e}");
        }
        MarkerGuard(path)
    }
}

pub struct MarkerGuard(PathBuf);

impl Drop for MarkerGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("djcraft-renderer-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn windows_skips_vulkan() {
        assert_eq!(wgpu_backends(None, true), Some(Backends::DX12));
        assert_eq!(wgpu_backends(Some(Backends::VULKAN), true), Some(Backends::VULKAN));
        assert_eq!(wgpu_backends(None, false), None);
        let mut config = WgpuConfiguration::default();
        if let WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
            setup.instance_descriptor.backends = Backends::all();
        }
        limit_wgpu_backends(&mut config);
        if let WgpuSetup::CreateNew(setup) = &config.wgpu_setup
            && cfg!(windows)
            && Backends::from_env().is_none()
        {
            assert_eq!(setup.instance_descriptor.backends, Backends::DX12);
        }
    }

    #[test]
    fn env_values() {
        assert_eq!(parse_env("gl"), Some(Backend::Gl));
        assert_eq!(parse_env(" OpenGL\n"), Some(Backend::Gl));
        assert_eq!(parse_env("WGPU"), Some(Backend::Wgpu));
        assert_eq!(parse_env("vulkan"), None);
        assert_eq!(parse_env(""), None);
    }

    #[test]
    fn decision_order() {
        assert_eq!(choose(None, false, false), (Backend::Wgpu, Reason::Default));
        assert_eq!(choose(None, false, true), (Backend::Gl, Reason::PreviousCrash));
        assert_eq!(choose(None, true, false), (Backend::Gl, Reason::Saved));
        assert_eq!(choose(None, true, true), (Backend::Gl, Reason::Saved));
        // The manual override always wins, in both directions.
        assert_eq!(choose(Some(Backend::Wgpu), true, true), (Backend::Wgpu, Reason::Env));
        assert_eq!(choose(Some(Backend::Gl), false, false), (Backend::Gl, Reason::Env));
    }

    #[test]
    fn crash_marker_switches_to_gl_and_sticks() {
        let dir = temp("crash");
        let sel = Selector::new(&dir);
        // A run that returns normally leaves nothing behind.
        drop(sel.arm());
        assert!(!dir.join(MARKER).exists());
        // A crash: the guard never drops.
        std::mem::forget(sel.arm());
        assert!(dir.join(MARKER).exists());
        // Next start (only meaningful without the env override set on this machine).
        if std::env::var_os("DJCRAFT_RENDERER").is_none() {
            assert_eq!(sel.pick(), (Backend::Gl, Reason::PreviousCrash));
            assert!(!dir.join(MARKER).exists());
            assert_eq!(sel.pick(), (Backend::Gl, Reason::Saved));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clean_folder_uses_wgpu() {
        let dir = temp("clean");
        if std::env::var_os("DJCRAFT_RENDERER").is_none() {
            assert_eq!(Selector::new(&dir).pick(), (Backend::Wgpu, Reason::Default));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
