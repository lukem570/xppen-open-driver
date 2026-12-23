# xppen-open-driver

Open-source Linux driver for the **XP-Pen Artist 13.3 Pro V2**, with a settings
app for the express keys, dial and pen buttons. For Wayland and X11.

> Early version, still being tested on a real tablet.

![Settings app](docs/main.png)

- Pen pressure and tilt
- Bind any control to a shortcut, mouse button, scroll or command
- Profiles you can switch from the tablet, such as drawing and Blender sculpting

![Changing a key](docs/edit.png)

## Install

Needs Rust and systemd. Uninstall XP-Pen's own driver first.

```sh
git clone https://github.com/lukem570/xppen-open-driver.git
cd xppen-open-driver
./install.sh
```

Then open **XP-Pen Tablet Settings** from your app menu. On KDE Plasma the pen
is mapped to the tablet's screen automatically. On other desktops, choose the
screen in the drawing tablet settings.

Run `./install.sh` again to update, or `./install.sh --uninstall` to remove it.

## More

- Bindings are saved in `~/.config/xppen-driver/config.toml`. See
  [config.example.toml](config.example.toml) for the format.
- Logs: `journalctl --user -u xppen-driver`
- Other XP-Pen models are untested. Stop the service, then try
  `xppen-driver --pid <hex product id> dump`.
- The tablet protocol is described in [src/protocol.rs](src/protocol.rs).

Not affiliated with XP-Pen.
