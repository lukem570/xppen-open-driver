//! Configuration: global pen settings plus any number of named binding
//! profiles (e.g. "Drawing", "Blender Sculpt"), one of which is active.
//!
//! Text → [`Document`] (plain strings, what editors work with) →
//! [`Config`] (parsed, validated actions the driver uses).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::action::{Action, ProfileSwitch};
use crate::protocol::MAX_BUTTONS;

pub const DEFAULT_CONFIG: &str = include_str!("../config.example.toml");
const LEGACY_PROFILE_NAME: &str = "Default";

// ------------------------------------------------------------ raw TOML

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    active_profile: Option<String>,
    #[serde(default)]
    pen: RawPen,
    #[serde(default)]
    profile: Vec<RawProfile>,
    // Pre-profile format: bindings at the top level.
    #[serde(default)]
    buttons: BTreeMap<String, String>,
    #[serde(default)]
    dial: RawDial,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPen {
    rotation: Option<u16>,
    tip_threshold: Option<f32>,
    // Pre-profile format.
    button1: Option<String>,
    button2: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    name: String,
    color: Option<String>,
    #[serde(default)]
    buttons: BTreeMap<String, String>,
    #[serde(default)]
    dial: RawDial,
    #[serde(default)]
    pen: RawProfilePen,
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
struct RawProfilePen {
    button1: Option<String>,
    button2: Option<String>,
}

// ------------------------------------------------------------ document

/// One profile's bindings as plain strings.
#[derive(Debug, Clone, PartialEq)]
pub struct DocProfile {
    pub name: String,
    /// Colour name shown in the settings app; empty = pick one automatically.
    pub color: String,
    /// Key = express key number (1-based). Missing = "none".
    pub buttons: BTreeMap<usize, String>,
    pub dial_cw: String,
    pub dial_ccw: String,
    pub dial2_cw: String,
    pub dial2_ccw: String,
    pub pen_button1: String,
    pub pen_button2: String,
}

impl DocProfile {
    pub fn empty(name: &str) -> Self {
        DocProfile {
            name: name.to_string(),
            color: String::new(),
            buttons: BTreeMap::new(),
            dial_cw: "none".into(),
            dial_ccw: "none".into(),
            dial2_cw: "none".into(),
            dial2_ccw: "none".into(),
            pen_button1: "pen:stylus".into(),
            pen_button2: "pen:stylus2".into(),
        }
    }

    pub fn button(&self, n: usize) -> &str {
        self.buttons.get(&n).map(String::as_str).unwrap_or("none")
    }

    fn from_raw(
        name: String,
        buttons: BTreeMap<String, String>,
        dial: RawDial,
        pen1: Option<String>,
        pen2: Option<String>,
    ) -> Result<Self> {
        let mut out = DocProfile::empty(&name);
        for (k, v) in buttons {
            let n: usize = k
                .parse()
                .ok()
                .filter(|n| (1..=MAX_BUTTONS).contains(n))
                .with_context(|| format!("[buttons] key '{k}' must be a number 1–{MAX_BUTTONS}"))?;
            out.buttons.insert(n, v);
        }
        let set = |slot: &mut String, v: Option<String>| {
            if let Some(v) = v {
                *slot = v;
            }
        };
        set(&mut out.dial_cw, dial.clockwise);
        set(&mut out.dial_ccw, dial.counter_clockwise);
        set(&mut out.dial2_cw, dial.clockwise2);
        set(&mut out.dial2_ccw, dial.counter_clockwise2);
        set(&mut out.pen_button1, pen1);
        set(&mut out.pen_button2, pen2);
        Ok(out)
    }
}

/// The whole config as plain strings, for editors (the GUI).
/// Round-trips through [`Document::to_toml`]; [`Document::compile`] validates.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub profiles: Vec<DocProfile>,
    pub active: String,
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
        let legacy = !raw.buttons.is_empty()
            || raw.dial.clockwise.is_some()
            || raw.dial.counter_clockwise.is_some()
            || raw.pen.button1.is_some()
            || raw.pen.button2.is_some();

        let mut profiles = Vec::new();
        if raw.profile.is_empty() {
            profiles.push(DocProfile::from_raw(
                LEGACY_PROFILE_NAME.into(),
                raw.buttons,
                raw.dial,
                raw.pen.button1,
                raw.pen.button2,
            )?);
        } else {
            if legacy {
                bail!("top-level [buttons]/[dial]/pen buttons can't be mixed with [[profile]] sections");
            }
            for p in raw.profile {
                let name = p.name.trim().to_string();
                if name.is_empty() {
                    bail!("a [[profile]] has an empty name");
                }
                if profiles.iter().any(|q: &DocProfile| q.name == name) {
                    bail!("two profiles are named '{name}'");
                }
                let mut prof = DocProfile::from_raw(name.clone(), p.buttons, p.dial, p.pen.button1, p.pen.button2)
                    .with_context(|| format!("in profile '{name}'"))?;
                prof.color = p.color.unwrap_or_default();
                profiles.push(prof);
            }
        }

        let active = match raw.active_profile {
            Some(a) if profiles.iter().any(|p| p.name == a) => a,
            Some(a) => bail!("active_profile '{a}' doesn't match any profile"),
            None => profiles[0].name.clone(),
        };

        Ok(Document {
            profiles,
            active,
            rotation: raw.pen.rotation.unwrap_or(0),
            tip_threshold: raw.pen.tip_threshold.unwrap_or(0.0),
        })
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    pub fn profile_names(&self) -> Vec<String> {
        self.profiles.iter().map(|p| p.name.clone()).collect()
    }

    /// Parse every binding and check cross-references.
    pub fn compile(&self) -> Result<Config> {
        let rotation = match self.rotation {
            0 => Rotation::R0,
            90 => Rotation::R90,
            180 => Rotation::R180,
            270 => Rotation::R270,
            r => bail!("[pen] rotation must be 0, 90, 180 or 270 (got {r})"),
        };
        if !(0.0..=1.0).contains(&self.tip_threshold) {
            bail!("[pen] tip_threshold must be between 0.0 and 1.0");
        }
        if self.profiles.is_empty() {
            bail!("no profiles defined");
        }
        let names = self.profile_names();

        let mut profiles = Vec::new();
        for dp in &self.profiles {
            let ctx = |what: &str| format!("in profile '{}' {what}", dp.name);
            let act = |v: &str, what: &str| -> Result<Action> {
                let a: Action = v.parse().with_context(|| ctx(what))?;
                if let Action::Profile(ProfileSwitch::Named(n)) = &a
                    && !names.contains(n)
                {
                    bail!("{}: there is no profile named '{n}'", ctx(what));
                }
                Ok(a)
            };
            let mut buttons = vec![Action::None; MAX_BUTTONS];
            for (n, v) in &dp.buttons {
                if !(1..=MAX_BUTTONS).contains(n) {
                    bail!("{}: button {n} out of range", ctx("[buttons]"));
                }
                buttons[n - 1] = act(v, &format!("[buttons] {n}"))?;
            }
            profiles.push(Profile {
                name: dp.name.clone(),
                buttons,
                dial_cw: act(&dp.dial_cw, "[dial] clockwise")?,
                dial_ccw: act(&dp.dial_ccw, "[dial] counter_clockwise")?,
                dial2_cw: act(&dp.dial2_cw, "[dial] clockwise2")?,
                dial2_ccw: act(&dp.dial2_ccw, "[dial] counter_clockwise2")?,
                pen_button1: act(&dp.pen_button1, "[pen] button1")?,
                pen_button2: act(&dp.pen_button2, "[pen] button2")?,
            });
        }
        let active = names
            .iter()
            .position(|n| *n == self.active)
            .with_context(|| format!("active profile '{}' doesn't exist", self.active))?;

        Ok(Config { profiles, active, rotation, tip_threshold: self.tip_threshold })
    }

    pub fn to_toml(&self) -> String {
        let q = |s: &str| toml::Value::String(s.to_string()).to_string();
        let mut out = format!(
            "# xppen-driver configuration (written by xppen-config).\n\
             # Binding syntax is documented in config.example.toml.\n\n\
             active_profile = {}\n\n[pen]\nrotation = {}\ntip_threshold = {}\n",
            q(&self.active),
            self.rotation,
            toml::Value::Float(self.tip_threshold as f64)
        );
        for p in &self.profiles {
            out += &format!("\n[[profile]]\nname = {}\n", q(&p.name));
            if !p.color.is_empty() {
                out += &format!("color = {}\n", q(&p.color));
            }
            out += "\n[profile.buttons]\n";
            for (n, v) in &p.buttons {
                out += &format!("{n} = {}\n", q(v));
            }
            out += &format!(
                "\n[profile.dial]\nclockwise = {}\ncounter_clockwise = {}\n",
                q(&p.dial_cw),
                q(&p.dial_ccw)
            );
            if p.dial2_cw != "none" || p.dial2_ccw != "none" {
                out += &format!(
                    "clockwise2 = {}\ncounter_clockwise2 = {}\n",
                    q(&p.dial2_cw),
                    q(&p.dial2_ccw)
                );
            }
            out += &format!(
                "\n[profile.pen]\nbutton1 = {}\nbutton2 = {}\n",
                q(&p.pen_button1),
                q(&p.pen_button2)
            );
        }
        out
    }
}

// ------------------------------------------------------------ compiled

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    R0,
    R90,
    R180,
    R270,
}

#[derive(Debug)]
pub struct Profile {
    pub name: String,
    /// Index 0 = express key 1.
    pub buttons: Vec<Action>,
    pub dial_cw: Action,
    pub dial_ccw: Action,
    pub dial2_cw: Action,
    pub dial2_ccw: Action,
    pub pen_button1: Action,
    pub pen_button2: Action,
}

#[derive(Debug)]
pub struct Config {
    pub profiles: Vec<Profile>,
    /// Index into `profiles` named by `active_profile` in the file.
    pub active: usize,
    pub rotation: Rotation,
    pub tip_threshold: f32,
}

impl Default for Config {
    fn default() -> Self {
        Config::parse(DEFAULT_CONFIG).expect("built-in config is valid")
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        Document::parse(text)?.compile()
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    pub fn profile_index(&self, name: &str) -> Option<usize> {
        self.profiles.iter().position(|p| p.name == name)
    }

    /// Resolve a switch request relative to profile `current`.
    pub fn resolve(&self, current: usize, req: &ProfileSwitch) -> usize {
        let n = self.profiles.len();
        match req {
            ProfileSwitch::Next => (current + 1) % n,
            ProfileSwitch::Previous => (current + n - 1) % n,
            ProfileSwitch::Named(name) => self.profile_index(name).unwrap_or(current),
        }
    }
}

pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("xppen-driver").join("config.toml")
}

/// Where the running driver records which profile it is using, so the GUI
/// can show it (profiles can be switched from the tablet itself).
pub fn state_path() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("xppen-driver.profile"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use evdev::KeyCode;

    #[test]
    fn builtin_config_parses() {
        let c = Config::default();
        assert!(c.profiles.len() >= 2);
        assert_ne!(c.profiles[0].buttons[0], Action::None);
    }

    #[test]
    fn legacy_format_becomes_default_profile() {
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
        assert_eq!(c.profiles.len(), 1);
        let p = &c.profiles[0];
        assert_eq!(p.name, "Default");
        assert_eq!(p.buttons[0], Action::Keys(vec![KeyCode::KEY_LEFTCTRL, KeyCode::KEY_Z]));
        assert_eq!(p.buttons[8], Action::Exec("echo hi".into()));
        assert_eq!(p.buttons[1], Action::None);
        assert_eq!(p.dial_cw, Action::Keys(vec![KeyCode::KEY_RIGHTBRACE]));
        assert_eq!(p.dial_ccw, Action::None);
        assert_eq!(p.pen_button1, Action::Mouse(KeyCode::BTN_RIGHT));
        assert_eq!(p.pen_button2, Action::PenButton(KeyCode::BTN_STYLUS2));
        assert_eq!(c.rotation, Rotation::R180);
    }

    #[test]
    fn profiles_and_switching() {
        let c = Config::parse(
            r#"
            active_profile = "B"
            [[profile]]
            name = "A"
            [profile.buttons]
            1 = "profile:B"
            [[profile]]
            name = "B"
            [profile.buttons]
            1 = "profile:next"
            "#,
        )
        .unwrap();
        assert_eq!(c.active, 1);
        assert_eq!(c.resolve(1, &ProfileSwitch::Next), 0);
        assert_eq!(c.resolve(0, &ProfileSwitch::Previous), 1);
        assert_eq!(c.resolve(0, &ProfileSwitch::Named("B".into())), 1);
        assert_eq!(c.resolve(0, &ProfileSwitch::Named("zzz".into())), 0);
    }

    #[test]
    fn document_round_trip() {
        let mut d = Document::default();
        d.profiles[0].buttons.insert(12, "exec:echo \"quoted\" \\ back".into());
        d.profiles[0].pen_button1 = "mouse:right".into();
        d.profiles.push(DocProfile::empty("Third \"one\""));
        d.active = "Third \"one\"".into();
        d.profiles[1].color = "mint".into();
        d.rotation = 90;
        for t in [0.0, 0.05] {
            d.tip_threshold = t;
            let text = d.to_toml();
            assert_eq!(Document::parse(&text).unwrap(), d, "{text}");
            let c = Config::parse(&text).unwrap();
            assert_eq!(c.profiles[0].buttons[11], Action::Exec("echo \"quoted\" \\ back".into()));
            assert_eq!(c.active, d.profiles.len() - 1);
            assert_eq!(c.rotation, Rotation::R90);
        }
    }

    #[test]
    fn bad() {
        assert!(Config::parse("[buttons]\n0 = \"a\"").is_err());
        assert!(Config::parse("[buttons]\nx = \"a\"").is_err());
        assert!(Config::parse("[pen]\nrotation = 45").is_err());
        assert!(Config::parse("[typo]\n").is_err());
        assert!(Config::parse("[buttons]\n1 = \"ctrl+nope\"").is_err());
        // profile problems
        assert!(Config::parse("active_profile = \"X\"\n[[profile]]\nname = \"A\"").is_err());
        assert!(Config::parse("[[profile]]\nname = \"A\"\n[[profile]]\nname = \"A\"").is_err());
        assert!(Config::parse("[[profile]]\nname = \" \"").is_err());
        assert!(Config::parse("[[profile]]\nname = \"A\"\n[profile.buttons]\n1 = \"profile:Nope\"").is_err());
        assert!(Config::parse("[buttons]\n1 = \"a\"\n[[profile]]\nname = \"A\"").is_err());
    }
}
