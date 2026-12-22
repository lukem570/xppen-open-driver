//! Left side: the profile list and the driver's state.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Key, Popup, Pos2, Rect, RichText, Role, Sense, Stroke, StrokeKind,
    Vec2, WidgetInfo,
};
use xppen_driver::config::DocProfile;

use crate::app::App;
use crate::binding::Slot;
use crate::service::SERVICE;
use crate::theme;

const ROW: f32 = 42.0;

impl App {
    pub fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("driver")
            .show_separator_line(false)
            .frame(egui::Frame::new())
            .show(ui, |ui| self.driver_row(ui));
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(2.0);
            ui.label(RichText::new("Profiles").font(theme::medium(15.0)));
            ui.add_space(2.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            let mut i = 0;
            // The menu can add or delete rows while this runs.
            while i < self.doc.profiles.len() {
                if self.renaming.as_ref().is_some_and(|(r, _)| *r == i) {
                    self.rename_row(ui, i);
                } else {
                    self.profile_row(ui, i);
                }
                i += 1;
            }
            ui.add_space(6.0);
            if ui.add(egui::Button::new("New profile").min_size(Vec2::new(ui.available_width(), 34.0))).clicked() {
                self.add_profile(self.doc.profiles.len(), DocProfile::empty("New profile"));
            }
            ui.add_space(8.0);
            if let Some(n) = (1..=8).find(|n| Slot::Key(*n).get(self.profile()).trim() == "profile:next") {
                ui.label(RichText::new(format!("Key {n} on the tablet switches to the next profile.")).weak().small());
            }
        });
    }

    fn profile_row(&mut self, ui: &mut egui::Ui, i: usize) {
        let selected = i == self.current();
        let accent = self.accent_of(i);
        let name = self.doc.profiles[i].name.clone();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &name));
        let more_rect = Rect::from_center_size(Pos2::new(rect.right() - 20.0, rect.center().y), Vec2::splat(28.0));
        let more = ui
            .interact(more_rect, ui.scope_id().with(("more", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        more.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Options for {name}")));
        let hovered = resp.hovered() || more.hovered();

        let p = ui.painter();
        let fill = if selected {
            theme::RAISED
        } else if hovered {
            theme::mix(theme::PANEL, theme::RAISED, 0.5)
        } else {
            Color32::TRANSPARENT
        };
        let r = CornerRadius::same(8);
        p.rect_filled(rect, r, fill);
        if resp.has_focus() || more.has_focus() {
            p.rect_stroke(rect, r, Stroke::new(1.5, accent), StrokeKind::Inside);
        }
        let dot = Pos2::new(rect.left() + 18.0, rect.center().y);
        if selected {
            p.circle_filled(dot, 6.0, accent);
        } else {
            p.circle_stroke(dot, 5.0, Stroke::new(2.0, accent));
        }
        let color = if selected { theme::TEXT } else { theme::MUTED };
        let font = if selected { theme::medium(14.5) } else { theme::regular(14.5) };
        let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 74.0);
        let g = p.layout_job(job);
        p.galley(Pos2::new(rect.left() + 34.0, rect.center().y - g.size().y / 2.0), g, color);
        if selected || hovered || more.has_focus() {
            if more.hovered() {
                p.rect_filled(more_rect, CornerRadius::same(6), theme::HOVER);
            }
            for dx in [-5.0, 0.0, 5.0] {
                p.circle_filled(more_rect.center() + Vec2::new(dx, 0.0), 1.6, theme::TEXT);
            }
        }

        Popup::menu(&more).width(170.0).show(|ui| self.profile_menu(ui, i));

        if resp.double_clicked() {
            self.renaming = Some((i, name));
        } else if resp.clicked() {
            self.pick_profile(i);
        }
        resp.on_hover_cursor(CursorIcon::PointingHand);
    }

    fn profile_menu(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(p) = self.doc.profiles.get(i).cloned() else { return };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (name, color) in theme::ACCENTS {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Colour {name}")));
                ui.painter().circle_filled(r.center(), if resp.hovered() { 9.5 } else { 8.0 }, *color);
                if self.accent_of(i) == *color {
                    ui.painter().circle_stroke(r.center(), 11.0, Stroke::new(1.5, theme::TEXT));
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.doc.profiles[i].color = name.to_string();
                }
            }
        });
        ui.separator();
        if ui.button("Rename").clicked() {
            self.renaming = Some((i, p.name.clone()));
        }
        if ui.button("Duplicate").clicked() {
            let copy = DocProfile { name: format!("{} copy", p.name), ..p };
            self.add_profile(i + 1, copy);
        }
        if ui.add_enabled(self.doc.profiles.len() > 1, egui::Button::new("Delete")).clicked() {
            self.delete_profile(i);
        }
    }

    fn rename_row(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some((_, mut text)) = self.renaming.clone() else { return };
        let id = egui::Id::unique("rename-profile");
        let accent = self.accent_of(i);
        ui.scope(|ui| {
            theme::field_style(ui, accent);
            let first = ui.data(|d| d.get_temp::<usize>(id)) != Some(i);
            let mut out = egui::TextEdit::singleline(&mut text)
                .id(id)
                .desired_width(f32::INFINITY)
                .min_size(Vec2::new(0.0, ROW))
                .align(Align2::LEFT_CENTER)
                .font(theme::regular(14.5))
                .show(ui);
            let resp = out.response.response.clone().accessible_name("Profile name");
            if first {
                // Start with the old name selected so typing replaces it.
                resp.request_focus();
                let end = egui::text::CCursor::new(text.chars().count());
                out.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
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
        });
    }

    fn driver_row(&mut self, ui: &mut egui::Ui) {
        let s = self.service.clone();
        let (text, color) = match s.active.as_str() {
            _ if !s.loaded => ("Driver not set up", theme::MUTED),
            "active" => ("Driver running", theme::OK),
            "activating" => ("Driver starting", theme::MUTED),
            "failed" => ("Driver stopped with an error", theme::ERROR),
            _ => ("Driver stopped", theme::MUTED),
        };
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
        let p = ui.painter();
        if resp.hovered() || resp.has_focus() {
            p.rect_filled(rect, CornerRadius::same(8), theme::RAISED);
        }
        p.circle_filled(Pos2::new(rect.left() + 18.0, rect.center().y), 4.0, color);
        p.text(
            Pos2::new(rect.left() + 34.0, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            theme::regular(13.5),
            theme::MUTED,
        );
        Popup::menu(&resp.on_hover_cursor(CursorIcon::PointingHand)).width(230.0).show(|ui| {
            if !s.loaded {
                ui.label("The driver service isn't set up yet. The README has the steps.");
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
