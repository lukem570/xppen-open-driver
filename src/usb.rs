//! USB access: open the tablet, switch it into raw mode, stream its reports.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context as _, Result};
use log::{debug, info, warn};
use rusb::{Context, DeviceHandle, Direction, TransferType, UsbContext};

use crate::protocol::{is_start_reply, TabletParams, MAGIC_STRING_INDEX, START_RAW_MODE};

const TIMEOUT: Duration = Duration::from_millis(1000);
const READ_TIMEOUT: Duration = Duration::from_millis(200);

pub struct DeviceInfo {
    pub manufacturer: String,
    pub product: String,
    pub serial: String,
    pub params: TabletParams,
    pub raw_params: Vec<u8>,
}

pub enum Packet {
    Data(Vec<u8>),
    /// The tablet went away or a transfer failed fatally.
    Gone(String),
}

pub struct Tablet {
    handle: Arc<DeviceHandle<Context>>,
    interfaces: Vec<u8>,
    /// Interfaces we detached by hand (no auto-detach support) and must re-attach.
    detached: Vec<u8>,
    endpoints: Vec<(u8, usize)>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    pub info: DeviceInfo,
}

impl Tablet {
    /// Returns `Ok(None)` when no matching tablet is plugged in.
    pub fn open(vid: u16, pid: u16) -> Result<Option<Self>> {
        let ctx = Context::new().context("libusb init")?;
        let device = match ctx.devices()?.iter().find(|d| {
            d.device_descriptor()
                .map(|desc| desc.vendor_id() == vid && desc.product_id() == pid)
                .unwrap_or(false)
        }) {
            Some(d) => d,
            None => return Ok(None),
        };

        let handle = device.open().map_err(|e| match e {
            rusb::Error::Access => anyhow!(
                "permission denied opening {vid:04x}:{pid:04x} — install udev/70-xppen-driver.rules \
                 (see README) or run as root"
            ),
            e => anyhow!("opening tablet: {e}"),
        })?;
        let desc = device.device_descriptor()?;

        // Collect every interrupt-IN endpoint; reports may arrive on any of them.
        let config = device.active_config_descriptor()?;
        let mut interfaces = Vec::new();
        let mut endpoints = Vec::new();
        // Interrupt OUT endpoint and the IN endpoint of the same interface.
        let mut command = None;
        for iface in config.interfaces() {
            let Some(alt) = iface.descriptors().next() else { continue };
            interfaces.push(alt.interface_number());
            let interrupt = |dir| {
                alt.endpoint_descriptors()
                    .find(|ep| ep.direction() == dir && ep.transfer_type() == TransferType::Interrupt)
                    .map(|ep| (ep.address(), ep.max_packet_size() as usize))
            };
            if let (Some((out, _)), Some(reply)) = (interrupt(Direction::Out), interrupt(Direction::In)) {
                command = Some((out, reply));
            }
            for ep in alt.endpoint_descriptors() {
                if ep.direction() == Direction::In && ep.transfer_type() == TransferType::Interrupt {
                    // Read exactly one packet at a time. Reports fill the whole
                    // packet, so asking for more makes USB join several
                    // reports together until they overflow and are lost.
                    endpoints.push((ep.address(), ep.max_packet_size() as usize));
                }
            }
        }
        if endpoints.is_empty() {
            bail!("tablet exposes no interrupt IN endpoints");
        }

        // Take the interfaces away from hid-generic so the kernel stops
        // turning the tablet's output into keyboard/mouse events. libusb
        // re-attaches the kernel driver when we release them.
        let mut detached = Vec::new();
        if handle.set_auto_detach_kernel_driver(true).is_err() {
            for &i in &interfaces {
                if handle.kernel_driver_active(i).unwrap_or(false) {
                    handle.detach_kernel_driver(i).with_context(|| format!("detach interface {i}"))?;
                    detached.push(i);
                }
            }
        }
        for &i in &interfaces {
            handle.claim_interface(i).with_context(|| format!("claim interface {i}"))?;
        }

        let lang = handle
            .read_languages(TIMEOUT)
            .ok()
            .and_then(|l| l.first().copied());
        let read_str = |idx: Option<u8>| -> String {
            match (idx, lang) {
                (Some(i), Some(l)) => handle.read_string_descriptor(l, i, TIMEOUT).unwrap_or_default(),
                _ => String::new(),
            }
        };
        let manufacturer = read_str(desc.manufacturer_string_index());
        let product = read_str(desc.product_string_index());
        let serial = read_str(desc.serial_number_string_index());

        if let Some((out, reply)) = command {
            start_raw_mode(&handle, out, reply)?;
        }

        // The parameter string. Binary payload, so do the GET_DESCRIPTOR by hand.
        let lang_id = lang.map(|l| l.lang_id()).unwrap_or(0x0409);
        let mut buf = [0u8; 256];
        let n = handle
            .read_control(
                rusb::request_type(Direction::In, rusb::RequestType::Standard, rusb::Recipient::Device),
                rusb::constants::LIBUSB_REQUEST_GET_DESCRIPTOR,
                (rusb::constants::LIBUSB_DT_STRING as u16) << 8 | MAGIC_STRING_INDEX as u16,
                lang_id,
                &mut buf,
                TIMEOUT,
            )
            .context("reading parameter string 100")?;
        let raw_params = buf[..n].get(2..).unwrap_or(&[]).to_vec();
        let params = TabletParams::parse(&raw_params)
            .ok_or_else(|| anyhow!("tablet returned a short parameter block: {:02x?}", &buf[..n]))?;
        info!(
            "{manufacturer} {product}: max x={} y={} pressure={} res={}lpi",
            params.max_x, params.max_y, params.max_pressure, params.resolution
        );

        Ok(Some(Self {
            handle: Arc::new(handle),
            interfaces,
            detached,
            endpoints,
            stop: Arc::new(AtomicBool::new(false)),
            threads: Vec::new(),
            info: DeviceInfo { manufacturer, product, serial, params, raw_params },
        }))
    }

    /// Spawn one reader thread per endpoint, all feeding one channel.
    pub fn stream(&mut self) -> mpsc::Receiver<Packet> {
        let (tx, rx) = mpsc::channel();
        for &(addr, size) in &self.endpoints {
            let handle = Arc::clone(&self.handle);
            let stop = Arc::clone(&self.stop);
            let tx = tx.clone();
            self.threads.push(std::thread::spawn(move || {
                let mut buf = vec![0u8; size];
                while !stop.load(Ordering::Relaxed) {
                    match handle.read_interrupt(addr, &mut buf, READ_TIMEOUT) {
                        Ok(n) => {
                            if tx.send(Packet::Data(buf[..n].to_vec())).is_err() {
                                return;
                            }
                        }
                        Err(rusb::Error::Timeout) | Err(rusb::Error::Interrupted) => {}
                        Err(rusb::Error::Overflow) => warn!("endpoint {addr:#04x}: overflow"),
                        Err(e) => {
                            debug!("endpoint {addr:#04x}: {e}");
                            let _ = tx.send(Packet::Gone(format!("endpoint {addr:#04x}: {e}")));
                            return;
                        }
                    }
                }
            }));
        }
        rx
    }
}

/// Tell the tablet to send raw reports and wait for it to agree.
fn start_raw_mode(handle: &DeviceHandle<Context>, out: u8, (reply, size): (u8, usize)) -> Result<()> {
    handle.write_interrupt(out, &START_RAW_MODE, TIMEOUT).context("sending the start command")?;
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut buf = vec![0u8; size];
    while Instant::now() < deadline {
        match handle.read_interrupt(reply, &mut buf, READ_TIMEOUT) {
            Ok(n) if is_start_reply(&buf[..n]) => {
                debug!("start command acknowledged: {:02x?}", &buf[..n]);
                return Ok(());
            }
            Ok(_) | Err(rusb::Error::Timeout) | Err(rusb::Error::Interrupted) => {}
            Err(e) => return Err(e).context("waiting for the start command's reply"),
        }
    }
    // XP-Pen's driver carries on in this case too.
    debug!("no reply to the start command");
    Ok(())
}

impl Drop for Tablet {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        for &i in &self.interfaces {
            let _ = self.handle.release_interface(i);
        }
        for &i in &self.detached {
            let _ = self.handle.attach_kernel_driver(i);
        }
    }
}
