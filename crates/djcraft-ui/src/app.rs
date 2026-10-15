//! The main window: menu, toolbar, tabs, side panel (thumbnails, outline, search), page view,
//! status bar, dialogs and keyboard shortcuts.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use djcraft_core::OutlineItem;
use egui::{Id, Key, KeyboardShortcut, Modifiers, RichText, Ui, ViewportCommand};

use crate::create_ui::{CreateDialog, CreateRequest};
use crate::i18n::{self, fmt, trn};
use crate::settings::{Settings, SidePanel, Theme, ZoomMode};
use crate::view::{Action, DocView, Tool};
use crate::worker::{Done, Pool};
use crate::{APP_NAME, HOMEPAGE, PrintRequest, Printer, VERSION, portable};

/// What a long task is doing (decides what happens when it ends).
#[derive(Clone, Debug, PartialEq)]
enum TaskKind {
    Create { open_after: bool },
    Pdf,
    Extract,
    Print,
}

struct Task {
    id: u64,
    kind: TaskKind,
    label: String,
    done: usize,
    total: usize,
    note: String,
    cancel: Arc<AtomicBool>,
}

enum Modal {
    GoToPage(String),
    /// Save pages `from`–`to` (as typed) as a new DjVu file.
    Extract(String, String),
    ConfirmLink(String),
    About,
    Shortcuts,
    Error(String),
}

pub struct DjCraftApp {
    settings: Settings,
    data_dir: PathBuf,
    pool: Pool,
    views: Vec<DocView>,
    active: usize,
    next_id: u64,
    opening: usize,
    /// A short note in the status bar and when it disappears.
    message: Option<(String, f64)>,
    modal: Option<Modal>,
    fullscreen: bool,
    focus_search: bool,
    page_field: String,
    page_field_page: Option<(u64, usize)>,
    title: String,
    applied_theme: Option<Theme>,
    create: CreateDialog,
    task: Option<Task>,
    next_task: u64,
    printer: Option<Printer>,
}

impl DjCraftApp {
    /// `files`: documents to open at start (from the command line).
    /// `printer`: the platform's print dialog and spooler (`None` hides Print).
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>, printer: Option<Printer>) -> DjCraftApp {
        let data_dir = portable::data_dir();
        let settings = Settings::load(&data_dir);
        i18n::set_language(&settings.language);
        let ctx = cc.egui_ctx.clone();
        let pool = Pool::new(Arc::new(move || ctx.request_repaint()));
        let mut app = DjCraftApp {
            settings,
            data_dir,
            pool,
            views: Vec::new(),
            active: 0,
            next_id: 1,
            opening: 0,
            message: None,
            modal: None,
            fullscreen: false,
            focus_search: false,
            page_field: String::new(),
            page_field_page: None,
            title: String::new(),
            applied_theme: None,
            create: CreateDialog::default(),
            task: None,
            next_task: 1,
            printer,
        };
        if let Some(why) = &portable::current().unwritable {
            log::warn!("{why}");
        }
        for f in files {
            app.open(f);
        }
        app
    }

    fn view(&self) -> Option<&DocView> {
        self.views.get(self.active)
    }

    fn view_mut(&mut self) -> Option<&mut DocView> {
        self.views.get_mut(self.active)
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save(&self.data_dir) {
            log::warn!("cannot save settings in {}: {e}", self.data_dir.display());
        }
    }

    fn note(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        self.message = Some((text.into(), ctx.input(|i| i.time) + 6.0));
    }

    // ---- files ------------------------------------------------------------------------------

    pub fn open(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).map(strip_verbatim).unwrap_or(path);
        if let Some(i) = self.views.iter().position(|v| v.path() == path) {
            self.active = i;
            return;
        }
        self.opening += 1;
        self.pool.open(path);
    }

    fn open_dialog(&mut self) {
        let mut dlg = rfd::FileDialog::new()
            .add_filter(tl!("DjVu documents"), &["djvu", "djv"])
            .add_filter(tl!("All files"), &["*"]);
        if let Some(dir) = self.view().and_then(|v| v.path().parent().map(Path::to_path_buf)) {
            dlg = dlg.set_directory(dir);
        }
        for f in dlg.pick_files().unwrap_or_default() {
            self.open(f);
        }
    }

    fn close(&mut self, index: usize) {
        if index >= self.views.len() {
            return;
        }
        let mut v = self.views.remove(index);
        v.stop_search();
        let id = v.id;
        self.pool.retain(|j| j.view() != id);
        if self.settings.restore_position {
            self.settings.remember(v.position());
        }
        self.save_settings();
        if self.active >= self.views.len() {
            self.active = self.views.len().saturating_sub(1);
        } else if self.active > index {
            self.active -= 1;
        }
    }

    fn remember_all(&mut self) {
        if self.settings.restore_position {
            for v in &self.views {
                self.settings.remember(v.position());
            }
        }
        self.save_settings();
    }

    fn start_task(&mut self, kind: TaskKind, label: String) -> Option<(u64, Arc<AtomicBool>)> {
        if self.task.is_some() {
            return None;
        }
        let id = self.next_task;
        self.next_task += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        self.task = Some(Task { id, kind, label, done: 0, total: 0, note: String::new(), cancel: cancel.clone() });
        Some((id, cancel))
    }

    fn start_create(&mut self, req: CreateRequest) {
        let label = fmt("Creating {file}", &[("file", &file_name(&req.out))]);
        let Some((id, cancel)) = self.start_task(TaskKind::Create { open_after: req.open_after }, label) else {
            return;
        };
        self.pool.task(id, move |report| {
            djcraft_create::create(
                &req.inputs,
                &req.out,
                &req.options,
                &mut |done, total, file| report(done, total, file_name(file)),
                &cancel,
            )
            .map(|_| req.out.clone())
            .map_err(|e| e.to_string())
        });
    }

    fn save_pdf(&mut self) {
        let Some(v) = self.view() else { return };
        let doc = v.doc.clone();
        let stem = v.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut dlg = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("{stem}.pdf"));
        if let Some(dir) = v.path().parent() {
            dlg = dlg.set_directory(dir);
        }
        let Some(out) = dlg.save_file() else { return };
        let label = fmt("Saving {file}", &[("file", &file_name(&out))]);
        let Some((id, cancel)) = self.start_task(TaskKind::Pdf, label) else { return };
        self.pool.task(id, move |report| {
            doc.export_pdf(&out, &mut |done, total| report(done, total, String::new()), &cancel)
                .map(|()| out.clone())
                .map_err(|e| e.to_string())
        });
    }

    fn save_pages(&mut self, from: usize, to: usize) {
        let Some(v) = self.view() else { return };
        let input = v.path();
        let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut dlg = rfd::FileDialog::new()
            .add_filter(tl!("DjVu documents"), &["djvu"])
            .set_file_name(format!("{stem} ({from}-{to}).djvu"));
        if let Some(dir) = input.parent() {
            dlg = dlg.set_directory(dir);
        }
        let Some(out) = dlg.save_file() else { return };
        if std::fs::canonicalize(&out).ok() == std::fs::canonicalize(&input).ok() {
            self.modal = Some(Modal::Error(tl!("Choose another file name: this is the open document.").to_string()));
            return;
        }
        let label = fmt("Saving {file}", &[("file", &file_name(&out))]);
        let Some((id, _)) = self.start_task(TaskKind::Extract, label) else { return };
        self.pool.task(id, move |_| {
            djcraft_create::extract_pages(&input, &out, from - 1, to - 1)
                .map(|_| out.clone())
                .map_err(|e| e.to_string())
        });
    }

    fn print(&mut self) {
        let (Some(printer), Some(v)) = (self.printer.clone(), self.view()) else { return };
        let req = PrintRequest {
            doc: v.doc.clone(),
            title: v.title.clone(),
            current_page: v.current_page,
            rotation: v.rotation,
        };
        // The system print dialog runs here (it is modal); the printing itself in the background.
        let Some(job) = printer(&req) else { return };
        let label = fmt("Printing {file}", &[("file", &req.title)]);
        let Some((id, cancel)) = self.start_task(TaskKind::Print, label) else { return };
        self.pool.task(id, move |report| job(report, &cancel).map(|()| PathBuf::new()));
    }

    fn export_page(&mut self, page: usize) {
        let Some(v) = self.view() else { return };
        let stem = v.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut dlg =
            rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name(format!("{stem}-{}.png", page + 1));
        if let Some(dir) = v.path().parent() {
            dlg = dlg.set_directory(dir);
        }
        if let Some(out) = dlg.save_file() {
            self.pool.export_png(v.doc.clone(), page, v.rotation, out);
        }
    }

    // ---- worker results ---------------------------------------------------------------------

    fn drain(&mut self, ctx: &egui::Context) {
        while let Ok(done) = self.pool.rx.try_recv() {
            match done {
                Done::Opened { path, result } => {
                    self.opening = self.opening.saturating_sub(1);
                    match result {
                        Ok(doc) => {
                            if let Some(i) = self.views.iter().position(|v| v.path() == path) {
                                self.active = i;
                                continue;
                            }
                            let pos = if self.settings.restore_position { self.settings.position(&path) } else { None };
                            let s = &self.settings;
                            let view =
                                DocView::new(self.next_id, doc, pos, (s.zoom_mode, s.zoom, s.facing, s.cover_page));
                            self.next_id += 1;
                            self.views.push(view);
                            self.active = self.views.len() - 1;
                            self.settings.add_recent(&path);
                            self.save_settings();
                        }
                        Err(e) => {
                            log::warn!("cannot open {}: {e}", path.display());
                            self.modal = Some(Modal::Error(fmt(
                                "Cannot open {file}:\n{error}",
                                &[("file", &path.display()), ("error", &e)],
                            )));
                        }
                    }
                }
                Done::TaskProgress { id, done, total, note } => {
                    if let Some(t) = self.task.as_mut().filter(|t| t.id == id) {
                        (t.done, t.total, t.note) = (done, total, note);
                    }
                }
                Done::TaskFinished { id, result } => {
                    let Some(task) = self.task.take_if(|t| t.id == id) else { continue };
                    let cancelled = task.cancel.load(Ordering::Relaxed);
                    match result {
                        Ok(path) => match task.kind {
                            TaskKind::Create { open_after } => {
                                self.note(ctx, fmt("Created {file}", &[("file", &path.display())]));
                                if open_after {
                                    self.create.open = false;
                                    self.open(path);
                                }
                            }
                            TaskKind::Pdf | TaskKind::Extract => {
                                self.note(ctx, fmt("Saved {file}", &[("file", &path.display())]))
                            }
                            TaskKind::Print => self.note(ctx, tl!("Sent to the printer")),
                        },
                        Err(_) if cancelled => self.note(ctx, tl!("Cancelled")),
                        Err(e) => {
                            self.modal = Some(Modal::Error(fmt(
                                "{task} failed:\n{error}",
                                &[("task", &task.label), ("error", &e)],
                            )))
                        }
                    }
                }
                Done::Exported { path, result } => match result {
                    Ok(()) => self.note(ctx, fmt("Saved {file}", &[("file", &path.display())])),
                    Err(e) => {
                        self.modal = Some(Modal::Error(fmt(
                            "Cannot save {file}:\n{error}",
                            &[("file", &path.display()), ("error", &e)],
                        )))
                    }
                },
                other => {
                    let id = match &other {
                        Done::Render { view, .. }
                        | Done::Text { view, .. }
                        | Done::SearchHits { view, .. }
                        | Done::SearchFinished { view, .. } => *view,
                        _ => 0,
                    };
                    if let Some(v) = self.views.iter_mut().find(|v| v.id == id) {
                        v.on_done(other, ctx);
                    }
                }
            }
        }
    }

    // ---- keyboard ---------------------------------------------------------------------------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let cmd = Modifiers::COMMAND;
        let shift_cmd = Modifiers::COMMAND | Modifiers::SHIFT;
        let key = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        // Work whether or not a text field has focus.
        if key(cmd, Key::O) {
            self.open_dialog();
        }
        if key(cmd, Key::N) {
            self.create.open = true;
        }
        if key(cmd, Key::P) && self.task.is_none() {
            self.print();
        }
        if key(cmd, Key::F) {
            self.settings.show_side_panel = true;
            self.settings.side_panel = SidePanel::Search;
            self.focus_search = true;
        }
        if key(Modifiers::NONE, Key::F11) {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
        }
        if key(Modifiers::SHIFT, Key::F3)
            && let Some(v) = self.view_mut()
        {
            v.next_hit(false);
        }
        if key(Modifiers::NONE, Key::F3)
            && let Some(v) = self.view_mut()
        {
            v.next_hit(true);
        }
        if key(Modifiers::NONE, Key::F9) {
            self.settings.show_side_panel = !self.settings.show_side_panel;
        }
        if key(cmd, Key::W) {
            self.close(self.active);
        }
        if key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) && !self.views.is_empty() {
            self.active = (self.active + self.views.len() - 1) % self.views.len();
        }
        if key(Modifiers::CTRL, Key::Tab) && !self.views.is_empty() {
            self.active = (self.active + 1) % self.views.len();
        }
        if key(cmd, Key::G) && !self.views.is_empty() {
            self.modal = Some(Modal::GoToPage(String::new()));
        }
        if self.modal.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        if key(Modifiers::NONE, Key::Escape) {
            if self.fullscreen {
                self.fullscreen = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            } else if let Some(v) = self.view_mut() {
                v.clear_selection();
                v.clear_search();
            }
        }
        if key(cmd, Key::C) {
            // egui turns Ctrl+C into a Copy event; read that below.
        }
        let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        let Some(v) = self.views.get_mut(self.active) else { return };
        if copy && v.has_selection() {
            ctx.copy_text(v.selected_text());
        }
        if key(cmd, Key::Plus) || key(cmd, Key::Equals) {
            v.zoom_in();
        }
        if key(cmd, Key::Minus) {
            v.zoom_out();
        }
        if key(cmd, Key::Num0) {
            v.set_zoom(1.0);
        }
        if key(cmd, Key::Num1) {
            v.set_zoom_mode(ZoomMode::FitWidth);
        }
        if key(cmd, Key::Num2) {
            v.set_zoom_mode(ZoomMode::FitPage);
        }
        if key(shift_cmd, Key::R) {
            v.rotate(false);
        } else if key(cmd, Key::R) {
            v.rotate(true);
        }
        if key(Modifiers::ALT, Key::ArrowLeft) {
            v.go_back();
        }
        if key(Modifiers::ALT, Key::ArrowRight) {
            v.go_forward();
        }
        if key(Modifiers::NONE, Key::PageDown) {
            v.next_page();
        }
        if key(Modifiers::NONE, Key::PageUp) {
            v.prev_page();
        }
        if key(cmd, Key::Home) || key(Modifiers::NONE, Key::Home) {
            v.go_to(0, true);
        }
        if key(cmd, Key::End) || key(Modifiers::NONE, Key::End) {
            v.go_to(v.page_count().saturating_sub(1), true);
        }
        if key(Modifiers::SHIFT, Key::Space) {
            v.scroll_screens(-0.9);
        } else if key(Modifiers::NONE, Key::Space) {
            v.scroll_screens(0.9);
        }
        if key(Modifiers::NONE, Key::ArrowDown) {
            v.scroll_by(egui::vec2(0.0, 60.0));
        }
        if key(Modifiers::NONE, Key::ArrowUp) {
            v.scroll_by(egui::vec2(0.0, -60.0));
        }
        if key(Modifiers::NONE, Key::ArrowRight) {
            v.scroll_by(egui::vec2(60.0, 0.0));
        }
        if key(Modifiers::NONE, Key::ArrowLeft) {
            v.scroll_by(egui::vec2(-60.0, 0.0));
        }
    }

    // ---- chrome -----------------------------------------------------------------------------

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(tl!("File"), |ui| {
                if ui
                    .add(
                        egui::Button::new(tl!("Open…")).shortcut_text(
                            ui.ctx().format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::O)),
                        ),
                    )
                    .clicked()
                {
                    ui.close();
                    self.open_dialog();
                }
                ui.menu_button(tl!("Recent files"), |ui| {
                    if self.settings.recent.is_empty() {
                        ui.label(RichText::new(tl!("No recent files")).weak());
                    }
                    let mut pick = None;
                    for p in &self.settings.recent {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let r =
                            ui.add_enabled(p.exists(), egui::Button::new(name)).on_hover_text(p.display().to_string());
                        if r.clicked() {
                            pick = Some(p.clone());
                        }
                    }
                    if !self.settings.recent.is_empty() {
                        ui.separator();
                        if ui.button(tl!("Clear the list")).clicked() {
                            self.settings.recent.clear();
                            self.save_settings();
                        }
                    }
                    if let Some(p) = pick {
                        ui.close();
                        self.open(p);
                    }
                });
                if ui
                    .add(
                        egui::Button::new(tl!("Create DjVu…")).shortcut_text(
                            ui.ctx().format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::N)),
                        ),
                    )
                    .clicked()
                {
                    ui.close();
                    self.create.open = true;
                }
                ui.separator();
                let has = !self.views.is_empty();
                let idle = self.task.is_none();
                if ui.add_enabled(has && idle, egui::Button::new(tl!("Save as PDF…"))).clicked() {
                    ui.close();
                    self.save_pdf();
                }
                if ui.add_enabled(has && idle, egui::Button::new(tl!("Save pages as DjVu…"))).clicked() {
                    ui.close();
                    if let Some(v) = self.view() {
                        self.modal = Some(Modal::Extract((v.current_page + 1).to_string(), v.page_count().to_string()));
                    }
                }
                if self.printer.is_some()
                    && ui
                        .add_enabled(
                            has && idle,
                            egui::Button::new(tl!("Print…")).shortcut_text(
                                ui.ctx().format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::P)),
                            ),
                        )
                        .clicked()
                {
                    ui.close();
                    self.print();
                }
                ui.separator();
                if ui.add_enabled(has, egui::Button::new(tl!("Export page as PNG…"))).clicked() {
                    ui.close();
                    if let Some(p) = self.view().map(|v| v.current_page) {
                        self.export_page(p);
                    }
                }
                if ui.add_enabled(has, egui::Button::new(tl!("Copy page text"))).clicked() {
                    ui.close();
                    if let Some(v) = self.view() {
                        match v.doc.page_text(v.current_page) {
                            Ok(t) if !t.is_empty() => ui.ctx().copy_text(t),
                            _ => self.note(ui.ctx(), tl!("This page has no text layer")),
                        }
                    }
                }
                ui.separator();
                if ui.add_enabled(has, egui::Button::new(tl!("Close tab"))).clicked() {
                    ui.close();
                    self.close(self.active);
                }
                if ui.button(tl!("Exit")).clicked() {
                    ui.close();
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
            ui.menu_button(tl!("View"), |ui| {
                let mut changed = false;
                changed |= ui.checkbox(&mut self.settings.show_side_panel, tl!("Side panel")).changed();
                ui.separator();
                let has = !self.views.is_empty();
                ui.add_enabled_ui(has, |ui| {
                    if ui.button(tl!("Fit width")).clicked() {
                        self.with_view(|v| v.set_zoom_mode(ZoomMode::FitWidth));
                        self.settings.zoom_mode = ZoomMode::FitWidth;
                        changed = true;
                    }
                    if ui.button(tl!("Fit page")).clicked() {
                        self.with_view(|v| v.set_zoom_mode(ZoomMode::FitPage));
                        self.settings.zoom_mode = ZoomMode::FitPage;
                        changed = true;
                    }
                    if ui.button(tl!("Actual size")).clicked() {
                        self.with_view(|v| v.set_zoom(1.0));
                    }
                    if ui.button(tl!("Zoom in")).clicked() {
                        self.with_view(DocView::zoom_in);
                    }
                    if ui.button(tl!("Zoom out")).clicked() {
                        self.with_view(DocView::zoom_out);
                    }
                    ui.separator();
                    if ui.button(tl!("Rotate left")).clicked() {
                        self.with_view(|v| v.rotate(false));
                    }
                    if ui.button(tl!("Rotate right")).clicked() {
                        self.with_view(|v| v.rotate(true));
                    }
                });
                ui.separator();
                if ui.checkbox(&mut self.settings.facing, tl!("Two pages side by side")).changed() {
                    let (f, c) = (self.settings.facing, self.settings.cover_page);
                    self.with_view(|v| v.set_facing(f, c));
                    changed = true;
                }
                if ui
                    .add_enabled(
                        self.settings.facing,
                        egui::Checkbox::new(&mut self.settings.cover_page, tl!("First page alone (cover)")),
                    )
                    .changed()
                {
                    let (f, c) = (self.settings.facing, self.settings.cover_page);
                    self.with_view(|v| v.set_facing(f, c));
                    changed = true;
                }
                ui.separator();
                if ui.checkbox(&mut self.fullscreen, tl!("Full screen")).changed() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
                }
                ui.menu_button(tl!("Theme"), |ui| {
                    changed |=
                        ui.radio_value(&mut self.settings.theme, Theme::System, tl!("As in the system")).changed();
                    changed |= ui.radio_value(&mut self.settings.theme, Theme::Light, tl!("Light")).changed();
                    changed |= ui.radio_value(&mut self.settings.theme, Theme::Dark, tl!("Dark")).changed();
                });
                if changed {
                    self.save_settings();
                }
            });
            ui.menu_button(tl!("Go"), |ui| {
                ui.add_enabled_ui(!self.views.is_empty(), |ui| {
                    if ui.button(tl!("First page")).clicked() {
                        self.with_view(|v| v.go_to(0, true));
                    }
                    if ui.button(tl!("Previous page")).clicked() {
                        self.with_view(DocView::prev_page);
                    }
                    if ui.button(tl!("Next page")).clicked() {
                        self.with_view(DocView::next_page);
                    }
                    if ui.button(tl!("Last page")).clicked() {
                        self.with_view(|v| v.go_to(v.page_count().saturating_sub(1), true));
                    }
                    if ui.button(tl!("Go to page…")).clicked() {
                        ui.close();
                        self.modal = Some(Modal::GoToPage(String::new()));
                    }
                    ui.separator();
                    let (back, fwd) = self.view().map_or((false, false), |v| (v.can_go_back(), v.can_go_forward()));
                    if ui.add_enabled(back, egui::Button::new(tl!("Back"))).clicked() {
                        self.with_view(DocView::go_back);
                    }
                    if ui.add_enabled(fwd, egui::Button::new(tl!("Forward"))).clicked() {
                        self.with_view(DocView::go_forward);
                    }
                });
            });
            ui.menu_button(tl!("Settings"), |ui| {
                ui.menu_button(tl!("Interface language"), |ui| {
                    let mut lang = self.settings.language.clone();
                    ui.radio_value(&mut lang, i18n::AUTO.to_string(), tl!("As in the system"));
                    for l in &i18n::LANGUAGES {
                        ui.radio_value(&mut lang, l.code.to_string(), l.name);
                    }
                    if lang != self.settings.language {
                        self.settings.language = lang;
                        i18n::set_language(&self.settings.language);
                        self.save_settings();
                    }
                });
                let mut changed = ui
                    .checkbox(&mut self.settings.restore_position, tl!("Reopen documents at the last page read"))
                    .changed();
                changed |= ui
                    .checkbox(&mut self.settings.confirm_external_links, tl!("Ask before opening web links"))
                    .changed();
                if changed {
                    self.save_settings();
                }
                ui.separator();
                let where_ = if portable::current().dir.is_some() {
                    tl!("Portable mode: settings are kept next to the program")
                } else {
                    tl!("Settings are kept in the user profile")
                };
                ui.label(RichText::new(where_).weak());
                if ui.button(tl!("Open the settings folder")).clicked() {
                    ui.close();
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!("file:///{}", self.data_dir.display())));
                }
            });
            ui.menu_button(tl!("Help"), |ui| {
                if ui.button(tl!("Keyboard shortcuts")).clicked() {
                    ui.close();
                    self.modal = Some(Modal::Shortcuts);
                }
                if ui.button(tl!("Project website")).clicked() {
                    ui.close();
                    ui.ctx().open_url(egui::OpenUrl::new_tab(HOMEPAGE));
                }
                if ui.button(fmt("About {app}", &[("app", &APP_NAME)])).clicked() {
                    ui.close();
                    self.modal = Some(Modal::About);
                }
            });
        });
    }

    fn with_view(&mut self, f: impl FnOnce(&mut DocView)) {
        if let Some(v) = self.view_mut() {
            f(v);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("🗁").on_hover_text(tl!("Open…")).clicked() {
                self.open_dialog();
            }
            if ui.button("➕").on_hover_text(tl!("Create DjVu…")).clicked() {
                self.create.open = true;
            }
            if self.printer.is_some()
                && ui
                    .add_enabled(!self.views.is_empty() && self.task.is_none(), egui::Button::new("🖶"))
                    .on_hover_text(tl!("Print…"))
                    .clicked()
            {
                self.print();
            }
            if ui.selectable_label(self.settings.show_side_panel, "☰").on_hover_text(tl!("Side panel")).clicked() {
                self.settings.show_side_panel = !self.settings.show_side_panel;
                self.save_settings();
            }
            ui.separator();
            let Some(v) = self.views.get_mut(self.active) else { return };
            if ui.button("⏮").on_hover_text(tl!("First page")).clicked() {
                v.go_to(0, true);
            }
            if ui.button("◀").on_hover_text(tl!("Previous page")).clicked() {
                v.prev_page();
            }
            // Page number field.
            let key = (v.id, v.current_page);
            if self.page_field_page != Some(key) {
                self.page_field = (v.current_page + 1).to_string();
                self.page_field_page = Some(key);
            }
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.page_field)
                    .desired_width(48.0)
                    .horizontal_align(egui::Align::Center),
            );
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                if let Ok(n) = self.page_field.trim().parse::<usize>() {
                    v.go_to(n.clamp(1, v.page_count()) - 1, true);
                }
                self.page_field_page = None;
            }
            ui.label(fmt("of {n}", &[("n", &v.page_count())]));
            if ui.button("▶").on_hover_text(tl!("Next page")).clicked() {
                v.next_page();
            }
            if ui.button("⏭").on_hover_text(tl!("Last page")).clicked() {
                v.go_to(v.page_count().saturating_sub(1), true);
            }
            ui.separator();
            if ui.button("➖").on_hover_text(tl!("Zoom out")).clicked() {
                v.zoom_out();
            }
            let label = match v.zoom_mode {
                ZoomMode::FitWidth => tl!("Fit width").to_string(),
                ZoomMode::FitPage => tl!("Fit page").to_string(),
                ZoomMode::Fixed => format!("{:.0}%", v.effective_zoom() * 100.0),
            };
            egui::ComboBox::from_id_salt("zoom").selected_text(label).width(110.0).show_ui(ui, |ui| {
                if ui.selectable_label(v.zoom_mode == ZoomMode::FitWidth, tl!("Fit width")).clicked() {
                    v.set_zoom_mode(ZoomMode::FitWidth);
                    self.settings.zoom_mode = ZoomMode::FitWidth;
                }
                if ui.selectable_label(v.zoom_mode == ZoomMode::FitPage, tl!("Fit page")).clicked() {
                    v.set_zoom_mode(ZoomMode::FitPage);
                    self.settings.zoom_mode = ZoomMode::FitPage;
                }
                ui.separator();
                for z in [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0] {
                    let on = v.zoom_mode == ZoomMode::Fixed && (v.zoom - z).abs() < 1e-3;
                    if ui.selectable_label(on, format!("{:.0}%", z * 100.0)).clicked() {
                        v.set_zoom(z);
                    }
                }
            });
            if ui.button("➕").on_hover_text(tl!("Zoom in")).clicked() {
                v.zoom_in();
            }
            ui.separator();
            if ui.button("⟲").on_hover_text(tl!("Rotate left")).clicked() {
                v.rotate(false);
            }
            if ui.button("⟳").on_hover_text(tl!("Rotate right")).clicked() {
                v.rotate(true);
            }
            if ui.selectable_label(v.facing, "📖").on_hover_text(tl!("Two pages side by side")).clicked() {
                self.settings.facing = !v.facing;
                v.set_facing(self.settings.facing, self.settings.cover_page);
            }
            ui.separator();
            if ui.selectable_label(v.tool == Tool::Hand, "✋").on_hover_text(tl!("Hand: drag to scroll")).clicked() {
                v.tool = Tool::Hand;
            }
            if ui
                .selectable_label(v.tool == Tool::Select, egui::RichText::new("T").strong())
                .on_hover_text(tl!("Select text"))
                .clicked()
            {
                v.tool = Tool::Select;
            }
            ui.separator();
            if ui.button("🔍").on_hover_text(tl!("Find…")).clicked() {
                self.settings.show_side_panel = true;
                self.settings.side_panel = SidePanel::Search;
                self.focus_search = true;
            }
            if ui.button("⛶").on_hover_text(tl!("Full screen")).clicked() {
                self.fullscreen = !self.fullscreen;
                ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
            }
        });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let mut close = None;
        egui::ScrollArea::horizontal().id_salt("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, v) in self.views.iter().enumerate() {
                    let r =
                        ui.selectable_label(i == self.active, &v.title).on_hover_text(v.path().display().to_string());
                    if r.clicked() {
                        self.active = i;
                    }
                    if r.middle_clicked() {
                        close = Some(i);
                    }
                    if ui.small_button("×").on_hover_text(tl!("Close tab")).clicked() {
                        close = Some(i);
                    }
                    ui.add_space(6.0);
                }
            });
        });
        if let Some(i) = close {
            self.close(i);
        }
    }

    fn side_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let mut changed = false;
            changed |=
                ui.selectable_value(&mut self.settings.side_panel, SidePanel::Thumbnails, tl!("Pages")).changed();
            changed |=
                ui.selectable_value(&mut self.settings.side_panel, SidePanel::Outline, tl!("Contents")).changed();
            changed |= ui.selectable_value(&mut self.settings.side_panel, SidePanel::Search, tl!("Search")).changed();
            if changed {
                self.save_settings();
            }
        });
        ui.separator();
        let Some(v) = self.views.get_mut(self.active) else {
            ui.label(RichText::new(tl!("No document open")).weak());
            return;
        };
        match self.settings.side_panel {
            SidePanel::Thumbnails => v.thumbnails(ui, &self.pool),
            SidePanel::Outline => {
                if v.doc.outline().is_empty() {
                    ui.label(RichText::new(tl!("This document has no table of contents")).weak());
                } else {
                    let doc = v.doc.clone();
                    let mut go = None;
                    egui::ScrollArea::both().id_salt(("outline", v.id)).auto_shrink(false).show(ui, |ui| {
                        outline_ui(ui, doc.outline(), &mut go, Id::new(("outline", v.id)));
                    });
                    if let Some(p) = go {
                        v.go_to(p, true);
                    }
                }
            }
            SidePanel::Search => search_ui(ui, v, &self.pool, std::mem::take(&mut self.focus_search)),
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(v) = self.view() {
                ui.label(fmt("Page {page} of {n}", &[("page", &(v.current_page + 1)), ("n", &v.page_count())]));
                if let Ok(m) = v.doc.page_meta(v.current_page) {
                    ui.separator();
                    ui.label(format!("{}×{} px, {} dpi", m.width, m.height, m.dpi));
                }
                ui.separator();
                ui.label(format!("{:.0}%", v.effective_zoom() * 100.0));
                if let Some(link) = &v.hover_link {
                    ui.separator();
                    ui.label(RichText::new(link).italics());
                }
            }
            if let Some(t) = &self.task {
                ui.separator();
                let frac = if t.total > 0 { t.done as f32 / t.total as f32 } else { 0.0 };
                let text = if t.total > 0 { format!("{} {}/{}", t.label, t.done, t.total) } else { t.label.clone() };
                ui.add(egui::ProgressBar::new(frac).desired_width(260.0).text(text).animate(t.total == 0));
                if !t.note.is_empty() {
                    ui.label(RichText::new(&t.note).weak());
                }
                if ui.small_button(tl!("Cancel")).clicked() {
                    t.cancel.store(true, Ordering::Relaxed);
                }
            }
            if self.opening > 0 {
                ui.separator();
                ui.spinner();
                ui.label(tl!("Opening…"));
            }
            let now = ui.input(|i| i.time);
            if let Some((msg, until)) = &self.message {
                if now < *until {
                    ui.separator();
                    ui.label(msg);
                } else {
                    self.message = None;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if portable::current().dir.is_some() {
                    ui.label(RichText::new(tl!("Portable")).weak()).on_hover_text(self.data_dir.display().to_string());
                }
            });
        });
    }

    fn welcome(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.2);
            ui.heading(RichText::new(APP_NAME).size(32.0));
            ui.label(tl!("A fast, portable DjVu viewer"));
            ui.add_space(16.0);
            if ui.add(egui::Button::new(RichText::new(tl!("Open a DjVu file…")).size(16.0))).clicked() {
                self.open_dialog();
            }
            ui.label(RichText::new(tl!("…or drop files on this window")).weak());
            if !self.settings.recent.is_empty() {
                ui.add_space(24.0);
                ui.label(RichText::new(tl!("Recent files")).strong());
                let mut pick = None;
                for p in self.settings.recent.iter().take(10) {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if ui
                        .add_enabled(p.exists(), egui::Link::new(name))
                        .on_hover_text(p.display().to_string())
                        .clicked()
                    {
                        pick = Some(p.clone());
                    }
                }
                if let Some(p) = pick {
                    self.open(p);
                }
            }
        });
    }

    fn modals(&mut self, ctx: &egui::Context) {
        let Some(modal) = &mut self.modal else { return };
        let mut close = false;
        let mut go = None;
        let mut open_url = None;
        let mut extract = None;
        let resp = egui::Modal::new(Id::new("modal")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            match modal {
                Modal::Extract(from, to) => {
                    ui.heading(tl!("Save pages as DjVu"));
                    let n = self.views.get(self.active).map_or(1, DocView::page_count);
                    ui.horizontal(|ui| {
                        ui.label(tl!("Pages"));
                        ui.add(egui::TextEdit::singleline(from).desired_width(60.0));
                        ui.label("–");
                        ui.add(egui::TextEdit::singleline(to).desired_width(60.0));
                        ui.label(fmt("of {n}", &[("n", &n)]));
                    });
                    let range = match (from.trim().parse::<usize>(), to.trim().parse::<usize>()) {
                        (Ok(a), Ok(b)) if a >= 1 && a <= b && b <= n => Some((a, b)),
                        _ => None,
                    };
                    ui.horizontal(|ui| {
                        if ui.add_enabled(range.is_some(), egui::Button::new(tl!("Save…"))).clicked() {
                            extract = range;
                            close = true;
                        }
                        if ui.button(tl!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                }
                Modal::GoToPage(text) => {
                    ui.heading(tl!("Go to page"));
                    let n = self.views.get(self.active).map_or(1, DocView::page_count);
                    let r = ui.add(egui::TextEdit::singleline(text).hint_text(format!("1–{n}")));
                    r.request_focus();
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        if ui.button(tl!("Go")).clicked() || enter {
                            if let Ok(p) = text.trim().parse::<usize>() {
                                go = Some(p.clamp(1, n) - 1);
                            }
                            close = true;
                        }
                        if ui.button(tl!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                }
                Modal::ConfirmLink(url) => {
                    ui.heading(tl!("Open web link?"));
                    ui.label(tl!("The document links to:"));
                    ui.label(RichText::new(url.as_str()).monospace());
                    ui.horizontal(|ui| {
                        if ui.button(tl!("Open in browser")).clicked() {
                            open_url = Some(url.clone());
                            close = true;
                        }
                        if ui.button(tl!("Copy address")).clicked() {
                            ui.ctx().copy_text(url.clone());
                            close = true;
                        }
                        if ui.button(tl!("Cancel")).clicked() {
                            close = true;
                        }
                    });
                }
                Modal::About => {
                    ui.heading(format!("{APP_NAME} {VERSION}"));
                    ui.label(tl!("A fast, portable DjVu viewer written in Rust."));
                    ui.label(tl!("Free and open source: MIT OR Apache-2.0."));
                    ui.label(tl!("DjVu decoding: djvu-rs (MIT). Interface: egui."));
                    ui.hyperlink(HOMEPAGE);
                    ui.label(RichText::new(fmt("Settings folder: {dir}", &[("dir", &self.data_dir.display())])).weak());
                    if ui.button(tl!("Close")).clicked() {
                        close = true;
                    }
                }
                Modal::Shortcuts => {
                    ui.heading(tl!("Keyboard shortcuts"));
                    egui::Grid::new("keys").striped(true).show(ui, |ui| {
                        for (k, what) in shortcut_list() {
                            ui.label(RichText::new(k).monospace());
                            ui.label(what);
                            ui.end_row();
                        }
                    });
                    if ui.button(tl!("Close")).clicked() {
                        close = true;
                    }
                }
                Modal::Error(text) => {
                    ui.heading(tl!("Something went wrong"));
                    ui.label(text.as_str());
                    if ui.button(tl!("Close")).clicked() {
                        close = true;
                    }
                }
            }
        });
        if resp.should_close() || close {
            self.modal = None;
        }
        if let Some(p) = go {
            self.with_view(|v| v.go_to(p, true));
        }
        if let Some(url) = open_url {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        if let Some((a, b)) = extract {
            self.save_pages(a, b);
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.applied_theme == Some(self.settings.theme) {
            return;
        }
        ctx.set_theme(match self.settings.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
        });
        self.applied_theme = Some(self.settings.theme);
    }
}

fn shortcut_list() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Ctrl+O", tl!("Open…")),
        ("Ctrl+W", tl!("Close tab")),
        ("Ctrl+N", tl!("Create DjVu…")),
        ("Ctrl+P", tl!("Print…")),
        ("Ctrl+Tab", tl!("Next tab")),
        ("PgDn / PgUp", tl!("Next / previous page")),
        ("Space / Shift+Space", tl!("Scroll one screen")),
        ("Home / End", tl!("First / last page")),
        ("Ctrl+G", tl!("Go to page…")),
        ("Alt+← / Alt+→", tl!("Back / forward")),
        ("Ctrl+F", tl!("Find…")),
        ("F3 / Shift+F3", tl!("Next / previous match")),
        ("Ctrl+C", tl!("Copy selected text")),
        ("Ctrl + / Ctrl −", tl!("Zoom in / out")),
        ("Ctrl+wheel", tl!("Zoom at the pointer")),
        ("Ctrl+0", tl!("Actual size")),
        ("Ctrl+1 / Ctrl+2", tl!("Fit width / fit page")),
        ("Ctrl+R / Ctrl+Shift+R", tl!("Rotate right / left")),
        ("F9", tl!("Side panel")),
        ("F11", tl!("Full screen")),
        ("Esc", tl!("Leave full screen, clear selection and search")),
    ]
}

fn outline_ui(ui: &mut Ui, items: &[OutlineItem], go: &mut Option<usize>, parent: Id) {
    for (i, item) in items.iter().enumerate() {
        let id = parent.with(i);
        let label = |ui: &mut Ui, go: &mut Option<usize>| {
            let r = ui.selectable_label(false, &item.title);
            let r = match item.page {
                Some(p) => r.on_hover_text(fmt("Page {page}", &[("page", &(p + 1))])),
                None => r,
            };
            if r.clicked()
                && let Some(p) = item.page
            {
                *go = Some(p);
            }
        };
        if item.children.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                label(ui, go);
            });
        } else {
            let open_default = false;
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open_default)
                .show_header(ui, |ui| label(ui, go))
                .body(|ui| outline_ui(ui, &item.children, go, id));
        }
    }
}

fn search_ui(ui: &mut Ui, v: &mut DocView, pool: &Pool, focus: bool) {
    let r = ui.add(
        egui::TextEdit::singleline(&mut v.search.options.query)
            .hint_text(tl!("Find in document"))
            .desired_width(f32::INFINITY),
    );
    if focus {
        r.request_focus();
    }
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    ui.horizontal(|ui| {
        ui.checkbox(&mut v.search.options.match_case, tl!("Match case"));
        ui.checkbox(&mut v.search.options.whole_words, tl!("Whole words"));
    });
    let same = v.search.options == v.search.searched && !v.search.hits.is_empty();
    ui.horizontal(|ui| {
        if ui.button(tl!("Find")).clicked() || enter {
            if same {
                v.next_hit(!ui.input(|i| i.modifiers.shift));
            } else {
                v.start_search(pool);
            }
            if enter {
                r.request_focus();
            }
        }
        if ui
            .add_enabled(!v.search.hits.is_empty(), egui::Button::new("▲"))
            .on_hover_text(tl!("Previous match"))
            .clicked()
        {
            v.next_hit(false);
        }
        if ui.add_enabled(!v.search.hits.is_empty(), egui::Button::new("▼")).on_hover_text(tl!("Next match")).clicked()
        {
            v.next_hit(true);
        }
        if v.search.running {
            ui.spinner();
            if ui.small_button(tl!("Stop")).clicked() {
                v.stop_search();
            }
        }
    });
    if !v.search.searched.query.is_empty() {
        let n = v.search.hits.len() as u64;
        let text = if n == 0 && !v.search.running {
            tl!("Nothing found").to_string()
        } else {
            trn("{n} match|{n} matches", n, &[])
        };
        ui.label(RichText::new(text).weak());
    }
    ui.separator();
    let mut pick = None;
    let row_h = ui.text_style_height(&egui::TextStyle::Body) * 2.4;
    let current = v.search.current;
    egui::ScrollArea::vertical().id_salt(("hits", v.id)).auto_shrink(false).show_rows(
        ui,
        row_h,
        v.search.hits.len(),
        |ui, range| {
            for i in range {
                let Some(hit) = v.search.hits.get(i) else { continue };
                let text = format!("{}: {}", fmt("p. {page}", &[("page", &(hit.page + 1))]), hit.context);
                let r = ui.add_sized(
                    [ui.available_width(), row_h],
                    egui::Button::selectable(current == Some(i), text).wrap_mode(egui::TextWrapMode::Truncate),
                );
                if r.clicked() {
                    pick = Some(i);
                }
            }
        },
    );
    if let Some(i) = pick {
        v.search.current = Some(i);
        v.reveal_hit(i);
    }
}

/// `\\?\C:\x` → `C:\x` (canonicalize adds the prefix on Windows; it looks odd in the UI).
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

impl eframe::App for DjCraftApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        self.drain(&ctx);
        for f in ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect::<Vec<_>>()
        }) {
            if self.create.open {
                self.create.add([f]);
            } else {
                self.open(f);
            }
        }
        self.shortcuts(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            self.remember_all();
        }

        let title = match self.view() {
            Some(v) => format!("{} — {APP_NAME}", v.title),
            None => APP_NAME.to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        if !self.fullscreen {
            egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
            egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
            if !self.views.is_empty() {
                egui::Panel::top("tabs").show(ui, |ui| self.tabs(ui));
            }
            egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
            if self.settings.show_side_panel {
                let r = egui::Panel::left("side")
                    .resizable(true)
                    .default_size(self.settings.side_panel_width)
                    .min_size(120.0)
                    .show(ui, |ui| self.side_panel(ui));
                let w = r.response.rect.width();
                if (w - self.settings.side_panel_width).abs() > 1.0 && !ctx.input(|i| i.pointer.any_down()) {
                    self.settings.side_panel_width = w;
                    self.save_settings();
                }
            }
        }
        let mut actions = Vec::new();
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(ui.visuals().extreme_bg_color)).show(ui, |ui| {
            match self.views.get_mut(self.active) {
                Some(v) => v.show(ui, &self.pool, &mut actions),
                None => self.welcome(ui),
            }
        });
        for a in actions {
            match a {
                Action::OpenExternal(url) => {
                    if self.settings.confirm_external_links {
                        self.modal = Some(Modal::ConfirmLink(url));
                    } else {
                        ctx.open_url(egui::OpenUrl::new_tab(url));
                    }
                }
                Action::ExportPage(p) => self.export_page(p),
                Action::Message(m) => self.note(&ctx, m),
            }
        }
        if let Some(req) = self.create.show(&ctx, self.task.is_some()) {
            self.start_create(req);
        }
        self.modals(&ctx);
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
