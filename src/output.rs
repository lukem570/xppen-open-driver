//! Turns parsed tablet reports into Linux input events through uinput.
//!
//! Two virtual devices are created:
//!  * a pen tablet (absolute X/Y, pressure, tilt, pen buttons) that the
//!    compositor treats like any other drawing tablet, so screen mapping,
//!    pressure curves and pen-button remaps in KDE/GNOME settings still work;
//!  * a keyboard + mouse used to perform express-key and dial bindings.

use std::process::{Command, Stdio};

use anyhow::{Context, Result};
use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode,
    PropType, RelativeAxisCode, UinputAbsSetup,
};
use log::{debug, warn};

use crate::action::{Action, ProfileSwitch};
use crate::config::{Config, Profile, Rotation};
use crate::protocol::{PadReport, PenReport, Report, TabletParams, MAX_BUTTONS, PRODUCT_ID, VENDOR_ID};

/// Tilt is reported in degrees; evdev wants units per radian.
const TILT_RES: i32 = 57;
const TILT_RANGE: i32 = 64;

#[derive(Default)]
struct PenState {
    in_range: bool,
    eraser: bool,
    touching: bool,
    held1: Option<Action>,
    held2: Option<Action>,
}

pub struct Output {
    pen: VirtualDevice,
    keys: VirtualDevice,
    params: TabletParams,
    pen_state: PenState,
    pad_prev: u64,
    pad_held: Vec<Option<Action>>,
    profile_request: Option<ProfileSwitch>,
}

fn ev(kind: EventType, code: u16, value: i32) -> InputEvent {
    InputEvent::new(kind.0, code, value)
}

fn key_ev(code: KeyCode, down: bool) -> InputEvent {
    ev(EventType::KEY, code.0, down as i32)
}

impl Output {
    pub fn new(params: TabletParams, rotation: Rotation, name: &str) -> Result<Self> {
        let (max_x, max_y) = match rotation {
            Rotation::R90 | Rotation::R270 => (params.max_y, params.max_x),
            _ => (params.max_x, params.max_y),
        };
        let res = params.units_per_mm();
        let id = InputId::new(BusType::BUS_USB, VENDOR_ID, PRODUCT_ID, 1);

        let mut pen_keys = AttributeSet::<KeyCode>::new();
        for k in [
            KeyCode::BTN_TOOL_PEN,
            KeyCode::BTN_TOOL_RUBBER,
            KeyCode::BTN_TOUCH,
            KeyCode::BTN_STYLUS,
            KeyCode::BTN_STYLUS2,
        ] {
            pen_keys.insert(k);
        }
        let mut props = AttributeSet::<PropType>::new();
        props.insert(PropType::DIRECT); // pen display, not an opaque tablet
        let axis = |code, max: i32, res: i32| UinputAbsSetup::new(code, AbsInfo::new(0, 0, max, 0, 0, res));
        let tilt = |code| {
            UinputAbsSetup::new(code, AbsInfo::new(0, -TILT_RANGE, TILT_RANGE, 0, 0, TILT_RES))
        };
        let pen_name = format!("{name} Pen");
        let pen = VirtualDevice::builder()?
            .name(&pen_name)
            .input_id(id.clone())
            .with_keys(&pen_keys)?
            .with_properties(&props)?
            .with_absolute_axis(&axis(AbsoluteAxisCode::ABS_X, max_x as i32, res))?
            .with_absolute_axis(&axis(AbsoluteAxisCode::ABS_Y, max_y as i32, res))?
            .with_absolute_axis(&axis(AbsoluteAxisCode::ABS_PRESSURE, params.max_pressure as i32, 0))?
            .with_absolute_axis(&tilt(AbsoluteAxisCode::ABS_TILT_X))?
            .with_absolute_axis(&tilt(AbsoluteAxisCode::ABS_TILT_Y))?
            .build()
            .context("creating uinput pen device (is /dev/uinput writable?)")?;

        let mut kb_keys = AttributeSet::<KeyCode>::new();
        for code in 1..=248u16 {
            kb_keys.insert(KeyCode::new(code));
        }
        for k in [
            KeyCode::BTN_LEFT,
            KeyCode::BTN_RIGHT,
            KeyCode::BTN_MIDDLE,
            KeyCode::BTN_SIDE,
            KeyCode::BTN_EXTRA,
        ] {
            kb_keys.insert(k);
        }
        let mut rel = AttributeSet::<RelativeAxisCode>::new();
        for r in [
            RelativeAxisCode::REL_X,
            RelativeAxisCode::REL_Y,
            RelativeAxisCode::REL_WHEEL,
            RelativeAxisCode::REL_HWHEEL,
            RelativeAxisCode::REL_WHEEL_HI_RES,
            RelativeAxisCode::REL_HWHEEL_HI_RES,
        ] {
            rel.insert(r);
        }
        let keys_name = format!("{name} Buttons");
        let keys = VirtualDevice::builder()?
            .name(&keys_name)
            .input_id(id)
            .with_keys(&kb_keys)?
            .with_relative_axes(&rel)?
            .build()
            .context("creating uinput keyboard device")?;

        Ok(Self {
            pen,
            keys,
            params,
            pen_state: PenState::default(),
            pad_prev: 0,
            pad_held: vec![None; MAX_BUTTONS],
            profile_request: None,
        })
    }

    /// Event node of the pen device, such as `event22`.
    pub fn pen_event(&mut self) -> Option<String> {
        self.pen
            .enumerate_dev_nodes_blocking()
            .ok()?
            .flatten()
            .filter_map(|p| p.file_name()?.to_str().map(str::to_string))
            .find(|n| n.starts_with("event"))
    }

    /// Process one report using the bindings of `profile`.
    pub fn handle(&mut self, report: &Report, cfg: &Config, profile: &Profile) -> Result<()> {
        match report {
            Report::Pen(p) => self.pen(p, cfg, profile),
            Report::PenOut => self.pen_out(),
            Report::Pad(p) => self.pad(p, profile),
            Report::PenId(id) => {
                debug!("pen id {id:#x}");
                Ok(())
            }
            Report::Unknown => Ok(()),
        }
    }

    fn transform(&self, x: u32, y: u32, rot: Rotation) -> (i32, i32) {
        let (mx, my) = (self.params.max_x, self.params.max_y);
        let (x, y) = (x.min(mx), y.min(my));
        let (nx, ny) = match rot {
            Rotation::R0 => (x, y),
            Rotation::R90 => (my - y, x),
            Rotation::R180 => (mx - x, my - y),
            Rotation::R270 => (y, mx - x),
        };
        (nx as i32, ny as i32)
    }

    fn pen(&mut self, p: &PenReport, cfg: &Config, prof: &Profile) -> Result<()> {
        let mut evs = Vec::with_capacity(12);
        let tool = |eraser: bool| if eraser { KeyCode::BTN_TOOL_RUBBER } else { KeyCode::BTN_TOOL_PEN };

        if self.pen_state.in_range && self.pen_state.eraser != p.eraser {
            // Tool flipped while hovering: leave with the old one first.
            self.pen_out()?;
        }
        if !self.pen_state.in_range {
            evs.push(key_ev(tool(p.eraser), true));
            self.pen_state.in_range = true;
            self.pen_state.eraser = p.eraser;
        }

        let (x, y) = self.transform(p.x, p.y, cfg.rotation);
        let pressure = p.pressure.min(self.params.max_pressure) as i32;
        let (tx, ty) = rotate_tilt(p.tilt_x as i32, p.tilt_y as i32, cfg.rotation);
        evs.push(ev(EventType::ABSOLUTE, AbsoluteAxisCode::ABS_X.0, x));
        evs.push(ev(EventType::ABSOLUTE, AbsoluteAxisCode::ABS_Y.0, y));
        evs.push(ev(EventType::ABSOLUTE, AbsoluteAxisCode::ABS_PRESSURE.0, if p.tip { pressure } else { 0 }));
        evs.push(ev(EventType::ABSOLUTE, AbsoluteAxisCode::ABS_TILT_X.0, tx.clamp(-TILT_RANGE, TILT_RANGE)));
        evs.push(ev(EventType::ABSOLUTE, AbsoluteAxisCode::ABS_TILT_Y.0, ty.clamp(-TILT_RANGE, TILT_RANGE)));

        let threshold = (cfg.tip_threshold * self.params.max_pressure as f32) as i32;
        let touching = p.tip && pressure >= threshold.max(1);
        if touching != self.pen_state.touching {
            evs.push(key_ev(KeyCode::BTN_TOUCH, touching));
            self.pen_state.touching = touching;
        }

        // Pen-device buttons have to go out in the same frame as the motion.
        let mut deferred = Vec::new();
        for (pressed, slot, action) in [
            (p.button1, 1, &prof.pen_button1),
            (p.button2, 2, &prof.pen_button2),
        ] {
            let held = if slot == 1 { &mut self.pen_state.held1 } else { &mut self.pen_state.held2 };
            match (pressed, held.is_some()) {
                (true, false) => {
                    *held = Some(action.clone());
                    deferred.push((action.clone(), true));
                }
                (false, true) => deferred.push((held.take().unwrap(), false)),
                _ => {}
            }
        }
        for (action, down) in &deferred {
            if let Action::PenButton(b) = action {
                evs.push(key_ev(*b, *down));
            }
        }
        self.pen.emit(&evs)?;
        for (action, down) in deferred {
            if !matches!(action, Action::PenButton(_)) {
                self.run(&action, down)?;
            }
        }
        Ok(())
    }

    fn pen_out(&mut self) -> Result<()> {
        if !self.pen_state.in_range {
            return Ok(());
        }
        let mut evs = Vec::new();
        let mut others = Vec::new();
        for held in [self.pen_state.held1.take(), self.pen_state.held2.take()].into_iter().flatten() {
            match held {
                Action::PenButton(b) => evs.push(key_ev(b, false)),
                a => others.push(a),
            }
        }
        if self.pen_state.touching {
            evs.push(key_ev(KeyCode::BTN_TOUCH, false));
        }
        evs.push(ev(EventType::ABSOLUTE, AbsoluteAxisCode::ABS_PRESSURE.0, 0));
        let tool = if self.pen_state.eraser { KeyCode::BTN_TOOL_RUBBER } else { KeyCode::BTN_TOOL_PEN };
        evs.push(key_ev(tool, false));
        self.pen.emit(&evs)?;
        self.pen_state = PenState::default();
        for a in others {
            self.run(&a, false)?;
        }
        Ok(())
    }

    fn pad(&mut self, p: &PadReport, cfg: &Profile) -> Result<()> {
        let changed = p.buttons ^ self.pad_prev;
        for i in 0..MAX_BUTTONS {
            if changed & (1 << i) == 0 {
                continue;
            }
            if p.buttons & (1 << i) != 0 {
                debug!("button {} down", i + 1);
                let a = cfg.buttons[i].clone();
                self.run(&a, true)?;
                self.pad_held[i] = Some(a);
            } else {
                debug!("button {} up", i + 1);
                if let Some(a) = self.pad_held[i].take() {
                    self.run(&a, false)?;
                }
            }
        }
        self.pad_prev = p.buttons;

        for (step, cw, ccw) in [
            (p.dial, &cfg.dial_cw, &cfg.dial_ccw),
            (p.dial2, &cfg.dial2_cw, &cfg.dial2_ccw),
        ] {
            let a = match step {
                1 => cw,
                -1 => ccw,
                _ => continue,
            };
            debug!("dial {}", if step > 0 { "cw" } else { "ccw" });
            self.run(a, true)?;
            self.run(a, false)?;
        }
        Ok(())
    }

    fn run(&mut self, action: &Action, down: bool) -> Result<()> {
        match action {
            Action::None => {}
            Action::Keys(keys) => {
                let evs: Vec<_> = if down {
                    keys.iter().map(|k| key_ev(*k, true)).collect()
                } else {
                    keys.iter().rev().map(|k| key_ev(*k, false)).collect()
                };
                self.keys.emit(&evs)?;
            }
            Action::Mouse(b) => self.keys.emit(&[key_ev(*b, down)])?,
            Action::Scroll { horizontal, amount } => {
                if down {
                    let (lo, hi) = if *horizontal {
                        (RelativeAxisCode::REL_HWHEEL, RelativeAxisCode::REL_HWHEEL_HI_RES)
                    } else {
                        (RelativeAxisCode::REL_WHEEL, RelativeAxisCode::REL_WHEEL_HI_RES)
                    };
                    self.keys.emit(&[
                        ev(EventType::RELATIVE, lo.0, *amount),
                        ev(EventType::RELATIVE, hi.0, amount * 120),
                    ])?;
                }
            }
            Action::PenButton(b) => self.pen.emit(&[key_ev(*b, down)])?,
            Action::Exec(cmd) => {
                if down {
                    spawn(cmd);
                }
            }
            Action::Profile(req) => {
                if down {
                    self.profile_request = Some(req.clone());
                }
            }
        }
        Ok(())
    }

    /// A profile switch triggered by a binding since the last call.
    pub fn take_profile_request(&mut self) -> Option<ProfileSwitch> {
        self.profile_request.take()
    }

    /// Let go of everything currently held (used on disconnect / shutdown).
    pub fn release_all(&mut self) {
        let _ = self.pen_out();
        for i in 0..MAX_BUTTONS {
            if let Some(a) = self.pad_held[i].take() {
                let _ = self.run(&a, false);
            }
        }
        self.pad_prev = 0;
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.release_all();
    }
}

fn rotate_tilt(x: i32, y: i32, rot: Rotation) -> (i32, i32) {
    match rot {
        Rotation::R0 => (x, y),
        Rotation::R90 => (-y, x),
        Rotation::R180 => (-x, -y),
        Rotation::R270 => (y, -x),
    }
}

pub fn spawn(cmd: &str) {
    match Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            // Reap it so it doesn't linger as a zombie.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => warn!("exec '{cmd}': {e}"),
    }
}
