//! DjCraft command line. Everything the GUI can make, without a window (scripts, batch jobs).
//!
//!     djcraft-cli create -o book.djvu [options] scan1.png scan2.jpg chapter.pdf old.djvu
//!     djcraft-cli extract book.djvu -o part.djvu --pages 5-12
//!     djcraft-cli pdf book.djvu -o book.pdf
//!     djcraft-cli info book.djvu

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use djcraft_create::{Options, Outline, Profile};

const HELP: &str = "\
DjCraft command line

USAGE
  djcraft-cli create -o OUT.djvu [options] INPUT...
      Make one DjVu file from images (png jpg tif bmp gif webp), PDF and DjVu files, in order.
      --profile auto|bw|color|archival|photo   compression (default auto)
      --dpi N            resolution written for images (default 300)
      --pdf-dpi N        resolution PDF pages are rendered at (default 300)
      --outline names|keep|none                table of contents (default names: one entry per file)
      --title TEXT       document title
      --author TEXT      document author
  djcraft-cli extract IN.djvu -o OUT.djvu --pages FIRST-LAST
      Copy a page range (1-based, inclusive) into a new file.
  djcraft-cli pdf IN.djvu -o OUT.pdf
      Save as PDF with the text layer, outline and links.
  djcraft-cli info IN.djvu
      Pages, sizes, outline.
  djcraft-cli --version
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("create") => create(&args[1..]),
        Some("extract") => extract(&args[1..]),
        Some("pdf") => pdf(&args[1..]),
        Some("info") => info(&args[1..]),
        Some("--version" | "-V") => {
            println!("djcraft-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h" | "help") | None => {
            print!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command {other:?}; see djcraft-cli --help")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Options with a value (`-o x`, `--dpi 300`) and the remaining positional arguments.
struct Parsed {
    opts: Vec<(String, String)>,
    positional: Vec<String>,
}

fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut p = Parsed { opts: Vec::new(), positional: Vec::new() };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a.starts_with('-') && a.len() > 1 {
            let v = it.next().ok_or_else(|| format!("{a} needs a value"))?;
            p.opts.push((a.clone(), v.clone()));
        } else {
            p.positional.push(a.clone());
        }
    }
    Ok(p)
}

impl Parsed {
    fn get(&self, names: &[&str]) -> Option<&str> {
        self.opts.iter().rev().find(|(k, _)| names.contains(&k.as_str())).map(|(_, v)| v.as_str())
    }

    fn out(&self) -> Result<PathBuf, String> {
        self.get(&["-o", "--output"]).map(PathBuf::from).ok_or_else(|| "missing -o OUTPUT".to_string())
    }

    fn check_known(&self, known: &[&str]) -> Result<(), String> {
        match self.opts.iter().find(|(k, _)| !known.contains(&k.as_str())) {
            Some((k, _)) => Err(format!("unknown option {k}")),
            None => Ok(()),
        }
    }
}

fn create(args: &[String]) -> Result<(), String> {
    let p = parse(args)?;
    p.check_known(&["-o", "--output", "--profile", "--dpi", "--pdf-dpi", "--outline", "--title", "--author"])?;
    let out = p.out()?;
    let inputs: Vec<PathBuf> = p.positional.iter().map(PathBuf::from).collect();
    if inputs.is_empty() {
        return Err("no input files".into());
    }
    let num = |name: &str, default: u16| -> Result<u16, String> {
        p.get(&[name]).map_or(Ok(default), |v| v.parse().map_err(|_| format!("{name}: not a number: {v}")))
    };
    let opts = Options {
        profile: match p.get(&["--profile"]).unwrap_or("auto") {
            "auto" => Profile::Auto,
            "bw" => Profile::BlackWhite,
            "color" => Profile::Color,
            "archival" => Profile::Archival,
            "photo" => Profile::Photo,
            o => return Err(format!("--profile: unknown {o:?}")),
        },
        dpi: num("--dpi", 300)?,
        pdf_dpi: num("--pdf-dpi", 300)?,
        outline: match p.get(&["--outline"]).unwrap_or("names") {
            "names" => Outline::FileNames,
            "keep" => Outline::Keep,
            "none" => Outline::None,
            o => return Err(format!("--outline: unknown {o:?}")),
        },
        title: p.get(&["--title"]).unwrap_or_default().to_string(),
        author: p.get(&["--author"]).unwrap_or_default().to_string(),
    };
    let mut last = usize::MAX;
    let s = djcraft_create::create(
        &inputs,
        &out,
        &opts,
        &mut |done, total, file| {
            if done != last {
                last = done;
                eprintln!("[{done}/{total}] {}", file.display());
            }
        },
        &AtomicBool::new(false),
    )
    .map_err(|e| e.to_string())?;
    println!("{}: {} pages, {} KiB", out.display(), s.pages, s.bytes.div_ceil(1024));
    Ok(())
}

fn extract(args: &[String]) -> Result<(), String> {
    let p = parse(args)?;
    p.check_known(&["-o", "--output", "--pages"])?;
    let [input] = &p.positional[..] else { return Err("give one input file".into()) };
    let range = p.get(&["--pages"]).ok_or("missing --pages FIRST-LAST")?;
    let (a, b) = range.split_once('-').unwrap_or((range, range));
    let first: usize = a.trim().parse().map_err(|_| format!("--pages: {range}"))?;
    let last: usize = b.trim().parse().map_err(|_| format!("--pages: {range}"))?;
    if first == 0 || last == 0 {
        return Err("pages are numbered from 1".into());
    }
    let out = p.out()?;
    let s = djcraft_create::extract_pages(input.as_ref(), &out, first - 1, last - 1).map_err(|e| e.to_string())?;
    println!("{}: {} pages, {} KiB", out.display(), s.pages, s.bytes.div_ceil(1024));
    Ok(())
}

fn pdf(args: &[String]) -> Result<(), String> {
    let p = parse(args)?;
    p.check_known(&["-o", "--output"])?;
    let [input] = &p.positional[..] else { return Err("give one input file".into()) };
    let out = p.out()?;
    let doc = djcraft_core::open(input.as_ref()).map_err(|e| e.to_string())?;
    doc.export_pdf(&out, &mut |done, total| eprint!("\r[{done}/{total}]"), &AtomicBool::new(false))
        .map_err(|e| e.to_string())?;
    eprintln!();
    println!("{}: {} pages", out.display(), doc.page_count());
    Ok(())
}

fn info(args: &[String]) -> Result<(), String> {
    let [input] = args else { return Err("give one input file".into()) };
    let doc = djcraft_core::open(input.as_ref()).map_err(|e| e.to_string())?;
    println!("{}: {} pages", input, doc.page_count());
    for (i, m) in doc.pages().iter().enumerate().take(10) {
        println!("  page {:>4}: {}×{} px, {} dpi", i + 1, m.width, m.height, m.dpi);
    }
    if doc.page_count() > 10 {
        println!("  …");
    }
    fn walk(items: &[djcraft_core::OutlineItem], depth: usize) {
        for o in items {
            let page = o.page.map_or("-".to_string(), |p| (p + 1).to_string());
            println!("{}{} … {page}", "  ".repeat(depth + 1), o.title);
            walk(&o.children, depth + 1);
        }
    }
    if !doc.outline().is_empty() {
        println!("outline:");
        walk(doc.outline(), 0);
    }
    Ok(())
}
