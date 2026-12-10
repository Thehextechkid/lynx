//! Visual design system: dark theme, Segoe UI, spacing and reusable widgets.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText,
    Stroke, TextStyle, Visuals,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x0B, 0x0E, 0x12);
pub const SURFACE: Color32 = Color32::from_rgb(0x14, 0x19, 0x22);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x1B, 0x21, 0x2C);
pub const ELEVATED: Color32 = Color32::from_rgb(0x10, 0x14, 0x1B);
pub const BORDER: Color32 = Color32::from_rgb(0x23, 0x2A, 0x36);
pub const BORDER_LIGHT: Color32 = Color32::from_rgb(0x2F, 0x38, 0x48);
pub const TEXT: Color32 = Color32::from_rgb(0xE9, 0xEE, 0xF5);
pub const MUTED: Color32 = Color32::from_rgb(0x8C, 0x97, 0xA8);
pub const ACCENT: Color32 = Color32::from_rgb(0xE5, 0xA0, 0x0D);
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(36, 25, 2, 40);
pub const SUCCESS: Color32 = Color32::from_rgb(0x3E, 0xCF, 0x8E);
pub const WARNING: Color32 = Color32::from_rgb(0xE8, 0xB4, 0x4A);
pub const DANGER: Color32 = Color32::from_rgb(0xEF, 0x6B, 0x6B);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x16, 0x12, 0x0A);

const SEMIBOLD: &str = "semibold";

pub fn semibold_family() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut have_regular = false;
    let mut have_bold = false;

    let fonts_dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("Fonts");

    if let Ok(bytes) = std::fs::read(fonts_dir.join("segoeui.ttf")) {
        fonts
            .font_data
            .insert("segoe".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".to_owned());
        have_regular = true;
    }
    if let Ok(bytes) = std::fs::read(fonts_dir.join("segoeuib.ttf")) {
        fonts.font_data.insert(
            "segoe-bold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        have_bold = true;
    }

    let mut bold_family: Vec<String> = Vec::new();
    if have_bold {
        bold_family.push("segoe-bold".to_owned());
    }
    if have_regular {
        bold_family.push("segoe".to_owned());
    }
    if let Some(default) = fonts.families.get(&FontFamily::Proportional) {
        for name in default {
            if !bold_family.contains(name) {
                bold_family.push(name.clone());
            }
        }
    }
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), bold_family);

    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(21.0, semibold_family())),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        ),
        (
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        ),
    ]
    .into();

    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(13.0, 7.0);
    style.spacing.interact_size = egui::vec2(40.0, 30.0);
    style.spacing.scroll.bar_width = 8.0;

    let mut v = Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.faint_bg_color = SURFACE;
    v.extreme_bg_color = ELEVATED;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    v.popup_shadow = v.window_shadow;

    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.noninteractive.weak_bg_fill = SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    v.widgets.inactive.bg_fill = SURFACE;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);

    v.widgets.hovered.bg_fill = SURFACE_HOVER;
    v.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_LIGHT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);

    v.widgets.active.bg_fill = ACCENT_SOFT;
    v.widgets.active.weak_bg_fill = ACCENT_SOFT;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.active.corner_radius = CornerRadius::same(8);

    v.widgets.open.bg_fill = SURFACE_HOVER;
    v.widgets.open.weak_bg_fill = SURFACE_HOVER;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER_LIGHT);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.open.corner_radius = CornerRadius::same(8);

    style.visuals = v;
    ctx.set_style(style);
}

pub fn heading(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text)
        .size(size)
        .family(semibold_family())
        .color(TEXT)
}

pub fn muted(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).size(size).color(MUTED)
}

pub fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).size(9.5).color(MUTED));
}

pub fn card() -> egui::Frame {
    egui::Frame::NONE
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

pub fn primary(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .size(13.5)
            .color(ON_ACCENT)
            .family(semibold_family()),
    )
    .fill(ACCENT)
    .stroke(Stroke::NONE)
}

pub fn pill(ui: &mut egui::Ui, text: &str) {
    egui::Frame::NONE
        .fill(SURFACE_HOVER)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(MUTED));
        });
}

pub fn stat(ui: &mut egui::Ui, label: &str, value: &str) {
    egui::Frame::NONE
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(label.to_uppercase()).size(9.5).color(MUTED));
                ui.label(heading(value, 20.0));
            });
        });
}

/// Full-width sidebar navigation row. Returns true when clicked.
pub fn nav_item(ui: &mut egui::Ui, selected: bool, glyph: &str, label: &str) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 36.0), egui::Sense::click());
    let hovered = response.hovered();

    if selected || hovered {
        let fill = if selected { ACCENT_SOFT } else { SURFACE_HOVER };
        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    }

    let glyph_color = if selected { ACCENT } else { MUTED };
    let label_color = if selected || hovered { TEXT } else { MUTED };
    let glyph_rect = egui::Rect::from_min_max(rect.min + egui::vec2(12.0, 0.0), rect.max);
    ui.painter().text(
        glyph_rect.left_center(),
        egui::Align2::LEFT_CENTER,
        glyph,
        egui::FontId::proportional(14.0),
        glyph_color,
    );
    ui.painter().text(
        rect.min + egui::vec2(38.0, rect.height() / 2.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.5),
        label_color,
    );

    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// UV rectangle that centre-crops a texture to the target aspect ratio.
pub fn cover_uv(texture_size: egui::Vec2, target: egui::Vec2) -> egui::Rect {
    let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    if texture_size.x <= 0.0 || texture_size.y <= 0.0 || target.x <= 0.0 || target.y <= 0.0 {
        return full;
    }
    let tex_aspect = texture_size.x / texture_size.y;
    let target_aspect = target.x / target.y;
    if (tex_aspect - target_aspect).abs() < 0.001 {
        return full;
    }
    if tex_aspect > target_aspect {
        // Texture is wider: crop the left and right sides.
        let w = target_aspect / tex_aspect;
        let x0 = (1.0 - w) / 2.0;
        egui::Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x0 + w, 1.0))
    } else {
        // Texture is taller: crop the top and bottom.
        let h = tex_aspect / target_aspect;
        let y0 = (1.0 - h) / 2.0;
        egui::Rect::from_min_max(egui::pos2(0.0, y0), egui::pos2(1.0, y0 + h))
    }
}

/// Rounded artwork with a subtle accent border on hover.
pub fn artwork(
    ui: &mut egui::Ui,
    texture: &egui::TextureHandle,
    size: egui::Vec2,
) -> egui::Response {
    let [tw, th] = texture.size();
    let uv = cover_uv(egui::vec2(tw as f32, th as f32), size);
    let image = egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
        .uv(uv)
        .corner_radius(CornerRadius::same(7))
        .sense(egui::Sense::click());
    let response = ui.add(image);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_stroke(
            response.rect,
            CornerRadius::same(7),
            Stroke::new(1.5_f32, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    response
}
