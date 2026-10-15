//! Windows only: embed the icon, version info and manifest into `djcraft.exe`, and harden how the
//! loader finds DLLs. On other targets this does nothing. A missing resource compiler is a warning
//! unless `DJCRAFT_REQUIRE_WINRES=1` (set by the release script). Pattern from PdfCraft.

#[path = "src/windows_manifest.rs"]
mod windows_manifest;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/app-icon/djcraft.ico");
    println!("cargo:rerun-if-changed=../../assets/app-icon/djcraft-document.ico");
    println!("cargo:rerun-if-changed=src/windows_manifest.rs");
    println!("cargo:rerun-if-env-changed=DJCRAFT_REQUIRE_WINRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // DLLs the exe imports are looked up in System32 only, never in the folder it was started
    // from (a portable app often runs from Downloads or a USB stick: classic DLL planting).
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/app-icon/djcraft.ico")
        .set_icon_with_id("../../assets/app-icon/djcraft-document.ico", "2")
        .set_manifest(windows_manifest::WINDOWS_MANIFEST)
        .set("ProductName", "DjCraft")
        .set("FileDescription", "DjCraft DjVu viewer")
        .set("CompanyName", "DjCraft contributors")
        .set("LegalCopyright", "Copyright (c) Gennadij Khimij and the DjCraft contributors. MIT OR Apache-2.0.")
        .set("OriginalFilename", "djcraft.exe")
        .set("InternalName", "djcraft")
        .set("ProductVersion", &version)
        .set("FileVersion", &version);
    if let Err(e) = res.compile() {
        if std::env::var_os("DJCRAFT_REQUIRE_WINRES").is_some() {
            println!("cargo::error=embedding Windows resources failed: {e}");
            return;
        }
        println!("cargo:warning=djcraft.exe built without icon/version resources: {e}");
    }
}
