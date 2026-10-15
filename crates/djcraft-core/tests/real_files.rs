//! Smoke test against real DjVu files. Set `DJCRAFT_SAMPLES` to a folder of `.djvu` files;
//! without it the test only checks the thread-safety contract.

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn document_is_shareable_between_threads() {
    assert_send_sync::<djcraft_core::Document>();
}

#[test]
fn sample_files_open_render_and_search() {
    let Some(dir) = std::env::var_os("DJCRAFT_SAMPLES") else { return };
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() != Some("djvu") {
            continue;
        }
        let doc = djcraft_core::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let last = doc.page_count() - 1;
        for i in [0, last] {
            for q in 0..4 {
                let img =
                    doc.render(i, 300, djcraft_core::Quarter::from_turns(q), djcraft_core::Quality::Fast).unwrap();
                assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize);
                assert!((img.width as i64 - 300).abs() <= 1, "display width {} at turn {q}", img.width);
            }
            let _ = doc.words(i).unwrap();
            let _ = doc.links(i).unwrap();
        }
        seen += 1;
    }
    assert!(seen > 0, "no .djvu files in DJCRAFT_SAMPLES");
}

#[test]
fn search_finds_words_on_the_page() {
    let Some(dir) = std::env::var_os("DJCRAFT_SAMPLES") else { return };
    let path = std::path::Path::new(&dir).join("trachtenberg.djvu");
    if !path.exists() {
        return;
    }
    let doc = djcraft_core::open(&path).unwrap();
    let opts = djcraft_core::SearchOptions { query: "trachtenberg".into(), ..Default::default() };
    let hits = doc.search_page(0, &opts).unwrap();
    assert!(!hits.is_empty(), "the title page names Trachtenberg");
    assert!(hits[0].rects.iter().all(|r| r.w > 0.0 && r.h > 0.0 && r.x + r.w <= 1.0));
}

#[test]
fn tiles_match_the_whole_page_render() {
    let Some(dir) = std::env::var_os("DJCRAFT_SAMPLES") else { return };
    let path = std::path::Path::new(&dir).join("trachtenberg.djvu");
    if !path.exists() {
        return;
    }
    let doc = djcraft_core::open(&path).unwrap();
    let q = djcraft_core::Quarter::CW90;
    let whole = doc.render(0, 1500, q, djcraft_core::Quality::High).unwrap();
    let (w, h, cols, rows) = doc.tile_grid(0, 1500, q, 512).unwrap();
    assert_eq!((w, h), (whole.width, whole.height));
    assert_eq!((cols, rows), (w.div_ceil(512), h.div_ceil(512)));
    let tile = doc.render_tile(0, 1500, q, 512, 1, 1).unwrap();
    for y in 0..tile.height {
        let a = ((y * tile.width) * 4) as usize;
        let b = (((512 + y) * whole.width + 512) * 4) as usize;
        let n = (tile.width * 4) as usize;
        assert_eq!(&tile.rgba[a..a + n], &whole.rgba[b..b + n], "row {y}");
    }
}

#[test]
fn pdf_export_writes_a_pdf() {
    let Some(dir) = std::env::var_os("DJCRAFT_SAMPLES") else { return };
    let path = std::path::Path::new(&dir).join("one.djvu");
    if !path.exists() {
        return;
    }
    let doc = djcraft_core::open(&path).unwrap();
    let out = std::env::temp_dir().join(format!("djcraft-pdf-{}.pdf", std::process::id()));
    let mut seen = 0;
    doc.export_pdf(&out, &mut |d, _| seen = d, &std::sync::atomic::AtomicBool::new(false)).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert_eq!(seen, 1);
    let _ = std::fs::remove_file(&out);
}
