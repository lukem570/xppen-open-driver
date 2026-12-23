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
./install.sh
```

This needs Rust and systemd. It builds the driver and settings app, installs
them to `~/.local/bin`, adds the settings app to your app menu, and starts the
driver now and at every login. It uses sudo only to install the udev rule that
gives you access to the tablet without root. Run it again to update.

`./install.sh --no-start` installs without starting the driver.
`./install.sh --uninstall` removes everything except your bindings.

If XP-Pen's official driver is installed, uninstall it, or at least stop
`PenTablet`, because both drivers can't own the tablet at once. Its udev rule
`/lib/udev/rules.d/10-xp-pen.rules` makes `/dev/uinput` world-writable;
remove it.

## Settings app

`xppen-config` shows an outline of the tablet and pen. What each control does
is written beside it, joined by a line.

* **Change a control:** click its label, or the control itself. A panel opens on
  the left where you choose what it does: a keyboard shortcut (click the box
  and press it, type it, or pick a common one), a mouse click, scrolling, a pen
  button, switching profile, or a shell command. Esc or the X closes the panel.
* **Profiles** are named sets of bindings, chosen from the list at the top. The
  selected profile is the one the tablet uses, so choosing one switches the
  tablet too. The `...` button creates, duplicates, renames or deletes.
* **The Pen tab** has orientation and the pressure needed to touch. They apply
  to every profile.
* **Saving is automatic.** Changes go to `~/.config/xppen-driver/config.toml`
  and the running driver reloads it. Undo (Ctrl+Z) steps back. Comments in a
  hand-written file are not kept.
* **Driver status** is at the top right. Click it to start, stop or restart
  the driver, or to start it at login.

### Switching profiles from the tablet

Set any control to **Switch profile**, which saves as `profile:next`,
`profile:previous` or `profile:<name>`. Both built-in profiles put
"next profile" on key 8. A desktop notification shows the new profile's name,
and the settings app follows. A switch made only from the tablet lasts until
the driver restarts or the config file changes.

## Use

```sh
xppen-driver probe        # switch to raw mode and print the tablet's parameters
xppen-driver dump         # print raw and decoded reports; press keys to learn their numbers
xppen-driver init-config  # write ~/.config/xppen-driver/config.toml
xppen-driver              # run the driver (waits for the tablet, handles replugging)
```

The installed driver runs as a user service. To control it or see its logs:

```sh
systemctl --user stop xppen-driver       # also start, restart, status
journalctl --user -u xppen-driver -f
```

Stop the service before using `probe` or `dump`.

Use `RUST_LOG=debug xppen-driver` to log every button and dial event.

## Configuration

See [`config.example.toml`](config.example.toml). The driver reloads the file
automatically when you save it, except `rotation`, which needs a restart.

```toml
active_profile = "Drawing"

[pen]                    # shared by all profiles
rotation = 180           # left-handed

[[profile]]
name = "Drawing"
[profile.buttons]
1 = "ctrl+z"
2 = "space"              # held for as long as the key is held
3 = "mouse:right"
4 = "exec:spectacle -r"  # run a command
8 = "profile:next"       # cycle profiles
[profile.dial]
clockwise = "]"
counter_clockwise = "["
[profile.pen]
button1 = "pen:stylus"   # or any binding, e.g. "e"
button2 = "mouse:middle"

[[profile]]
name = "Blender Sculpt"
# ...
```

Config files from before profiles existed, with `[buttons]` at the top level,
still load as a single profile named "Default".

Map the pen to the tablet's own screen in **System Settings → Drawing
Tablet**. It shows up as *xppen-driver Pen*.

## Other XP-Pen models

Other UC-Logic based XP-Pen tablets probably work if you pass
`--pid <hex product id>`; use `lsusb` to find it. Run `probe` and `dump` first
to check.

## Limitations

* Profiles don't switch automatically when you change apps, because Wayland
  doesn't let a client see which window has focus. Switch them from the
  tablet or the settings app.
* After the driver exits, the tablet stays in raw mode until it's replugged,
  so its buttons do nothing until then.

## Development

`cargo test` also drives the settings window offscreen. Set `SHOTS=<folder>`
to save screenshots of it.

The settings app embeds Noto Sans, licensed under the SIL Open Font License
(`assets/NotoSans-OFL.txt`).
