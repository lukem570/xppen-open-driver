//! Application state: the document, automatic saving, undo, and keeping in
//! step with the driver.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Frame, Key, Margin, Modifiers, RichText};
use xppen_driver::action::{Action, ProfileSwitch};
use xppen_driver::config::{DocProfile, Document};

use crate::binding::{Selection, Slot, combo_from};
use crate::service::{SERVICE, ServiceState, query_service, systemctl};
use crate::theme;

const UNDO_LIMIT: usize = 100;
const POLL: Duration = Duration::from_secs(2);

pub struct Status {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct App {
    path: PathBuf,
    /// What is on screen. `doc.active` is the selected profile.
    pub doc: Document,
    /// What was last written to (or read from) the file.
    pub saved: Document,
    file_text: Option<String>,
    /// The file couldn't be read; keep a copy before replacing it.
    backup_first: bool,
    history: Vec<Document>,
    pub selection: Selection,
    pub recording: Option<Slot>,
    pub renaming: Option<(usize, String)>,
    pub preset_group: usize,
    pub status: Option<Status>,
    pub service: ServiceState,
    last_running: Option<String>,
    polled: Instant,
    accent: Color32,
}

impl App {
    pub fn new(path: PathBuf) -> Self {
        let file_text = std::fs::read_to_string(&path).ok();
        let mut status = None;
        let mut backup_first = false;
        let doc = match &file_text {
            None => Document::default(),
            Some(text) => match load(text) {
                Ok(d) => d,
                Err(e) => {
                    backup_first = true;
                    status = Some(Status {
                        text: format!(
                            "Your config has a mistake, so this shows the defaults. Your next change replaces it \
                             and keeps the old one as config.toml.bak. ({e:#})"
                        ),
                        error: true,
                        at: Instant::now(),
                    });
                    Document::default()
                }
            },
        };
        let service = query_service();
        let mut app = Self {
            path,
            saved: doc.clone(),
            doc,
            file_text,
            backup_first,
            history: Vec::new(),
            selection: Selection::Key(1),
            recording: None,
            renaming: None,
            preset_group: 0,
            status,
            last_running: None,
            service,
            polled: Instant::now(),
            accent: Color32::TRANSPARENT,
        };
        app.follow_driver();
        app
    }

    pub fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some(Status { text: text.into(), error, at: Instant::now() });
    }

    // ------------------------------------------------------ profiles

    pub fn current(&self) -> usize {
        self.doc.profiles.iter().position(|p| p.name == self.doc.active).unwrap_or(0)
    }

    pub fn profile(&self) -> &DocProfile {
        &self.doc.profiles[self.current()]
    }

    pub fn profile_mut(&mut self) -> &mut DocProfile {
        let i = self.current();
        &mut self.doc.profiles[i]
    }

    pub fn accent_of(&self, i: usize) -> Color32 {
        theme::accent(&self.doc.profiles[i].color, i)
    }

    /// Select a profile; the driver switches to it as well.
    pub fn pick_profile(&mut self, i: usize) {
        self.leave_control();
        self.doc.active = self.doc.profiles[i].name.clone();
        // Always write, even if the file already names this profile: the
        // tablet may have switched away since.
        self.write(false);
    }

    fn unique_name(&self, base: &str) -> String {
        let taken = |n: &str| self.doc.profiles.iter().any(|p| p.name == n);
        if !taken(base) {
            return base.to_string();
        }
        (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap()
    }

    /// Insert a profile, select it and start renaming it.
    pub fn add_profile(&mut self, at: usize, mut p: DocProfile) {
        self.leave_control();
        p.name = self.unique_name(&p.name);
        let unused = theme::ACCENTS.iter().find(|(n, _)| self.doc.profiles.iter().all(|q| q.color != *n));
        p.color = unused.unwrap_or(&theme::ACCENTS[self.doc.profiles.len() % theme::ACCENTS.len()]).0.into();
        self.doc.active = p.name.clone();
        self.renaming = Some((at, p.name.clone()));
        self.doc.profiles.insert(at, p);
    }

    pub fn delete_profile(&mut self, i: usize) {
        if self.doc.profiles.len() < 2 {
            return;
        }
        self.leave_control();
        let gone = self.doc.profiles.remove(i);
        self.retarget(&gone.name, "next");
        if self.doc.active == gone.name {
            self.doc.active = self.doc.profiles[i.min(self.doc.profiles.len() - 1)].name.clone();
        }
        self.set_status(format!("Deleted {}. Undo brings it back.", gone.name), false);
    }

    pub fn rename_profile(&mut self, i: usize, new: &str) -> Result<(), String> {
        let new = new.trim();
        let old = self.doc.profiles[i].name.clone();
        if new.is_empty() || new == old {
            return Ok(());
        }
        if ["next", "previous", "prev"].contains(&new.to_ascii_lowercase().as_str()) {
            return Err(format!("“{new}” has a special meaning for the driver. Pick another name."));
        }
        if self.doc.profiles.iter().any(|p| p.name == new) {
            return Err(format!("There is already a profile called {new}."));
        }
        self.retarget(&old, new);
        if self.doc.active == old {
            self.doc.active = new.to_string();
        }
        self.doc.profiles[i].name = new.to_string();
        Ok(())
    }

    /// Point every "switch to `old`" binding at `new`.
    fn retarget(&mut self, old: &str, new: &str) {
        let is_old = |v: &str| matches!(v.parse(), Ok(Action::Profile(ProfileSwitch::Named(n))) if n == old);
        for p in &mut self.doc.profiles {
            let fixed = [
                &mut p.dial_cw,
                &mut p.dial_ccw,
                &mut p.dial2_cw,
                &mut p.dial2_ccw,
                &mut p.pen_button1,
                &mut p.pen_button2,
            ];
            for v in p.buttons.values_mut().chain(fixed) {
                if is_old(v) {
                    *v = format!("profile:{new}");
                }
            }
        }
    }

    // ------------------------------------------------------ bindings

    pub fn select(&mut self, s: Selection) {
        if s != self.selection {
            self.leave_control();
            self.selection = s;
        }
    }

    pub fn set_binding(&mut self, slot: Slot, value: String) {
        *slot.get_mut(self.profile_mut()) = value;
    }

    pub fn error_for(&self, slot: Slot) -> Option<String> {
        slot.get(self.profile()).parse::<Action>().err().map(|e| format!("{e:#}"))
    }

    /// Stop recording and drop half-typed bindings, so nothing unsaveable is
    /// left behind on a control that is no longer shown.
    fn leave_control(&mut self) {
        self.recording = None;
        let before = self.saved.profiles.iter().find(|p| p.name == self.doc.active).cloned();
        for slot in Slot::ALL_VISIBLE {
            if self.error_for(slot).is_some() {
                let old = before.as_ref().map_or("none", |p| slot.get(p)).to_string();
                self.set_binding(slot, old);
            }
        }
    }

    // -------------------------------------------------- saving, undo

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.history.pop() {
            self.recording = None;
            self.renaming = None;
            self.doc = prev;
            self.write(false);
        }
    }

    /// Save pending edits, if any and if they are valid.
    fn autosave(&mut self) {
        if self.doc != self.saved && self.doc.compile().is_ok() {
            self.write(true);
        }
    }

    fn write(&mut self, undoable: bool) {
        if self.doc.compile().is_err() {
            return;
        }
        let text = self.doc.to_toml();
        let backup = if self.backup_first {
            std::fs::copy(&self.path, self.path.with_extension("toml.bak")).map(|_| ())
        } else {
            Ok(())
        };
        // Without a backup, leave the broken file alone.
        let result = backup.and_then(|()| write_atomic(&self.path, &text));
        if let Err(e) = result {
            self.set_status(format!("Couldn't save {}: {e}", self.path.display()), true);
            // Don't retry every frame; the next edit tries again.
            self.saved = self.doc.clone();
            return;
        }
        self.backup_first = false;
        let rotated = self.doc.rotation != self.saved.rotation;
        let old = std::mem::replace(&mut self.saved, self.doc.clone());
        self.file_text = Some(text);
        if undoable {
            self.history.push(old);
            if self.history.len() > UNDO_LIMIT {
                self.history.remove(0);
            }
        }
        if self.status.as_ref().is_some_and(|s| s.error) {
            self.status = None;
        }
        // The driver only reads the orientation when it starts.
        if rotated && self.service.active == "active" {
            self.service_action(&["restart", SERVICE]);
        }
    }

    // -------------------------------------------------------- driver

    pub fn service_action(&mut self, args: &[&str]) {
        if let Err(e) = systemctl(args) {
            self.set_status(e, true);
        }
        self.service = query_service();
    }

    /// If the profile was switched from the tablet, show that one.
    fn follow_driver(&mut self) {
        let running = self.service.running_profile.clone();
        if running == self.last_running {
            return;
        }
        self.last_running = running.clone();
        if let Some(name) = running
            && self.renaming.is_none()
            && self.doc.profiles.iter().any(|p| p.name == name)
        {
            self.saved.active = name.clone();
            self.doc.active = name;
        }
    }

    fn poll(&mut self) {
        if self.polled.elapsed() < POLL {
            return;
        }
        self.polled = Instant::now();
        self.service = query_service();
        if self.recording.is_some() || self.doc != self.saved {
            return;
        }
        self.follow_driver();
        // Pick up edits made to the file by hand.
        if let Ok(text) = std::fs::read_to_string(&self.path)
            && self.file_text.as_ref() != Some(&text)
        {
            if let Ok(d) = load(&text) {
                self.saved = d.clone();
                self.doc = d;
                self.renaming = None;
                self.history.clear();
            }
            self.file_text = Some(text);
        }
    }

    // ----------------------------------------------------- recording

    fn handle_recording(&mut self, ui: &mut egui::Ui) {
        let Some(slot) = self.recording else { return };
        let mut done: Option<Result<String, bool>> = None; // Err(cancelled?)
        ui.input_mut(|i| {
            i.events.retain(|e| {
                let got = match e {
                    egui::Event::Key { key: Key::Escape, pressed: true, modifiers, .. } if modifiers.is_none() => {
                        Err(true)
                    }
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => {
                        combo_from(*key, *modifiers).ok_or(false)
                    }
                    // Clipboard shortcuts never arrive as key events.
                    egui::Event::Copy => Ok("ctrl+c".into()),
                    egui::Event::Cut => Ok("ctrl+x".into()),
                    egui::Event::Paste(_) => Ok("ctrl+v".into()),
                    egui::Event::Key { .. } | egui::Event::Text(_) => return false,
                    _ => return true,
                };
                done.get_or_insert(got);
                false
            });
        });
        match done {
            Some(Ok(combo)) => self.set_binding(slot, combo),
            Some(Err(false)) => self.set_status("That key can't be recorded. Type its name instead.", true),
            Some(Err(true)) => {}
            None => return,
        }
        self.recording = None;
    }

    // -------------------------------------------------------- layout

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        self.poll();
        self.handle_recording(ui);
        let typing = ui.ctx().text_edit_focused();
        if !typing && self.recording.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Z)) {
            self.undo();
        }

        let accent = self.accent_of(self.current());
        if accent != self.accent {
            self.accent = accent;
            theme::set_accent(ui.ctx(), accent);
            ui.set_style(ui.ctx().global_style());
        }

        let side = Frame::new().fill(theme::PANEL).inner_margin(Margin::same(14));
        egui::Panel::left("sidebar")
            .exact_size(232.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(side)
            .show(ui, |ui| self.sidebar(ui));
        egui::Panel::right("inspector")
            .exact_size(330.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(side.inner_margin(Margin::same(20)))
            .show(ui, |ui| self.inspector(ui));
        egui::CentralPanel::default().frame(Frame::new().fill(theme::CANVAS).inner_margin(Margin::same(18))).show(
            ui,
            |ui| {
                self.header(ui);
                self.tablet_view(ui);
            },
        );

        // Wait until a text field or slider is let go before saving.
        let busy = ui.ctx().text_edit_focused() || ui.input(|i| i.pointer.any_down());
        if !busy && self.recording.is_none() && self.renaming.is_none() {
            self.autosave();
        }
        ui.ctx().request_repaint_after(POLL);
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Artist 13.3 Pro V2").font(theme::medium(15.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Pen settings").clicked() {
                    self.select(Selection::Settings);
                }
                if ui
                    .add_enabled(self.can_undo(), egui::Button::new("Undo"))
                    .on_hover_text("Undo the last change (Ctrl+Z). Changes save by themselves.")
                    .clicked()
                {
                    self.undo();
                }
            });
        });
        if let Some(s) = &self.status
            && (s.error || s.at.elapsed() < Duration::from_secs(6))
        {
            ui.label(RichText::new(&s.text).color(if s.error { theme::ERROR } else { theme::MUTED }));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.autosave();
    }
}

/// Parse and fully check a config.
fn load(text: &str) -> anyhow::Result<Document> {
    let d = Document::parse(text)?;
    d.compile()?;
    Ok(d)
}

/// Replace the file in one step so the driver never reads half of it.
/// Follows a symlink rather than replacing it.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let tmp = target.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &target)
}
