//! The panel that opens for a clicked control, and the pen page.

use eframe::egui::{
    self, Align, Align2, Button, CursorIcon, Layout, Pos2, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, WidgetInfo,
};

use crate::app::App;
use crate::binding::{Kind, PRESETS, Slot, pretty};
use crate::tablet::cross;
use crate::theme;

impl App {
    pub fn editor(&mut self, ui: &mut Ui, slot: Slot) {
        ui.horizontal(|ui| {
            ui.heading(slot.title());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close"));
                let hot = resp.hovered() || resp.has_focus();
                cross(ui.painter(), r.center(), 5.5, if hot { theme::TEXT } else { theme::MUTED });
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.select(None);
                }
            });
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            // Keep clear of the scroll bar.
            egui::Frame::new().inner_margin(egui::Margin { right: 12, ..Default::default() }).show(ui, |ui| {
                self.binding_editor(ui, slot);
            });
        });
    }

    fn binding_editor(&mut self, ui: &mut Ui, slot: Slot) {
        let before = slot.get(self.profile()).to_string();
        let mut v = before.clone();
        let mut kind = Kind::of(&v);
        let mut pick = kind;
        egui::ComboBox::from_id_salt("kind")
            .width(ui.available_width())
            .height(300.0)
            .selected_text(kind.label())
            .show_ui(ui, |ui| {
                for k in Kind::ALL {
                    ui.selectable_value(&mut pick, k, k.label());
                }
            })
            .response
            .accessible_name("What it does");
        if pick != kind {
            self.recording = None;
            v = pick.initial().to_string();
            kind = pick;
        }
        ui.add_space(4.0);

        match kind {
            Kind::None => {
                ui.label(RichText::new("This control does nothing.").weak());
            }
            Kind::Keys => self.keys_editor(ui, slot, &mut v),
            Kind::Mouse => options(
                ui,
                &mut v,
                &[
                    ("mouse:left", "Left"),
                    ("mouse:right", "Right"),
                    ("mouse:middle", "Middle"),
                    ("mouse:back", "Back"),
                    ("mouse:forward", "Forward"),
                ],
            ),
            Kind::Scroll => options(
                ui,
                &mut v,
                &[("scroll:up", "Up"), ("scroll:down", "Down"), ("scroll:left", "Left"), ("scroll:right", "Right")],
            ),
            Kind::Pen => {
                options(ui, &mut v, &[("pen:stylus", "Pen button 1"), ("pen:stylus2", "Pen button 2")]);
                ui.label(RichText::new("Your art app or desktop decides what these do.").weak());
            }
            Kind::Profile => {
                let mut opts = vec![
                    ("profile:next".to_string(), "Next profile".to_string()),
                    ("profile:previous".into(), "Previous profile".into()),
                ];
                opts.extend(self.doc.profile_names().into_iter().map(|n| (format!("profile:{n}"), n)));
                let opts: Vec<_> = opts.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                options(ui, &mut v, &opts);
            }
            Kind::Exec => {
                let mut cmd = v.trim_start().get(5..).unwrap_or("").to_string();
                let edit = TextEdit::singleline(&mut cmd).hint_text("spectacle -r").desired_width(f32::INFINITY);
                if ui.add(edit).accessible_name("Command").changed() {
                    v = format!("exec:{cmd}");
                }
                ui.label(RichText::new("Runs in a shell once per press.").weak());
            }
        }
        if v != before {
            self.set_binding(slot, v);
        }
        if let Some(e) = self.error_for(slot) {
            let msg = match kind {
                Kind::Exec => "Type a command to run.".to_string(),
                _ => format!("Not saved yet: {e}."),
            };
            ui.colored_label(theme::ERROR, msg);
        }
    }

    fn keys_editor(&mut self, ui: &mut Ui, slot: Slot, v: &mut String) {
        let recording = self.recording == Some(slot);

        // The shortcut itself; clicking it records a new one.
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Record shortcut"));
        let edge = if recording {
            theme::ACCENT
        } else if resp.hovered() || resp.has_focus() {
            theme::OUTLINE
        } else {
            theme::EDGE
        };
        ui.painter().rect(rect, theme::RADIUS, theme::BAR, Stroke::new(1.0, edge), StrokeKind::Inside);
        let (text, color, size) = if recording {
            ("Press the shortcut. Esc cancels.".to_string(), theme::ACCENT, 14.0)
        } else if v.trim().is_empty() {
            ("Click, then press a shortcut".into(), theme::MUTED, 14.0)
        } else {
            (pretty(v), theme::TEXT, 17.0)
        };
        let g = theme::fit(ui.painter(), &text, theme::medium(size), color, rect.width() - 24.0);
        ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
        if resp.clicked() {
            self.recording = if recording { None } else { Some(slot) };
            // Otherwise Space or Enter would press this again while recording.
            resp.surrender_focus();
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new("or type it").weak());
            let edit = TextEdit::singleline(v).hint_text("ctrl+shift+z").desired_width(f32::INFINITY);
            ui.add_enabled(!recording, edit).accessible_name("Shortcut text");
        });
        // The dial taps, so holding a key down makes no sense there.
        let taps = matches!(slot, Slot::DialCw | Slot::DialCcw);
        if !taps {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new("Hold down").weak());
                for (name, value) in [("Ctrl", "ctrl"), ("Shift", "shift"), ("Alt", "alt"), ("Space", "space")] {
                    if ui.add(Button::new(RichText::new(name).size(13.0)).selected(v == value)).clicked() {
                        *v = value.into();
                        self.recording = None;
                    }
                }
            });
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, (group, _)) in PRESETS.iter().enumerate() {
                if ui.add(Button::new(*group).selected(self.preset_group == i)).clicked() {
                    self.preset_group = i;
                }
            }
        });
        ui.spacing_mut().item_spacing.y = 0.0;
        for (name, value) in PRESETS[self.preset_group].1 {
            if taps && name.contains("hold") {
                continue;
            }
            if row(ui, name, &pretty(value), v == value).clicked() {
                *v = value.to_string();
                self.recording = None;
            }
        }
    }

    pub fn pen_settings(&mut self, ui: &mut Ui) {
        ui.set_max_width(460.0);
        ui.heading("Orientation");
        for (r, name) in
            [(0u16, "Normal"), (180, "Left-handed (upside down)"), (90, "Turned 90°"), (270, "Turned 270°")]
        {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if row(ui, name, "", self.doc.rotation == r).clicked() {
                    self.doc.rotation = r;
                }
            });
        }
        ui.add_space(20.0);
        ui.heading("Pressure needed to touch");
        let mut pct = self.doc.tip_threshold * 100.0;
        let slider = egui::Slider::new(&mut pct, 0.0..=30.0).suffix("%").fixed_decimals(0);
        if ui.add(slider).accessible_name("Pressure needed to touch").changed() {
            self.doc.tip_threshold = pct.round() / 100.0;
        }
        ui.label(RichText::new("Raise this if the pen draws before you mean it to.").weak());
        ui.add_space(20.0);
        ui.label(
            RichText::new(
                "These apply to every profile. The pressure curve and which screen the pen maps to are in \
                 System Settings, under Drawing Tablet.",
            )
            .weak(),
        );
    }
}

/// A full-width choice with a green marker when it is the current one.
fn row(ui: &mut Ui, label: &str, detail: &str, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    let p = ui.painter();
    let hot = resp.hovered() || resp.has_focus();
    if on || hot {
        p.rect_filled(r, 0, theme::RAISED);
    }
    if on {
        p.rect_filled(Rect::from_min_size(r.min, Vec2::new(2.0, r.height())), 0, theme::ACCENT);
    }
    let color = if on || hot { theme::TEXT } else { theme::MUTED };
    let y = r.center().y;
    p.text(Pos2::new(r.left() + 12.0, y), Align2::LEFT_CENTER, label, theme::regular(14.0), color);
    p.text(Pos2::new(r.right() - 10.0, y), Align2::RIGHT_CENTER, detail, theme::regular(13.0), theme::MUTED);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Pick one of several full binding values.
fn options(ui: &mut Ui, v: &mut String, opts: &[(&str, &str)]) {
    let cur = v.trim().to_string();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (value, label) in opts {
            if row(ui, label, "", cur.eq_ignore_ascii_case(value)).clicked() {
                *v = value.to_string();
            }
        }
    });
}
