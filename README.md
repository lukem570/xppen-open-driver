# xppen-driver

An open-source userspace driver for the **XP-Pen Artist 13.3 Pro V2**
(USB `28bd:096e`), written in Rust. It replaces XP-Pen's closed-source
`PenTablet` app: pressure and tilt for the pen, and bindings you can change
for the 8 express keys, the dial and the pen's barrel buttons. It works on
Wayland and X11.

## Why it's needed

The kernel's `hid-uclogic` driver doesn't know this model, so the tablet is
handled by `hid-generic` while still in its fallback mode. In that mode the
express keys send fixed keyboard shortcuts and the dial acts as a scroll wheel.
They can't be remapped as tablet buttons.

## How it works

The protocol was worked out from XP-Pen's Linux driver 4.0.21.

1. Open the device with libusb and detach `hid-generic` from its interfaces.
2. Read **USB string descriptor 100**. This switches the tablet into raw mode,
   and the reply carries its parameters: max X, max Y, max pressure and
   resolution.
3. Read the raw reports, which have report ID `0x02`. Byte 1 says what kind of
   report it is:
   * `0xF0`: express keys and dial. Bytes 2–6 are one bit per key. Byte 7 is
     the dial: `01` is clockwise, `02`/`FF` is counter-clockwise.
   * `(b1 & 0x30) == 0x20`: pen. The low nibble of byte 1 is tip, barrel 1,
     barrel 2 and eraser. X is `b2 b3 b10` and Y is `b4 b5 b11`, little-endian.
     Pressure is `b6`, `b7 & 0x1f` and `b13 & 7`. Tilt X and Y are `b8` and
     `b9`, signed.
   * `0xC0`: the pen left proximity. `0xF6`: pen identification.
4. Send the events out through two uinput devices:
   * **xppen-driver Pen** is a normal direct-input pen tablet. KDE and GNOME
     tablet settings (map to screen, pressure curve, pen button remaps) work
     on it as usual.
   * **xppen-driver Buttons** is a virtual keyboard and mouse that performs
     your bindings.

`src/protocol.rs` has the parser, with unit tests.

## Install

```sh
cargo install --path .     # installs xppen-driver and xppen-config
sudo cp udev/70-xppen-driver.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger
# then unplug and replug the tablet
```

If XP-Pen's official driver is installed, uninstall it, or at least stop
`PenTablet`, because both drivers can't own the tablet at once. Its udev rule
`/lib/udev/rules.d/10-xp-pen.rules` makes `/dev/uinput` world-writable;
remove it.

## Settings app

`xppen-config` is a settings window for the driver:

* Click an express key, a dial direction or a pen button, then pick what it
  does: a keyboard shortcut (press **Record** and type the combination, or
  pick a preset), a mouse button, scrolling, a native pen button, or a shell
  command.
* Pen orientation (left-handed) and tip threshold.
* Start, stop and restart the driver service, toggle start at login, or
  install the service with one click.

Saving writes `~/.config/xppen-driver/config.toml`. The running driver picks
up the change immediately, with no restart. Changing the rotation restarts
the driver automatically.

To add it to your app launcher:

```sh
cp packaging/xppen-config.desktop ~/.local/share/applications/
```

## Use

```sh
xppen-driver probe        # switch to raw mode and print the tablet's parameters
xppen-driver dump         # print raw and decoded reports; press keys to learn their numbers
xppen-driver init-config  # write ~/.config/xppen-driver/config.toml
xppen-driver              # run the driver (waits for the tablet, handles replugging)
```

To run it automatically at login:

```sh
mkdir -p ~/.config/systemd/user
cp systemd/xppen-driver.service ~/.config/systemd/user/
systemctl --user enable --now xppen-driver
journalctl --user -u xppen-driver -f     # logs
```

Use `RUST_LOG=debug xppen-driver` to log every button and dial event.

## Configuration

See [`config.example.toml`](config.example.toml). The driver reloads the file
automatically when you save it, except `rotation`, which needs a restart.

```toml
[buttons]
1 = "ctrl+z"
2 = "space"              # held for as long as the key is held
3 = "mouse:right"
4 = "exec:spectacle -r"  # run a command

[dial]
clockwise = "]"
counter_clockwise = "["

[pen]
button1 = "pen:stylus"   # or any binding, e.g. "e"
button2 = "mouse:middle"
rotation = 180           # left-handed
```

Map the pen to the tablet's own screen in **System Settings → Drawing
Tablet**. It shows up as *xppen-driver Pen*.

## Other XP-Pen models

Other UC-Logic based XP-Pen tablets probably work if you pass
`--pid <hex product id>`; use `lsusb` to find it. Run `probe` and `dump` first
to check.

## Limitations

* There are no per-application profiles, because Wayland doesn't let a client
  see which window has focus.
* After the driver exits, the tablet stays in raw mode until it's replugged,
  so its buttons do nothing until then.
