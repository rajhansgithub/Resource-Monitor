//! Live values of the open device page, read on the sensor thread with the Monitor detail.
//! Only the open page's sources run: its PDH counters are attached when it opens and
//! removed when it closes, and nothing here runs while the Monitor page is hidden.
//!
//! The one exception is the network pinger: once the Network page has been opened it keeps
//! pinging (two tiny ICMP echoes a second, on its own thread) so the outage log covers the
//! whole session, not only the minutes the page was on screen.

use super::{addons, battery, bluetooth, cpu, etw, etw_disk, gpu, net, reader::Reader, refresh::Meter, smooth::Smooth, AppNet, DeepLive, Dev, Needs};
use std::sync::{Arc, Mutex};
use crate::sensors::pdh::{Counter, Query};

/// Re-read static facts this often while a page stays open.
const STATIC_SECS: f64 = 60.0;
/// Connections and Wi-Fi are re-read this often.
const NET_SECS: f64 = 2.0;
/// Paired Bluetooth devices are re-read this often on the overview...
const BT_SECS: f64 = 15.0;
/// ...and this often while the Bluetooth page is open. Sony's and the helper's levels land
/// within 2 s of arriving in between (the reader thread publishes them on their own).
const BT_PAGE_SECS: f64 = 5.0;
/// Add-ons are re-read this often on the overview (the tab's warning dot)...
const ADDON_SECS: f64 = 20.0;
/// ...and this often while the Add-ons page is open (mic in use, zone temperatures).
const ADDON_PAGE_SECS: f64 = 2.0;

#[derive(Default)]
struct Counters {
    // CPU page
    freq: Option<Counter>,
    perf: Option<Counter>,
    intr: Option<Counter>,
    dpc: Option<Counter>,
    ctx: Option<Counter>,
    queue: Option<Counter>,
    // GPU page
    ded: Option<Counter>,
    shr: Option<Counter>,
    eng3d: Option<Counter>,
}

/// The ETW session for per-app bytes. Starting and stopping it can block for a second or
/// two, so both happen on a short-lived thread, never on the sensor beat.
enum Etw<T> {
    Off,
    Starting(Arc<Mutex<Option<Result<T, etw::StartError>>>>),
    On(T),
    /// Refused for lack of admin rights: not retried until the app restarts elevated.
    Denied,
    /// Failed otherwise: tried again the next time the page opens.
    Failed,
}

#[allow(clippy::derivable_impls)] // a derive would demand `T: Default`
impl<T> Default for Etw<T> {
    fn default() -> Self {
        Etw::Off
    }
}

impl<T: Send + 'static> Etw<T> {
    /// Start on first use (on a short-lived thread), pick the result up later; returns the
    /// state and the running session.
    fn poll(&mut self, start: fn() -> Result<T, etw::StartError>) -> (AppNet, Option<&mut T>) {
        if let Etw::Off = self {
            let slot: Arc<Mutex<Option<_>>> = Arc::default();
            let s = slot.clone();
            let ok = std::thread::Builder::new()
                .name("etw-start".into())
                .spawn(move || {
                    let r = start();
                    *s.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                })
                .is_ok();
            *self = if ok { Etw::Starting(slot) } else { Etw::Off };
            return (AppNet::Starting, None);
        }
        if let Etw::Starting(slot) = self {
            let r = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            *self = match r {
                None => return (AppNet::Starting, None),
                Some(Ok(e)) => Etw::On(e),
                Some(Err(etw::StartError::NeedsAdmin)) => Etw::Denied,
                Some(Err(etw::StartError::Failed(_))) => Etw::Failed,
            };
        }
        match self {
            Etw::On(e) => (AppNet::On, Some(e)),
            Etw::Denied => (AppNet::NeedsAdmin, None),
            Etw::Failed => (AppNet::Failed, None),
            _ => (AppNet::Starting, None),
        }
    }

    /// Stop the session (on its own thread: stopping can block for a second).
    fn stop(&mut self) {
        *self = match std::mem::take(self) {
            Etw::On(e) => {
                let _ = std::thread::Builder::new().name("etw-stop".into()).spawn(move || drop(e));
                Etw::Off
            }
            Etw::Denied => Etw::Denied,
            // A start still running drops its session on its own thread when it lands.
            _ => Etw::Off,
        };
    }
}

#[derive(Default)]
pub struct LiveSensors {
    /// Everything to read: the page's facts and the hover window's.
    need: Needs,
    c: Counters,
    buf: Vec<u64>,
    rows: Vec<(String, f64)>,
    sets: cpu::CpuSets,
    reader: Reader,
    /// Seconds since statics were asked for (None = not since the page opened).
    static_age: Option<f64>,
    /// Drive numbers the last static read covered.
    disks: Vec<u32>,
    meter: Meter,
    pinger: Option<net::Pinger>,
    conns: net::Conns,
    wlan: Option<net::Wlan>,
    net_age: f64,
    /// Connections and Wi-Fi as last read (re-read every `NET_SECS`).
    net_kept: Option<(Vec<net::Conn>, Option<net::WifiInfo>)>,
    bats: Option<battery::Batteries>,
    bat: Vec<battery::Battery>,
    etw: Etw<etw::NetEtw>,
    /// Per-letter disk bytes by app (drive pages).
    etw_disk: Etw<etw_disk::DiskEtw>,
    /// Per-app network rates averaged over a few seconds (see `smooth`).
    net_smooth: Smooth<u32>,
    /// Per-(letter, app) disk rates averaged the same way.
    disk_smooth: Smooth<(u8, u32)>,
    /// The Monitor page is not on screen, only the hover window (set before each sample).
    pub hover_only: bool,
    /// The Bluetooth module is on (set before each sample).
    pub bt_on: bool,
    bt: std::sync::Arc<Vec<bluetooth::BtDevice>>,
    /// Reads the paired devices off the sensor thread (Device Query can take seconds).
    bt_reader: bluetooth::BtReader,
    /// Seconds since the last Bluetooth read was asked for (None = never, or the module was off).
    bt_age: Option<f64>,
    /// Add-ons that are on (set before each sample).
    pub addons_on: addons::On,
    addons: Arc<addons::Addons>,
    addon_reader: addons::AddonReader,
    /// Seconds since the last add-on read was asked for (None = never, or all were off).
    addon_age: Option<f64>,
}

fn utf16(s: &[u16]) -> String {
    String::from_utf16_lossy(s)
}

impl LiveSensors {
    /// Attach the counters the open page (None = Monitor hidden or overview) and the hover
    /// window's items need.
    pub fn sync(&mut self, q: &Query, dev: Option<Dev>, hover: Needs) {
        let need = dev.map_or(Needs::default(), Needs::page).or(hover);
        let was = self.need;
        if !need.st {
            self.static_age = None;
        }
        // Stop what nothing needs any more.
        if was.screen.is_some() && need.screen.is_none() {
            self.meter.set(None);
        }
        if was.bat && !need.bat {
            self.bats = None;
            self.bat.clear();
        }
        if was.net && !need.net {
            self.wlan = None;
            self.net_kept = None;
        }
        if was.app_net && !need.app_net {
            self.etw.stop();
            self.net_smooth.clear();
        }
        if was.app_disk && !need.app_disk {
            self.etw_disk.stop();
            self.disk_smooth.clear();
        }
        // Just came on screen: read now, not when the slower beat is next due.
        if need.bt && !was.bt {
            self.bt_now();
        }
        if need.addons && !was.addons && self.addon_age.is_some() {
            self.addon_age = Some(f64::MAX / 2.0);
        }
        self.need = need;
        let c = &mut self.c;
        if was.cpu != need.cpu {
            (c.freq, c.perf, c.intr, c.dpc, c.ctx, c.queue) = (None, None, None, None, None, None);
            if need.cpu {
                c.freq = q.add(r"\Processor Information(*)\Processor Frequency");
                c.perf = q.add(r"\Processor Information(*)\% Processor Performance");
                c.intr = q.add(r"\Processor Information(_Total)\% Interrupt Time");
                c.dpc = q.add(r"\Processor Information(_Total)\% DPC Time");
                c.ctx = q.add(r"\System\Context Switches/sec");
                c.queue = q.add(r"\System\Processor Queue Length");
            }
        }
        if was.gpu != need.gpu {
            (c.ded, c.shr, c.eng3d) = (None, None, None);
            if need.gpu {
                c.ded = q.add(r"\GPU Process Memory(*)\Dedicated Usage");
                c.shr = q.add(r"\GPU Process Memory(*)\Shared Usage");
                c.eng3d = q.add(r"\GPU Engine(*engtype_3D)\Utilization Percentage");
            }
        }
    }

    /// Fill `out` after `Query::collect`. `disks` = PhysicalDrive numbers present now.
    pub fn sample(&mut self, elapsed: f64, disks: &[u32], out: &mut DeepLive) {
        self.bluetooth(elapsed);
        self.addons(elapsed);
        let need = self.need;
        // Static facts: on open, every minute, and when the drive list changes.
        if need.st {
            let due = self.static_age.is_none_or(|a| a >= STATIC_SECS) || self.disks != disks;
            if due {
                self.static_age = Some(0.0);
                self.disks = disks.to_vec();
                self.reader.request(disks);
            } else if let Some(a) = &mut self.static_age {
                *a += elapsed;
            }
        }
        if need.ping && self.pinger.is_none() {
            self.pinger = Some(net::Pinger::start());
        }
        // Only what is needed is filled; the rest clears so a stale page never shows.
        *out = DeepLive { st: self.reader.latest(), ping: self.pinger.as_ref().map(net::Pinger::snapshot), bt: self.bt.clone(), addons: self.addons.clone(), ..Default::default() };
        if need.cpu {
            self.cpu(out);
        }
        if need.gpu {
            self.gpu(out);
        }
        if let Some(i) = need.screen {
            let gdi = out.st.screens.get(i as usize).map(|s| s.gdi.clone());
            self.meter.set(gdi.as_deref());
            out.measured_hz = super::refresh::tidy(self.meter.hz());
            out.measured = Some(i);
        }
        if need.net {
            self.net_age += elapsed;
            match &self.net_kept {
                Some((conns, wifi)) if self.net_age < NET_SECS => {
                    out.conns = conns.clone();
                    out.wifi = wifi.clone();
                }
                _ => {
                    self.net_age = 0.0;
                    out.conns = self.conns.read();
                    out.wifi = self.wlan.get_or_insert_with(net::Wlan::new).read();
                    self.net_kept = Some((out.conns.clone(), out.wifi.clone()));
                }
            }
        }
        if need.app_net {
            self.app_net(elapsed, out);
        }
        if need.bat {
            if self.bats.is_none() {
                let mut b = battery::Batteries::open();
                self.bat = b.statics();
                self.bats = Some(b);
            } else if let Some(b) = &mut self.bats {
                b.live(&mut self.bat);
            }
            out.batteries = self.bat.clone();
        }
        if need.app_disk {
            let (st, e) = self.etw_disk.poll(etw_disk::DiskEtw::start);
            out.vol_apps_state = st;
            out.vol_apps = match e {
                Some(e) => smooth_disk(&mut self.disk_smooth, elapsed, e.take(elapsed)),
                None => Vec::new(),
            };
        }
    }

    /// Ask for a fresh add-on read when due and pick up the newest finished one (only while
    /// the Monitor page is on screen). Reads run on the add-on thread.
    fn addons(&mut self, elapsed: f64) {
        if !self.addons_on.any() {
            if self.addon_age.is_some() {
                self.addon_age = None;
                self.addon_reader.clear();
                self.addons = Arc::default();
            }
            return;
        }
        // Only the hover window is open and it shows no add-on: keep what there is.
        if self.hover_only && !self.need.addons {
            return;
        }
        let every = if self.need.addons { ADDON_PAGE_SECS } else { ADDON_SECS };
        // An add-on was switched on or off: read again now.
        let changed = self.addons.on != self.addons_on;
        match &mut self.addon_age {
            Some(a) if *a + elapsed < every && !changed => *a += elapsed,
            Some(a) if changed && *a < 0.5 => *a += elapsed,
            _ => {
                self.addon_age = Some(0.0);
                self.addon_reader.request(self.addons_on);
            }
        }
        self.addons = self.addon_reader.latest();
    }

    /// Ask for a fresh paired-device list when due and pick up the newest finished one
    /// (only while the Monitor page is on screen, since `sample` runs only then). The read
    /// itself runs on the Bluetooth reader thread: this never waits on Device Query, so
    /// the first numbers on the Monitor page are not held up by Bluetooth.
    fn bluetooth(&mut self, elapsed: f64) {
        if !self.bt_on {
            if self.bt_age.is_some() {
                self.bt_age = None;
                self.bt_reader.clear();
                self.bt = std::sync::Arc::default();
            }
            return;
        }
        // Only the hover window is open and it shows no Bluetooth device: keep what there is.
        if self.hover_only && !self.need.bt {
            return;
        }
        let every = if self.need.bt { BT_PAGE_SECS } else { BT_SECS };
        match &mut self.bt_age {
            Some(a) if *a + elapsed < every => *a += elapsed,
            _ => {
                self.bt_age = Some(0.0);
                self.bt_reader.request();
            }
        }
        self.bt = self.bt_reader.latest();
    }

    /// Read the Bluetooth devices on the next sample (the page just opened).
    pub fn bt_now(&mut self) {
        if self.bt_age.is_some() {
            self.bt_age = Some(f64::MAX / 2.0);
        }
    }

    /// Per-app bytes: start the ETW session on first use, then read it every second.
    fn app_net(&mut self, elapsed: f64, out: &mut DeepLive) {
        let (st, e) = self.etw.poll(etw::NetEtw::start);
        out.app_net_state = st;
        if let Some(e) = e {
            out.app_net = smooth_net(&mut self.net_smooth, elapsed, e.take(elapsed));
        }
    }

    fn cpu(&mut self, out: &mut DeepLive) {
        let val = |c: &Option<Counter>| c.as_ref().and_then(Counter::value);
        // Effective clock per logical processor = nominal frequency x % performance.
        let mut freq: Vec<(u32, u32, f64)> = Vec::new();
        let mut perf: Vec<(u32, u32, f64)> = Vec::new();
        for (c, dst) in [(&self.c.freq, &mut freq), (&self.c.perf, &mut perf)] {
            if let Some(c) = c {
                c.for_each(&mut self.buf, |name, v| {
                    if let Some((g, i)) = utf16(name).split_once(',') {
                        if let (Ok(g), Ok(i)) = (g.parse::<u32>(), i.parse::<u32>()) {
                            dst.push((g, i, v));
                        }
                    }
                });
            }
        }
        freq.sort_by_key(|x| (x.0, x.1));
        perf.sort_by_key(|x| (x.0, x.1));
        out.core_mhz = freq
            .iter()
            .map(|f| {
                let p = perf.iter().find(|p| p.0 == f.0 && p.1 == f.1).map_or(100.0, |p| p.2);
                (f.2 * p / 100.0).max(0.0) as f32
            })
            .collect();
        out.parked = self.sets.parked();
        out.interrupt_pct = val(&self.c.intr).map(|v| v.clamp(0.0, 100.0) as f32);
        out.dpc_pct = val(&self.c.dpc).map(|v| v.clamp(0.0, 100.0) as f32);
        out.ctx_switches = val(&self.c.ctx).map(|v| v.max(0.0) as f32);
        out.queue = val(&self.c.queue).map(|v| v.max(0.0) as f32);
    }

    fn gpu(&mut self, out: &mut DeepLive) {
        let rows = |c: &Option<Counter>, buf: &mut Vec<u64>, rows: &mut Vec<(String, f64)>| {
            rows.clear();
            if let Some(c) = c {
                c.for_each(buf, |name, v| rows.push((utf16(name), v)));
            }
            gpu::sum_by_pid(rows.drain(..))
        };
        let ded = rows(&self.c.ded, &mut self.buf, &mut self.rows);
        let shr = rows(&self.c.shr, &mut self.buf, &mut self.rows);
        let e3d = rows(&self.c.eng3d, &mut self.buf, &mut self.rows);
        let mut mem: Vec<(u32, u64, u64, u64)> = ded.iter().map(|d| (d.0, d.1, d.2.max(0.0) as u64, 0)).collect();
        for s in &shr {
            match mem.iter_mut().find(|m| m.0 == s.0 && m.1 == s.1) {
                Some(m) => m.3 = s.2.max(0.0) as u64,
                None => mem.push((s.0, s.1, 0, s.2.max(0.0) as u64)),
            }
        }
        mem.retain(|m| m.0 != 0 && (m.2 > 0 || m.3 > 0));
        mem.sort_by(|a, b| b.2.cmp(&a.2).then(b.3.cmp(&a.3)));
        out.gpu_mem = mem;
        out.gpu_3d = e3d.into_iter().filter(|e| e.0 != 0 && e.2 > 0.0).map(|e| (e.0, e.1, e.2.clamp(0.0, 100.0) as f32)).collect();
        out.gpu_perf = out.st.gpus.iter().filter_map(|a| gpu::perf(a.luid).map(|p| (a.luid, p))).collect();
    }
}

/// Per-app network rows with their rates averaged over the window. Every pid that ever
/// moved a byte is in `rows` (totals since start), so only the rates change.
fn smooth_net(sm: &mut Smooth<u32>, elapsed: f64, mut rows: Vec<etw::AppBytes>) -> Vec<etw::AppBytes> {
    let avg = sm.push(elapsed, rows.iter().map(|a| (a.pid, a.down_bps, a.up_bps)));
    for a in &mut rows {
        (a.down_bps, a.up_bps) = avg.get(&a.pid).copied().unwrap_or((0.0, 0.0));
    }
    rows.sort_by(|a, b| {
        (b.down_bps + b.up_bps)
            .total_cmp(&(a.down_bps + a.up_bps))
            .then((b.total_down + b.total_up).cmp(&(a.total_down + a.total_up)))
            .then(a.pid.cmp(&b.pid))
    });
    rows
}

/// Per-letter disk rows averaged over the window, busiest first.
fn smooth_disk(sm: &mut Smooth<(u8, u32)>, elapsed: f64, rows: Vec<etw_disk::VolApp>) -> Vec<etw_disk::VolApp> {
    let avg = sm.push(elapsed, rows.iter().map(|a| ((a.letter, a.pid), a.read_bps, a.write_bps)));
    let mut v: Vec<etw_disk::VolApp> =
        avg.into_iter().map(|((letter, pid), (r, w))| etw_disk::VolApp { letter, pid, read_bps: r, write_bps: w }).collect();
    v.sort_by(|a, b| (b.read_bps + b.write_bps).total_cmp(&(a.read_bps + a.write_bps)).then(a.letter.cmp(&b.letter)).then(a.pid.cmp(&b.pid)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v2.29.0 flicker guard: an app whose bytes land only on every other sample stays in
    /// the per-app network list on every sample.
    #[test]
    fn net_rows_hold_between_flushes() {
        let mut sm = Smooth::default();
        for i in 0..8u64 {
            let rate = if i % 2 == 0 { 4000.0 } else { 0.0 };
            let row = etw::AppBytes { pid: 42, down_bps: rate, up_bps: 0.0, total_down: 4000 * (i / 2 + 1), total_up: 0 };
            let v = smooth_net(&mut sm, 1.0, vec![row]);
            assert!(v[0].down_bps > 0.0, "sample {i} read 0 B/s");
        }
    }

    /// Same for the per-drive app list.
    #[test]
    fn disk_rows_hold_between_flushes() {
        let mut sm = Smooth::default();
        for i in 0..8 {
            let rows = if i % 2 == 0 { vec![etw_disk::VolApp { letter: b'C', pid: 9, read_bps: 1e6, write_bps: 0.0 }] } else { Vec::new() };
            let v = smooth_disk(&mut sm, 1.0, rows);
            assert_eq!(v.len(), 1, "sample {i} lost the app");
        }
    }

    /// Startup guard (v2.22.0 regression): with the Bluetooth module on, the Monitor page's
    /// deep sample must not wait for the Bluetooth read, or the first numbers on the page
    /// wait for it too.
    #[test]
    fn bluetooth_never_holds_the_sample() {
        let mut live = LiveSensors { bt_on: true, ..Default::default() };
        let mut out = DeepLive::default();
        let t = std::time::Instant::now();
        for _ in 0..3 {
            live.sample(1.0, &[], &mut out);
        }
        let ms = t.elapsed().as_millis();
        assert!(ms < 100, "deep sample with Bluetooth on took {ms} ms");
    }
}
