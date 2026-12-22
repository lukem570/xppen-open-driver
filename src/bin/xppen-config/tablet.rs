//! The outline of the tablet and pen, with what each control does in a box
//! outside it.
//!
//! Everything sits on one grid of ten rows: keys 1-4, two for the dial, keys
//! 5-8. A control, its line and its box share a row, so every line is
//! straight, and all of them use the same stroke.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Vec2,
    WidgetInfo,
};

use crate::app::App;
use crate::binding::{Slot, pretty};
use crate::theme::{self, ACCENT, ERROR, MUTED, OUTLINE, RAISED, TEXT};

const STROKE: f32 = 1.5;

// Drawing units.
const BOX_W: f32 = 30.0;
const BOX_H: f32 = 3.9;
const ROW: f32 = 5.0;
const TABLET_X: f32 = BOX_W + 6.0;
const TABLET_W: f32 = 98.0;
const TABLET_H: f32 = 54.0;
const PEN_X: f32 = TABLET_X + TABLET_W + 9.0;
const PEN_BOX_X: f32 = PEN_X + 8.0;
const W: f32 = PEN_BOX_X + BOX_W;

const KEY_X: f32 = TABLET_X + 3.0;
const KEY_W: f32 = 7.4;
const DIAL_X: f32 = KEY_X + KEY_W / 2.0;
const DIAL_R: f32 = 4.2;

/// Every control and its row.
const ROWS: [(Slot, usize); 12] = [
    (Slot::Key(1), 0),
    (Slot::Key(2), 1),
    (Slot::Key(3), 2),
    (Slot::Key(4), 3),
    (Slot::DialCw, 4),
    (Slot::DialCcw, 5),
    (Slot::Key(5), 6),
    (Slot::Key(6), 7),
    (Slot::Key(7), 8),
    (Slot::Key(8), 9),
    (Slot::Pen2, 5),
    (Slot::Pen1, 6),
];

fn row_y(row: usize) -> f32 {
    2.0 + ROW * (row as f32 + 0.5)
}

impl App {
    pub fn tablet_view(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_rect_before_wrap();
        let background = ui.allocate_rect(avail, Sense::click());
        let scale = (avail.width() / W).min(avail.height() / TABLET_H).min(8.0);
        let origin = avail.center() - Vec2::new(W, TABLET_H) * scale / 2.0;
        let pt = |x: f32, y: f32| origin + Vec2::new(x, y) * scale;
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pt(x, y), Vec2::new(w, h) * scale);
        let p = ui.painter_at(avail.expand(4.0));
        let prof = self.profile().clone();
        let mut clicked = None;

        // The device itself.
        frame(&p, rect(TABLET_X, 0.0, TABLET_W, TABLET_H), 2.2 * scale, OUTLINE);
        frame(&p, rect(TABLET_X + 13.4, 3.0, TABLET_W - 16.4, TABLET_H - 6.0), 0.6 * scale, OUTLINE);
        let dial = pt(DIAL_X, (row_y(4) + row_y(5)) / 2.0);
        p.circle_stroke(dial, DIAL_R * scale, Stroke::new(STROKE, OUTLINE));
        p.circle_stroke(dial, DIAL_R * 0.55 * scale, Stroke::new(STROKE, OUTLINE));
        let pen = |x: f32, y: f32| pt(PEN_X + x, y);
        p.add(Shape::closed_line(
            vec![
                pen(-0.9, 0.0),
                pen(0.9, 0.0),
                pen(1.6, 1.4),
                pen(2.0, 28.0),
                pen(1.8, 46.0),
                pen(0.25, TABLET_H),
                pen(-0.25, TABLET_H),
                pen(-1.8, 46.0),
                pen(-2.0, 28.0),
                pen(-1.6, 1.4),
            ],
            Stroke::new(STROKE, OUTLINE),
        ));
        p.line_segment([pen(-1.8, 46.0), pen(1.8, 46.0)], Stroke::new(STROKE, OUTLINE));

        // Controls. The highlighted ones go last so their lines end up on top.
        let mut order = ROWS.map(|(slot, row)| {
            let y = row_y(row);
            let is_pen = matches!(slot, Slot::Pen1 | Slot::Pen2);
            let bx = rect(if is_pen { PEN_BOX_X } else { 0.0 }, y - BOX_H / 2.0, BOX_W, BOX_H);
            let part = match slot {
                Slot::Key(_) => rect(KEY_X, y - 1.7, KEY_W, 3.4),
                Slot::Pen1 | Slot::Pen2 => rect(PEN_X - 0.8, y - 1.9, 1.6, 3.8),
                // Upper and lower half of the dial.
                _ => rect(DIAL_X - DIAL_R, y - ROW / 2.0, DIAL_R * 2.0, ROW),
            };
            let id = ui.scope_id().with(slot.title());
            let on_part = ui
                .interact(part.expand(0.5 * scale), id.with("part"), Sense::CLICK)
                .on_hover_cursor(CursorIcon::PointingHand);
            let resp = ui.interact(bx, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, slot.title()));
            if resp.clicked() || on_part.clicked() {
                clicked = Some(slot);
            }
            let hot = resp.hovered() || on_part.hovered() || resp.has_focus();
            (slot, y, bx, part, hot)
        });
        order.sort_by_key(|(slot, _, _, _, hot)| (self.selection == Some(*slot), *hot));

        let size = (2.3 * scale).clamp(10.0, 15.0);
        for (slot, y, bx, part, hot) in order {
            let selected = self.selection == Some(slot);
            let color = match () {
                _ if self.error_for(slot).is_some() => ERROR,
                _ if selected => ACCENT,
                _ if hot => TEXT,
                _ => OUTLINE,
            };
            let line = Stroke::new(STROKE, color);
            let end = match slot {
                Slot::Key(n) => {
                    frame(&p, part, 0.6 * scale, color);
                    p.text(part.center(), Align2::CENTER_CENTER, n, theme::regular(size * 0.9), color);
                    pt(KEY_X, y)
                }
                Slot::Pen1 | Slot::Pen2 => {
                    frame(&p, part, 0.8 * scale, color);
                    pt(PEN_X + 0.8, y)
                }
                _ => {
                    let dy = ROW / 2.0;
                    let edge = pt(DIAL_X - (DIAL_R * DIAL_R - dy * dy).sqrt(), y);
                    if selected || hot {
                        // Light up the half of the ring this direction stands for.
                        let from = if slot == Slot::DialCw { std::f32::consts::PI } else { 0.0 };
                        let arc = (0..=32).map(|i| {
                            dial + Vec2::angled(from + i as f32 / 32.0 * std::f32::consts::PI) * DIAL_R * scale
                        });
                        p.add(Shape::line(arc.collect(), line));
                    }
                    edge
                }
            };
            let side = if matches!(slot, Slot::Pen1 | Slot::Pen2) { bx.left_center() } else { bx.right_center() };
            p.line_segment([side, end], line);

            if selected || hot {
                p.rect_filled(bx, theme::RADIUS, RAISED);
            }
            frame(&p, bx, 3.0, color);
            let value = slot.get(&prof);
            let mut text = pretty(value);
            match slot {
                Slot::DialCw => text = format!("Right: {text}"),
                Slot::DialCcw => text = format!("Left: {text}"),
                _ => {}
            }
            let ink = if selected || hot { TEXT } else { MUTED };
            let g = theme::fit(&p, &text, theme::regular(size), ink, bx.width() - 1.6 * scale);
            p.galley(bx.center() - g.size() / 2.0, g, ink);
        }

        if clicked.is_some() {
            self.select(clicked);
        } else if background.clicked() {
            self.select(None);
        }
    }
}

fn frame(p: &Painter, r: Rect, radius: f32, color: Color32) {
    p.rect_stroke(r, CornerRadius::same(radius.min(255.0) as u8), Stroke::new(STROKE, color), StrokeKind::Middle);
}

/// An X, used by the panel's close button.
pub fn cross(p: &Painter, c: Pos2, r: f32, color: Color32) {
    for d in [Vec2::new(r, r), Vec2::new(r, -r)] {
        p.line_segment([c - d, c + d], Stroke::new(STROKE, color));
    }
}
