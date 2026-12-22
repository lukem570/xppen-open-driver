//! What a button, dial step or pen button does.
//!
//! Binding syntax (case-insensitive):
//!   "ctrl+z", "ctrl+shift+z", "b", "f5", "[", "space"   key combo
//!   "mouse:left" | "mouse:right" | "mouse:middle" | "mouse:back" | "mouse:forward"
//!   "scroll:up" | "scroll:down" | "scroll:left" | "scroll:right"
//!   "pen:stylus" | "pen:stylus2"   native pen buttons (remappable in KDE/GNOME)
//!   "exec:<shell command>"         run on press
//!   "profile:next" | "profile:previous" | "profile:<name>"   switch binding profile
//!   "none" or ""                   disabled

use std::str::FromStr;

use anyhow::{anyhow, bail, Result};
use evdev::KeyCode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileSwitch {
    Next,
    Previous,
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Keys(Vec<KeyCode>),
    Mouse(KeyCode),
    Scroll { horizontal: bool, amount: i32 },
    PenButton(KeyCode),
    Exec(String),
    Profile(ProfileSwitch),
}

impl FromStr for Action {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let s = s.trim();
        if s.is_empty() || s.eq_ignore_ascii_case("none") {
            return Ok(Action::None);
        }
        if let Some((kind, arg)) = s.split_once(':') {
            let arg_l = arg.trim().to_ascii_lowercase();
            match kind.trim().to_ascii_lowercase().as_str() {
                "exec" => {
                    if arg.trim().is_empty() {
                        bail!("exec: needs a command");
                    }
                    return Ok(Action::Exec(arg.trim().to_string()));
                }
                "profile" => {
                    let name = arg.trim();
                    return Ok(Action::Profile(match arg_l.as_str() {
                        "" => bail!("profile: needs next, previous or a profile name"),
                        "next" => ProfileSwitch::Next,
                        "previous" | "prev" => ProfileSwitch::Previous,
                        _ => ProfileSwitch::Named(name.to_string()),
                    }));
                }
                "mouse" => {
                    let b = match arg_l.as_str() {
                        "left" => KeyCode::BTN_LEFT,
                        "right" => KeyCode::BTN_RIGHT,
                        "middle" => KeyCode::BTN_MIDDLE,
                        "back" | "side" => KeyCode::BTN_SIDE,
                        "forward" | "extra" => KeyCode::BTN_EXTRA,
                        _ => bail!("unknown mouse button '{arg}'"),
                    };
                    return Ok(Action::Mouse(b));
                }
                "scroll" => {
                    let (horizontal, amount) = match arg_l.as_str() {
                        "up" => (false, 1),
                        "down" => (false, -1),
                        "right" => (true, 1),
                        "left" => (true, -1),
                        _ => bail!("unknown scroll direction '{arg}'"),
                    };
                    return Ok(Action::Scroll { horizontal, amount });
                }
                "pen" => {
                    let b = match arg_l.as_str() {
                        "stylus" | "1" => KeyCode::BTN_STYLUS,
                        "stylus2" | "2" => KeyCode::BTN_STYLUS2,
                        _ => bail!("unknown pen button '{arg}'"),
                    };
                    return Ok(Action::PenButton(b));
                }
                _ => bail!("unknown action type '{kind}'"),
            }
        }
        let keys = s
            .split('+')
            .map(|k| parse_key(k.trim()))
            .collect::<Result<Vec<_>>>()?;
        Ok(Action::Keys(keys))
    }
}

pub fn parse_key(name: &str) -> Result<KeyCode> {
    let lower = name.to_ascii_lowercase();
    let alias = match lower.as_str() {
        "ctrl" | "control" | "lctrl" => Some(KeyCode::KEY_LEFTCTRL),
        "rctrl" => Some(KeyCode::KEY_RIGHTCTRL),
        "shift" | "lshift" => Some(KeyCode::KEY_LEFTSHIFT),
        "rshift" => Some(KeyCode::KEY_RIGHTSHIFT),
        "alt" | "lalt" => Some(KeyCode::KEY_LEFTALT),
        "altgr" | "ralt" => Some(KeyCode::KEY_RIGHTALT),
        "super" | "meta" | "win" | "cmd" => Some(KeyCode::KEY_LEFTMETA),
        "esc" => Some(KeyCode::KEY_ESC),
        "return" => Some(KeyCode::KEY_ENTER),
        "del" => Some(KeyCode::KEY_DELETE),
        "ins" => Some(KeyCode::KEY_INSERT),
        "pgup" => Some(KeyCode::KEY_PAGEUP),
        "pgdn" => Some(KeyCode::KEY_PAGEDOWN),
        "[" | "bracketleft" => Some(KeyCode::KEY_LEFTBRACE),
        "]" | "bracketright" => Some(KeyCode::KEY_RIGHTBRACE),
        "-" => Some(KeyCode::KEY_MINUS),
        "=" => Some(KeyCode::KEY_EQUAL),
        ";" => Some(KeyCode::KEY_SEMICOLON),
        "'" => Some(KeyCode::KEY_APOSTROPHE),
        "," => Some(KeyCode::KEY_COMMA),
        "." => Some(KeyCode::KEY_DOT),
        "/" => Some(KeyCode::KEY_SLASH),
        "\\" => Some(KeyCode::KEY_BACKSLASH),
        "`" => Some(KeyCode::KEY_GRAVE),
        _ => None,
    };
    if let Some(k) = alias {
        return Ok(k);
    }
    let upper = name.to_ascii_uppercase();
    let full = if upper.starts_with("KEY_") || upper.starts_with("BTN_") {
        upper
    } else {
        format!("KEY_{upper}")
    };
    KeyCode::from_str(&full).map_err(|_| anyhow!("unknown key '{name}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos() {
        assert_eq!(
            "Ctrl+Shift+Z".parse::<Action>().unwrap(),
            Action::Keys(vec![KeyCode::KEY_LEFTCTRL, KeyCode::KEY_LEFTSHIFT, KeyCode::KEY_Z])
        );
        assert_eq!("[".parse::<Action>().unwrap(), Action::Keys(vec![KeyCode::KEY_LEFTBRACE]));
        assert_eq!("f5".parse::<Action>().unwrap(), Action::Keys(vec![KeyCode::KEY_F5]));
        assert_eq!("1".parse::<Action>().unwrap(), Action::Keys(vec![KeyCode::KEY_1]));
        assert_eq!("KEY_VOLUMEUP".parse::<Action>().unwrap(), Action::Keys(vec![KeyCode::KEY_VOLUMEUP]));
    }

    #[test]
    fn others() {
        assert_eq!("none".parse::<Action>().unwrap(), Action::None);
        assert_eq!("".parse::<Action>().unwrap(), Action::None);
        assert_eq!("mouse:right".parse::<Action>().unwrap(), Action::Mouse(KeyCode::BTN_RIGHT));
        assert_eq!(
            "scroll:down".parse::<Action>().unwrap(),
            Action::Scroll { horizontal: false, amount: -1 }
        );
        assert_eq!("pen:stylus2".parse::<Action>().unwrap(), Action::PenButton(KeyCode::BTN_STYLUS2));
        assert_eq!(
            "exec: notify-send hi".parse::<Action>().unwrap(),
            Action::Exec("notify-send hi".into())
        );
    }

    #[test]
    fn profiles() {
        assert_eq!("profile:next".parse::<Action>().unwrap(), Action::Profile(ProfileSwitch::Next));
        assert_eq!("profile:Prev".parse::<Action>().unwrap(), Action::Profile(ProfileSwitch::Previous));
        assert_eq!(
            "profile: Blender Sculpt".parse::<Action>().unwrap(),
            Action::Profile(ProfileSwitch::Named("Blender Sculpt".into()))
        );
        assert!("profile:".parse::<Action>().is_err());
    }

    #[test]
    fn errors() {
        assert!("ctrl+nosuchkey".parse::<Action>().is_err());
        assert!("mouse:sideways".parse::<Action>().is_err());
        assert!("bogus:x".parse::<Action>().is_err());
        assert!("exec:".parse::<Action>().is_err());
    }
}
