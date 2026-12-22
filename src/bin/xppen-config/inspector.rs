//! Right side: what the selected control does.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Pos2, RichText, Role, Sense, Stroke, StrokeKind, TextEdit, Vec2,
    WidgetInfo,
};

use crate::app::App;
use crate::binding::{Kind, PRESETS, Selection, Slot};
use crate::theme::{self, paint_binding};

impl App {
    pub fn inspector(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| match self.selection {
            Selection::Key(n) => {
                ui.heading(Slot::Key(n).title());
                self.binding_editor(ui, Slot::Key(n), true);
            }
            Selection::Pen1 | Selection::Pen2 => {
                let slot = if self.selection == Selection::Pen1 { Slot::Pen1 } else { Slot::Pen2 };
                ui.heading(slot.title());
                self.binding_editor(ui, slot, true);
            }
            Selection::Dial => {
                ui.heading("Dial");
                for slot in [Slot::DialCw, Slot::DialCcw] {
                    ui.add_space(6.0);
                    ui.label(RichText::new(slot.title()).font(theme::medium(14.5)));
                    self.binding_editor(ui, slot, false);
                    ui.add_space(12.0);
                }
            }
            Selection::Settings => self.pen_settings(ui),
        });
    }

    fn binding_editor(&mut self, ui: &mut egui::Ui, slot: Slot, list_presets: bool) {
        ui.push_id(format!("{slot:?}"), |ui| {
            let before = slot.get(self.profile()).to_string();
            let mut v = before.clone();
            let kind = Kind::of(&v);
            let mut pick = kind;
            egui::ComboBox::from_id_salt("kind")
                .width(ui.available_width())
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
            }

            match pick {
                Kind::None => {}
                Kind::Keys => self.keys_editor(ui, slot, &mut v, list_presets),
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
                    let accent = self.accent_of(self.current());
                    theme::field_style(ui, accent);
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
                let msg = match pick {
                    Kind::Exec => "Type a command to run.".to_string(),
                    _ => format!("Not saved yet: {e}."),
                };
                ui.label(RichText::new(msg).color(theme::ERROR));
            }
        });
    }

    fn keys_editor(&mut self, ui: &mut egui::Ui, slot: Slot, v: &mut String, list_presets: bool) {
        let recording = self.recording == Some(slot);
        let accent = self.accent_of(self.current());

        // The shortcut itself; clicking it records a new one.
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Record shortcut"));
        let edge = if recording || resp.hovered() || resp.has_focus() { accent } else { theme::RAISED };
        let p = ui.painter();
        p.rect(rect, CornerRadius::same(10), theme::WELL, Stroke::new(1.5, edge), StrokeKind::Inside);
        let left = Pos2::new(rect.left() + 16.0, rect.center().y);
        let text = |s: &str, c: Color32| {
            p.text(left, Align2::LEFT_CENTER, s, theme::regular(14.5), c);
        };
        if recording {
            text("Press the shortcut. Esc cancels.", accent);
        } else if v.trim().is_empty() {
            text("Click, then press a shortcut", theme::MUTED);
        } else {
            paint_binding(p, left, v, 16.0, rect.width() - 88.0, theme::TEXT);
            p.text(
                Pos2::new(rect.right() - 14.0, rect.center().y),
                Align2::RIGHT_CENTER,
                "Change",
                theme::regular(13.0),
                if resp.hovered() { theme::TEXT } else { theme::MUTED },
            );
        }
        if resp.clicked() {
            self.recording = if recording { None } else { Some(slot) };
            // Otherwise Space or Enter would press this again while recording.
            resp.surrender_focus();
        }

        ui.horizontal(|ui| {
            theme::field_style(ui, accent);
            ui.label(RichText::new("or type it").weak());
            let edit = TextEdit::singleline(v).hint_text("ctrl+shift+z").desired_width(f32::INFINITY);
            ui.add_enabled(!recording, edit).accessible_name("Shortcut text");
        });

        if !list_presets {
            egui::ComboBox::from_id_salt("preset")
                .width(ui.available_width())
                .selected_text("Common shortcuts")
                .show_ui(ui, |ui| {
                    for (group, items) in PRESETS {
                        ui.label(RichText::new(*group).font(theme::medium(13.0)));
                        for (name, value) in *items {
                            if !name.contains("hold") && ui.selectable_label(v == value, *name).clicked() {
                                *v = value.to_string();
                                self.recording = None;
                            }
                        }
                    }
                })
                .response
                .accessible_name("Common shortcuts");
            return;
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Hold down").weak());
            for (name, value) in [("Ctrl", "ctrl"), ("Shift", "shift"), ("Alt", "alt"), ("Space", "space")] {
                let b = egui::Button::new(RichText::new(name).size(13.0)).selected(v == value);
                if ui.add(b).clicked() {
                    *v = value.into();
                    self.recording = None;
                }
            }
        });

        ui.add_space(10.0);
        ui.label(RichText::new("Common shortcuts").font(theme::medium(14.5)));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, (group, _)) in PRESETS.iter().enumerate() {
                if ui.add(egui::Button::new(*group).selected(self.preset_group == i)).clicked() {
                    self.preset_group = i;
                }
            }
        });
        ui.spacing_mut().item_spacing.y = 2.0;
        for (name, value) in PRESETS[self.preset_group].1 {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, *name));
            let p = ui.painter();
            if v == value {
                p.rect_filled(r, CornerRadius::same(7), theme::RAISED);
            } else if resp.hovered() || resp.has_focus() {
                p.rect_filled(r, CornerRadius::same(7), theme::mix(theme::PANEL, theme::RAISED, 0.5));
            }
            let left = Pos2::new(r.left() + 10.0, r.center().y);
            p.text(left, Align2::LEFT_CENTER, *name, theme::regular(14.0), theme::TEXT);
            p.text(
                Pos2::new(r.right() - 10.0, r.center().y),
                Align2::RIGHT_CENTER,
                crate::binding::pretty(value),
                theme::regular(13.0),
                theme::MUTED,
            );
            if resp.clicked() {
                *v = value.to_string();
                self.recording = None;
            }
        }
    }

    fn pen_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Pen settings");
        ui.label(RichText::new("These apply to every profile.").weak());
        ui.add_space(8.0);
        ui.label(RichText::new("Orientation").font(theme::medium(14.5)));
        ui.scope(|ui| {
            theme::radio_style(ui);
            for (r, name) in
                [(0u16, "Normal"), (180, "Left-handed (upside down)"), (90, "Turned 90°"), (270, "Turned 270°")]
            {
                ui.radio_value(&mut self.doc.rotation, r, name);
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new("Pressure needed to touch").font(theme::medium(14.5)));
        let mut pct = self.doc.tip_threshold * 100.0;
        if ui
            .add(egui::Slider::new(&mut pct, 0.0..=30.0).suffix("%").fixed_decimals(0))
            .accessible_name("Pressure needed to touch")
            .changed()
        {
            self.doc.tip_threshold = pct.round() / 100.0;
        }
        ui.label(RichText::new("Raise this if the pen draws before you mean it to.").weak());
        ui.add_space(12.0);
        ui.label(
            RichText::new(
                "The pressure curve and which screen the pen maps to are in System Settings, under Drawing Tablet.",
            )
            .weak(),
        );
    }
}

/// Pick one of several full binding values.
fn options(ui: &mut egui::Ui, v: &mut String, opts: &[(&str, &str)]) {
    let cur = v.trim().to_string();
    ui.scope(|ui| {
        theme::radio_style(ui);
        for (value, label) in opts {
            if ui.radio(cur.eq_ignore_ascii_case(value), *label).clicked() {
                *v = value.to_string();
            }
        }
    });
}
