//! The home screen (docs/design, "01 / Головна"): navigation on the left (Home, Recent,
//! Bookmarks, Settings), the open-file call to action and the recent documents as cards.

use std::path::{Path, PathBuf};

use egui::{Align, Align2, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

use crate::i18n::{self, fmt};
use crate::icons::{self, Icon};
use crate::portable;
use crate::settings::{Settings, Theme};
use crate::theme::{self, Palette};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeTab {
    #[default]
    Home,
    Recent,
    Bookmarks,
    Settings,
}

pub enum HomeAction {
    OpenDialog,
    Create,
    /// Open a file, optionally at a page (0-based).
    Open(PathBuf, Option<usize>),
    SettingsChanged,
    OpenDataFolder,
}

/// "14 бер. 2025, 18:24" in local time; empty for unknown times.
pub fn format_time(secs: u64) -> String {
    if secs == 0 {
        return String::new();
    }
    let Some(t) = i64::try_from(secs)
        .ok()
        .and_then(|s| jiff::Timestamp::from_second(s).ok())
        .map(|ts| ts.to_zoned(jiff::tz::TimeZone::system()))
    else {
        return String::new();
    };
    let months = [
        tl!("Jan."),
        tl!("Feb."),
        tl!("Mar."),
        tl!("Apr."),
        tl!("May"),
        tl!("Jun."),
        tl!("Jul."),
        tl!("Aug."),
        tl!("Sep."),
        tl!("Oct."),
        tl!("Nov."),
        tl!("Dec."),
    ];
    let month = usize::try_from(t.month() - 1).ok().and_then(|m| months.get(m)).copied().unwrap_or("");
    format!("{} {month} {}, {:02}:{:02}", t.day(), t.year(), t.hour(), t.minute())
}

pub fn show(ui: &mut Ui, tab: &mut HomeTab, settings: &mut Settings, data_dir: &Path) -> Vec<HomeAction> {
    let p = theme::palette(ui);
    let mut actions = Vec::new();
    egui::Panel::left("home-nav")
        .exact_size(200.0)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(p.panel).inner_margin(egui::Margin::same(8)).stroke(Stroke::new(1.0, p.border)))
        .show(ui, |ui| {
            ui.add_space(4.0);
            for (t, icon, label) in [
                (HomeTab::Home, Icon::Home, tl!("Home")),
                (HomeTab::Recent, Icon::Clock, tl!("Recent")),
                (HomeTab::Bookmarks, Icon::Bookmark, tl!("Bookmarks")),
            ] {
                if theme::nav_item(ui, icon, label, *tab == t).clicked() {
                    *tab = t;
                }
                ui.add_space(2.0);
            }
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.add_space(4.0);
                if theme::nav_item(ui, Icon::Gear, tl!("Settings"), *tab == HomeTab::Settings).clicked() {
                    *tab = HomeTab::Settings;
                }
            });
        });
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(p.window)).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let width = ui.available_width().min(560.0);
            let margin = ((ui.available_width() - width) / 2.0).max(16.0);
            ui.horizontal(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    match *tab {
                        HomeTab::Home => welcome(ui, p, settings, tab, &mut actions),
                        HomeTab::Recent => recent_page(ui, p, settings, &mut actions),
                        HomeTab::Bookmarks => bookmarks_page(ui, p, settings, &mut actions),
                        HomeTab::Settings => settings_page(ui, settings, data_dir, &mut actions),
                    }
                });
            });
        });
    });
    actions
}

fn welcome(ui: &mut Ui, p: Palette, settings: &Settings, tab: &mut HomeTab, actions: &mut Vec<HomeAction>) {
    ui.add_space(28.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(88.0), Sense::hover());
        theme::logo(ui.painter(), rect);
        ui.add_space(14.0);
        ui.label(
            RichText::new(tl!("Your documents, close at hand")).font(FontId::new(28.0, theme::bold())).color(p.text),
        );
        ui.label(RichText::new(tl!("A fast DjVu viewer")).size(17.0).color(p.text_weak));
        ui.add_space(18.0);
        // Button and its shortcut, centred together.
        let hint = "Ctrl + O";
        let total = 190.0 + 12.0 + 60.0;
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
            if theme::primary_button_large(ui, Some(Icon::Folder), tl!("Open file")).clicked() {
                actions.push(HomeAction::OpenDialog);
            }
            ui.add_space(4.0);
            ui.label(RichText::new(hint).color(p.text_weak));
        });
        ui.add_space(8.0);
        ui.label(RichText::new(tl!("or drag a file here")).color(p.text_weak));
        if ui.link(RichText::new(tl!("Create DjVu from scans, photos or PDF…")).size(13.0)).clicked() {
            actions.push(HomeAction::Create);
        }
    });
    ui.add_space(18.0);
    theme::rule(ui);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tl!("Recent documents")).font(FontId::new(16.0, theme::bold())).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !settings.recent.is_empty()
                && ui.link(RichText::new(format!("{} ›", tl!("Show all"))).size(13.0)).clicked()
            {
                *tab = HomeTab::Recent;
            }
        });
    });
    ui.add_space(6.0);
    if settings.recent.is_empty() {
        ui.label(RichText::new(tl!("No recent files")).color(p.text_weak));
    }
    for r in settings.recent.iter().take(3) {
        if file_card(ui, p, Icon::File, &r.path, &file_title(&r.path), &format_time(r.opened)).clicked() {
            actions.push(HomeAction::Open(r.path.clone(), None));
        }
    }
}

fn page_title(ui: &mut Ui, p: Palette, text: &str) {
    ui.add_space(24.0);
    ui.label(RichText::new(text).font(FontId::new(24.0, theme::bold())).color(p.text));
    ui.add_space(12.0);
}

fn recent_page(ui: &mut Ui, p: Palette, settings: &mut Settings, actions: &mut Vec<HomeAction>) {
    page_title(ui, p, tl!("Recent documents"));
    if settings.recent.is_empty() {
        ui.label(RichText::new(tl!("No recent files")).color(p.text_weak));
        return;
    }
    for r in &settings.recent {
        if file_card(ui, p, Icon::File, &r.path, &file_title(&r.path), &format_time(r.opened)).clicked() {
            actions.push(HomeAction::Open(r.path.clone(), None));
        }
    }
    ui.add_space(8.0);
    if theme::outline_button(ui, None, tl!("Clear the list")).clicked() {
        settings.recent.clear();
        actions.push(HomeAction::SettingsChanged);
    }
}

fn bookmarks_page(ui: &mut Ui, p: Palette, settings: &mut Settings, actions: &mut Vec<HomeAction>) {
    page_title(ui, p, tl!("Bookmarks"));
    if settings.bookmarks.is_empty() {
        ui.label(
            RichText::new(tl!("No bookmarks yet. While reading, press Ctrl+D to mark a page.")).color(p.text_weak),
        );
        return;
    }
    let mut remove = None;
    for (i, b) in settings.bookmarks.iter().enumerate() {
        let title = fmt("{file} — p. {page}", &[("file", &file_title(&b.path)), ("page", &(b.page + 1))]);
        let r = file_card(ui, p, Icon::Bookmark, &b.path, &title, &format_time(b.created));
        if r.clicked() {
            actions.push(HomeAction::Open(b.path.clone(), Some(b.page)));
        }
        r.context_menu(|ui| {
            if ui.button(tl!("Remove")).clicked() {
                remove = Some(i);
                ui.close();
            }
        });
    }
    if let Some(i) = remove {
        settings.bookmarks.remove(i);
        actions.push(HomeAction::SettingsChanged);
    }
    ui.add_space(6.0);
    ui.label(RichText::new(tl!("Right-click a bookmark to remove it.")).size(12.0).color(p.text_weak));
}

fn settings_page(ui: &mut Ui, settings: &mut Settings, data_dir: &Path, actions: &mut Vec<HomeAction>) {
    let p = theme::palette(ui);
    page_title(ui, p, tl!("Settings"));
    let mut changed = false;
    egui::Grid::new("home-settings").num_columns(2).spacing([24.0, 12.0]).show(ui, |ui| {
        ui.label(tl!("Interface language"));
        let mut lang = settings.language.clone();
        let current = if lang == i18n::AUTO {
            tl!("As in the system").to_string()
        } else {
            i18n::LANGUAGES.iter().find(|l| l.code == lang).map_or(lang.clone(), |l| l.name.to_string())
        };
        egui::ComboBox::from_id_salt("lang").selected_text(current).width(220.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut lang, i18n::AUTO.to_string(), tl!("As in the system"));
            for l in &i18n::LANGUAGES {
                ui.selectable_value(&mut lang, l.code.to_string(), l.name);
            }
        });
        if lang != settings.language {
            settings.language = lang;
            i18n::set_language(&settings.language);
            changed = true;
        }
        ui.end_row();
        ui.label(tl!("Theme"));
        ui.horizontal(|ui| {
            for (t, label) in
                [(Theme::System, tl!("As in the system")), (Theme::Light, tl!("Light")), (Theme::Dark, tl!("Dark"))]
            {
                changed |= ui.selectable_value(&mut settings.theme, t, label).changed();
            }
        });
        ui.end_row();
        ui.label(tl!("Reading"));
        ui.vertical(|ui| {
            changed |=
                ui.checkbox(&mut settings.restore_position, tl!("Reopen documents at the last page read")).changed();
            changed |= ui.checkbox(&mut settings.confirm_external_links, tl!("Ask before opening web links")).changed();
        });
        ui.end_row();
        ui.label(tl!("Settings folder"));
        ui.vertical(|ui| {
            let mut shown = data_dir.display().to_string();
            ui.add(egui::TextEdit::singleline(&mut shown).interactive(false).desired_width(320.0));
            let mode = if portable::current().dir.is_some() {
                tl!("Portable mode: settings are kept next to the program")
            } else {
                tl!("Settings are kept in the user profile")
            };
            ui.label(RichText::new(mode).size(12.0).color(p.text_weak));
            if theme::outline_button(ui, Some(Icon::Folder), tl!("Open folder")).clicked() {
                actions.push(HomeAction::OpenDataFolder);
            }
        });
        ui.end_row();
    });
    if changed {
        actions.push(HomeAction::SettingsChanged);
    }
}

fn file_title(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A recent-file card: icon, name, path, time on the right.
fn file_card(ui: &mut Ui, p: Palette, icon: Icon, path: &Path, title: &str, time: &str) -> egui::Response {
    let exists = path.exists();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
    let fill = if resp.hovered() && exists { p.hover } else { p.surface };
    ui.painter().rect(rect, 6.0, fill, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let fg = if exists { p.text } else { p.text_weak };
    icons::paint(ui.painter(), Rect::from_min_size(rect.min + vec2(14.0, 16.0), Vec2::splat(24.0)), icon, fg);
    let text_x = rect.min.x + 56.0;
    let right = if time.is_empty() { 0.0 } else { 140.0 };
    let max_w = (rect.width() - 56.0 - right - 12.0).max(40.0);
    let title_g = ui.painter().layout_job(one_line(title, 14.0, fg, max_w));
    ui.painter().galley(egui::pos2(text_x, rect.min.y + 9.0), title_g, fg);
    let path_g = ui.painter().layout_job(one_line(&path.display().to_string(), 12.0, p.text_weak, max_w));
    ui.painter().galley(egui::pos2(text_x, rect.min.y + 31.0), path_g, p.text_weak);
    if !time.is_empty() {
        ui.painter().text(
            egui::pos2(rect.max.x - 14.0, rect.center().y),
            Align2::RIGHT_CENTER,
            time,
            FontId::proportional(12.0),
            p.text_weak,
        );
    }
    ui.add_space(4.0);
    let resp = if exists { resp } else { resp.on_hover_text(tl!("The file is not found")) };
    if exists { resp } else { resp.on_hover_cursor(egui::CursorIcon::NotAllowed) }
}

/// One line of text, cut with "…" when wider than `width`.
fn one_line(text: &str, size: f32, color: egui::Color32, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat::simple(FontId::proportional(size), color),
    );
    job.wrap =
        egui::text::TextWrapping {
            max_width: width, max_rows: 1, break_anywhere: true, overflow_character: Some('…')
        };
    job
}
