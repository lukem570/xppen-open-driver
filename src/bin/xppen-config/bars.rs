//! The two bars at the top: pages and driver state, then the profile.

use eframe::egui::{
    self, Align, Align2, Button, Color32, CursorIcon, Key, Layout, Popup, Pos2, Rect, Role, Sense, Stroke, TextEdit,
    Vec2, WidgetInfo,
};
use xppen_driver::config::DocProfile;

use crate::app::{App, Page};
use crate::service::SERVICE;
use crate::theme;

impl App {
    pub fn tab_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            for (page, label, name) in [(Page::Customize, "CUSTOMIZE", "Customize"), (Page::Pen, "PEN", "Pen settings")]
            {
                let on = self.page == page;
                let g = ui.painter().layout_no_wrap(label.into(), theme::medium(14.0), Color32::PLACEHOLDER);
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(g.size().x + 24.0, ui.available_height()), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
                let hot = resp.hovered() || resp.has_focus();
                let color = if on {
                    theme::ACCENT
                } else if hot {
                    theme::TEXT
                } else {
                    theme::MUTED
                };
                ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
                if on {
                    let line = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 2.0), rect.max);
                    ui.painter().rect_filled(line, 0, theme::ACCENT);
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.select(None);
                    self.page = page;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.driver_state(ui));
        });
    }

    pub fn profile_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.label("Profile");
            ui.add_space(4.0);
            if self.renaming.is_some() {
                self.rename_field(ui);
            } else {
                self.profile_picker(ui);
                let more = dots(ui, "Profile options");
                Popup::menu(&more).width(170.0).show(|ui| self.profile_menu(ui));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(self.can_undo(), Button::new("Undo"))
                    .on_hover_text("Undo the last change (Ctrl+Z). Changes save by themselves.")
                    .clicked()
                {
                    self.undo();
                }
            });
        });
    }

    fn profile_picker(&mut self, ui: &mut egui::Ui) {
        let current = self.current();
        let mut pick = None;
        egui::ComboBox::from_id_salt("profile")
            .width(240.0)
            .selected_text(self.profile().name.clone())
            .truncate()
            .show_ui(ui, |ui| {
                for (i, p) in self.doc.profiles.iter().enumerate() {
                    if ui.selectable_label(i == current, &p.name).clicked() {
                        pick = Some(i);
                    }
                }
            })
            .response
            .accessible_name("Choose profile");
        if let Some(i) = pick {
            self.pick_profile(i);
        }
    }

    fn profile_menu(&mut self, ui: &mut egui::Ui) {
        let i = self.current();
        let p = self.profile().clone();
        if ui.button("New profile").clicked() {
            self.add_profile(self.doc.profiles.len(), DocProfile::empty("New profile"));
        }
        if ui.button("Duplicate").clicked() {
            self.add_profile(i + 1, DocProfile { name: format!("{} copy", p.name), ..p.clone() });
        }
        if ui.button("Rename").clicked() {
            self.renaming = Some((i, p.name));
        }
        if ui.add_enabled(self.doc.profiles.len() > 1, Button::new("Delete")).clicked() {
            self.delete_profile(i);
        }
    }

    fn rename_field(&mut self, ui: &mut egui::Ui) {
        let Some((i, mut text)) = self.renaming.clone() else { return };
        let id = egui::Id::unique("rename-profile");
        let first = ui.data(|d| d.get_temp::<usize>(id)) != Some(i);
        let mut out = TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(240.0)
            .min_size(Vec2::new(0.0, 32.0))
            .align(Align2::LEFT_CENTER)
            .show(ui);
        let resp = out.response.response.clone().accessible_name("Profile name");
        if first {
            // Start with the old name selected so typing replaces it.
            use egui::text::{CCursor, CCursorRange};
            resp.request_focus();
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
            out.state.cursor.set_char_range(Some(all));
            out.state.store(ui.ctx(), id);
            ui.data_mut(|d| d.insert_temp(id, i));
        }
        self.renaming = Some((i, text.clone()));
        if !first && !resp.has_focus() {
            let cancelled = ui.input(|inp| inp.key_pressed(Key::Escape));
            self.renaming = None;
            ui.data_mut(|d| d.remove::<usize>(id));
            if !cancelled && let Err(e) = self.rename_profile(i, &text) {
                self.set_status(e, true);
            }
        }
        ui.label(egui::RichText::new("Enter to keep, Esc to cancel").weak());
    }

    fn driver_state(&mut self, ui: &mut egui::Ui) {
        let s = self.service.clone();
        let (text, color) = match s.active.as_str() {
            _ if !s.loaded => ("Driver not set up", theme::MUTED),
            "active" => ("Driver running", theme::ACCENT),
            "activating" => ("Driver starting", theme::MUTED),
            "failed" => ("Driver stopped with an error", theme::ERROR),
            _ => ("Driver stopped", theme::MUTED),
        };
        let button = ui.add(Button::new(egui::RichText::new(text).color(color)).fill(Color32::TRANSPARENT));
        Popup::menu(&button).width(230.0).show(|ui| {
            if !s.loaded {
                ui.label("The driver isn't installed yet. Run install.sh from the xppen-driver folder.");
                return;
            }
            if s.active == "failed" {
                ui.label("See why with: journalctl --user -u xppen-driver");
            }
            if s.active == "active" || s.active == "activating" {
                if ui.button("Restart driver").clicked() {
                    self.service_action(&["restart", SERVICE]);
                }
                if ui.button("Stop driver").clicked() {
                    self.service_action(&["stop", SERVICE]);
                }
            } else if ui.button("Start driver").clicked() {
                self.service_action(&["start", SERVICE]);
            }
            let mut enabled = s.enabled;
            if ui.checkbox(&mut enabled, "Start at login").changed() {
                self.service_action(&[if enabled { "enable" } else { "disable" }, SERVICE]);
            }
        });
    }
}

/// A "..." button.
fn dots(ui: &mut egui::Ui, name: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let st = *ui.style().interact(&resp);
    ui.painter().rect(rect, theme::RADIUS, st.bg_fill, st.bg_stroke, egui::StrokeKind::Inside);
    for dx in [-5.0, 0.0, 5.0] {
        ui.painter().circle(rect.center() + Vec2::new(dx, 0.0), 1.6, theme::TEXT, Stroke::NONE);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
