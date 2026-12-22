//! The clickable wireframe of the tablet and pen.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind,
    Vec2, WidgetInfo,
};

use crate::app::App;
use crate::binding::{Selection, Slot, pretty};
use crate::theme::{self, CANVAS, ERROR, INK, LINE, MUTED, PANEL, TEXT, WELL, mix, paint_binding};

/// Drawing units: the tablet body is 100 wide.
const W: f32 = 100.0;
const H: f32 = 71.0;

/// Fill, outline and label colour of a control.
struct Look {
    fill: Color32,
    line: Stroke,
    label: Color32,
}

fn look(accent: Color32, selected: bool, resp: &Response, error: bool) -> Look {
    let hot = resp.hovered() || resp.has_focus();
    let color = if error { ERROR } else { accent };
    if selected {
        Look { fill: color, line: Stroke::new(1.5, color), label: INK }
    } else if hot {
        Look { fill: mix(PANEL, color, 0.28), line: Stroke::new(1.8, color), label: TEXT }
    } else {
        let edge = if error { ERROR } else { mix(PANEL, accent, 0.62) };
        Look { fill: PANEL, line: Stroke::new(1.4, edge), label: MUTED }
    }
}

impl App {
    pub fn tablet_view(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_rect_before_wrap();
        ui.allocate_rect(avail, Sense::hover());
        let scale = (avail.width() / W).min(avail.height() / H);
        let origin = avail.center() - Vec2::new(W, H) * scale / 2.0;
        let pt = |x: f32, y: f32| origin + Vec2::new(x, y) * scale;
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pt(x, y), Vec2::new(w, h) * scale);
        let cr = |r: f32| CornerRadius::same((r * scale).min(255.0) as u8);
        let size = (1.95 * scale).clamp(10.0, 17.0);

        let accent = self.accent_of(self.current());
        let prof = self.profile().clone();
        let sel = self.selection;
        let p = ui.painter_at(avail.expand(4.0));
        let mut clicked = None;
        let hit = |r: Rect, name: &str, tip: String| {
            let resp = ui
                .interact(r, ui.scope_id().with(name), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tip);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
            resp
        };
        // Lead line from a control to its label.
        let lead = |on: bool, pts: &[Pos2]| {
            let c = if on { accent } else { LINE };
            p.add(Shape::line(pts.to_vec(), Stroke::new(1.2, c)));
            p.circle_filled(pts[pts.len() - 1], 2.4, c);
        };

        // Body and display.
        let outline = Stroke::new(2.0, accent);
        p.rect(rect(0.0, 0.0, W, 54.0), cr(2.6), PANEL, outline, StrokeKind::Inside);
        let screen = rect(14.5, 3.0, 82.5, 48.0);
        let resp = hit(screen, "Display", "Pen settings".into());
        let on = sel == Selection::Settings || resp.has_focus();
        let edge = if on { accent } else { mix(PANEL, accent, if resp.hovered() { 0.75 } else { 0.4 }) };
        p.rect(screen, cr(0.7), WELL, Stroke::new(1.4, edge), StrokeKind::Inside);
        if resp.clicked() {
            clicked = Some(Selection::Settings);
        }

        let name = egui::text::LayoutJob {
            wrap: egui::text::TextWrapping::truncate_at_width(38.0 * scale),
            ..egui::text::LayoutJob::simple_singleline(prof.name.clone(), theme::medium(4.0 * scale), accent)
        };
        let g = p.layout_job(name);
        p.galley(pt(93.5, 47.5) - g.size(), g, accent);

        // Express keys: four above the dial, four below.
        let label_x = 19.0;
        let label_w = 44.0 * scale;
        for n in 1..=8usize {
            let y = if n <= 4 { 4.2 + (n - 1) as f32 * 4.8 } else { 32.4 + (n - 5) as f32 * 4.8 };
            let slot = Slot::Key(n);
            let value = slot.get(&prof);
            let selected = sel == Selection::Key(n);
            let r = rect(3.2, y, 8.0, 3.8);
            let resp = hit(r.expand2(Vec2::new(0.45, 0.45) * scale), &slot.title(), pretty(value));
            let l = look(accent, selected, &resp, self.error_for(slot).is_some());
            p.rect(r, cr(0.8), l.fill, l.line, StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, n, theme::medium(size), l.label);
            let cy = y + 1.9;
            lead(selected, &[pt(11.2, cy), pt(17.0, cy)]);
            let c = if selected || resp.hovered() { TEXT } else { MUTED };
            paint_binding(&p, pt(label_x, cy), value, size, label_w, c);
            if resp.clicked() {
                clicked = Some(Selection::Key(n));
            }
        }

        // Dial.
        let center = pt(7.2, 27.35);
        let radius = 4.0 * scale;
        let selected = sel == Selection::Dial;
        let resp = hit(Rect::from_center_size(center, Vec2::splat(radius * 2.0)), "Dial", "Turn the dial".into());
        let err = self.error_for(Slot::DialCw).is_some() || self.error_for(Slot::DialCcw).is_some();
        let l = look(accent, selected, &resp, err);
        p.circle(center, radius, l.fill, l.line);
        for i in 0..24 {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            let d = Vec2::angled(a);
            p.line_segment([center + d * radius * 0.76, center + d * radius * 0.88], Stroke::new(1.2, l.label));
        }
        p.circle_stroke(center, radius * 0.52, Stroke::new(1.4, l.label));
        for (y, slot, dir) in [(25.4, Slot::DialCw, 1.0), (29.3, Slot::DialCcw, -1.0)] {
            lead(selected, &[pt(11.4, 27.35 + (y - 27.35) * 0.45), pt(14.0, y), pt(17.0, y)]);
            let c = if selected || resp.hovered() { TEXT } else { MUTED };
            turn_arrow(&p, pt(label_x + 1.0, y), 0.95 * scale, dir, c);
            paint_binding(&p, pt(label_x + 3.4, y), slot.get(&prof), size, label_w, c);
        }
        if resp.clicked() {
            clicked = Some(Selection::Dial);
        }

        // Pen, lying below the tablet with its tip to the left.
        let py = 65.0;
        let resp = hit(rect(20.0, py - 2.0, 66.0, 4.0), "Pen", "Pen settings".into());
        let hot = resp.hovered() || resp.has_focus() || sel == Selection::Settings;
        let edge = Stroke::new(if hot { 2.0 } else { 1.5 }, if hot { accent } else { mix(CANVAS, accent, 0.62) });
        p.add(Shape::convex_polygon(
            vec![
                pt(20.6, py - 0.25),
                pt(27.5, py - 1.75),
                pt(50.0, py - 2.0),
                pt(84.0, py - 1.5),
                pt(85.6, py - 0.8),
                pt(85.6, py + 0.8),
                pt(84.0, py + 1.5),
                pt(50.0, py + 2.0),
                pt(27.5, py + 1.75),
                pt(20.6, py + 0.25),
            ],
            PANEL,
            edge,
        ));
        p.line_segment([pt(27.5, py - 1.75), pt(27.5, py + 1.75)], edge);
        p.line_segment([pt(19.4, py), pt(20.6, py)], Stroke::new(2.0, edge.color));
        if resp.clicked() {
            clicked = Some(Selection::Settings);
        }
        for (slot, target, x, lx) in
            [(Slot::Pen1, Selection::Pen1, 32.0, 12.0), (Slot::Pen2, Selection::Pen2, 40.0, 47.0)]
        {
            let selected = sel == target;
            let value = slot.get(&prof);
            let r = rect(x, py - 0.95, 6.4, 1.9);
            let resp = hit(r.expand2(Vec2::new(0.5, 1.0) * scale), &slot.title(), pretty(value));
            let l = look(accent, selected, &resp, self.error_for(slot).is_some());
            p.rect(r, cr(0.95), l.fill, l.line, StrokeKind::Inside);
            let ly = 58.6;
            let c = if selected || resp.hovered() { TEXT } else { MUTED };
            let mid = x + 3.2;
            let w = paint_binding(&p, pt(lx, ly), value, size, 32.0 * scale, c) / scale;
            // Label 1 sits left of its button, label 2 to the right.
            let end = if slot == Slot::Pen1 { (lx + w + 1.2).min(mid) } else { lx - 1.6 };
            lead(selected, &[pt(mid, py - 0.95), pt(mid, ly), pt(end, ly)]);
            if resp.clicked() {
                clicked = Some(target);
            }
        }

        if let Some(s) = clicked {
            self.select(s);
        }
    }
}

/// A three-quarter turn with an arrowhead; `dir` 1 is clockwise.
fn turn_arrow(p: &egui::Painter, c: Pos2, r: f32, dir: f32, color: Color32) {
    let at = |t: f32| {
        // Ends at the upper right (clockwise) or upper left.
        let a = -std::f32::consts::FRAC_PI_2 + dir * (1.1 - (1.0 - t) * 4.8);
        (c + Vec2::angled(a) * r, Vec2::angled(a + dir * std::f32::consts::FRAC_PI_2))
    };
    p.add(Shape::line((0..=16).map(|i| at(i as f32 / 16.0).0).collect(), Stroke::new(1.5, color)));
    let (tip, d) = at(1.0);
    let s = r * 0.55;
    let n = d.rot90();
    p.add(Shape::convex_polygon(vec![tip + d * s, tip + n * s * 0.8, tip - n * s * 0.8], color, Stroke::NONE));
}
