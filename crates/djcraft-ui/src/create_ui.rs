//! The "Create DjVu" window: a list of input files (scans, photos, PDF, DjVu) in page order,
//! compression and table-of-contents options, and the button that starts the build.

use std::path::PathBuf;

use djcraft_create::{INPUT_EXTENSIONS, Kind, Options, Outline, Profile, kind_of};
use egui::{RichText, Ui};

use crate::i18n::{fmt, trn};

/// A build the user asked for.
pub struct CreateRequest {
    pub inputs: Vec<PathBuf>,
    pub out: PathBuf,
    pub options: Options,
    pub open_after: bool,
}

pub struct CreateDialog {
    pub open: bool,
    inputs: Vec<PathBuf>,
    selected: Option<usize>,
    options: Options,
    open_after: bool,
}

impl Default for CreateDialog {
    fn default() -> Self {
        CreateDialog { open: false, inputs: Vec::new(), selected: None, options: Options::default(), open_after: true }
    }
}

fn profile_label(p: Profile) -> &'static str {
    match p {
        Profile::Auto => tl!("Automatic (by page content)"),
        Profile::BlackWhite => tl!("Black and white — text scans, smallest"),
        Profile::Color => tl!("Colour — text over pictures"),
        Profile::Archival => tl!("Colour, archival quality"),
        Profile::Photo => tl!("Photo — pictures and grey scans"),
    }
}

fn outline_label(o: Outline) -> &'static str {
    match o {
        Outline::FileNames => tl!("One entry per file"),
        Outline::Keep => tl!("Only what DjVu files already have"),
        Outline::None => tl!("None"),
    }
}

impl CreateDialog {
    /// Add files (dropped on the window or picked), skipping duplicates.
    pub fn add(&mut self, files: impl IntoIterator<Item = PathBuf>) {
        for f in files {
            if !self.inputs.contains(&f) {
                self.inputs.push(f);
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, busy: bool) -> Option<CreateRequest> {
        if !self.open {
            return None;
        }
        let mut request = None;
        let mut open = self.open;
        egui::Window::new(tl!("Create DjVu"))
            .open(&mut open)
            .default_width(560.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(tl!("Pages come from the files below, in this order. Add scans, photos, PDF or DjVu files — or drop them on the window."));
                ui.add_space(4.0);
                self.file_list(ui);
                ui.separator();
                self.settings(ui);
                ui.separator();
                ui.horizontal(|ui| {
                    let ready = !self.inputs.is_empty() && !busy;
                    if ui.add_enabled(ready, egui::Button::new(RichText::new(tl!("Create DjVu…")).strong())).clicked()
                        && let Some(out) = self.pick_output()
                    {
                        request = Some(CreateRequest {
                            inputs: self.inputs.clone(),
                            out,
                            options: self.options.clone(),
                            open_after: self.open_after,
                        });
                    }
                    ui.checkbox(&mut self.open_after, tl!("Open when done"));
                    if busy {
                        ui.spinner();
                        ui.label(tl!("Working…"));
                    }
                });
            });
        self.open = open;
        request
    }

    fn file_list(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button(tl!("Add files…")).clicked() {
                let picked = rfd::FileDialog::new()
                    .add_filter(tl!("Scans, PDF and DjVu"), &INPUT_EXTENSIONS)
                    .add_filter(tl!("All files"), &["*"])
                    .pick_files();
                self.add(picked.unwrap_or_default());
            }
            let sel = self.selected.filter(|&i| i < self.inputs.len());
            if ui
                .add_enabled(sel.is_some_and(|i| i > 0), egui::Button::new("▲"))
                .on_hover_text(tl!("Move up"))
                .clicked()
                && let Some(i) = sel
            {
                self.inputs.swap(i, i - 1);
                self.selected = Some(i - 1);
            }
            if ui
                .add_enabled(sel.is_some_and(|i| i + 1 < self.inputs.len()), egui::Button::new("▼"))
                .on_hover_text(tl!("Move down"))
                .clicked()
                && let Some(i) = sel
            {
                self.inputs.swap(i, i + 1);
                self.selected = Some(i + 1);
            }
            if ui.add_enabled(sel.is_some(), egui::Button::new(tl!("Remove"))).clicked()
                && let Some(i) = sel
            {
                self.inputs.remove(i);
                self.selected = None;
            }
            if ui.add_enabled(!self.inputs.is_empty(), egui::Button::new(tl!("Sort by name"))).clicked() {
                self.inputs.sort_by_key(|p| {
                    natural_key(&p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default())
                });
            }
            if ui.add_enabled(!self.inputs.is_empty(), egui::Button::new(tl!("Clear"))).clicked() {
                self.inputs.clear();
                self.selected = None;
            }
        });
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_height(140.0);
            if self.inputs.is_empty() {
                ui.centered_and_justified(|ui| ui.label(RichText::new(tl!("No files yet")).weak()));
                return;
            }
            egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                for (i, p) in self.inputs.iter().enumerate() {
                    let tag = match kind_of(p) {
                        Kind::Image => tl!("image"),
                        Kind::Pdf => "PDF",
                        Kind::Djvu => "DjVu",
                    };
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let r = ui
                        .selectable_label(self.selected == Some(i), format!("{:>3}. {name}   [{tag}]", i + 1))
                        .on_hover_text(p.display().to_string());
                    if r.clicked() {
                        self.selected = Some(i);
                    }
                }
            });
        });
        ui.label(RichText::new(trn("{n} file|{n} files", self.inputs.len() as u64, &[])).weak());
    }

    fn settings(&mut self, ui: &mut Ui) {
        let o = &mut self.options;
        egui::Grid::new("create-settings").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(tl!("Compression"));
            egui::ComboBox::from_id_salt("profile").selected_text(profile_label(o.profile)).width(300.0).show_ui(
                ui,
                |ui| {
                    for p in [Profile::Auto, Profile::BlackWhite, Profile::Color, Profile::Archival, Profile::Photo] {
                        ui.selectable_value(&mut o.profile, p, profile_label(p));
                    }
                },
            );
            ui.end_row();
            ui.label(tl!("Image resolution"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut o.dpi).range(50..=1200).speed(5).suffix(" dpi"));
                ui.label(RichText::new(tl!("the scanner's resolution, for the page size")).weak());
            });
            ui.end_row();
            ui.label(tl!("PDF pages at"));
            ui.add(egui::DragValue::new(&mut o.pdf_dpi).range(72..=1200).speed(5).suffix(" dpi"));
            ui.end_row();
            ui.label(tl!("Table of contents"));
            egui::ComboBox::from_id_salt("outline").selected_text(outline_label(o.outline)).width(300.0).show_ui(
                ui,
                |ui| {
                    for v in [Outline::FileNames, Outline::Keep, Outline::None] {
                        ui.selectable_value(&mut o.outline, v, outline_label(v));
                    }
                },
            );
            ui.end_row();
            ui.label(tl!("Title"));
            ui.add(egui::TextEdit::singleline(&mut o.title).desired_width(300.0));
            ui.end_row();
            ui.label(tl!("Author"));
            ui.add(egui::TextEdit::singleline(&mut o.author).desired_width(300.0));
            ui.end_row();
        });
    }

    fn pick_output(&self) -> Option<PathBuf> {
        let first = self.inputs.first()?;
        let stem = if self.options.title.trim().is_empty() {
            first.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into())
        } else {
            sanitize(&self.options.title)
        };
        let mut dlg =
            rfd::FileDialog::new().add_filter(tl!("DjVu documents"), &["djvu"]).set_file_name(format!("{stem}.djvu"));
        if let Some(dir) = first.parent() {
            dlg = dlg.set_directory(dir);
        }
        let out = dlg.save_file()?;
        // Writing over one of the inputs would destroy it before it is read.
        if self.inputs.iter().any(|i| same_file(i, &out)) {
            log::warn!("refused to overwrite an input: {}", out.display());
            rfd::MessageDialog::new()
                .set_title(tl!("Create DjVu"))
                .set_description(fmt(
                    "{file} is one of the files being joined; choose another name.",
                    &[("file", &out.display())],
                ))
                .show();
            return None;
        }
        Some(out)
    }
}

fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// A file name from a title (no characters Windows refuses).
fn sanitize(title: &str) -> String {
    let s: String =
        title
            .trim()
            .chars()
            .map(|c| {
                if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .take(120)
            .collect();
    if s.is_empty() { "document".into() } else { s }
}

/// Sort key that orders "scan2" before "scan10".
fn natural_key(s: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut num: Option<u64> = None;
    for c in s.chars() {
        match c.to_digit(10) {
            Some(d) => num = Some(num.unwrap_or(0).saturating_mul(10).saturating_add(u64::from(d))),
            None => {
                if let Some(n) = num.take() {
                    out.push((std::mem::take(&mut text), n));
                }
                text.push(c);
            }
        }
    }
    out.push((text, num.unwrap_or(0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["scan10.png", "scan2.png", "scan1.png", "cover.png"];
        v.sort_by_key(|s| natural_key(s));
        assert_eq!(v, ["cover.png", "scan1.png", "scan2.png", "scan10.png"]);
    }

    #[test]
    fn titles_become_safe_file_names() {
        assert_eq!(sanitize(" Звіт: 2026/10 "), "Звіт_ 2026_10");
        assert_eq!(sanitize("   "), "document");
    }
}
