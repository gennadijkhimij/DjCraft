//! Printing on Windows: the system Print dialog (`PrintDlgW`), then GDI on a background thread
//! (`StartDocW` … `StretchDIBits` … `EndDoc`). The second and last place DjCraft uses `unsafe`
//! (see AGENTS.md §1.6): plain Win32 calls with locally owned buffers.
//!
//! Each page is shrunk to the printable area when it is bigger (never enlarged past actual size),
//! centred, and turned a quarter when its orientation differs from the paper's.

#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use djcraft_core::{Quality, Quarter};
use djcraft_ui::{PrintJob, PrintRequest, Printer, Report, tl};
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteDC, GDI_ERROR, GetDeviceCaps, HALFTONE, HDC, HORZRES,
    LOGPIXELSX, LOGPIXELSY, SRCCOPY, SetBrushOrgEx, SetStretchBltMode, StretchDIBits, VERTRES,
};
use windows_sys::Win32::Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
use windows_sys::Win32::UI::Controls::Dialogs::{
    PD_ALLPAGES, PD_NOSELECTION, PD_PAGENUMS, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGW, PrintDlgW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;

/// The printer device context, moved to the printing thread (it is used by one thread at a time).
struct Dc(usize);

impl Dc {
    fn hdc(&self) -> HDC {
        self.0 as HDC
    }
}

impl Drop for Dc {
    fn drop(&mut self) {
        // SAFETY: the DC came from PrintDlgW with PD_RETURNDC and is deleted exactly once.
        unsafe { DeleteDC(self.hdc()) };
    }
}

pub fn printer() -> Printer {
    std::sync::Arc::new(dialog)
}

/// Show the Print dialog; `None` when the reader cancels it.
fn dialog(req: &PrintRequest) -> Option<PrintJob> {
    let n = req.doc.page_count();
    let max = u16::try_from(n).unwrap_or(u16::MAX);
    let current = u16::try_from(req.current_page + 1).unwrap_or(1).min(max);
    // SAFETY: PRINTDLGW is plain data; all-zero is its documented "unset" state.
    let mut pd: PRINTDLGW = unsafe { std::mem::zeroed() };
    pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
    // SAFETY: no arguments; returns the active window of this (UI) thread or null.
    pd.hwndOwner = unsafe { GetActiveWindow() } as HWND;
    pd.Flags = PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE | PD_ALLPAGES;
    pd.nMinPage = 1;
    pd.nMaxPage = max;
    pd.nFromPage = current;
    pd.nToPage = current;
    pd.nCopies = 1;
    // SAFETY: `pd` is initialised as the API requires and lives across the call.
    let ok = unsafe { PrintDlgW(&mut pd) };
    // The dialog's device settings are copied into the DC; free the handles either way.
    let (dev_mode, dev_names) = (pd.hDevMode, pd.hDevNames);
    // SAFETY: handles allocated by PrintDlgW (or null, which GlobalFree accepts).
    unsafe {
        GlobalFree(dev_mode);
        GlobalFree(dev_names);
    }
    if ok == 0 || pd.hDC.is_null() {
        return None;
    }
    let dc = Dc(pd.hDC as usize);
    let flags = pd.Flags;
    let (from, to) = if flags & PD_PAGENUMS != 0 {
        (usize::from(pd.nFromPage.max(1)) - 1, usize::from(pd.nToPage.max(pd.nFromPage)).min(n) - 1)
    } else {
        (0, n.saturating_sub(1))
    };
    let doc = req.doc.clone();
    let title = req.title.clone();
    let user = req.rotation;
    Some(Box::new(move |report: Report<'_>, cancel: &AtomicBool| {
        print_pages(&dc, &doc, &title, user, from, to, report, cancel)
    }))
}

#[allow(clippy::too_many_arguments)]
fn print_pages(
    dc: &Dc,
    doc: &djcraft_core::Document,
    title: &str,
    user: Quarter,
    from: usize,
    to: usize,
    report: Report<'_>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let hdc = dc.hdc();
    let name: Vec<u16> = title.encode_utf16().chain([0]).collect();
    // SAFETY: plain data, zero = unset.
    let mut di: DOCINFOW = unsafe { std::mem::zeroed() };
    di.cbSize = std::mem::size_of::<DOCINFOW>() as i32;
    di.lpszDocName = name.as_ptr();
    // SAFETY: valid DC and DOCINFOW; `name` outlives the call.
    if unsafe { StartDocW(hdc, &di) } <= 0 {
        return Err(tl!("The printer refused the document").to_string());
    }
    // SAFETY: valid DC; device capability queries.
    let (paper_w, paper_h, dpi_x, dpi_y) = unsafe {
        (
            GetDeviceCaps(hdc, HORZRES as i32),
            GetDeviceCaps(hdc, VERTRES as i32),
            GetDeviceCaps(hdc, LOGPIXELSX as i32),
            GetDeviceCaps(hdc, LOGPIXELSY as i32),
        )
    };
    let total = to + 1 - from;
    for (k, page) in (from..=to).enumerate() {
        if cancel.load(Ordering::Relaxed) {
            // SAFETY: valid DC with an open document.
            unsafe { AbortDoc(hdc) };
            return Err("cancelled".into());
        }
        report(k, total, crate_fmt_page(page));
        if let Err(e) = print_one(hdc, doc, page, user, (paper_w, paper_h), (dpi_x, dpi_y)) {
            // SAFETY: as above.
            unsafe { AbortDoc(hdc) };
            return Err(e);
        }
    }
    // SAFETY: valid DC with an open document.
    if unsafe { EndDoc(hdc) } <= 0 {
        return Err(tl!("The printer refused the document").to_string());
    }
    report(total, total, String::new());
    Ok(())
}

fn crate_fmt_page(page: usize) -> String {
    djcraft_ui::i18n::fmt("Page {page}", &[("page", &(page + 1))])
}

fn print_one(
    hdc: HDC,
    doc: &djcraft_core::Document,
    page: usize,
    user: Quarter,
    paper: (i32, i32),
    dpi: (i32, i32),
) -> Result<(), String> {
    let meta = doc.page_meta(page).map_err(|e| e.to_string())?;
    let (pw, ph) = (paper.0.max(1) as f64, paper.1.max(1) as f64);
    let (dx, dy) = (dpi.0.max(1) as f64, dpi.1.max(1) as f64);
    // Turn the page to the paper's orientation.
    let (iw, ih) = meta.display_inches(user);
    let turn = if (iw > ih) != (pw > ph) && (iw - ih).abs() > 0.01 { Quarter::CW90 } else { Quarter::NONE };
    let rot = user.then(turn);
    let (iw, ih) = meta.display_inches(rot);
    let (w_dev, h_dev) = (f64::from(iw) * dx, f64::from(ih) * dy);
    let s = (pw / w_dev).min(ph / h_dev).min(1.0);
    let (tw, th) = ((w_dev * s).round().max(1.0), (h_dev * s).round().max(1.0));
    let img = doc.render(page, tw as u32, rot, Quality::High).map_err(|e| e.to_string())?;
    // RGBA → BGRA for a 32-bit DIB.
    let mut bits = img.rgba;
    for px in bits.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    // SAFETY: plain data, zero = unset.
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: img.width as i32,
        biHeight: -(img.height as i32), // top-down rows
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..bmi.bmiHeader
    };
    let x = ((pw - tw) / 2.0).round() as i32;
    let y = ((ph - th) / 2.0).round() as i32;
    // SAFETY: valid DC with an open document; `bits` holds width×height×4 bytes as `bmi` says
    // and lives across the call.
    unsafe {
        if StartPage(hdc) <= 0 {
            return Err(tl!("The printer refused the page").to_string());
        }
        SetStretchBltMode(hdc, HALFTONE);
        SetBrushOrgEx(hdc, 0, 0, std::ptr::null_mut());
        let r = StretchDIBits(
            hdc,
            x,
            y,
            tw as i32,
            th as i32,
            0,
            0,
            img.width as i32,
            img.height as i32,
            bits.as_ptr().cast(),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if r == 0 || r == GDI_ERROR {
            return Err(tl!("The printer refused the page").to_string());
        }
        if EndPage(hdc) <= 0 {
            return Err(tl!("The printer refused the page").to_string());
        }
    }
    Ok(())
}
