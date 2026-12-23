//! Ties the pen to the tablet's own screen.
//!
//! A pen display is a tablet and a monitor on separate cables, and nothing
//! tells the desktop they belong together. The monitor whose size matches the
//! pen's active area is the tablet's. KDE Plasma is told over D-Bus; other
//! desktops have to be set up in their own tablet settings.

use std::process::Command;
use std::time::Duration;

use log::{info, warn};

use crate::protocol::TabletParams;

/// How far, in mm, the monitor's reported size may be from the active area.
const TOLERANCE_MM: f64 = 4.0;

/// Physical size in mm from an EDID's preferred video mode.
fn edid_size_mm(edid: &[u8]) -> Option<(u32, u32)> {
    let d = edid.get(54..72)?;
    let high = d[14] as u32;
    let size = (d[12] as u32 | (high & 0xf0) << 4, d[13] as u32 | (high & 0x0f) << 8);
    // A zero pixel clock means this isn't a video mode.
    (d[..2] != [0, 0] && size.0 > 0 && size.1 > 0).then_some(size)
}

/// `card1-HDMI-A-2` -> `HDMI-A-2`
fn connector_name(dir: &str) -> Option<&str> {
    dir.strip_prefix("card")?.split_once('-').map(|(_, name)| name)
}

/// The only monitor that matches the active area, if there is exactly one.
fn best_match(monitors: &[(String, (u32, u32))], area: (f64, f64)) -> Option<&str> {
    let near = |size: (u32, u32)| {
        (size.0 as f64 - area.0).abs() <= TOLERANCE_MM && (size.1 as f64 - area.1).abs() <= TOLERANCE_MM
    };
    let mut hits = monitors.iter().filter(|(_, size)| near(*size));
    let first = hits.next()?;
    hits.next().is_none().then_some(first.0.as_str())
}

/// Connector name of the tablet's screen, such as `HDMI-A-2`.
pub fn find_screen(params: &TabletParams) -> Option<String> {
    let mut monitors = Vec::new();
    for entry in std::fs::read_dir("/sys/class/drm").ok()?.flatten() {
        let dir = entry.file_name();
        let Some(name) = dir.to_str().and_then(connector_name) else { continue };
        if let Some(size) = std::fs::read(entry.path().join("edid")).ok().and_then(|e| edid_size_mm(&e)) {
            monitors.push((name.to_string(), size));
        }
    }
    let mm = |units: u32| units as f64 / params.units_per_mm() as f64;
    best_match(&monitors, (mm(params.max_x), mm(params.max_y))).map(str::to_string)
}

fn busctl(verb: &str, event: &str, extra: &[&str]) -> Option<String> {
    let out = Command::new("busctl")
        .args(["--user", "--timeout=2", verb, "org.kde.KWin", &format!("/org/kde/KWin/InputDevice/{event}")])
        .args(["org.kde.KWin.InputDevice", "outputName"])
        .args(extra)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Map the pen (`event`, such as `event22`) to the tablet's screen in KDE, in
/// the background. A screen already chosen in System Settings is kept.
pub fn map_pen_to_screen(event: String, params: TabletParams) {
    std::thread::spawn(move || {
        // KWin needs a moment to notice the new device, and the tablet's
        // screen can take a few seconds to wake up.
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            let Some(current) = busctl("get-property", &event, &[]) else { continue };
            if current != "s \"\"" {
                info!("pen is mapped to the screen chosen in KDE ({})", current.trim_start_matches("s "));
                return;
            }
            let Some(screen) = find_screen(&params) else { continue };
            if busctl("set-property", &event, &["s", &screen]).is_some() {
                info!("mapped the pen to the tablet's screen, {screen}");
                return;
            }
        }
        warn!("couldn't map the pen to the tablet's screen; choose it in your desktop's drawing tablet settings");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_from_edid() {
        let mut e = vec![0u8; 128];
        e[54] = 1; // pixel clock
        (e[66], e[67], e[68]) = (0x26, 0xa5, 0x10); // 294 x 165
        assert_eq!(edid_size_mm(&e), Some((294, 165)));
        e[54] = 0;
        assert_eq!(edid_size_mm(&e), None);
        assert_eq!(edid_size_mm(&[]), None);
    }

    #[test]
    fn connectors() {
        assert_eq!(connector_name("card1-HDMI-A-2"), Some("HDMI-A-2"));
        assert_eq!(connector_name("card1"), None);
        assert_eq!(connector_name("renderD128"), None);
    }

    #[test]
    fn picks_only_a_clear_match() {
        let m = |n: &str, w, h| (n.to_string(), (w, h));
        let area = (293.8, 165.2);
        let mut all = vec![m("DP-1", 477, 268), m("DP-2", 598, 336), m("HDMI-A-2", 294, 165)];
        assert_eq!(best_match(&all, area), Some("HDMI-A-2"));
        all.push(m("eDP-1", 294, 166));
        assert_eq!(best_match(&all, area), None);
        assert_eq!(best_match(&all[..2], area), None);
    }
}
