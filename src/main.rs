use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use log::{error, info, warn};

use xppen_driver::config::{self, Config};
use xppen_driver::action::ProfileSwitch;
use xppen_driver::mapping;
use xppen_driver::output::{self, Output};
use xppen_driver::protocol::{self, parse_report, Report};
use xppen_driver::usb::{Packet, Tablet};

#[derive(Parser)]
#[command(version, about = "Open-source userspace driver for XP-Pen tablets")]
struct Cli {
    /// Config file (default: ~/.config/xppen-driver/config.toml)
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    /// USB product id, hex (default: 096e, Artist 13.3 Pro V2)
    #[arg(long, global = true, value_parser = parse_hex)]
    pid: Option<u16>,

    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the driver (default)
    Run,
    /// Switch the tablet to raw mode and print what it reports about itself
    Probe,
    /// Print every raw report and how it was decoded (find button numbers)
    Dump,
    /// Write the example config to the config path
    InitConfig {
        /// Overwrite an existing file
        #[arg(long)]
        force: bool,
    },
}

fn parse_hex(s: &str) -> Result<u16, String> {
    u16::from_str_radix(s.trim_start_matches("0x"), 16).map_err(|e| e.to_string())
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();
    if let Err(e) = real_main(cli) {
        error!("{e:#}");
        std::process::exit(1);
    }
}

fn real_main(cli: Cli) -> Result<()> {
    let pid = cli.pid.unwrap_or(protocol::PRODUCT_ID);
    let cfg_path = cli.config.unwrap_or_else(config::default_path);
    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = Arc::clone(&stop);
        ctrlc::set_handler(move || stop.store(true, Ordering::Relaxed)).context("signal handler")?;
    }

    match cli.cmd.unwrap_or(Cmd::Run) {
        Cmd::Run => run(pid, &cfg_path, &stop),
        Cmd::Probe => probe(pid),
        Cmd::Dump => dump(pid, &stop),
        Cmd::InitConfig { force } => init_config(&cfg_path, force),
    }
}

fn open_or_fail(pid: u16) -> Result<Tablet> {
    match Tablet::open(protocol::VENDOR_ID, pid)? {
        Some(t) => Ok(t),
        None => bail!("no tablet {:04x}:{pid:04x} found", protocol::VENDOR_ID),
    }
}

fn probe(pid: u16) -> Result<()> {
    let t = open_or_fail(pid)?;
    let i = &t.info;
    println!("manufacturer : {}", i.manufacturer);
    println!("product      : {}", i.product);
    println!("serial       : {}", i.serial);
    println!("raw params   : {:02x?}", i.raw_params);
    println!("max x / y    : {} / {}", i.params.max_x, i.params.max_y);
    println!("max pressure : {}", i.params.max_pressure);
    println!(
        "resolution   : {} lpi ({} units/mm, active area {:.1} x {:.1} mm)",
        i.params.resolution,
        i.params.units_per_mm(),
        i.params.max_x as f64 / i.params.units_per_mm() as f64,
        i.params.max_y as f64 / i.params.units_per_mm() as f64
    );
    Ok(())
}

fn dump(pid: u16, stop: &AtomicBool) -> Result<()> {
    let mut t = open_or_fail(pid)?;
    let rx = t.stream();
    println!("Move the pen, press buttons, turn the dial. Ctrl+C to quit.");
    let mut last: Option<Vec<u8>> = None;
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Packet::Data(d)) => {
                // Collapse runs of identical packets (idle pad reports etc.)
                if last.as_ref() == Some(&d) {
                    continue;
                }
                let decoded = parse_report(&d);
                let extra = match &decoded {
                    Report::Pad(p) if p.buttons != 0 => format!(
                        "  <- buttons {:?}",
                        (0..protocol::MAX_BUTTONS).filter(|b| p.buttons & (1 << b) != 0).map(|b| b + 1).collect::<Vec<_>>()
                    ),
                    _ => String::new(),
                };
                println!("{:02x?}\n    {decoded:?}{extra}", d);
                last = Some(d);
            }
            Ok(Packet::Gone(why)) => bail!("tablet disconnected: {why}"),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("all readers stopped"),
        }
    }
    Ok(())
}

fn init_config(path: &Path, force: bool) -> Result<()> {
    if path.exists() && !force {
        bail!("{} already exists (use --force to overwrite)", path.display());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, config::DEFAULT_CONFIG)?;
    println!("wrote {}", path.display());
    Ok(())
}

struct ConfigWatch {
    path: PathBuf,
    mtime: Option<SystemTime>,
    last_check: Instant,
}

impl ConfigWatch {
    fn load(path: &Path) -> (Config, Self) {
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let cfg = if path.exists() {
            match Config::load(path) {
                Ok(c) => {
                    info!("loaded config {}", path.display());
                    c
                }
                Err(e) => {
                    warn!("{e:#}; using built-in defaults");
                    Config::default()
                }
            }
        } else {
            info!("no config at {}, using built-in defaults (see `init-config`)", path.display());
            Config::default()
        };
        (cfg, Self { path: path.to_path_buf(), mtime, last_check: Instant::now() })
    }

    /// Returns a new config if the file changed and parses cleanly.
    fn poll(&mut self) -> Option<Config> {
        if self.last_check.elapsed() < Duration::from_millis(250) {
            return None;
        }
        self.last_check = Instant::now();
        let mtime = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if mtime == self.mtime {
            return None;
        }
        self.mtime = mtime;
        match Config::load(&self.path) {
            Ok(c) => {
                info!("reloaded config");
                Some(c)
            }
            Err(e) => {
                warn!("{e:#}; keeping previous config");
                None
            }
        }
    }
}

/// Which profile is in use. Starts at the file's `active_profile`; bindings
/// can switch it at runtime. Reloading the file returns to its
/// `active_profile`. The settings app follows runtime switches (through the
/// state file) before it writes, so the two stay in step.
struct ActiveProfile {
    index: usize,
}

impl ActiveProfile {
    fn new(cfg: &Config) -> Self {
        let a = Self { index: cfg.active };
        a.publish(cfg, false);
        a
    }

    fn name<'a>(&self, cfg: &'a Config) -> &'a str {
        &cfg.profiles[self.index].name
    }

    fn reload(&mut self, old: &Config, new: &Config) {
        let changed = self.name(old) != new.profiles[new.active].name;
        self.index = new.active;
        if changed {
            info!("profile: {}", self.name(new));
        }
        self.publish(new, changed);
    }

    fn switch(&mut self, cfg: &Config, req: &ProfileSwitch) {
        let new = cfg.resolve(self.index, req);
        if new != self.index {
            self.index = new;
            info!("profile: {}", self.name(cfg));
            self.publish(cfg, true);
        }
    }

    /// Record the profile for the GUI and optionally pop a desktop notification.
    fn publish(&self, cfg: &Config, notify: bool) {
        if let Some(p) = config::state_path() {
            let _ = std::fs::write(p, self.name(cfg));
        }
        if notify {
            let name = self.name(cfg).replace('\'', "'\\''");
            output::spawn(&format!(
                "command -v notify-send >/dev/null && notify-send -a xppen-driver -i input-tablet \
                 -t 1500 -h string:x-canonical-private-synchronous:xppen-profile 'Tablet profile' '{name}'"
            ));
        }
    }
}

/// Logs the first report of each kind, so the log shows whether the pen and
/// the keys reach the driver at all.
#[derive(Default)]
struct Seen {
    pen: bool,
    pad: bool,
    unknown: u8,
}

impl Seen {
    fn note(&mut self, report: &Report, raw: &[u8]) {
        match report {
            Report::Pen(_) if !self.pen => {
                self.pen = true;
                info!("receiving pen reports");
            }
            Report::Pad(_) if !self.pad => {
                self.pad = true;
                info!("receiving key and dial reports");
            }
            Report::Unknown if self.unknown < 5 => {
                self.unknown += 1;
                warn!("unrecognised report: {raw:02x?}");
            }
            _ => {}
        }
    }
}

fn run(pid: u16, cfg_path: &Path, stop: &AtomicBool) -> Result<()> {
    let (mut cfg, mut watch) = ConfigWatch::load(cfg_path);
    let mut active = ActiveProfile::new(&cfg);
    let mut waiting_logged = false;

    while !stop.load(Ordering::Relaxed) {
        let mut tablet = match Tablet::open(protocol::VENDOR_ID, pid) {
            Ok(Some(t)) => t,
            Ok(None) => {
                if !waiting_logged {
                    info!("waiting for tablet {:04x}:{pid:04x}…", protocol::VENDOR_ID);
                    waiting_logged = true;
                }
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            Err(e) => {
                warn!("{e:#}; retrying");
                std::thread::sleep(Duration::from_secs(3));
                continue;
            }
        };
        waiting_logged = false;

        let rotation = cfg.rotation;
        let mut out = Output::new(tablet.info.params, rotation, "xppen-driver")?;
        if let Some(event) = out.pen_event() {
            mapping::map_pen_to_screen(event, tablet.info.params);
        }
        let rx = tablet.stream();
        let mut seen = Seen::default();
        info!("driver active, profile '{}'", active.name(&cfg));

        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if let Some(new) = watch.poll() {
                if new.rotation != rotation {
                    warn!("rotation changed; it takes effect after reconnecting the tablet or restarting");
                }
                out.release_all();
                active.reload(&cfg, &new);
                cfg = new;
            }
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(Packet::Data(d)) => {
                    let profile = &cfg.profiles[active.index];
                    let report = parse_report(&d);
                    seen.note(&report, &d);
                    if let Err(e) = out.handle(&report, &cfg, profile) {
                        warn!("emitting events: {e:#}");
                    }
                    if let Some(req) = out.take_profile_request() {
                        active.switch(&cfg, &req);
                    }
                }
                Ok(Packet::Gone(why)) => {
                    info!("tablet disconnected ({why})");
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        // `out` and `tablet` drop here: keys released, interfaces handed back.
    }
    Ok(())
}
