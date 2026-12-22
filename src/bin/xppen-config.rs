//! xppen-config: settings window for xppen-driver.
//!
//! Edits ~/.config/xppen-driver/config.toml (the running driver reloads it on
//! save) and controls the `xppen-driver` systemd user service.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Key, Modifiers, RichText, Vec2};
use xppen_driver::action::Action;
use xppen_driver::config::{self, Config, Document};

const SERVICE: &str = "xppen-driver";
const EXPRESS_KEYS: usize = 8;
const EXTRA_KEYS: usize = 16;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("XP-Pen Tablet Settings")
            .with_app_id("xppen-config")
            .with_inner_size([900.0, 700.0])
            .with_min_inner_size([720.0, 520.0]),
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

// ---------------------------------------------------------------- model

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Slot {
    Key(usize),
    DialCw,
    DialCcw,
    Pen1,
    Pen2,
}

impl Slot {
    fn title(self) -> String {
        match self {
            Slot::Key(n) => format!("Express key {n}"),
            Slot::DialCw => "Dial — clockwise".into(),
            Slot::DialCcw => "Dial — counter-clockwise".into(),
            Slot::Pen1 => "Pen — lower barrel button".into(),
            Slot::Pen2 => "Pen — upper barrel button".into(),
        }
    }

    fn get(self, d: &Document) -> &str {
        match self {
            Slot::Key(n) => d.button(n),
            Slot::DialCw => &d.dial_cw,
            Slot::DialCcw => &d.dial_ccw,
            Slot::Pen1 => &d.pen_button1,
            Slot::Pen2 => &d.pen_button2,
        }
    }

    fn get_mut(self, d: &mut Document) -> &mut String {
        match self {
            Slot::Key(n) => d.buttons.entry(n).or_insert_with(|| "none".into()),
            Slot::DialCw => &mut d.dial_cw,
            Slot::DialCcw => &mut d.dial_ccw,
            Slot::Pen1 => &mut d.pen_button1,
            Slot::Pen2 => &mut d.pen_button2,
        }
    }

    /// Dial steps are momentary taps, so holding a modifier makes no sense there.
    fn is_tap(self) -> bool {
        matches!(self, Slot::DialCw | Slot::DialCcw)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    None,
    Keys,
    Mouse,
    Scroll,
    Pen,
    Exec,
}

impl Kind {
    const ALL: [Kind; 6] = [Kind::Keys, Kind::Mouse, Kind::Scroll, Kind::Pen, Kind::Exec, Kind::None];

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
        }
    }
}

/// Human-friendly rendering of a binding for the overview list.
fn pretty(s: &str) -> String {
    let t = s.trim();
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
                    "space" => "Space".into(),
                    _ if k.chars().count() == 1 => k.to_uppercase(),
                    _ => {
                        let mut c = k.chars();
                        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
                    }
                }
            })
            .collect::<Vec<_>>()
            .join(" + "),
        Kind::Mouse => format!("{} click", cap(&t[6..])),
        Kind::Scroll => format!("Scroll {}", &t[7..]),
        Kind::Pen => match &t[4..] {
            "stylus2" | "2" => "Pen button 2".into(),
            _ => "Pen button 1".into(),
        },
        Kind::Exec => format!("$ {}", t[5..].trim()),
    }
}

fn cap(s: &str) -> String {
    let s = s.trim();
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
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

const PRESETS: &[(&str, &str)] = &[
    ("Undo", "ctrl+z"),
    ("Redo", "ctrl+shift+z"),
    ("Save", "ctrl+s"),
    ("Copy", "ctrl+c"),
    ("Paste", "ctrl+v"),
    ("Brush size up", "]"),
    ("Brush size down", "["),
    ("Zoom in", "ctrl+="),
    ("Zoom out", "ctrl+-"),
    ("Pan (hold)", "space"),
    ("Brush tool (Krita)", "b"),
    ("Eraser mode (Krita)", "e"),
    ("Colour picker (hold, Krita)", "ctrl"),
    ("Resize brush (hold, Krita)", "shift"),
    ("Mirror canvas (Krita)", "m"),
    ("Reset view (Krita)", "5"),
    ("Rotate canvas left (Krita)", "4"),
    ("Rotate canvas right (Krita)", "6"),
];

// -------------------------------------------------------------- service

#[derive(Default, Clone)]
struct ServiceState {
    loaded: bool,
    active: String,
    enabled: bool,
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
    let Ok(out) = systemctl(&["show", SERVICE, "-p", "LoadState", "-p", "ActiveState", "-p", "UnitFileState"])
    else {
        return ServiceState::default();
    };
    let mut st = ServiceState::default();
    for line in out.lines() {
        match line.split_once('=') {
            Some(("LoadState", v)) => st.loaded = v == "loaded",
            Some(("ActiveState", v)) => st.active = v.to_string(),
            Some(("UnitFileState", v)) => st.enabled = v == "enabled",
            _ => {}
        }
    }
    st
}

fn driver_binary() -> PathBuf {
    std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("xppen-driver"))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("xppen-driver"))
}

fn install_service() -> Result<(), String> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or("no HOME")?
        .join("systemd/user");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let unit = format!(
        "[Unit]\nDescription=Open-source XP-Pen tablet driver\nAfter=graphical-session.target\n\
         PartOf=graphical-session.target\n\n[Service]\nExecStart={} run\nRestart=on-failure\n\
         RestartSec=3\n\n[Install]\nWantedBy=graphical-session.target\n",
        driver_binary().display()
    );
    std::fs::write(dir.join(format!("{SERVICE}.service")), unit).map_err(|e| e.to_string())?;
    systemctl(&["daemon-reload"]).map(|_| ())
}

// ------------------------------------------------------------------ app

struct Status {
    text: String,
    error: bool,
    at: Instant,
}

struct App {
    path: PathBuf,
    doc: Document,
    saved: Document,
    selected: Slot,
    recording: Option<Slot>,
    show_extra: bool,
    status: Option<Status>,
    service: ServiceState,
    service_polled: Option<Instant>,
}

impl App {
    fn new() -> Self {
        let path = config::default_path();
        let mut status = None;
        let doc = if path.exists() {
            match Document::load(&path) {
                Ok(d) => d,
                Err(e) => {
                    status = Some(Status { text: format!("{e:#} — showing defaults"), error: true, at: Instant::now() });
                    Document::default()
                }
            }
        } else {
            Document::default()
        };
        let show_extra = doc.buttons.keys().any(|&n| n > EXPRESS_KEYS && doc.button(n) != "none");
        // A file that doesn't exist yet counts as unsaved.
        let saved = if path.exists() { doc.clone() } else { Document { rotation: u16::MAX, ..doc.clone() } };
        Self {
            path,
            doc,
            saved,
            selected: Slot::Key(1),
            recording: None,
            show_extra,
            status,
            service: query_service(),
            service_polled: Some(Instant::now()),
        }
    }

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some(Status { text: text.into(), error, at: Instant::now() });
    }

    fn dirty(&self) -> bool {
        self.doc != self.saved
    }

    fn error_for(&self, slot: Slot) -> Option<String> {
        slot.get(&self.doc).parse::<Action>().err().map(|e| format!("{e:#}"))
    }

    fn first_error(&self) -> Option<(Slot, String)> {
        self.all_slots()
            .into_iter()
            .find_map(|s| self.error_for(s).map(|e| (s, e)))
    }

    fn all_slots(&self) -> Vec<Slot> {
        let mut v: Vec<Slot> = (1..=EXTRA_KEYS).map(Slot::Key).collect();
        v.extend([Slot::DialCw, Slot::DialCcw, Slot::Pen1, Slot::Pen2]);
        v
    }

    fn save(&mut self) {
        if let Some((slot, e)) = self.first_error() {
            self.selected = slot;
            self.set_status(format!("Can't save — {}: {e}", slot.title()), true);
            return;
        }
        // Don't litter the file with unused high-numbered keys.
        self.doc.buttons.retain(|&n, v| n <= EXPRESS_KEYS || v.trim() != "none");
        let text = self.doc.to_toml();
        if let Err(e) = Config::parse(&text) {
            self.set_status(format!("Internal error, not saved: {e:#}"), true);
            return;
        }
        let write = self
            .path
            .parent()
            .map(std::fs::create_dir_all)
            .transpose()
            .and_then(|_| std::fs::write(&self.path, text));
        match write {
            Err(e) => self.set_status(format!("Saving {}: {e}", self.path.display()), true),
            Ok(()) => {
                let rotation_changed = self.doc.rotation != self.saved.rotation;
                self.saved = self.doc.clone();
                if self.service.active == "active" && rotation_changed {
                    match systemctl(&["restart", SERVICE]) {
                        Ok(_) => self.set_status("Saved. Driver restarted to apply the new rotation.", false),
                        Err(e) => self.set_status(format!("Saved, but restarting the driver failed: {e}"), true),
                    }
                } else if self.service.active == "active" {
                    self.set_status("Saved. The driver picked up the changes.", false);
                } else {
                    self.set_status("Saved. Start the driver to use it.", false);
                }
                self.service_polled = None;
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

    // ---- input capture for "Record"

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
                *slot.get_mut(&mut self.doc) = combo;
                self.recording = None;
            }
            Some(None) => self.recording = None,
            None => {}
        }
    }

    // ---- panels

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
                    if ui.button("Install driver service").clicked() {
                        match install_service() {
                            Ok(()) => self.set_status("Service installed.", false),
                            Err(e) => self.set_status(format!("Installing service: {e}"), true),
                        }
                        self.service_polled = None;
                    }
                    ui.label(RichText::new("service not installed").color(Color32::GRAY));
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
                    "active" => ("driver running", Color32::from_rgb(60, 180, 90)),
                    "activating" => ("driver starting", Color32::from_rgb(220, 170, 40)),
                    "failed" => ("driver failed — see journalctl --user -u xppen-driver", Color32::from_rgb(220, 70, 60)),
                    _ => ("driver stopped", Color32::GRAY),
                };
                ui.label(RichText::new(txt).color(col));
            });
        });
    }

    fn slot_button(&mut self, ui: &mut egui::Ui, slot: Slot, label: &str) {
        let binding = pretty(slot.get(&self.doc));
        let has_err = self.error_for(slot).is_some();
        let text = RichText::new(format!("{label:<4} {binding}")).monospace();
        let text = if has_err { text.color(Color32::from_rgb(220, 70, 60)) } else { text };
        let w = ui.available_width();
        let resp = ui.add(
            egui::Button::new(text)
                .selected(self.selected == slot)
                .min_size(Vec2::new(w, 30.0)),
        );
        if resp.clicked() {
            self.selected = slot;
            self.recording = None;
        }
    }

    fn tablet_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("EXPRESS KEYS").small().strong());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                for n in 1..=4 {
                    self.slot_button(ui, Slot::Key(n), &format!("K{n}"));
                }
                ui.add_space(4.0);
                egui::Frame::group(ui.style())
                    .corner_radius(24.0)
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| ui.label(RichText::new("DIAL").small().strong()));
                        self.slot_button(ui, Slot::DialCw, "CW");
                        self.slot_button(ui, Slot::DialCcw, "CCW");
                    });
                ui.add_space(4.0);
                for n in 5..=EXPRESS_KEYS {
                    self.slot_button(ui, Slot::Key(n), &format!("K{n}"));
                }
            });
            ui.checkbox(&mut self.show_extra, "Show extra button slots (9–16)");
            if self.show_extra {
                for n in EXPRESS_KEYS + 1..=EXTRA_KEYS {
                    self.slot_button(ui, Slot::Key(n), &format!("K{n}"));
                }
            }
            ui.add_space(10.0);
            ui.label(RichText::new("PEN").small().strong());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                self.slot_button(ui, Slot::Pen1, "B1");
                self.slot_button(ui, Slot::Pen2, "B2");
            });
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let slot = self.selected;
        ui.heading(slot.title());
        ui.add_space(6.0);

        let current = slot.get(&self.doc).to_string();
        let mut kind = Kind::of(&current);
        ui.horizontal(|ui| {
            ui.label("Action:");
            egui::ComboBox::from_id_salt("kind")
                .width(200.0)
                .selected_text(kind.label())
                .show_ui(ui, |ui| {
                    for k in Kind::ALL {
                        ui.selectable_value(&mut kind, k, k.label());
                    }
                });
        });
        if kind != Kind::of(&current) {
            *slot.get_mut(&mut self.doc) = kind.initial().to_string();
            self.recording = (kind == Kind::Keys).then_some(slot);
        }
        ui.add_space(8.0);

        match kind {
            Kind::None => {
                ui.label("This control does nothing.");
            }
            Kind::Keys => self.keys_editor(ui, slot),
            Kind::Mouse => {
                let v = slot.get_mut(&mut self.doc);
                choice(ui, v, "mouse:", &[("left", "Left"), ("right", "Right"), ("middle", "Middle"), ("back", "Back"), ("forward", "Forward")]);
            }
            Kind::Scroll => {
                let v = slot.get_mut(&mut self.doc);
                choice(ui, v, "scroll:", &[("up", "Up"), ("down", "Down"), ("left", "Left"), ("right", "Right")]);
                ui.label(RichText::new("One wheel step per press / dial detent.").weak());
            }
            Kind::Pen => {
                let v = slot.get_mut(&mut self.doc);
                choice(ui, v, "pen:", &[("stylus", "Pen button 1 (BTN_STYLUS)"), ("stylus2", "Pen button 2 (BTN_STYLUS2)")]);
                ui.label(
                    RichText::new(
                        "Sent as a real pen button. KDE's Drawing Tablet settings and apps like Krita \
                         can assign it further (right-click, eraser, …).",
                    )
                    .weak(),
                );
            }
            Kind::Exec => {
                let v = slot.get_mut(&mut self.doc);
                let mut cmd = v.trim().strip_prefix("exec:").unwrap_or("").trim_start().to_string();
                ui.label("Shell command:");
                if ui
                    .add(egui::TextEdit::singleline(&mut cmd).hint_text("e.g. spectacle -r").desired_width(f32::INFINITY))
                    .changed()
                {
                    *v = format!("exec:{cmd}");
                }
                ui.label(RichText::new("Runs once each time the control is pressed.").weak());
            }
        }

        if let Some(e) = self.error_for(slot) {
            ui.add_space(6.0);
            ui.colored_label(Color32::from_rgb(220, 70, 60), format!("Error: {e}"));
        }

        if matches!(slot, Slot::Pen1 | Slot::Pen2) {
            ui.add_space(16.0);
            ui.separator();
            self.pen_settings(ui);
        }
    }

    fn keys_editor(&mut self, ui: &mut egui::Ui, slot: Slot) {
        let recording = self.recording == Some(slot);
        ui.horizontal(|ui| {
            let v = slot.get_mut(&mut self.doc);
            ui.add_enabled(
                !recording,
                egui::TextEdit::singleline(v).hint_text("ctrl+shift+z").desired_width(220.0).font(egui::TextStyle::Monospace),
            );
            let label = if recording { "Press a key… (Esc cancels)" } else { "Record" };
            if ui.add(egui::Button::new(label).selected(recording)).clicked() {
                self.recording = if recording { None } else { Some(slot) };
                ui.ctx().memory_mut(|m| m.stop_text_input());
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Hold-modifier:");
            for (label, val) in [("Ctrl", "ctrl"), ("Shift", "shift"), ("Alt", "alt"), ("Super", "super"), ("Space", "space")] {
                if ui.small_button(label).clicked() {
                    *slot.get_mut(&mut self.doc) = val.into();
                    self.recording = None;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Preset:");
            egui::ComboBox::from_id_salt("preset")
                .width(260.0)
                .selected_text("Choose…")
                .show_ui(ui, |ui| {
                    for (name, val) in PRESETS {
                        if ui.selectable_label(false, format!("{name}  ({val})")).clicked() {
                            *slot.get_mut(&mut self.doc) = (*val).into();
                            self.recording = None;
                        }
                    }
                });
        });
        ui.add_space(4.0);
        let hint = if slot.is_tap() {
            "Each dial detent taps this shortcut once."
        } else {
            "Keys stay held while the button is held, so a lone modifier (Ctrl, Space…) works as a hold key."
        };
        ui.label(RichText::new(hint).weak());
        if slot.get(&self.doc).trim().is_empty() {
            ui.label(RichText::new("No keys set yet — click Record or type a combination.").weak().italics());
        }
    }

    fn pen_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Pen settings").strong());
        egui::Grid::new("pen").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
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
            if ui
                .add(egui::Slider::new(&mut pct, 0.0..=30.0).suffix(" %").fixed_decimals(0))
                .changed()
            {
                self.doc.tip_threshold = (pct / 100.0 * 1000.0).round() / 1000.0;
            }
            ui.end_row();
        });
        ui.label(
            RichText::new(
                "Screen mapping and pressure curve are set in System Settings → Drawing Tablet \
                 (device \"xppen-driver Pen\").",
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
            if ui.add_enabled(dirty, egui::Button::new("Revert")).clicked() {
                self.doc = self.saved.clone();
                if self.doc.rotation == u16::MAX {
                    self.doc.rotation = 0;
                }
                self.recording = None;
            }
            if ui.button("Defaults").on_hover_text("Load the built-in bindings (not saved until you press Save)").clicked() {
                self.doc = Document::default();
                self.recording = None;
            }
            ui.separator();
            if let Some(s) = &self.status {
                if s.at.elapsed() < Duration::from_secs(8) || s.error {
                    let col = if s.error { Color32::from_rgb(220, 70, 60) } else { Color32::from_rgb(60, 180, 90) };
                    ui.colored_label(col, &s.text);
                }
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
        180 => "Upside down / left-handed (180°)",
        270 => "Rotated 270°",
        _ => "Unknown",
    }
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
        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(4.0);
            self.bottom_bar(ui);
            ui.add_space(2.0);
        });
        egui::Panel::left("tablet").exact_size(320.0).show(ui, |ui| {
            ui.add_space(6.0);
            self.tablet_panel(ui);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(6.0);
            self.editor(ui);
        });

        // Keep the service indicator fresh without spinning the CPU.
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
        assert_eq!(Kind::of("ctrl+z"), Kind::Keys);
        assert_eq!(Kind::of("mouse:right"), Kind::Mouse);
        assert_eq!(Kind::of("exec:foo"), Kind::Exec);
        assert_eq!(pretty("ctrl+shift+z"), "Ctrl + Shift + Z");
        assert_eq!(pretty("mouse:right"), "Right click");
        assert_eq!(pretty("pen:stylus2"), "Pen button 2");
        assert_eq!(pretty("exec: ls"), "$ ls");
        assert_eq!(pretty("none"), "—");
    }

    #[test]
    fn recorded_combos_parse() {
        let m = Modifiers { ctrl: true, shift: true, ..Default::default() };
        let c = combo_from(Key::Z, m).unwrap();
        assert_eq!(c, "ctrl+shift+z");
        for k in [Key::F5, Key::OpenBracket, Key::Num4, Key::PageUp, Key::Space, Key::Equals, Key::Backslash] {
            let s = combo_from(k, Modifiers::NONE).unwrap();
            assert!(s.parse::<Action>().is_ok(), "{s}");
        }
        for (_, v) in PRESETS {
            assert!(v.parse::<Action>().is_ok(), "{v}");
        }
    }
}
