//! Wire protocol of XP-Pen (UC-Logic based) tablets in "raw" mode.
//!
//! Layout recovered by reverse engineering XP-Pen's Linux driver 4.0.21
//! (`CUSBTablet::InitTablet`, `CParseTabletData::ParseData`).
//!
//! The kernel's `hid-uclogic` doesn't know the Artist 13.3 Pro V2, so
//! `hid-generic` handles it in a fallback mode where the keys send fixed
//! shortcuts. Writing [`START_RAW_MODE`] to the interrupt OUT endpoint
//! (interface 2) switches it to raw mode. String descriptor 100 then gives the
//! maximum X, Y and pressure and the resolution. It stays in raw mode until it
//! is unplugged.
//!
//! Raw reports have report ID `0x02`. Byte 1 is the kind of report:
//!
//! * `0xF0`: express keys and dial. Bytes 2-6 are one bit per key. Byte 7 is
//!   the dial: `01` is clockwise, `02`/`FF` is counter-clockwise.
//! * `(b1 & 0x30) == 0x20`: pen. The low nibble of byte 1 is tip, barrel 1,
//!   barrel 2 and eraser. X is `b2 b3 b10` and Y is `b4 b5 b11`,
//!   little-endian. Pressure is `b6`, `b7 & 0x1f` and `b13 & 7`. Tilt X and Y
//!   are `b8` and `b9`, signed.
//! * `0xC0`: the pen left proximity. `0xF6`: pen identification.

/// XP-Pen / Hanvon Ugee USB vendor id.
pub const VENDOR_ID: u16 = 0x28bd;
/// Artist 13.3 Pro V2.
pub const PRODUCT_ID: u16 = 0x096e;

/// Switches the tablet from its fallback "keyboard + mouse" mode to raw
/// reports. The third byte is the mode; XP-Pen's device table has 4 for the
/// Artist 13.3 Pro V2.
pub const START_RAW_MODE: [u8; 10] = [0x02, 0xb0, 0x04, 0, 0, 0, 0, 0, 0, 0];

/// Whether a report is the tablet's answer to [`START_RAW_MODE`].
pub fn is_start_reply(r: &[u8]) -> bool {
    r.len() >= 2 && r[0] == 0x02 && r[1] == 0xb0
}

/// USB string descriptor that holds the tablet parameters.
pub const MAGIC_STRING_INDEX: u8 = 100;

/// Resolution the official driver assumes when the tablet reports 0 (lines per inch).
const DEFAULT_RESOLUTION: u32 = 5080;

/// Number of express-key bits a pad report can carry.
pub const MAX_BUTTONS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabletParams {
    pub max_x: u32,
    pub max_y: u32,
    pub max_pressure: u32,
    /// Lines per inch.
    pub resolution: u32,
}

impl TabletParams {
    /// Parse the body (without the 2-byte `bLength, bDescriptorType` header)
    /// of string descriptor [`MAGIC_STRING_INDEX`].
    pub fn parse(body: &[u8]) -> Option<Self> {
        if body.len() < 8 {
            return None;
        }
        let b = |i: usize| body.get(i).copied().unwrap_or(0) as u32;
        let resolution = match b(8) | b(9) << 8 {
            0 => DEFAULT_RESOLUTION,
            r => r,
        };
        Some(Self {
            max_x: b(0) | b(1) << 8 | b(10) << 16,
            max_y: b(2) | b(3) << 8 | b(11) << 16,
            max_pressure: b(6) | b(7) << 8,
            resolution,
        })
    }

    /// Resolution in units per millimetre, as evdev expects for ABS_X/ABS_Y.
    pub fn units_per_mm(&self) -> i32 {
        ((self.resolution as f64) / 25.4).round() as i32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PenReport {
    pub x: u32,
    pub y: u32,
    pub pressure: u32,
    pub tilt_x: i8,
    pub tilt_y: i8,
    pub tip: bool,
    /// Lower barrel button.
    pub button1: bool,
    /// Upper barrel button.
    pub button2: bool,
    pub eraser: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PadReport {
    /// Bit `n` set = express key `n + 1` held.
    pub buttons: u64,
    /// +1 one detent clockwise, -1 counter-clockwise, 0 none.
    pub dial: i8,
    /// Second dial on models that have one.
    pub dial2: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    Pen(PenReport),
    /// Pen left proximity.
    PenOut,
    Pad(PadReport),
    /// Identifies which pen model is in use.
    PenId(u16),
    Unknown,
}

pub fn parse_report(r: &[u8]) -> Report {
    if r.len() < 2 {
        return Report::Unknown;
    }

    // Alternate key report: 32 key bits in bytes 1..5.
    if r[0] == 0x06 {
        let mut buttons = 0u64;
        for (i, byte) in r.iter().skip(1).take(4).enumerate() {
            buttons |= (*byte as u64) << (i * 8);
        }
        return Report::Pad(PadReport { buttons, ..Default::default() });
    }

    if r.len() < 8 {
        return Report::Unknown;
    }

    match r[1] {
        0xf6 => Report::PenId(((r[2] as u16 & 0xf0) | (r[3] as u16) << 8) >> 4),
        0xf0 => {
            let mut buttons = 0u64;
            for (i, byte) in r[2..7].iter().enumerate() {
                buttons |= (*byte as u64) << (i * 8);
            }
            let (dial, dial2) = match r[7] {
                0x01 => (1, 0),
                0x02 | 0xff => (-1, 0),
                0x10 | 0x04 => (0, 1),
                0x20 | 0x08 => (0, -1),
                _ => (0, 0),
            };
            Report::Pad(PadReport { buttons, dial, dial2 })
        }
        0xc0 => Report::PenOut,
        s if s & 0x30 == 0x20 => Report::Pen(parse_pen(r)),
        _ => Report::Unknown,
    }
}

fn parse_pen(r: &[u8]) -> PenReport {
    let b = |i: usize| r.get(i).copied().unwrap_or(0) as u32;
    let status = r[1];
    let (x, y) = if r.len() >= 12 {
        (b(2) | b(3) << 8 | b(10) << 16, b(4) | b(5) << 8 | b(11) << 16)
    } else {
        (b(2) | b(3) << 8, b(4) | b(5) << 8)
    };
    // The top three bits of byte 7 can carry a pen-type id; byte 13 extends
    // pressure on 16K-level pens.
    let pressure = if r.len() >= 14 {
        b(6) | (b(7) & 0x1f) << 8 | (b(13) & 0x07) << 13
    } else {
        b(6) | (b(7) & 0x1f) << 8
    };
    PenReport {
        x,
        y,
        pressure,
        tilt_x: b(8) as u8 as i8,
        tilt_y: b(9) as u8 as i8,
        tip: status & 0x01 != 0,
        button1: status & 0x02 != 0,
        button2: status & 0x04 != 0,
        eraser: status & 0x08 != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params() {
        // max_x 0x6a40 (27200), max_y 0x3c00 (15360), pressure 8191, res 5080
        let body = [0x40, 0x6a, 0x00, 0x3c, 0x00, 0x00, 0xff, 0x1f, 0xd8, 0x13, 0x00, 0x00];
        let p = TabletParams::parse(&body).unwrap();
        assert_eq!(p, TabletParams { max_x: 27200, max_y: 15360, max_pressure: 8191, resolution: 5080 });
        assert_eq!(p.units_per_mm(), 200);
    }

    #[test]
    fn params_default_resolution_and_high_bytes() {
        let body = [0x00, 0x00, 0x00, 0x00, 0, 0, 0xff, 0x3f, 0, 0, 0x01, 0x02];
        let p = TabletParams::parse(&body).unwrap();
        assert_eq!(p.max_x, 0x010000);
        assert_eq!(p.max_y, 0x020000);
        assert_eq!(p.resolution, 5080);
        assert!(TabletParams::parse(&[0; 4]).is_none());
    }

    #[test]
    fn pen_touching_with_button() {
        let r = [0x02, 0xa3, 0x34, 0x12, 0x78, 0x56, 0x00, 0x10, 0xfb, 0x05, 0x00, 0x00];
        let Report::Pen(p) = parse_report(&r) else { panic!() };
        assert_eq!((p.x, p.y, p.pressure), (0x1234, 0x5678, 0x1000));
        assert_eq!((p.tilt_x, p.tilt_y), (-5, 5));
        assert!(p.tip && p.button1 && !p.button2 && !p.eraser);
    }

    #[test]
    fn pen_hover_and_out() {
        let r = [0x02, 0xa0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0];
        let Report::Pen(p) = parse_report(&r) else { panic!() };
        assert!(!p.tip);
        assert_eq!(parse_report(&[0x02, 0xc0, 0, 0, 0, 0, 0, 0, 0, 0]), Report::PenOut);
    }

    #[test]
    fn pad_keys_and_dial() {
        let r = [0x02, 0xf0, 0b0000_0101, 0x01, 0, 0, 0, 0x00, 0, 0, 0, 0];
        assert_eq!(parse_report(&r), Report::Pad(PadReport { buttons: 0x105, dial: 0, dial2: 0 }));
        let cw = [0x02, 0xf0, 0, 0, 0, 0, 0, 0x01, 0, 0, 0, 0];
        let ccw = [0x02, 0xf0, 0, 0, 0, 0, 0, 0xff, 0, 0, 0, 0];
        assert!(matches!(parse_report(&cw), Report::Pad(PadReport { dial: 1, .. })));
        assert!(matches!(parse_report(&ccw), Report::Pad(PadReport { dial: -1, .. })));
    }

    #[test]
    fn alt_key_report() {
        assert_eq!(
            parse_report(&[0x06, 0x80, 0x00, 0x01, 0x00]),
            Report::Pad(PadReport { buttons: 0x01_0080, dial: 0, dial2: 0 })
        );
    }

    #[test]
    fn start_reply_is_not_input() {
        let r = [0x02, 0xb0, 0x04, 0x01, 0, 0, 0, 0, 0, 0];
        assert!(is_start_reply(&r));
        assert!(!is_start_reply(&[0x02, 0xf0, 0, 0]));
        assert_eq!(parse_report(&r), Report::Unknown);
    }

    #[test]
    fn junk() {
        assert_eq!(parse_report(&[]), Report::Unknown);
        assert_eq!(parse_report(&[0x02, 0xf0, 0]), Report::Unknown);
        assert_eq!(parse_report(&[0x02, 0x00, 0, 0, 0, 0, 0, 0]), Report::Unknown);
    }
}
