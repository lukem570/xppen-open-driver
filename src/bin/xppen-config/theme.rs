//! Colours, type and widget style: near-black, grey outlines, and one green
//! that only marks what is selected or in use.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Vec2,
};

pub const BAR: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
pub const BG: Color32 = Color32::from_rgb(0x09, 0x09, 0x09);
pub const PANEL: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
pub const RAISED: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);
pub const HOVER: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x2C);
pub const EDGE: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x3A);
/// Every line of the tablet drawing.
pub const OUTLINE: Color32 = Color32::from_rgb(0x8C, 0x8C, 0x8C);
pub const TEXT: Color32 = Color32::from_rgb(0xE8, 0xE8, 0xE8);
pub const MUTED: Color32 = Color32::from_rgb(0xA0, 0xA0, 0xA0);
pub const ACCENT: Color32 = Color32::from_rgb(0x5C, 0xDB, 0x4B);
pub const ERROR: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x7A);

pub const RADIUS: CornerRadius = CornerRadius::same(3);

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        ("noto", &include_bytes!("../../../assets/NotoSans-Regular.ttf")[..]),
        ("noto-medium", &include_bytes!("../../../assets/NotoSans-Medium.ttf")[..]),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, name) in [(FontFamily::Proportional, "noto"), (medium(1.0).family, "noto-medium")] {
        let mut list = vec![name.to_string()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(style);
}

fn style(s: &mut egui::Style) {
    s.text_styles = [
        (TextStyle::Small, regular(12.5)),
        (TextStyle::Body, regular(14.0)),
        (TextStyle::Button, regular(14.0)),
        (TextStyle::Heading, medium(19.0)),
        (TextStyle::Monospace, FontId::monospace(13.5)),
    ]
    .into();
    s.spacing.item_spacing = Vec2::new(8.0, 8.0);
    s.spacing.button_padding = Vec2::new(12.0, 6.0);
    s.spacing.interact_size.y = 32.0;
    s.spacing.icon_width = 18.0;
    s.spacing.icon_width_inner = 9.0;
    s.spacing.slider_width = 260.0;

    let v = &mut s.visuals;
    v.panel_fill = BG;
    v.window_fill = RAISED;
    v.window_stroke = Stroke::new(1.0, EDGE);
    v.window_corner_radius = RADIUS;
    v.menu_corner_radius = RADIUS;
    v.extreme_bg_color = BAR;
    v.text_edit_bg_color = Some(BAR);
    v.weak_text_color = Some(MUTED);
    v.selection.bg_fill = Color32::from_rgb(0x22, 0x4A, 0x1D);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.slider_trailing_fill = true;
    v.error_fg_color = ERROR;
    let w = &mut v.widgets;
    for (st, fill, edge, fg) in [
        (&mut w.noninteractive, PANEL, RAISED, TEXT),
        (&mut w.inactive, RAISED, EDGE, TEXT),
        (&mut w.hovered, HOVER, OUTLINE, TEXT),
        (&mut w.active, HOVER, ACCENT, TEXT),
        (&mut w.open, HOVER, OUTLINE, TEXT),
    ] {
        st.bg_fill = fill;
        st.weak_bg_fill = fill;
        st.bg_stroke = Stroke::new(1.0, edge);
        st.fg_stroke = Stroke::new(1.2, fg);
        st.corner_radius = RADIUS;
        st.expansion = 0.0;
    }
}

/// One line of text cut to `width`.
pub fn fit(p: &egui::Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    p.layout_job(job)
}
