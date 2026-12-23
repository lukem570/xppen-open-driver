//! Line drawing of the tablet and pen, to scale, with what each control does
//! written outside it.
//!
//! Sizes are in millimetres. Body: XPPen's published 390.4 x 250; display:
//! 294 x 165, as the tablet reports over HDMI. Key, dial and pen details are
//! approximate. Every line has the same width and sits on whole pixels.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Painter, Pos2, Rect, Role, Sense, Shape, Stroke, Vec2, WidgetInfo,
};

use crate::app::App;
use crate::binding::{Slot, pretty};
use crate::theme::{self, ACCENT, ERROR, MUTED, OUTLINE, RAISED, TEXT};

const STROKE: f32 = 1.0;

const LABEL_W: f32 = 112.0;
const BODY: Vec2 = Vec2::new(390.4, 250.0);
const BODY_X: f32 = LABEL_W + 24.0;
const SCREEN: Vec2 = Vec2::new(294.0, 165.0);
const SCREEN_X: f32 = BODY_X + BODY.x - SCREEN.x - 25.0;
const CONTROL_X: f32 = BODY_X + 36.0;
const KEY: Vec2 = Vec2::new(27.0, 9.5);
const DIAL_R: f32 = 15.5;
const PEN_X: f32 = BODY_X + BODY.x + 34.0;
const PEN_LEN: f32 = 160.0;
const PEN_LABEL_X: f32 = PEN_X + 28.0;
const PEN_LABEL_W: f32 = 84.0;
const W: f32 = PEN_LABEL_X + PEN_LABEL_W;

/// Distance between rows. Each control shares a row with its label, so every
/// leader line is straight.
const ROW: f32 = 18.0;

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
    BODY.y / 2.0 + ROW * (row as f32 - 4.5)
}

/// Maps millimetres to the screen, snapping to pixel centres.
struct Map {
    origin: Pos2,
    scale: f32,
    ppp: f32,
}

impl Map {
    fn snap(&self, v: f32) -> f32 {
        ((v * self.ppp).floor() + 0.5) / self.ppp
    }

    fn free(&self, x: f32, y: f32) -> Pos2 {
        self.origin + Vec2::new(x, y) * self.scale
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        let p = self.free(x, y);
        Pos2::new(self.snap(p.x), self.snap(p.y))
    }

    /// A rectangle whose centre and edges all fall on pixel centres.
    fn centered(&self, x: f32, y: f32, size: Vec2) -> Rect {
        let half = |v: f32| (v * self.scale / 2.0 * self.ppp).round() / self.ppp;
        Rect::from_center_size(self.at(x, y), Vec2::new(half(size.x), half(size.y)) * 2.0)
    }
}

impl App {
    pub fn tablet_view(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_rect_before_wrap();
        let background = ui.allocate_rect(avail, Sense::click());
        let scale = (avail.width() / W).min(avail.height() / BODY.y).min(2.6);
        let m = Map {
            origin: avail.center() - Vec2::new(W, BODY.y) * scale / 2.0,
            scale,
            ppp: ui.ctx().pixels_per_point(),
        };
        let p = ui.painter_at(avail.expand(4.0));
        let prof = self.profile().clone();
        let mut clicked = None;
        let line = Stroke::new(STROKE, OUTLINE);

        // The tablet.
        let body = m.centered(BODY_X + BODY.x / 2.0, BODY.y / 2.0, BODY);
        outline(&p, body, 13.0 * scale, OUTLINE);
        let screen = m.centered(SCREEN_X + SCREEN.x / 2.0, BODY.y / 2.0, SCREEN);
        outline(&p, screen, 1.5 * scale, OUTLINE);
        let dial = m.free(CONTROL_X, BODY.y / 2.0);
        for r in [DIAL_R, DIAL_R * 0.82, DIAL_R * 0.3] {
            arc(&p, dial, r * scale, 0.0, TAU, OUTLINE);
        }
        pen(&p, &m, line);

        // Controls. The highlighted ones go last so their lines end up on top.
        let mut order = ROWS.map(|(slot, row)| {
            let y = row_y(row);
            let (x, w) = if is_pen(slot) { (PEN_LABEL_X, PEN_LABEL_W) } else { (0.0, LABEL_W) };
            let label = m.centered(x + w / 2.0, y, Vec2::new(w, ROW - 2.0));
            let part = match slot {
                Slot::Key(_) => m.centered(CONTROL_X, y, KEY),
                Slot::Pen1 | Slot::Pen2 => m.centered(PEN_X, y, Vec2::new(4.4, ROW - 2.6)),
                // Upper and lower half of the dial.
                _ => m.centered(CONTROL_X, y, Vec2::new(DIAL_R * 2.0, ROW)),
            };
            let id = ui.scope_id().with(slot.title());
            let on_part = ui
                .interact(part.expand(2.5 * scale), id.with("part"), Sense::CLICK)
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(slot.title());
            let resp = ui
                .interact(label, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(slot.title());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, slot.title()));
            if resp.clicked() || on_part.clicked() {
                clicked = Some(slot);
            }
            let hot = resp.hovered() || on_part.hovered() || resp.has_focus();
            (slot, label, part, hot)
        });
        order.sort_by_key(|(slot, _, _, hot)| (self.selection == Some(*slot), *hot));

        let size = (7.6 * scale).clamp(11.5, 15.0);
        for (slot, label, part, hot) in order {
            let selected = self.selection == Some(slot);
            let color = match () {
                _ if self.error_for(slot).is_some() => ERROR,
                _ if selected => ACCENT,
                _ if hot => TEXT,
                _ => OUTLINE,
            };
            let y = label.center().y;

            // The control, and where its leader line meets it.
            let end = match slot {
                Slot::Key(_) => {
                    outline(&p, part, 3.0 * scale, color);
                    part.left()
                }
                Slot::Pen1 | Slot::Pen2 => {
                    outline(&p, part, part.width() / 2.0, color);
                    part.right()
                }
                _ => {
                    let r = DIAL_R * scale;
                    if selected || hot {
                        // Light up the half of the ring this direction stands for.
                        arc(&p, dial, r, if slot == Slot::DialCw { PI } else { 0.0 }, PI, color);
                    }
                    dial.x - (r * r - (y - dial.y).powi(2)).max(0.0).sqrt()
                }
            };
            if selected || hot {
                p.rect_filled(label, theme::RADIUS, RAISED);
            }
            let side = if is_pen(slot) { label.left() } else { label.right() };
            p.line_segment([Pos2::new(side, y), Pos2::new(end, y)], Stroke::new(STROKE, color));

            // Number (or turning direction) next to the line, then the binding.
            let ink = if selected || hot { TEXT } else { MUTED };
            let mark = Pos2::new(label.right() - size, y);
            match slot {
                Slot::Key(n) => {
                    // Same size as the binding so both share a baseline.
                    p.text(mark, Align2::CENTER_CENTER, n, theme::regular(size), color);
                }
                Slot::DialCw => turn_arrow(&p, mark, size * 0.42, 1.0, color),
                Slot::DialCcw => turn_arrow(&p, mark, size * 0.42, -1.0, color),
                _ => {}
            }
            let room = label.width() - size * if is_pen(slot) { 1.2 } else { 2.8 };
            let g = theme::fit(&p, &pretty(slot.get(&prof)), theme::regular(size), ink, room);
            let x = if is_pen(slot) { label.left() + size * 0.7 } else { label.right() - size * 2.1 - g.size().x };
            p.galley(Pos2::new(x, y - g.size().y / 2.0), g, ink);
        }

        if clicked.is_some() {
            self.select(clicked);
        } else if background.clicked() {
            self.select(None);
        }
    }
}

fn is_pen(slot: Slot) -> bool {
    matches!(slot, Slot::Pen1 | Slot::Pen2)
}

/// The pen, tip down: a slim barrel that swells towards the grip, then tapers
/// to the nib.
fn pen(p: &Painter, m: &Map, line: Stroke) {
    let top = (BODY.y - PEN_LEN) / 2.0;
    let cx = (m.at(PEN_X, 0.0).x - m.origin.x) / m.scale;
    let pt = |x: f32, y: f32| m.free(cx + x, top + y);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    const CAP: f32 = 5.0;
    const GRIP: f32 = 124.0;
    const CONE: f32 = 153.0;
    let half = |y: f32| -> f32 {
        if y < CAP {
            4.8 * (1.0 - (1.0 - y / CAP).powi(2)).sqrt()
        } else if y < GRIP {
            4.8 + 2.2 * ease((y - CAP) / (GRIP - CAP))
        } else {
            let t = (y - GRIP) / (CONE - GRIP);
            7.0 - 5.2 * t.powf(1.7)
        }
    };
    // Points bunch up at the cap, where the curve is tightest.
    let ys: Vec<f32> = (0..=16)
        .map(|i| CAP * (1.0 - (i as f32 / 16.0 * PI / 2.0).cos()))
        .chain((1..=64).map(|i| CAP + (CONE - CAP) * i as f32 / 64.0))
        .collect();
    let right = ys.iter().map(|&y| pt(half(y), y));
    let left = ys.iter().skip(1).rev().map(|&y| pt(-half(y), y));
    p.add(Shape::closed_line(right.chain(left).collect(), line));

    // Seams bow with the barrel.
    for y in [14.0, GRIP + 6.0] {
        let h = half(y);
        let seam = (0..=16).map(|i| {
            let t = i as f32 / 8.0 - 1.0;
            pt(h * t, y + 1.3 * (1.0 - t * t).max(0.0).sqrt())
        });
        p.add(Shape::line(seam.collect(), line));
    }
    let nib = (0..=12).map(|i| {
        let a = i as f32 / 12.0 * PI;
        pt(0.9 * a.cos(), PEN_LEN - 1.2 + 1.2 * a.sin())
    });
    p.add(Shape::line([pt(0.9, CONE)].into_iter().chain(nib).chain([pt(-0.9, CONE)]).collect(), line));
}

/// A closed rounded rectangle. Corners ease into the sides instead of
/// starting abruptly like plain quarter circles.
fn outline(p: &Painter, r: Rect, radius: f32, color: Color32) {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    // Only soften where there is room for it.
    let n = if radius * 2.0 + 0.5 >= r.width().min(r.height()) { 2.0 } else { 2.5 };
    let corners = [
        (r.right_top(), 1.0, -1.0),
        (r.right_bottom(), 1.0, 1.0),
        (r.left_bottom(), -1.0, 1.0),
        (r.left_top(), -1.0, -1.0),
    ];
    let steps = 14;
    let mut pts = Vec::new();
    for (i, (c, sx, sy)) in corners.into_iter().enumerate() {
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let a = if i % 2 == 0 { 1.0 - t } else { t } * PI / 2.0;
            let q = |v: f32| radius * (1.0 - v.max(0.0).powf(2.0 / n));
            pts.push(Pos2::new(c.x - sx * q(a.cos()), c.y - sy * q(a.sin())));
        }
    }
    p.add(Shape::closed_line(pts, Stroke::new(STROKE, color)));
}

fn arc(p: &Painter, c: Pos2, r: f32, from: f32, sweep: f32, color: Color32) {
    let n = 72;
    let pts = (0..n + 1).map(|i| c + Vec2::angled(from + sweep * i as f32 / n as f32) * r);
    let stroke = Stroke::new(STROKE, color);
    p.add(if sweep >= TAU {
        Shape::closed_line(pts.take(n).collect(), stroke)
    } else {
        Shape::line(pts.collect(), stroke)
    });
}

/// An open circle with an arrowhead; `dir` 1 is clockwise.
fn turn_arrow(p: &Painter, c: Pos2, r: f32, dir: f32, color: Color32) {
    let end = -PI / 2.0 + dir * 1.0;
    arc(p, c, r, end - dir * 4.9, dir * 4.9, color);
    let tip = c + Vec2::angled(end) * r;
    let back = -Vec2::angled(end + dir * PI / 2.0);
    for turn in [0.75f32, -0.75] {
        p.line_segment([tip, tip + egui::emath::Rot2::from_angle(turn) * back * r * 0.75], Stroke::new(STROKE, color));
    }
}

/// An X, used by the panel's close button.
pub fn cross(p: &Painter, c: Pos2, r: f32, color: Color32) {
    for d in [Vec2::new(r, r), Vec2::new(r, -r)] {
        p.line_segment([c - d, c + d], Stroke::new(STROKE, color));
    }
}
