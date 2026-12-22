//! xppen-config: settings window for xppen-driver.
//!
//! Shows a wireframe of the tablet; click a key, the dial or a pen button to
//! change what it does. Bindings live in named profiles (e.g. "Drawing",
//! "Blender Sculpt"). Saving writes ~/.config/xppen-driver/config.toml, which
//! the running driver reloads immediately.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Modifiers, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Vec2,
};
use xppen_driver::action::Action;
use xppen_driver::config::{self, DocProfile, Document};

const SERVICE: &str = "xppen-driver";
const EXPRESS_KEYS: usize = 8;
const RED: Color32 = Color32::from_rgb(225, 75, 65);
const GREEN: Color32 = Color32::from_rgb(70, 185, 100);
const AMBER: Color32 = Color32::from_rgb(225, 170, 40);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("XP-Pen Tablet Settings")
            .with_app_id("xppen-config")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "xppen-config",
        options,
        Box::new(|cc| {
            cc.egui_ctx.all_styles_mut(|s| {
                s.spacing.item_spacing = egui::vec2(8.0, 6.0);
                s.spacing.button_padding = egui::vec2(10.0, 5.0);
            });
            Ok(Box::new(App::new()))
        }),
    )
}

// ================================================================ model

/// One bindable control.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Slot {
    Key(usize),
    DialCw,
    DialCcw,
    Pen1,
    Pen2,
}

impl Slot {
    const ALL_VISIBLE: [Slot; 12] = [
        Slot::Key(1),
        Slot::Key(2),
        Slot::Key(3),
        Slot::Key(4),
        Slot::Key(5),
        Slot::Key(6),
        Slot::Key(7),
        Slot::Key(8),
        Slot::DialCw,
        Slot::DialCcw,
        Slot::Pen1,
        Slot::Pen2,
    ];

    fn title(self) -> String {
        match self {
            Slot::Key(n) => format!("Express key {n}"),
            Slot::DialCw => "Turn clockwise".into(),
            Slot::DialCcw => "Turn counter-clockwise".into(),
            Slot::Pen1 => "Pen — lower barrel button".into(),
            Slot::Pen2 => "Pen — upper barrel button".into(),
        }
    }

    fn get(self, p: &DocProfile) -> &str {
        match self {
            Slot::Key(n) => p.button(n),
            Slot::DialCw => &p.dial_cw,
            Slot::DialCcw => &p.dial_ccw,
            Slot::Pen1 => &p.pen_button1,
            Slot::Pen2 => &p.pen_button2,
        }
    }

    fn get_mut(self, p: &mut DocProfile) -> &mut String {
        match self {
            Slot::Key(n) => p.buttons.entry(n).or_insert_with(|| "none".into()),
            Slot::DialCw => &mut p.dial_cw,
            Slot::DialCcw => &mut p.dial_ccw,
            Slot::Pen1 => &mut p.pen_button1,
            Slot::Pen2 => &mut p.pen_button2,
        }
    }

    fn is_tap(self) -> bool {
        matches!(self, Slot::DialCw | Slot::DialCcw)
    }

    fn selection(self) -> Selection {
        match self {
            Slot::Key(n) => Selection::Key(n),
            Slot::DialCw | Slot::DialCcw => Selection::Dial,
            Slot::Pen1 => Selection::Pen1,
            Slot::Pen2 => Selection::Pen2,
        }
    }
}

/// What is highlighted on the drawing / shown in the editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Selection {
    Key(usize),
    Dial,
    Pen1,
    Pen2,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    None,
    Keys,
    Mouse,
    Scroll,
    Pen,
    Exec,
    Profile,
}

impl Kind {
    const ALL: [Kind; 7] = [Kind::Keys, Kind::Mouse, Kind::Scroll, Kind::Pen, Kind::Profile, Kind::Exec, Kind::None];

    fn of(s: &str) -> Kind {
        let l = s.trim().to_ascii_lowercase();
        if l == "none" {
            Kind::None
        } else if l.starts_with("mouse:") {
            Kind::Mouse
        } else if l.starts_with("scroll:") {
            Kind::Scroll
        } else if l.starts_with("pen:") {
            Kind::Pen
        } else if l.starts_with("exec:") {
            Kind::Exec
        } else if l.starts_with("profile:") {
            Kind::Profile
        } else {
            Kind::Keys
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kind::None => "Disabled",
            Kind::Keys => "Keyboard shortcut",
            Kind::Mouse => "Mouse button",
            Kind::Scroll => "Scroll",
            Kind::Pen => "Pen button",
            Kind::Exec => "Run command",
            Kind::Profile => "Switch profile",
        }
    }

    fn initial(self) -> &'static str {
        match self {
            Kind::None => "none",
            Kind::Keys => "",
            Kind::Mouse => "mouse:right",
            Kind::Scroll => "scroll:up",
            Kind::Pen => "pen:stylus",
            Kind::Exec => "exec:",
            Kind::Profile => "profile:next",
        }
    }
}

fn cap(s: &str) -> String {
    let s = s.trim();
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Human-friendly rendering of a binding.
fn pretty(s: &str) -> String {
    let t = s.trim();
    let arg = |p: usize| t.get(p..).unwrap_or("").trim();
    match Kind::of(t) {
        Kind::None => "—".into(),
        Kind::Keys if t.is_empty() => "—".into(),
        Kind::Keys => t
            .split('+')
            .map(|k| {
                let k = k.trim();
                match k.to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => "Ctrl".to_string(),
                    "shift" => "Shift".into(),
                    "alt" => "Alt".into(),
                    "super" | "meta" | "win" => "Super".into(),
                    "kpdot" => "Num .".into(),
                    l if l.starts_with("kp") && l.len() == 3 => format!("Num {}", &l[2..]),
                    _ if k.chars().count() == 1 => k.to_uppercase(),
                    _ => cap(k),
                }
            })
            .collect::<Vec<_>>()
            .join(" + "),
        Kind::Mouse => format!("{} click", cap(arg(6))),
        Kind::Scroll => format!("Scroll {}", arg(7)),
        Kind::Pen => match arg(4) {
            "stylus2" | "2" => "Pen button 2".into(),
            _ => "Pen button 1".into(),
        },
        Kind::Exec => format!("$ {}", arg(5)),
        Kind::Profile => match arg(8).to_ascii_lowercase().as_str() {
            "next" => "Next profile".into(),
            "previous" | "prev" => "Previous profile".into(),
            _ => format!("Profile: {}", arg(8)),
        },
    }
}

/// Map an egui key to the driver's key-name syntax.
fn key_name(k: Key) -> Option<String> {
    let s = match k {
        Key::ArrowUp => "up",
        Key::ArrowDown => "down",
        Key::ArrowLeft => "left",
        Key::ArrowRight => "right",
        Key::Escape => "esc",
        Key::Tab => "tab",
        Key::Backspace => "backspace",
        Key::Enter => "enter",
        Key::Space => "space",
        Key::Insert => "insert",
        Key::Delete => "delete",
        Key::Home => "home",
        Key::End => "end",
        Key::PageUp => "pageup",
        Key::PageDown => "pagedown",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Backtick => "`",
        Key::Minus => "-",
        Key::Equals | Key::Plus => "=",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        other => {
            let n = other.name();
            let letter = n.len() == 1 && n.chars().all(|c| c.is_ascii_alphabetic());
            let fkey = n.len() >= 2 && n.starts_with('F') && n[1..].chars().all(|c| c.is_ascii_digit());
            return (letter || fkey).then(|| n.to_ascii_lowercase());
        }
    };
    Some(s.to_string())
}

fn combo_from(key: Key, m: Modifiers) -> Option<String> {
    let mut parts = Vec::new();
    if m.ctrl {
        parts.push("ctrl".to_string());
    }
    if m.shift {
        parts.push("shift".into());
    }
    if m.alt {
        parts.push("alt".into());
    }
    parts.push(key_name(key)?);
    Some(parts.join("+"))
}

const PRESETS: &[(&str, &[(&str, &str)])] = &[
    (
        "General",
        &[
            ("Undo", "ctrl+z"),
            ("Redo", "ctrl+shift+z"),
            ("Save", "ctrl+s"),
            ("Copy", "ctrl+c"),
            ("Paste", "ctrl+v"),
            ("Zoom in", "ctrl+="),
            ("Zoom out", "ctrl+-"),
        ],
    ),
    (
        "Krita",
        &[
            ("Brush size up", "]"),
            ("Brush size down", "["),
            ("Pan (hold)", "space"),
            ("Brush tool", "b"),
            ("Eraser mode", "e"),
            ("Colour picker (hold)", "ctrl"),
            ("Resize brush (hold)", "shift"),
            ("Mirror canvas", "m"),
            ("Reset view", "5"),
            ("Rotate canvas left", "4"),
            ("Rotate canvas right", "6"),
        ],
    ),
    (
        "Blender",
        &[
            ("Brush radius", "f"),
            ("Brush strength", "shift+f"),
            ("Smooth (hold, sculpt)", "shift"),
            ("Invert brush (hold, sculpt)", "ctrl"),
            ("Frame selected", "kpdot"),
            ("Front view", "kp1"),
            ("Right view", "kp3"),
            ("Top view", "kp7"),
            ("Toggle ortho / persp", "kp5"),
            ("Toggle X-ray", "alt+z"),
            ("Mask (hold, sculpt)", "m"),
            ("Search menu", "f3"),
        ],
    ),
];

// ============================================================== service

#[derive(Default, Clone)]
struct ServiceState {
    loaded: bool,
    active: String,
    enabled: bool,
    /// Profile the running driver reports it is using.
    running_profile: Option<String>,
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| format!("systemctl: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn query_service() -> ServiceState {
    let mut st = ServiceState::default();
    if let Ok(out) = systemctl(&["show", SERVICE, "-p", "LoadState", "-p", "ActiveState", "-p", "UnitFileState"]) {
        for line in out.lines() {
            match line.split_once('=') {
                Some(("LoadState", v)) => st.loaded = v == "loaded",
                Some(("ActiveState", v)) => st.active = v.to_string(),
                Some(("UnitFileState", v)) => st.enabled = v == "enabled",
                _ => {}
            }
        }
    }
    if st.active == "active" {
        st.running_profile = config::state_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }
    st
}

// ================================================================== app

struct Status {
    text: String,
    error: bool,
    at: Instant,
}

enum ProfileEdit {
    Renaming { index: usize, text: String },
    ConfirmDelete(usize),
}

struct App {
    path: PathBuf,
    doc: Document,
    saved: Document,
    file_exists: bool,
    editing: usize,
    selection: Selection,
    recording: Option<Slot>,
    profile_edit: Option<ProfileEdit>,
    status: Option<Status>,
    service: ServiceState,
    service_polled: Option<Instant>,
}

impl App {
    fn new() -> Self {
        let path = config::default_path();
        let mut status = None;
        let file_exists = path.exists();
        let doc = if file_exists {
            Document::load(&path).unwrap_or_else(|e| {
                status = Some(Status { text: format!("{e:#} — showing defaults"), error: true, at: Instant::now() });
                Document::default()
            })
        } else {
            Document::default()
        };
        let editing = doc.profiles.iter().position(|p| p.name == doc.active).unwrap_or(0);
        Self {
            path,
            saved: doc.clone(),
            doc,
            file_exists,
            editing,
            selection: Selection::Key(1),
            recording: None,
            profile_edit: None,
            status,
            service: query_service(),
            service_polled: Some(Instant::now()),
        }
    }

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some(Status { text: text.into(), error, at: Instant::now() });
    }

    fn dirty(&self) -> bool {
        !self.file_exists || self.doc != self.saved
    }

    fn profile(&self) -> &DocProfile {
        &self.doc.profiles[self.editing]
    }

    fn profile_mut(&mut self) -> &mut DocProfile {
        &mut self.doc.profiles[self.editing]
    }

    fn error_in(&self, profile: usize, slot: Slot) -> Option<String> {
        let v = slot.get(&self.doc.profiles[profile]);
        match v.parse::<Action>() {
            Err(e) => Some(format!("{e:#}")),
            Ok(Action::Profile(xppen_driver::action::ProfileSwitch::Named(n)))
                if !self.doc.profiles.iter().any(|p| p.name == n) =>
            {
                Some(format!("there is no profile named '{n}'"))
            }
            Ok(_) => None,
        }
    }

    fn error_for(&self, slot: Slot) -> Option<String> {
        self.error_in(self.editing, slot)
    }

    fn profile_has_errors(&self, i: usize) -> bool {
        Slot::ALL_VISIBLE.iter().any(|s| self.error_in(i, *s).is_some())
    }

    fn select_profile(&mut self, i: usize) {
        self.editing = i;
        self.recording = None;
    }

    // ---------------------------------------------------------- saving

    fn save(&mut self) -> bool {
        for (pi, p) in self.doc.profiles.iter().enumerate() {
            for s in Slot::ALL_VISIBLE {
                if let Some(e) = self.error_in(pi, s) {
                    let msg = format!("Can't save — {} / {}: {e}", p.name, s.title());
                    self.editing = pi;
                    self.selection = s.selection();
                    self.set_status(msg, true);
                    return false;
                }
            }
        }
        for p in &mut self.doc.profiles {
            p.buttons.retain(|&n, v| n <= EXPRESS_KEYS || v.trim() != "none");
        }
        let text = self.doc.to_toml();
        if let Err(e) = self.doc.compile() {
            self.set_status(format!("Not saved: {e:#}"), true);
            return false;
        }
        let write = self
            .path
            .parent()
            .map(std::fs::create_dir_all)
            .transpose()
            .and_then(|_| std::fs::write(&self.path, text));
        match write {
            Err(e) => {
                self.set_status(format!("Saving {}: {e}", self.path.display()), true);
                false
            }
            Ok(()) => {
                let rotation_changed = self.file_exists && self.doc.rotation != self.saved.rotation;
                self.saved = self.doc.clone();
                self.file_exists = true;
                if self.service.active == "active" && rotation_changed {
                    match systemctl(&["restart", SERVICE]) {
                        Ok(_) => self.set_status("Saved. Driver restarted to apply the new orientation.", false),
                        Err(e) => self.set_status(format!("Saved, but restarting the driver failed: {e}"), true),
                    }
                } else if self.service.active == "active" {
                    self.set_status("Saved — the driver is using the new settings.", false);
                } else {
                    self.set_status("Saved. Start the driver to use it.", false);
                }
                self.service_polled = None;
                true
            }
        }
    }

    fn service_action(&mut self, args: &[&str], ok: &str) {
        match systemctl(args) {
            Ok(_) => self.set_status(ok, false),
            Err(e) => self.set_status(e, true),
        }
        self.service_polled = None;
    }

    // ------------------------------------------------------- profiles

    fn unique_name(&self, base: &str) -> String {
        let taken = |n: &str| self.doc.profiles.iter().any(|p| p.name == n);
        if !taken(base) {
            return base.to_string();
        }
        (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap()
    }

    fn rename_profile(&mut self, index: usize, new: &str) -> Result<(), String> {
        let new = new.trim();
        if new.is_empty() {
            return Err("Profile name can't be empty".into());
        }
        let old = self.doc.profiles[index].name.clone();
        if new == old {
            return Ok(());
        }
        if self.doc.profiles.iter().any(|p| p.name == new) {
            return Err(format!("There is already a profile named '{new}'"));
        }
        // Keep profile:<name> bindings and the active profile pointing at it.
        let old_ref = format!("profile:{old}");
        for p in &mut self.doc.profiles {
            for s in Slot::ALL_VISIBLE {
                let v = s.get_mut(p);
                if v.trim() == old_ref {
                    *v = format!("profile:{new}");
                }
            }
        }
        if self.doc.active == old {
            self.doc.active = new.to_string();
        }
        self.doc.profiles[index].name = new.to_string();
        Ok(())
    }

    // -------------------------------------------------- key recording

    fn handle_recording(&mut self, ui: &mut egui::Ui) {
        let Some(slot) = self.recording else { return };
        let mut result: Option<Option<String>> = None;
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => {
                    if result.is_none() {
                        result = Some(if *key == Key::Escape && modifiers.is_none() {
                            None
                        } else {
                            combo_from(*key, *modifiers)
                        });
                    }
                    false
                }
                egui::Event::Key { .. } | egui::Event::Text(_) => false,
                _ => true,
            });
        });
        match result {
            Some(Some(combo)) => {
                *slot.get_mut(self.profile_mut()) = combo;
                self.recording = None;
            }
            Some(None) => self.recording = None,
            None => {}
        }
    }

    // ========================================================== panels

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        if self.service_polled.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.service = query_service();
            self.service_polled = Some(Instant::now());
        }
        ui.horizontal(|ui| {
            ui.heading("XP-Pen Artist 13.3 Pro V2");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let s = self.service.clone();
                if !s.loaded {
                    ui.label(RichText::new("Driver service not set up (see README)").color(Color32::GRAY));
                    return;
                }
                let mut enabled = s.enabled;
                if ui.checkbox(&mut enabled, "Start at login").changed() {
                    if enabled {
                        self.service_action(&["enable", SERVICE], "Driver will start at login.");
                    } else {
                        self.service_action(&["disable", SERVICE], "Driver won't start at login.");
                    }
                }
                let running = s.active == "active" || s.active == "activating";
                if running {
                    if ui.button("Stop").clicked() {
                        self.service_action(&["stop", SERVICE], "Driver stopped.");
                    }
                    if ui.button("Restart").clicked() {
                        self.service_action(&["restart", SERVICE], "Driver restarted.");
                    }
                } else if ui.button("Start").clicked() {
                    self.service_action(&["start", SERVICE], "Driver started.");
                }
                let (txt, col) = match s.active.as_str() {
                    "active" => ("Driver running", GREEN),
                    "activating" => ("Driver starting", AMBER),
                    "failed" => ("Driver failed — journalctl --user -u xppen-driver", RED),
                    _ => ("Driver stopped", Color32::GRAY),
                };
                status_dot(ui, col);
                ui.label(RichText::new(txt).color(col));
            });
        });
    }

    fn profile_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Profiles").strong());
            ui.add_space(4.0);

            let mut clicked = None;
            let mut commit_rename = None;
            let mut cancel_rename = false;
            for i in 0..self.doc.profiles.len() {
                if let Some(ProfileEdit::Renaming { index, text }) = &mut self.profile_edit
                    && *index == i
                {
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(140.0));
                    if r.lost_focus() {
                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                            cancel_rename = true;
                        } else {
                            commit_rename = Some((i, text.clone()));
                        }
                    } else if !r.has_focus() {
                        r.request_focus();
                    }
                    continue;
                }
                let p = &self.doc.profiles[i];
                let is_active = p.name == self.doc.active;
                let mut label = RichText::new(&p.name);
                if is_active {
                    label = label.strong();
                }
                if self.profile_has_errors(i) {
                    label = label.color(RED);
                }
                let resp = ui.add(egui::Button::new(label).selected(i == self.editing));
                if is_active {
                    // Green underline marks the active profile.
                    let r = resp.rect;
                    ui.painter().line_segment(
                        [Pos2::new(r.left() + 6.0, r.bottom() + 1.0), Pos2::new(r.right() - 6.0, r.bottom() + 1.0)],
                        Stroke::new(2.5, GREEN),
                    );
                }
                let mut tip = String::new();
                if is_active {
                    tip += "Active profile (used when the driver starts). ";
                }
                if self.service.running_profile.as_deref() == Some(p.name.as_str()) {
                    tip += "The driver is using this profile right now. ";
                }
                tip += "Double-click to rename.";
                let resp = resp.on_hover_text(tip);
                if resp.double_clicked() {
                    self.profile_edit = Some(ProfileEdit::Renaming { index: i, text: p.name.clone() });
                } else if resp.clicked() {
                    clicked = Some(i);
                }
            }
            if let Some(i) = clicked {
                self.select_profile(i);
            }
            if cancel_rename {
                self.profile_edit = None;
            }
            if let Some((i, name)) = commit_rename {
                match self.rename_profile(i, &name) {
                    Ok(()) => self.profile_edit = None,
                    Err(e) => {
                        self.set_status(e, true);
                        self.profile_edit = None;
                    }
                }
            }

            ui.separator();
            if ui.button("New").on_hover_text("Add an empty profile").clicked() {
                let name = self.unique_name("New profile");
                self.doc.profiles.push(DocProfile::empty(&name));
                self.select_profile(self.doc.profiles.len() - 1);
                self.profile_edit = Some(ProfileEdit::Renaming { index: self.editing, text: name });
            }
            if ui.button("Duplicate").on_hover_text("Copy this profile").clicked() {
                let mut p = self.profile().clone();
                p.name = self.unique_name(&format!("{} copy", p.name));
                let name = p.name.clone();
                self.doc.profiles.insert(self.editing + 1, p);
                self.select_profile(self.editing + 1);
                self.profile_edit = Some(ProfileEdit::Renaming { index: self.editing, text: name });
            }
            if ui.button("Rename").clicked() {
                self.profile_edit =
                    Some(ProfileEdit::Renaming { index: self.editing, text: self.profile().name.clone() });
            }
            let can_delete = self.doc.profiles.len() > 1;
            let confirming = matches!(self.profile_edit, Some(ProfileEdit::ConfirmDelete(i)) if i == self.editing);
            let del_label = if confirming { RichText::new("Really delete?").color(RED) } else { RichText::new("Delete") };
            if ui.add_enabled(can_delete, egui::Button::new(del_label)).clicked() {
                if confirming {
                    let removed = self.doc.profiles.remove(self.editing);
                    if self.doc.active == removed.name {
                        self.doc.active = self.doc.profiles[0].name.clone();
                    }
                    self.select_profile(self.editing.min(self.doc.profiles.len() - 1));
                    self.profile_edit = None;
                    self.set_status(format!("Deleted profile '{}' (not saved yet)", removed.name), false);
                } else {
                    self.profile_edit = Some(ProfileEdit::ConfirmDelete(self.editing));
                }
            }

            let is_active = self.profile().name == self.doc.active;
            let running = self.service.running_profile.as_deref() == Some(self.profile().name.as_str());
            let btn = ui
                .add_enabled(!is_active || !running, egui::Button::new("Use this profile"))
                .on_hover_text("Make this the active profile and save, so the driver switches to it now");
            if btn.clicked() {
                let name = self.profile().name.clone();
                let prev = std::mem::replace(&mut self.doc.active, name);
                if self.save() {
                    let n = self.doc.active.clone();
                    self.set_status(format!("Switched to '{n}'."), false);
                } else {
                    self.doc.active = prev;
                }
            }
        });
    }

    // ------------------------------------------------- tablet drawing

    fn tablet_view(&mut self, ui: &mut egui::Ui) {
        const W: f32 = 100.0;
        const H: f32 = 72.0;
        let avail = ui.available_rect_before_wrap();
        ui.allocate_rect(avail, Sense::hover());
        let scale = (avail.width() / W).min(avail.height() / H) * 0.94;
        let origin = avail.center() - Vec2::new(W, H) * scale / 2.0;
        let pt = |x: f32, y: f32| origin + Vec2::new(x, y) * scale;
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pt(x, y), Vec2::new(w, h) * scale);

        let vis = ui.visuals().clone();
        let line = vis.widgets.noninteractive.fg_stroke.color.gamma_multiply(0.75);
        let faint = line.gamma_multiply(0.45);
        let accent = vis.selection.bg_fill;
        let text_col = vis.text_color();
        let font = |s: f32| FontId::proportional((s * scale).clamp(9.0, 18.0));
        let mono = |s: f32| FontId::monospace((s * scale).clamp(9.0, 16.0));
        let painter = ui.painter_at(avail);
        let thin = Stroke::new(1.2, line);

        let style = |selected: bool, hovered: bool, error: bool| -> (Color32, Stroke) {
            let stroke_col = if error {
                RED
            } else if selected {
                accent
            } else if hovered {
                text_col
            } else {
                line
            };
            let fill = if selected {
                accent.gamma_multiply(0.35)
            } else if hovered {
                text_col.gamma_multiply(0.08)
            } else {
                Color32::TRANSPARENT
            };
            (fill, Stroke::new(if selected || hovered { 2.0 } else { 1.4 }, stroke_col))
        };

        let mut clicked: Option<Selection> = None;
        let hit = |ui: &mut egui::Ui, r: Rect, id: &str, tip: String| {
            ui.interact(r.expand(3.0), ui.scope_id().with(id), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tip)
        };

        // --- body and screen
        let body = rect(0.0, 0.0, W, 54.0);
        painter.rect_stroke(body, CornerRadius::same((3.0 * scale) as u8), Stroke::new(1.8, line), StrokeKind::Inside);
        let screen = rect(15.0, 3.5, 82.0, 47.0);
        let sresp = hit(ui, screen, "screen", "Pen & display settings".into());
        let (fill, stroke) = style(self.selection == Selection::Settings, sresp.hovered(), false);
        painter.rect(screen, CornerRadius::same((1.0 * scale) as u8), fill, Stroke::new(stroke.width, stroke.color.gamma_multiply(0.8)), StrokeKind::Inside);
        if sresp.clicked() {
            clicked = Some(Selection::Settings);
        }
        // Screen centre: profile name
        painter.text(pt(56.0, 24.0), Align2::CENTER_CENTER, &self.profile().name, font(4.2), faint);
        painter.text(
            pt(56.0, 29.0),
            Align2::CENTER_CENTER,
            "click a key, the dial or a pen button",
            font(1.9),
            faint.gamma_multiply(0.8),
        );
        // Little brand mark on the bottom bezel
        painter.text(pt(56.0, 52.4), Align2::CENTER_CENTER, "XPPen", font(1.5), faint);

        // --- express keys
        let key_y = |n: usize| -> f32 {
            let i = (n - 1) as f32;
            if n <= 4 { 4.5 + i * 4.8 } else { 32.5 + (i - 4.0) * 4.8 }
        };
        for n in 1..=EXPRESS_KEYS {
            let y = key_y(n);
            let r = rect(3.5, y, 8.0, 3.8);
            let slot = Slot::Key(n);
            let binding = pretty(slot.get(self.profile()));
            let resp = hit(ui, r, &format!("key{n}"), format!("Express key {n}: {binding}"));
            let err = self.error_for(slot).is_some();
            let (fill, stroke) = style(self.selection == Selection::Key(n), resp.hovered(), err);
            painter.rect(r, CornerRadius::same((0.9 * scale) as u8), fill, stroke, StrokeKind::Inside);
            let num_col = if self.selection == Selection::Key(n) { text_col } else { stroke.color };
            painter.text(r.center(), Align2::CENTER_CENTER, n.to_string(), font(1.9), num_col);
            // Callout into the screen
            let cy = y + 1.9;
            painter.line_segment([pt(11.5, cy), pt(17.0, cy)], Stroke::new(1.0, faint));
            painter.circle_filled(pt(17.0, cy), 0.35 * scale, faint);
            let col = if err { RED } else if self.selection == Selection::Key(n) { text_col } else { line };
            painter.text(pt(18.0, cy), Align2::LEFT_CENTER, binding, mono(1.85), col);
            if resp.clicked() {
                clicked = Some(Selection::Key(n));
            }
        }

        // --- dial
        let dc = pt(7.5, 27.5);
        let dr = 3.9 * scale;
        let dial_rect = Rect::from_center_size(dc, Vec2::splat(dr * 2.0));
        let cw = pretty(&self.profile().dial_cw);
        let ccw = pretty(&self.profile().dial_ccw);
        let resp = hit(ui, dial_rect, "dial", format!("Dial\nclockwise: {cw}\ncounter-clockwise: {ccw}"));
        let err = self.error_for(Slot::DialCw).is_some() || self.error_for(Slot::DialCcw).is_some();
        let (fill, stroke) = style(self.selection == Selection::Dial, resp.hovered(), err);
        painter.circle(dc, dr, fill, stroke);
        painter.circle_stroke(dc, dr * 0.55, Stroke::new(1.0, stroke.color.gamma_multiply(0.7)));
        // Rotation arrows around the ring
        arc_arrow(&painter, dc, dr * 0.78, -0.35, 0.95, stroke.color.gamma_multiply(0.8), scale);
        arc_arrow(&painter, dc, dr * 0.78, std::f32::consts::PI - 0.35, std::f32::consts::PI + 0.95, stroke.color.gamma_multiply(0.8), scale);
        if resp.clicked() {
            clicked = Some(Selection::Dial);
        }
        let dial_col = if err { RED } else if self.selection == Selection::Dial { text_col } else { line };
        for (dy, label, b) in [(-1.6, "CW ", &cw), (1.6, "CCW", &ccw)] {
            let y = 27.5 + dy;
            painter.line_segment([pt(11.6, 27.5 + dy * 0.6), pt(17.0, y)], Stroke::new(1.0, faint));
            painter.circle_filled(pt(17.0, y), 0.35 * scale, faint);
            painter.text(pt(18.0, y), Align2::LEFT_CENTER, format!("{label} {b}"), mono(1.85), dial_col);
        }

        // --- pen
        let py = 64.0;
        let pen_body = rect(28.0, py - 1.8, 56.0, 3.6);
        let presp = hit(ui, pen_body, "penbody", "Pen & display settings".into());
        if presp.clicked() {
            clicked = Some(Selection::Settings);
        }
        let pen_stroke = if presp.hovered() || self.selection == Selection::Settings { Stroke::new(1.8, text_col) } else { Stroke::new(1.4, line) };
        painter.add(Shape::convex_polygon(
            vec![pt(21.0, py), pt(28.0, py - 1.8), pt(28.0, py + 1.8)],
            Color32::TRANSPARENT,
            pen_stroke,
        ));
        painter.line_segment([pt(21.0, py), pt(22.2, py)], Stroke::new(2.0, pen_stroke.color));
        painter.rect_stroke(pen_body, CornerRadius::same((0.6 * scale) as u8), pen_stroke, StrokeKind::Inside);
        painter.rect_stroke(rect(84.0, py - 1.4, 4.5, 2.8), CornerRadius::same((1.2 * scale) as u8), pen_stroke, StrokeKind::Inside);
        painter.line_segment([pt(50.0, py - 1.8), pt(50.0, py + 1.8)], thin);

        for (slot, sel, x, label_x, align, id) in [
            (Slot::Pen1, Selection::Pen1, 33.0, 32.0, Align2::RIGHT_CENTER, "pen1"),
            (Slot::Pen2, Selection::Pen2, 40.5, 46.5, Align2::LEFT_CENTER, "pen2"),
        ] {
            let r = rect(x, py - 2.9, 5.0, 1.9);
            let binding = pretty(slot.get(self.profile()));
            let resp = hit(ui, r, id, format!("{}: {binding}", slot.title()));
            let err = self.error_for(slot).is_some();
            let (fill, stroke) = style(self.selection == sel, resp.hovered(), err);
            painter.rect(r, CornerRadius::same((0.8 * scale) as u8), fill, stroke, StrokeKind::Inside);
            let top = py - 2.9;
            let ly = 58.6;
            let lx = x + 2.5;
            painter.line_segment([pt(lx, top), pt(lx, ly)], Stroke::new(1.0, faint));
            let end = if align == Align2::RIGHT_CENTER { label_x + 0.4 } else { label_x - 0.4 };
            painter.line_segment([pt(lx, ly), pt(end, ly)], Stroke::new(1.0, faint));
            let col = if err { RED } else if self.selection == sel { text_col } else { line };
            let name = if slot == Slot::Pen1 { "B1" } else { "B2" };
            let txt = if align == Align2::RIGHT_CENTER { format!("{binding}  {name}") } else { format!("{name}  {binding}") };
            painter.text(pt(label_x, ly), align, txt, mono(1.85), col);
            if resp.clicked() {
                clicked = Some(sel);
            }
        }

        if let Some(s) = clicked {
            self.selection = s;
            self.recording = None;
        }
    }

    // ------------------------------------------------------ editor

    fn editor(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new(format!("Profile: {}", self.profile().name)).weak());
            match self.selection {
                Selection::Key(n) => {
                    ui.heading(format!("Express key {n}"));
                    ui.add_space(6.0);
                    self.binding_editor(ui, Slot::Key(n));
                }
                Selection::Dial => {
                    ui.heading("Dial");
                    ui.add_space(6.0);
                    for slot in [Slot::DialCw, Slot::DialCcw] {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(slot.title()).strong());
                            self.binding_editor(ui, slot);
                        });
                        ui.add_space(6.0);
                    }
                }
                Selection::Pen1 | Selection::Pen2 => {
                    let slot = if self.selection == Selection::Pen1 { Slot::Pen1 } else { Slot::Pen2 };
                    ui.heading(slot.title());
                    ui.add_space(6.0);
                    self.binding_editor(ui, slot);
                }
                Selection::Settings => self.pen_settings(ui),
            }
        });
    }

    fn binding_editor(&mut self, ui: &mut egui::Ui, slot: Slot) {
        ui.push_id(format!("{slot:?}"), |ui| {
            let current = slot.get(self.profile()).to_string();
            let mut kind = Kind::of(&current);
            ui.horizontal(|ui| {
                ui.label("Action:");
                egui::ComboBox::from_id_salt("kind")
                    .width(190.0)
                    .selected_text(kind.label())
                    .show_ui(ui, |ui| {
                        for k in Kind::ALL {
                            ui.selectable_value(&mut kind, k, k.label());
                        }
                    });
            });
            if kind != Kind::of(&current) {
                *slot.get_mut(self.profile_mut()) = kind.initial().to_string();
                self.recording = (kind == Kind::Keys).then_some(slot);
            }
            ui.add_space(4.0);

            match kind {
                Kind::None => {
                    ui.label(RichText::new("Does nothing.").weak());
                }
                Kind::Keys => self.keys_editor(ui, slot),
                Kind::Mouse => {
                    let v = slot.get_mut(self.profile_mut());
                    choice(ui, v, "mouse:", &[("left", "Left"), ("right", "Right"), ("middle", "Middle"), ("back", "Back"), ("forward", "Forward")]);
                }
                Kind::Scroll => {
                    let v = slot.get_mut(self.profile_mut());
                    choice(ui, v, "scroll:", &[("up", "Up"), ("down", "Down"), ("left", "Left"), ("right", "Right")]);
                    ui.label(RichText::new("One wheel step per press or dial detent.").weak());
                }
                Kind::Pen => {
                    let v = slot.get_mut(self.profile_mut());
                    choice(ui, v, "pen:", &[("stylus", "Pen button 1"), ("stylus2", "Pen button 2")]);
                    ui.label(
                        RichText::new("Sent as a real pen button; desktop tablet settings and apps (Krita, Blender) can map it further.")
                            .weak(),
                    );
                }
                Kind::Profile => {
                    let names = self.doc.profile_names();
                    let v = slot.get_mut(self.profile_mut());
                    let cur = v.trim().strip_prefix("profile:").unwrap_or("").trim().to_string();
                    let mut opts: Vec<(String, String)> =
                        vec![("next".into(), "Next profile".into()), ("previous".into(), "Previous profile".into())];
                    opts.extend(names.iter().map(|n| (n.clone(), format!("Switch to \"{n}\""))));
                    for (val, label) in opts {
                        if ui.radio(cur.eq_ignore_ascii_case(&val) || cur == val, label).clicked() {
                            *v = format!("profile:{val}");
                        }
                    }
                    ui.label(RichText::new("Shows a desktop notification with the new profile's name.").weak());
                }
                Kind::Exec => {
                    let v = slot.get_mut(self.profile_mut());
                    let mut cmd = v.trim().strip_prefix("exec:").unwrap_or("").trim_start().to_string();
                    if ui
                        .add(egui::TextEdit::singleline(&mut cmd).hint_text("e.g. spectacle -r").desired_width(f32::INFINITY))
                        .changed()
                    {
                        *v = format!("exec:{cmd}");
                    }
                    ui.label(RichText::new("Runs once per press.").weak());
                }
            }

            if let Some(e) = self.error_for(slot) {
                ui.add_space(4.0);
                ui.colored_label(RED, format!("Error: {e}"));
            }
        });
    }

    fn keys_editor(&mut self, ui: &mut egui::Ui, slot: Slot) {
        let recording = self.recording == Some(slot);
        ui.horizontal(|ui| {
            let v = slot.get_mut(self.profile_mut());
            ui.add_enabled(
                !recording,
                egui::TextEdit::singleline(v).hint_text("ctrl+shift+z").desired_width(170.0).font(egui::TextStyle::Monospace),
            );
            let label = if recording { "Press keys… (Esc)" } else { "Record" };
            if ui.add(egui::Button::new(label).selected(recording)).clicked() {
                self.recording = if recording { None } else { Some(slot) };
                ui.ctx().memory_mut(|m| m.stop_text_input());
            }
        });
        if !slot.is_tap() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Hold:");
                for (label, val) in [("Ctrl", "ctrl"), ("Shift", "shift"), ("Alt", "alt"), ("Super", "super"), ("Space", "space")] {
                    if ui.small_button(label).clicked() {
                        *slot.get_mut(self.profile_mut()) = val.into();
                        self.recording = None;
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Preset:");
            egui::ComboBox::from_id_salt("preset")
                .width(220.0)
                .selected_text("Choose…")
                .show_ui(ui, |ui| {
                    for (group, items) in PRESETS {
                        ui.label(RichText::new(*group).strong().small());
                        for (name, val) in *items {
                            if ui.selectable_label(false, format!("{name}   {}", pretty(val))).clicked() {
                                *slot.get_mut(self.profile_mut()) = (*val).into();
                                self.recording = None;
                            }
                        }
                        ui.separator();
                    }
                });
        });
        let hint = if slot.is_tap() {
            "Each detent taps this shortcut once."
        } else {
            "Held while the button is held — a lone Ctrl/Shift/Space works as a hold key."
        };
        ui.label(RichText::new(hint).weak());
        if slot.get(self.profile()).trim().is_empty() {
            ui.label(RichText::new("No keys yet — click Record or type a combination.").weak().italics());
        }
    }

    fn pen_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Pen & display");
        ui.label(RichText::new("Shared by all profiles.").weak());
        ui.add_space(6.0);
        egui::Grid::new("pen").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
            ui.label("Orientation:");
            egui::ComboBox::from_id_salt("rot")
                .selected_text(rot_label(self.doc.rotation))
                .show_ui(ui, |ui| {
                    for r in [0u16, 90, 180, 270] {
                        ui.selectable_value(&mut self.doc.rotation, r, rot_label(r));
                    }
                });
            ui.end_row();
            ui.label("Tip threshold:");
            let mut pct = self.doc.tip_threshold * 100.0;
            if ui.add(egui::Slider::new(&mut pct, 0.0..=30.0).suffix(" %").fixed_decimals(0)).changed() {
                self.doc.tip_threshold = (pct / 100.0 * 1000.0).round() / 1000.0;
            }
            ui.end_row();
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Map the pen to this screen and tune the pressure curve in System Settings → \
                 Drawing Tablet (device \"xppen-driver Pen\").",
            )
            .weak(),
        );
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let dirty = self.dirty();
            if ui
                .add_enabled(dirty, egui::Button::new(if dirty { "Save" } else { "Saved" }))
                .on_hover_text("Ctrl+S")
                .clicked()
            {
                self.save();
            }
            if ui.add_enabled(dirty && self.file_exists, egui::Button::new("Revert")).clicked() {
                self.doc = self.saved.clone();
                self.editing = self.editing.min(self.doc.profiles.len() - 1);
                self.recording = None;
                self.profile_edit = None;
            }
            if ui
                .button("Reset to defaults")
                .on_hover_text("Replace all profiles with the built-in Drawing and Blender Sculpt profiles (not saved until you press Save)")
                .clicked()
            {
                self.doc = Document::default();
                self.editing = 0;
                self.recording = None;
                self.profile_edit = None;
            }
            ui.separator();
            if let Some(s) = &self.status
                && (s.at.elapsed() < Duration::from_secs(8) || s.error)
            {
                ui.colored_label(if s.error { RED } else { GREEN }, &s.text);
            } else if self.dirty() {
                ui.label(RichText::new("Unsaved changes").color(AMBER));
            } else {
                ui.label(RichText::new(self.path.display().to_string()).weak().small());
            }
        });
    }
}

fn rot_label(r: u16) -> &'static str {
    match r {
        0 => "Normal (0°)",
        90 => "Rotated 90°",
        180 => "Left-handed (180°)",
        270 => "Rotated 270°",
        _ => "Unknown",
    }
}

fn status_dot(ui: &mut egui::Ui, col: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, col);
}

/// A short arc with an arrowhead, drawn around the dial.
fn arc_arrow(p: &egui::Painter, c: Pos2, r: f32, a0: f32, a1: f32, col: Color32, scale: f32) {
    let n = 12;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            c + Vec2::new(a.cos(), a.sin()) * r
        })
        .collect();
    p.add(Shape::line(pts.clone(), Stroke::new(1.0, col)));
    let tip = pts[n];
    let dir = (pts[n] - pts[n - 1]).normalized();
    let side = Vec2::new(-dir.y, dir.x);
    let s = 0.55 * scale;
    p.add(Shape::convex_polygon(vec![tip + dir * s, tip - dir * s * 0.4 + side * s * 0.7, tip - dir * s * 0.4 - side * s * 0.7], col, Stroke::NONE));
}

/// Radio choice among `prefix:value` options, writing back into `v`.
fn choice(ui: &mut egui::Ui, v: &mut String, prefix: &str, opts: &[(&str, &str)]) {
    let cur = v.trim().to_ascii_lowercase();
    let cur = cur.strip_prefix(prefix).unwrap_or("").trim().to_string();
    for (val, label) in opts {
        if ui.radio(cur == *val, *label).clicked() {
            *v = format!("{prefix}{val}");
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.handle_recording(ui);
        if self.recording.is_none()
            && ui.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(Modifiers::CTRL, Key::S)))
            && self.dirty()
        {
            self.save();
        }

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(2.0);
        });
        egui::Panel::top("profiles").show(ui, |ui| {
            ui.add_space(3.0);
            self.profile_bar(ui);
            ui.add_space(3.0);
        });
        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(4.0);
            self.bottom_bar(ui);
            ui.add_space(2.0);
        });
        egui::Panel::right("editor").exact_size(360.0).show(ui, |ui| {
            ui.add_space(8.0);
            self.editor(ui);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            self.tablet_view(ui);
        });

        ui.ctx().request_repaint_after(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_pretty() {
        assert_eq!(Kind::of("none"), Kind::None);
        assert_eq!(Kind::of(""), Kind::Keys);
        assert_eq!(Kind::of("profile:next"), Kind::Profile);
        assert_eq!(pretty("ctrl+shift+z"), "Ctrl + Shift + Z");
        assert_eq!(pretty("mouse:right"), "Right click");
        assert_eq!(pretty("pen:stylus2"), "Pen button 2");
        assert_eq!(pretty("exec: ls"), "$ ls");
        assert_eq!(pretty("profile:next"), "Next profile");
        assert_eq!(pretty("profile:Blender Sculpt"), "Profile: Blender Sculpt");
        assert_eq!(pretty("kpdot"), "Num .");
        assert_eq!(pretty("kp5"), "Num 5");
        assert_eq!(pretty("none"), "—");
        assert_eq!(pretty("mouse:"), " click");
    }

    #[test]
    fn recorded_combos_and_presets_parse() {
        let m = Modifiers { ctrl: true, shift: true, ..Default::default() };
        assert_eq!(combo_from(Key::Z, m).unwrap(), "ctrl+shift+z");
        for k in [Key::F5, Key::OpenBracket, Key::Num4, Key::PageUp, Key::Space, Key::Equals, Key::Backslash] {
            let s = combo_from(k, Modifiers::NONE).unwrap();
            assert!(s.parse::<Action>().is_ok(), "{s}");
        }
        for (_, items) in PRESETS {
            for (_, v) in *items {
                assert!(v.parse::<Action>().is_ok(), "{v}");
            }
        }
    }

    #[test]
    fn rename_updates_references() {
        let mut app = App {
            path: PathBuf::from("/nonexistent"),
            doc: Document::default(),
            saved: Document::default(),
            file_exists: true,
            editing: 0,
            selection: Selection::Key(1),
            recording: None,
            profile_edit: None,
            status: None,
            service: ServiceState::default(),
            service_polled: None,
        };
        app.doc.profiles[0].buttons.insert(7, "profile:Blender Sculpt".into());
        app.rename_profile(1, "Sculpt").unwrap();
        assert_eq!(app.doc.profiles[0].button(7), "profile:Sculpt");
        assert!(app.rename_profile(1, "Drawing").is_err());
        assert!(app.rename_profile(1, "  ").is_err());
        app.rename_profile(0, "Paint").unwrap();
        assert_eq!(app.doc.active, "Paint");
        assert!(app.doc.compile().is_ok());
    }
}
