#![allow(clippy::unwrap_used)] // test helpers
//! End to end: build DjVu files from images, a PDF and DjVu inputs, then open them with the
//! viewer engine and check pages, outline, links and text geometry.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use djcraft_core::LinkTarget;
use djcraft_create::{Options, Outline, Profile, create, extract_pages};

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("djcraft-create-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A 600×800 "scan": white paper with black bars (text lines), plus a coloured block when `color`.
fn write_scan(path: &Path, color: bool) {
    let mut img = image::RgbImage::from_pixel(600, 800, image::Rgb([250, 250, 245]));
    for line in 0..12 {
        let y0 = 80 + line * 50;
        for y in y0..y0 + 18 {
            for x in 60..540 {
                img.put_pixel(x, y, image::Rgb([10, 10, 10]));
            }
        }
    }
    if color {
        for y in 650..760 {
            for x in 300..560 {
                img.put_pixel(x, y, image::Rgb([200, 40, (x % 255) as u8]));
            }
        }
    }
    img.save(path).unwrap();
}

/// A minimal one-page PDF (US Letter) with a filled black rectangle.
fn write_pdf(path: &Path) {
    let content = b"0 0 0 rg 72 600 300 50 re f";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), String::from_utf8_lossy(content)),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for off in offsets {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes(),
    );
    std::fs::write(path, pdf).unwrap();
}

fn build(inputs: &[PathBuf], out: &Path, opts: &Options) -> djcraft_create::Summary {
    let mut calls = 0;
    let s = create(inputs, out, opts, &mut |_, _, _| calls += 1, &AtomicBool::new(false)).unwrap();
    assert!(calls > 0, "progress is reported");
    s
}

#[test]
fn images_and_pdf_become_one_document_with_an_outline() {
    let dir = temp("mixed");
    let a = dir.join("Розділ 1.png");
    let b = dir.join("Розділ 2.jpg");
    let c = dir.join("Додаток.pdf");
    write_scan(&a, false);
    write_scan(&b, true);
    write_pdf(&c);
    let out = dir.join("book.djvu");
    let opts = Options { title: "Тестова книга".into(), author: "DjCraft".into(), ..Options::default() };
    let summary = build(&[a, b, c], &out, &opts);
    assert_eq!(summary.pages, 3);

    let doc = djcraft_core::open(&out).unwrap();
    assert_eq!(doc.page_count(), 3);
    assert_eq!(doc.page_meta(0).unwrap().dpi, 300);
    let titles: Vec<_> = doc.outline().iter().map(|o| (o.title.as_str(), o.page)).collect();
    assert_eq!(titles, [("Розділ 1", Some(0)), ("Розділ 2", Some(1)), ("Додаток", Some(2))]);
    for i in 0..3 {
        let img = doc.render(i, 200, djcraft_core::Quarter::NONE, djcraft_core::Quality::Fast).unwrap();
        // Text lines are dark, paper is light: the page really has content.
        let dark = img.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] < 80).count();
        assert!(dark > 100, "page {i} looks blank");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_profile_encodes() {
    let dir = temp("profiles");
    let img = dir.join("scan.png");
    write_scan(&img, true);
    for p in [Profile::Auto, Profile::BlackWhite, Profile::Color, Profile::Archival, Profile::Photo] {
        let out = dir.join(format!("{p:?}.djvu"));
        build(std::slice::from_ref(&img), &out, &Options { profile: p, outline: Outline::None, ..Options::default() });
        let doc = djcraft_core::open(&out).unwrap();
        assert_eq!(doc.page_count(), 1, "{p:?}");
        assert!(doc.outline().is_empty());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn djvu_inputs_merge_and_keep_their_outlines() {
    let dir = temp("merge");
    let img = dir.join("p.png");
    write_scan(&img, false);
    let one = dir.join("one.djvu");
    build(&[img.clone(), img.clone()], &one, &Options::default()); // outline: "p" → #1, "p" → #2
    let two = dir.join("two.djvu");
    build(&[one.clone(), img.clone()], &two, &Options { outline: Outline::FileNames, ..Options::default() });

    let doc = djcraft_core::open(&two).unwrap();
    assert_eq!(doc.page_count(), 3);
    let o = doc.outline();
    assert_eq!(o.len(), 2);
    assert_eq!(o[0].title, "one");
    assert_eq!(o[0].children.len(), 2, "the merged file's outline is nested");
    assert_eq!(o[0].children[1].page, Some(1));
    assert_eq!(o[1].page, Some(2));

    let part = dir.join("part.djvu");
    let s = extract_pages(&two, &part, 1, 2).unwrap();
    assert_eq!(s.pages, 2);
    assert_eq!(djcraft_core::open(&part).unwrap().page_count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn links_added_to_a_page_are_clickable_in_the_viewer() {
    use djvu_rs::annotation::{Annotation, MapArea, Rect, Shape};
    let dir = temp("links");
    let img = dir.join("p.png");
    write_scan(&img, false);
    let out = dir.join("linked.djvu");
    build(&[img.clone(), img.clone(), img], &out, &Options { outline: Outline::None, ..Options::default() });

    // Page 1 gets an internal link to page 3 and a web link (DjVu rectangles: bottom-left origin).
    let bytes = std::fs::read(&out).unwrap();
    let mut doc = djvu_rs::djvu_mut::DjVuDocumentMut::from_bytes(&bytes).unwrap();
    let area = |url: &str, y: u32| MapArea {
        url: url.into(),
        target: None,
        description: String::new(),
        shape: Shape::Rect(Rect { x: 60, y, width: 200, height: 40 }),
        border: None,
        highlight: None,
        extra: Vec::new(),
    };
    doc.page_mut(0)
        .unwrap()
        .set_annotations(&Annotation::default(), &[area("#3", 700), area("https://example.org", 100)]);
    std::fs::write(&out, doc.try_into_bytes().unwrap()).unwrap();

    let doc = djcraft_core::open(&out).unwrap();
    let links = doc.links(0).unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].target, LinkTarget::Page(2));
    // y = 700..740 from the bottom of an 800 px page → 60..100 from the top.
    assert!((links[0].rect.y - 60.0 / 800.0).abs() < 1e-4, "{:?}", links[0].rect);
    assert!((links[0].rect.x - 0.1).abs() < 1e-4);
    assert_eq!(links[1].target, LinkTarget::External("https://example.org".into()));
    assert!(doc.links(1).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hostile_inputs_fail_cleanly() {
    let dir = temp("hostile");
    let bad_png = dir.join("bad.png");
    std::fs::write(&bad_png, b"\x89PNG\r\n\x1a\nnot really").unwrap();
    let bad_pdf = dir.join("bad.pdf");
    std::fs::write(&bad_pdf, b"%PDF-1.7 garbage").unwrap();
    let bad_djvu = dir.join("bad.djvu");
    std::fs::write(&bad_djvu, b"AT&TFORM\0\0\0\x04DJVU").unwrap();
    for f in [bad_png, bad_pdf, bad_djvu] {
        let r = create(
            std::slice::from_ref(&f),
            &dir.join("out.djvu"),
            &Options::default(),
            &mut |_, _, _| {},
            &AtomicBool::new(false),
        );
        assert!(r.is_err(), "{}", f.display());
    }
    assert!(!dir.join("out.djvu").exists(), "no half-written output");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_stops_without_output() {
    let dir = temp("cancel");
    let img = dir.join("p.png");
    write_scan(&img, false);
    let out = dir.join("x.djvu");
    let r = create(&[img], &out, &Options::default(), &mut |_, _, _| {}, &AtomicBool::new(true));
    assert!(matches!(r, Err(djcraft_create::Error::Cancelled)));
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
