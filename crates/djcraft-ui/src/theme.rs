//! The DjCraft look (docs/design/djcraft-light.png and djcraft-dark.png): a violet accent, quiet
//! neutral surfaces, 6–10 px corners, Segoe UI when Windows has it, and a few shared widgets
//! (primary and outline buttons, navigation rows, underline tabs, icon buttons, the logo).

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    vec2,
};

use crate::icons::{self, Icon};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub accent: Color32,
    pub accent_hover: Color32,
    /// Text and icons on the accent colour.
    pub on_accent: Color32,
    /// Background of a selected row / pressed toggle.
    pub accent_soft: Color32,
    /// Text of a selected row.
    pub accent_soft_text: Color32,
    pub window: Color32,
    /// Side bars and the home navigation.
    pub panel: Color32,
    /// Cards, fields, menus.
    pub surface: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    /// Behind the pages.
    pub page_area: Color32,
}

pub const LIGHT: Palette = Palette {
    dark: false,
    accent: Color32::from_rgb(0x6C, 0x3F, 0xCF),
    accent_hover: Color32::from_rgb(0x5D, 0x31, 0xBE),
    on_accent: Color32::WHITE,
    accent_soft: Color32::from_rgb(0xEE, 0xE7, 0xFC),
    accent_soft_text: Color32::from_rgb(0x5A, 0x2C, 0xBA),
    window: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    panel: Color32::from_rgb(0xF7, 0xF6, 0xFA),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    hover: Color32::from_rgb(0xF0, 0xEE, 0xF5),
    border: Color32::from_rgb(0xE3, 0xE1, 0xEA),
    text: Color32::from_rgb(0x1C, 0x1B, 0x21),
    text_weak: Color32::from_rgb(0x6A, 0x69, 0x75),
    page_area: Color32::from_rgb(0xF1, 0xF1, 0xF5),
};

pub const DARK: Palette = Palette {
    dark: true,
    accent: Color32::from_rgb(0x7A, 0x4C, 0xDB),
    accent_hover: Color32::from_rgb(0x8A, 0x5E, 0xEA),
    on_accent: Color32::WHITE,
    accent_soft: Color32::from_rgb(0x6B, 0x40, 0xC8),
    accent_soft_text: Color32::WHITE,
    window: Color32::from_rgb(0x17, 0x18, 0x1E),
    panel: Color32::from_rgb(0x1C, 0x1D, 0x24),
    surface: Color32::from_rgb(0x22, 0x23, 0x2B),
    hover: Color32::from_rgb(0x2B, 0x2C, 0x36),
    border: Color32::from_rgb(0x30, 0x31, 0x3C),
    text: Color32::from_rgb(0xEC, 0xEB, 0xF2),
    text_weak: Color32::from_rgb(0x9C, 0x9B, 0xA8),
    page_area: Color32::from_rgb(0x24, 0x25, 0x2D),
};

pub fn palette(ui: &Ui) -> Palette {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

/// The bold font family (Segoe UI Bold when present).
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Install fonts and both themes' styles. Call once at start.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    for (theme, pal) in [(egui::Theme::Light, LIGHT), (egui::Theme::Dark, DARK)] {
        ctx.style_mut_of(theme, |style| apply(style, pal));
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut bold_family = Vec::new();
    // Windows' own UI font, read from the system (not shipped with DjCraft).
    let dir =
        std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    for (name, file) in [("segoe", "segoeui.ttf"), ("segoe-bold", "segoeuib.ttf")] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            if name == "segoe" {
                if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
                    list.insert(0, name.into());
                }
            } else {
                bold_family.push(name.to_string());
            }
        }
    }
    // Fall back to the regular proportional fonts (and their Cyrillic/emoji coverage).
    bold_family.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(bold(), bold_family);
    ctx.set_fonts(fonts);
}

fn apply(style: &mut egui::Style, p: Palette) {
    use egui::TextStyle::*;
    style.text_styles = [
        (Small, FontId::proportional(11.5)),
        (Body, FontId::proportional(14.0)),
        (Button, FontId::proportional(14.0)),
        (Heading, FontId::new(26.0, bold())),
        (Monospace, FontId::monospace(13.0)),
    ]
    .into();
    let s = &mut style.spacing;
    s.item_spacing = vec2(8.0, 6.0);
    s.button_padding = vec2(10.0, 5.0);
    s.interact_size.y = 28.0;
    s.menu_margin = Margin::same(6);
    s.window_margin = Margin::same(16);

    let v = &mut style.visuals;
    *v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.window;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = p.page_area;
    v.text_edit_bg_color = Some(p.surface);
    v.faint_bg_color = p.panel;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, if p.dark { p.on_accent } else { p.accent_soft_text });
    v.override_text_color = None;
    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.window;
    w.noninteractive.weak_bg_fill = p.window;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = radius;
    for (state, fill) in [
        (&mut w.inactive, p.surface),
        (&mut w.hovered, p.hover),
        (&mut w.active, p.hover),
        (&mut w.open, p.accent_soft),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.corner_radius = radius;
        state.bg_stroke = Stroke::new(1.0, p.border);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.expansion = 0.0;
    }
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    w.open.fg_stroke = Stroke::new(1.0, p.accent_soft_text);
    w.open.bg_stroke = Stroke::NONE;
}

// ---- widgets ----------------------------------------------------------------------------------

/// The DjCraft mark: a violet rounded square with "Dj".
pub fn logo(painter: &egui::Painter, rect: Rect) {
    let side = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::splat(side));
    painter.rect_filled(r, side * 0.22, LIGHT.accent);
    painter.text(
        r.center() + vec2(0.0, side * 0.02),
        Align2::CENTER_CENTER,
        "Dj",
        FontId::new(side * 0.56, bold()),
        Color32::WHITE,
    );
}

/// A square button with one icon; `on` draws it pressed (accent).
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, on: bool) -> Response {
    let p = palette(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 30.0), Sense::click());
    let fill = if on {
        p.accent_soft
    } else if resp.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    let color = if !ui.is_enabled() {
        p.text_weak.gamma_multiply(0.6)
    } else if on {
        p.accent_soft_text
    } else {
        p.text
    };
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(19.0)), icon, color);
    resp.on_hover_text(tooltip)
}

#[allow(clippy::too_many_arguments)] // one private helper behind the three button styles
fn labelled_button(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    fill: Color32,
    hover: Color32,
    fg: Color32,
    stroke: Stroke,
    height: f32,
) -> Response {
    let font = FontId::proportional(if height > 34.0 { 16.0 } else { 14.0 });
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let icon_w = if icon.is_some() { 26.0 } else { 0.0 };
    let width = galley.size().x + icon_w + 32.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let fill = if resp.hovered() && ui.is_enabled() { hover } else { fill };
    ui.painter().rect(rect, 6.0, fill, stroke, StrokeKind::Inside);
    let mut x = rect.min.x + 16.0;
    if let Some(i) = icon {
        icons::paint(
            ui.painter(),
            Rect::from_min_size(egui::pos2(x, rect.center().y - 10.0), Vec2::splat(20.0)),
            i,
            fg,
        );
        x += icon_w;
    }
    ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
    resp
}

/// The violet call-to-action button.
pub fn primary_button(ui: &mut Ui, icon: Option<Icon>, text: &str) -> Response {
    let p = palette(ui);
    labelled_button(ui, icon, text, p.accent, p.accent_hover, p.on_accent, Stroke::NONE, 32.0)
}

/// A large primary button (home screen).
pub fn primary_button_large(ui: &mut Ui, icon: Option<Icon>, text: &str) -> Response {
    let p = palette(ui);
    labelled_button(ui, icon, text, p.accent, p.accent_hover, p.on_accent, Stroke::NONE, 44.0)
}

/// A secondary button: surface fill, thin border.
pub fn outline_button(ui: &mut Ui, icon: Option<Icon>, text: &str) -> Response {
    let p = palette(ui);
    labelled_button(ui, icon, text, p.surface, p.hover, p.text, Stroke::new(1.0, p.border), 32.0)
}

/// A row of the home navigation.
pub fn nav_item(ui: &mut Ui, icon: Icon, text: &str, selected: bool) -> Response {
    let p = palette(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let (fill, fg) = if selected {
        (if p.dark { p.accent } else { p.accent_soft }, p.accent_soft_text)
    } else if resp.hovered() {
        (p.hover, p.text)
    } else {
        (Color32::TRANSPARENT, p.text)
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    icons::paint(
        ui.painter(),
        Rect::from_min_size(egui::pos2(rect.min.x + 12.0, rect.center().y - 11.0), Vec2::splat(22.0)),
        icon,
        fg,
    );
    ui.painter().text(
        egui::pos2(rect.min.x + 46.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.0),
        fg,
    );
    resp
}

/// An underline tab ("Сторінки | Зміст | Пошук").
pub fn tab(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let p = palette(ui);
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.5), p.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 30.0), Sense::click());
    let fg = if selected {
        if p.dark { p.text } else { p.accent_soft_text }
    } else if resp.hovered() {
        p.text
    } else {
        p.text_weak
    };
    ui.painter().text(rect.center() - vec2(0.0, 2.0), Align2::CENTER_CENTER, text, FontId::proportional(13.5), fg);
    if selected {
        let bar = Rect::from_min_max(
            egui::pos2(rect.min.x + 2.0, rect.max.y - 3.0),
            egui::pos2(rect.max.x - 2.0, rect.max.y - 1.0),
        );
        ui.painter().rect_filled(bar, 1.0, p.accent);
    }
    resp
}

/// A menu entry with an icon on the left and an optional shortcut on the right.
pub fn menu_item(ui: &mut Ui, icon: Icon, text: &str, shortcut: &str) -> Response {
    let p = palette(ui);
    let width = ui.available_width().max(230.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect_filled(rect, 6.0, p.accent_soft);
    }
    let fg = if hovered { p.accent_soft_text } else { p.text };
    icons::paint(
        ui.painter(),
        Rect::from_min_size(egui::pos2(rect.min.x + 10.0, rect.center().y - 10.0), Vec2::splat(20.0)),
        icon,
        fg,
    );
    ui.painter().text(
        egui::pos2(rect.min.x + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.0),
        fg,
    );
    if !shortcut.is_empty() {
        ui.painter().text(
            egui::pos2(rect.max.x - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            shortcut,
            FontId::proportional(13.0),
            p.text_weak,
        );
    }
    resp
}

/// A thin horizontal rule in the border colour.
pub fn rule(ui: &mut Ui) {
    let p = palette(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, p.border));
}
