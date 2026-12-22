//! Colours, type and shared drawing helpers.
//!
//! The base is a neutral slate so it sits quietly next to art software. The
//! only strong colour is the current profile's, which tints the tablet
//! drawing and every highlight.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2, Rect, Stroke,
    StrokeKind, TextStyle, Vec2,
};

use crate::binding::{Kind, pretty};

pub const CANVAS: Color32 = Color32::from_rgb(0x26, 0x2A, 0x33);
pub const PANEL: Color32 = Color32::from_rgb(0x2E, 0x33, 0x3E);
pub const RAISED: Color32 = Color32::from_rgb(0x3B, 0x42, 0x50);
pub const HOVER: Color32 = Color32::from_rgb(0x48, 0x50, 0x61);
pub const LINE: Color32 = Color32::from_rgb(0x5C, 0x66, 0x7A);
pub const WELL: Color32 = Color32::from_rgb(0x1F, 0x23, 0x2B);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF3);
pub const MUTED: Color32 = Color32::from_rgb(0xAE, 0xB6, 0xC6);
/// Text on top of an accent fill.
pub const INK: Color32 = Color32::from_rgb(0x1B, 0x1E, 0x25);
pub const ERROR: Color32 = Color32::from_rgb(0xFF, 0x8F, 0x8F);
pub const OK: Color32 = Color32::from_rgb(0x6F, 0xD3, 0x9A);

/// Profile colours, by the name stored in the config.
pub const ACCENTS: &[(&str, Color32)] = &[
    ("coral", Color32::from_rgb(0xFF, 0x91, 0x7A)),
    ("sky", Color32::from_rgb(0x74, 0xBA, 0xF7)),
    ("mint", Color32::from_rgb(0x66, 0xD4, 0xAB)),
    ("amber", Color32::from_rgb(0xF4, 0xBC, 0x62)),
    ("violet", Color32::from_rgb(0xB3, 0xA2, 0xFB)),
    ("rose", Color32::from_rgb(0xF4, 0x95, 0xC2)),
];

/// A profile's colour; unnamed or unknown colours go by position.
pub fn accent(name: &str, index: usize) -> Color32 {
    ACCENTS.iter().find(|(n, _)| *n == name).unwrap_or(&ACCENTS[index % ACCENTS.len()]).1
}

/// Blend `a` towards `b` by `t`, as an opaque colour.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn medium_family() -> FontFamily {
    FontFamily::Name("medium".into())
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, medium_family())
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
    for (family, name) in [(FontFamily::Proportional, "noto"), (medium_family(), "noto-medium")] {
        let mut list = vec![name.to_string()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    set_accent(ctx, ACCENTS[0].1);
}

/// Apply the whole style with `accent` as the highlight colour.
pub fn set_accent(ctx: &egui::Context, accent: Color32) {
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, regular(12.5)),
            (TextStyle::Body, regular(14.0)),
            (TextStyle::Button, regular(14.0)),
            (TextStyle::Heading, medium(21.0)),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.icon_width = 18.0;
        s.spacing.icon_width_inner = 9.0;
        s.spacing.slider_width = 170.0;

        let v = &mut s.visuals;
        v.panel_fill = CANVAS;
        v.window_fill = RAISED;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = WELL;
        v.text_edit_bg_color = Some(WELL);
        v.weak_text_color = Some(MUTED);
        v.override_text_color = None;
        v.selection.bg_fill = accent;
        v.selection.stroke = Stroke::new(1.5, INK);
        v.slider_trailing_fill = true;
        v.error_fg_color = ERROR;

        let r = CornerRadius::same(7);
        let w = &mut v.widgets;
        for (st, fill, edge, fg) in [
            (&mut w.noninteractive, PANEL, RAISED, TEXT),
            (&mut w.inactive, RAISED, Color32::TRANSPARENT, TEXT),
            (&mut w.hovered, HOVER, Color32::TRANSPARENT, TEXT),
            (&mut w.active, mix(RAISED, accent, 0.35), Color32::TRANSPARENT, TEXT),
            (&mut w.open, HOVER, Color32::TRANSPARENT, TEXT),
        ] {
            st.bg_fill = fill;
            st.weak_bg_fill = fill;
            st.bg_stroke = Stroke::new(1.0, edge);
            st.fg_stroke = Stroke::new(1.2, fg);
            st.corner_radius = r;
            st.expansion = 0.0;
        }
    });
}

/// Text fields: keep selected text readable and the focus outline visible.
pub fn field_style(ui: &mut egui::Ui, accent: Color32) {
    let s = &mut ui.visuals_mut().selection;
    s.bg_fill = mix(WELL, accent, 0.4);
    s.stroke = Stroke::new(1.5, accent);
}

/// Radio buttons: visible rings, close together.
pub fn radio_style(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.bg_fill = WELL;
    w.inactive.bg_stroke = Stroke::new(1.5, LINE);
    w.hovered.bg_stroke = Stroke::new(1.5, MUTED);
}

/// Draw a binding starting at `left` (its left-centre): shortcuts as
/// keycaps, everything else as text. Text is cut to fit `max_width`.
pub fn paint_binding(p: &Painter, left: Pos2, value: &str, size: f32, max_width: f32, color: Color32) -> f32 {
    let label = pretty(value);
    let is_keys = Kind::of(value) == Kind::Keys && !value.trim().is_empty();
    if !is_keys {
        let mut job = egui::text::LayoutJob::simple_singleline(label, regular(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
        let g = p.layout_job(job);
        let w = g.size().x;
        p.galley(left - Vec2::new(0.0, g.size().y / 2.0), g, color);
        return w;
    }
    let mut x = left.x;
    let h = size * 1.75;
    for part in label.split(" + ") {
        let g = p.layout_no_wrap(part.to_string(), medium(size * 0.94), color);
        let w = (g.size().x + size * 0.95).max(h);
        if x + w > left.x + max_width {
            break;
        }
        let r = Rect::from_min_size(Pos2::new(x, left.y - h / 2.0), Vec2::new(w, h));
        let cr = CornerRadius::same((size * 0.35) as u8);
        // A darker lip underneath makes it read as a physical key.
        p.rect_filled(r.translate(Vec2::new(0.0, size * 0.14)), cr, mix(CANVAS, Color32::BLACK, 0.45));
        p.rect(r, cr, RAISED, Stroke::new(1.0, LINE), StrokeKind::Inside);
        p.galley(r.center() - g.size() / 2.0, g, color);
        x += w + size * 0.35;
    }
    x - left.x
}
