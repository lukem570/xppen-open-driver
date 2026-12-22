//! What can be bound, and how bindings are written, shown and recorded.

use eframe::egui::{Key, Modifiers};
use xppen_driver::config::DocProfile;

/// One bindable control.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Key(usize),
    DialCw,
    DialCcw,
    Pen1,
    Pen2,
}

impl Slot {
    pub const ALL_VISIBLE: [Slot; 12] = [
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

    pub fn title(self) -> String {
        match self {
            Slot::Key(n) => format!("Key {n}"),
            Slot::DialCw => "Turn clockwise".into(),
            Slot::DialCcw => "Turn counter-clockwise".into(),
            Slot::Pen1 => "Lower pen button".into(),
            Slot::Pen2 => "Upper pen button".into(),
        }
    }

    pub fn get(self, p: &DocProfile) -> &str {
        match self {
            Slot::Key(n) => p.button(n),
            Slot::DialCw => &p.dial_cw,
            Slot::DialCcw => &p.dial_ccw,
            Slot::Pen1 => &p.pen_button1,
            Slot::Pen2 => &p.pen_button2,
        }
    }

    pub fn get_mut(self, p: &mut DocProfile) -> &mut String {
        match self {
            Slot::Key(n) => p.buttons.entry(n).or_insert_with(|| "none".into()),
            Slot::DialCw => &mut p.dial_cw,
            Slot::DialCcw => &mut p.dial_ccw,
            Slot::Pen1 => &mut p.pen_button1,
            Slot::Pen2 => &mut p.pen_button2,
        }
    }
}

/// What is highlighted on the drawing / shown in the editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Selection {
    Key(usize),
    Dial,
    Pen1,
    Pen2,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    None,
    Keys,
    Mouse,
    Scroll,
    Pen,
    Exec,
    Profile,
}

impl Kind {
    pub const ALL: [Kind; 7] =
        [Kind::Keys, Kind::Mouse, Kind::Scroll, Kind::Pen, Kind::Profile, Kind::Exec, Kind::None];

    pub fn of(s: &str) -> Kind {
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

    pub fn label(self) -> &'static str {
        match self {
            Kind::None => "Nothing",
            Kind::Keys => "Keyboard shortcut",
            Kind::Mouse => "Mouse click",
            Kind::Scroll => "Scroll",
            Kind::Pen => "Pen button",
            Kind::Exec => "Run a command",
            Kind::Profile => "Switch profile",
        }
    }

    pub fn initial(self) -> &'static str {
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

pub fn cap(s: &str) -> String {
    let s = s.trim();
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Human-friendly rendering of a binding.
pub fn pretty(s: &str) -> String {
    let t = s.trim();
    let arg = |p: usize| t.get(p..).unwrap_or("").trim();
    match Kind::of(t) {
        Kind::None => "Nothing".into(),
        Kind::Keys if t.is_empty() => "Nothing".into(),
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
        Kind::Exec => format!("Run {}", arg(5)),
        Kind::Profile => match arg(8).to_ascii_lowercase().as_str() {
            "next" => "Next profile".into(),
            "previous" | "prev" => "Previous profile".into(),
            _ => format!("Profile: {}", arg(8)),
        },
    }
}

/// Map an egui key to the driver's key-name syntax.
pub fn key_name(k: Key) -> Option<String> {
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

pub fn combo_from(key: Key, m: Modifiers) -> Option<String> {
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

pub const PRESETS: &[(&str, &[(&str, &str)])] = &[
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
