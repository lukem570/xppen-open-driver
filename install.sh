#!/usr/bin/env bash
# Install or remove xppen-driver for the current user.
set -euo pipefail

usage() {
    cat <<'USAGE'
Usage: ./install.sh [option]

Builds xppen-driver and its settings app, installs them for your user, and
starts the driver now and at every login. Run it again to update.

  --no-start    install without starting the driver or enabling it at login
  --uninstall   stop the driver and remove everything this script installed
                (your bindings in ~/.config/xppen-driver are kept)
  -h, --help    show this help

sudo is used only for the udev rule that lets you use the tablet without root.
USAGE
}

say() { printf '\n==> %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

start=1 uninstall=0
for arg in "$@"; do
    case $arg in
        --no-start) start=0 ;;
        --uninstall) uninstall=1 ;;
        -h | --help) usage; exit 0 ;;
        *) usage >&2; die "unknown option: $arg" ;;
    esac
done

[ "$(id -u)" -ne 0 ] || die "run this as your normal user, not with sudo. It asks for your password when needed."

cd "$(dirname "$(readlink -f "$0")")"

bin=$HOME/.local/bin
units=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user
apps=${XDG_DATA_HOME:-$HOME/.local/share}/applications
rule=/etc/udev/rules.d/70-xppen-driver.rules
service=xppen-driver.service

reload_udev() {
    sudo udevadm control --reload
    sudo udevadm trigger --action=change --subsystem-match=usb --attr-match=idVendor=28bd
    sudo udevadm trigger --action=change --subsystem-match=misc --sysname-match=uinput
    sudo udevadm settle --timeout=5 || true
}

if [ "$uninstall" = 1 ]; then
    say "Removing xppen-driver"
    systemctl --user disable --now "$service" 2>/dev/null || true
    rm -f "$bin/xppen-driver" "$bin/xppen-config" "$units/$service" "$apps/xppen-config.desktop"
    systemctl --user daemon-reload || true
    if [ -e "$rule" ]; then
        sudo rm -f "$rule"
        reload_udev
    fi
    say "Removed. Unplug and replug the tablet to get its built-in shortcuts back."
    echo "Your bindings are still in ${XDG_CONFIG_HOME:-$HOME/.config}/xppen-driver."
    exit 0
fi

command -v cargo >/dev/null || die "Rust is needed to build this. Install it from your package manager (rustup) or https://rustup.rs"

say "Building"
cargo build --release --locked --target-dir target

if cmp -s udev/70-xppen-driver.rules "$rule"; then
    say "Tablet access rule is already installed"
else
    say "Installing the tablet access rule (needs your password)"
    sudo install -Dm644 udev/70-xppen-driver.rules "$rule"
    sudo modprobe uinput || warn "couldn't load the uinput module"
    reload_udev
fi

say "Installing the programs to $bin"
install -Dm755 -t "$bin" target/release/xppen-driver target/release/xppen-config
install -Dm644 -t "$units" "systemd/$service"
# Launchers don't always have ~/.local/bin on their PATH, so use the full path.
mkdir -p "$apps"
while IFS= read -r line; do
    [ "$line" != "Exec=xppen-config" ] || line="Exec=\"$bin/xppen-config\""
    printf '%s\n' "$line"
done <packaging/xppen-config.desktop >"$apps/xppen-config.desktop"
systemctl --user daemon-reload

# XP-Pen's own driver would fight over the tablet.
conflict=0
if pgrep -x PenTablet >/dev/null; then
    conflict=1
    warn "XP-Pen's own driver (PenTablet) is running. Quit and uninstall it; only one driver can use the tablet."
fi
for f in /usr/lib/udev/rules.d/10-xp-pen.rules /lib/udev/rules.d/10-xp-pen.rules /etc/udev/rules.d/10-xp-pen.rules; do
    if [ -e "$f" ]; then
        warn "$f from XP-Pen's driver lets every program create fake input devices. Uninstall that driver or delete the file."
        break
    fi
done

if [ "$start" = 1 ] && [ "$conflict" = 0 ]; then
    say "Starting the driver"
    systemctl --user enable "$service"
    systemctl --user restart "$service"
    sleep 2
    systemctl --user is-active --quiet "$service" ||
        die "the driver didn't stay running. See why with: journalctl --user -u xppen-driver -n 20"
elif [ "$start" = 1 ]; then
    warn "not starting the driver. Once PenTablet is gone, run this script again."
fi

# Say what is still in the way, if anything.
[ -w /dev/uinput ] || warn "you can't use /dev/uinput yet. Log out and back in, or reboot."
tablet=
for d in /sys/bus/usb/devices/*; do
    if [ "$(cat "$d/idVendor" 2>/dev/null)" = 28bd ] && [ "$(cat "$d/idProduct" 2>/dev/null)" = 096e ]; then
        tablet=$(printf '/dev/bus/usb/%03d/%03d' "$(cat "$d/busnum")" "$(cat "$d/devnum")")
    fi
done
if [ -z "$tablet" ]; then
    echo "The tablet isn't plugged in. The driver picks it up when you connect it."
elif [ ! -w "$tablet" ]; then
    warn "you can't use the tablet yet. Unplug it and plug it back in."
fi

say "Done. Open \"XP-Pen Tablet Settings\" from your app menu to change bindings."
