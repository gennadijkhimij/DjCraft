//! DLL search hardening (Windows). The one place DjCraft uses `unsafe`: a single Win32 call.
//!
//! Static imports are already limited to System32 by the `/DEPENDENTLOADFLAG` linker flag (see
//! `build.rs`). This covers the DLLs loaded at run time (the GPU stack, file dialogs, shell
//! extensions): the current directory and the exe folder are dropped from the search path, so a
//! `dxgi.dll` planted next to a downloaded copy of DjCraft is never loaded.

#[cfg(windows)]
#[allow(unsafe_code)]
pub fn harden() {
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
    // SAFETY: plain Win32 call with a constant flag; no pointers, no Rust state involved.
    let ok = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if ok == 0 {
        log::warn!("SetDefaultDllDirectories failed; DLL search order not hardened");
    }
}

#[cfg(not(windows))]
pub fn harden() {}
