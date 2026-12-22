use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::action::Action;
use crate::protocol::MAX_BUTTONS;

pub const DEFAULT_CONFIG: &str = include_str!("../config.example.toml");

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    buttons: BTreeMap<String, String>,
    #[serde(default)]
    dial: RawDial,
    #[serde(default)]
    pen: RawPen,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawDial {
    clockwise: Option<String>,
    counter_clockwise: Option<String>,
    clockwise2: Option<String>,
    counter_clockwise2: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPen {
    button1: Option<String>,
    button2: Option<String>,
    rotation: Option<u16>,
    /// Pressure needed before the tip counts as touching (0.0–1.0 of max).
    tip_threshold: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    R0,
    R90,
    R180,
    R270,
}

#[derive(Debug)]
pub struct Config {
    /// Index 0 = express key 1.
    pub buttons: Vec<Action>,
    pub dial_cw: Action,
    pub dial_ccw: Action,
    pub dial2_cw: Action,
    pub dial2_ccw: Action,
    pub pen_button1: Action,
    pub pen_button2: Action,
    pub rotation: Rotation,
    pub tip_threshold: f32,
}

impl Default for Config {
    fn default() -> Self {
        Config::parse(DEFAULT_CONFIG).expect("built-in config is valid")
    }
}

fn act(v: Option<String>, default: &str, what: &str) -> Result<Action> {
    v.as_deref()
        .unwrap_or(default)
        .parse()
        .with_context(|| format!("in {what}"))
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        let raw: RawConfig = toml::from_str(text)?;

        let mut buttons = vec![Action::None; MAX_BUTTONS];
        for (k, v) in raw.buttons {
            let n: usize = k
                .parse()
                .ok()
                .filter(|n| (1..=MAX_BUTTONS).contains(n))
                .with_context(|| format!("[buttons] key '{k}' must be a number 1–{MAX_BUTTONS}"))?;
            buttons[n - 1] = v.parse().with_context(|| format!("in [buttons] {k}"))?;
        }

        let rotation = match raw.pen.rotation.unwrap_or(0) {
            0 => Rotation::R0,
            90 => Rotation::R90,
            180 => Rotation::R180,
            270 => Rotation::R270,
            r => bail!("[pen] rotation must be 0, 90, 180 or 270 (got {r})"),
        };
        let tip_threshold = raw.pen.tip_threshold.unwrap_or(0.0);
        if !(0.0..=1.0).contains(&tip_threshold) {
            bail!("[pen] tip_threshold must be between 0.0 and 1.0");
        }

        Ok(Config {
            buttons,
            dial_cw: act(raw.dial.clockwise, "none", "[dial] clockwise")?,
            dial_ccw: act(raw.dial.counter_clockwise, "none", "[dial] counter_clockwise")?,
            dial2_cw: act(raw.dial.clockwise2, "none", "[dial] clockwise2")?,
            dial2_ccw: act(raw.dial.counter_clockwise2, "none", "[dial] counter_clockwise2")?,
            pen_button1: act(raw.pen.button1, "pen:stylus", "[pen] button1")?,
            pen_button2: act(raw.pen.button2, "pen:stylus2", "[pen] button2")?,
            rotation,
            tip_threshold,
        })
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }
}

/// The config as plain strings, for editors (the GUI). Round-trips through
/// [`Document::to_toml`]; validate with [`Config::parse`].
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// Key = express key number (1-based). Missing = "none".
    pub buttons: BTreeMap<usize, String>,
    pub dial_cw: String,
    pub dial_ccw: String,
    pub dial2_cw: String,
    pub dial2_ccw: String,
    pub pen_button1: String,
    pub pen_button2: String,
    pub rotation: u16,
    pub tip_threshold: f32,
}

impl Default for Document {
    fn default() -> Self {
        Document::parse(DEFAULT_CONFIG).expect("built-in config is valid")
    }
}

impl Document {
    pub fn parse(text: &str) -> Result<Self> {
        let raw: RawConfig = toml::from_str(text)?;
        let mut buttons = BTreeMap::new();
        for (k, v) in raw.buttons {
            let n: usize = k
                .parse()
                .ok()
                .filter(|n| (1..=MAX_BUTTONS).contains(n))
                .with_context(|| format!("[buttons] key '{k}' must be a number 1–{MAX_BUTTONS}"))?;
            buttons.insert(n, v);
        }
        let s = |v: Option<String>, d: &str| v.unwrap_or_else(|| d.to_string());
        Ok(Document {
            buttons,
            dial_cw: s(raw.dial.clockwise, "none"),
            dial_ccw: s(raw.dial.counter_clockwise, "none"),
            dial2_cw: s(raw.dial.clockwise2, "none"),
            dial2_ccw: s(raw.dial.counter_clockwise2, "none"),
            pen_button1: s(raw.pen.button1, "pen:stylus"),
            pen_button2: s(raw.pen.button2, "pen:stylus2"),
            rotation: raw.pen.rotation.unwrap_or(0),
            tip_threshold: raw.pen.tip_threshold.unwrap_or(0.0),
        })
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    pub fn button(&self, n: usize) -> &str {
        self.buttons.get(&n).map(String::as_str).unwrap_or("none")
    }

    pub fn to_toml(&self) -> String {
        let q = |s: &str| toml::Value::String(s.to_string()).to_string();
        let mut out = String::from(
            "# xppen-driver configuration (written by xppen-config).\n\
             # Binding syntax is documented in config.example.toml.\n\n[buttons]\n",
        );
        for (n, v) in &self.buttons {
            out += &format!("{n} = {}\n", q(v));
        }
        out += &format!(
            "\n[dial]\nclockwise = {}\ncounter_clockwise = {}\n",
            q(&self.dial_cw),
            q(&self.dial_ccw)
        );
        if self.dial2_cw != "none" || self.dial2_ccw != "none" {
            out += &format!(
                "clockwise2 = {}\ncounter_clockwise2 = {}\n",
                q(&self.dial2_cw),
                q(&self.dial2_ccw)
            );
        }
        out += &format!(
            "\n[pen]\nbutton1 = {}\nbutton2 = {}\nrotation = {}\ntip_threshold = {}\n",
            q(&self.pen_button1),
            q(&self.pen_button2),
            self.rotation,
            self.tip_threshold
        );
        out
    }
}

pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("xppen-driver").join("config.toml")
}

#[cfg(test)]
mod tests {
    use super::*;
    use evdev::KeyCode;

    #[test]
    fn builtin_config_parses() {
        let c = Config::default();
        assert_ne!(c.buttons[0], Action::None);
    }

    #[test]
    fn custom() {
        let c = Config::parse(
            r#"
            [buttons]
            1 = "ctrl+z"
            9 = "exec:echo hi"
            [dial]
            clockwise = "]"
            [pen]
            button1 = "mouse:right"
            rotation = 180
            "#,
        )
        .unwrap();
        assert_eq!(c.buttons[0], Action::Keys(vec![KeyCode::KEY_LEFTCTRL, KeyCode::KEY_Z]));
        assert_eq!(c.buttons[8], Action::Exec("echo hi".into()));
        assert_eq!(c.buttons[1], Action::None);
        assert_eq!(c.dial_cw, Action::Keys(vec![KeyCode::KEY_RIGHTBRACE]));
        assert_eq!(c.dial_ccw, Action::None);
        assert_eq!(c.pen_button1, Action::Mouse(KeyCode::BTN_RIGHT));
        assert_eq!(c.pen_button2, Action::PenButton(KeyCode::BTN_STYLUS2));
        assert_eq!(c.rotation, Rotation::R180);
    }

    #[test]
    fn document_round_trip() {
        let mut d = Document::default();
        d.buttons.insert(12, "exec:echo \"quoted\" \\ back".into());
        d.pen_button1 = "mouse:right".into();
        d.rotation = 90;
        d.tip_threshold = 0.05;
        let text = d.to_toml();
        assert_eq!(Document::parse(&text).unwrap(), d);
        let c = Config::parse(&text).unwrap();
        assert_eq!(c.buttons[11], Action::Exec("echo \"quoted\" \\ back".into()));
        assert_eq!(c.rotation, Rotation::R90);
    }

    #[test]
    fn bad() {
        assert!(Config::parse("[buttons]\n0 = \"a\"").is_err());
        assert!(Config::parse("[buttons]\nx = \"a\"").is_err());
        assert!(Config::parse("[pen]\nrotation = 45").is_err());
        assert!(Config::parse("[typo]\n").is_err());
        assert!(Config::parse("[buttons]\n1 = \"ctrl+nope\"").is_err());
    }
}
