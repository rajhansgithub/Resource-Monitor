//! Device detail pages: click a tile on the Monitor page (CPU, memory, GPU, a disk, a
//! display, network, battery) and the page turns into everything about that one device.
//!
//! Every page has the same shape, because that is what people asked for: a row of device
//! tabs, a one-line verdict in plain words, a big chart with a real scale and min / average
//! / max, where hovering shows the app that was busiest at that second (click it for the
//! app's menu), then cards of facts that reflow into 1 to 6 columns.
//!
//! A child module of `monitor`, so it draws with the same `Draw` helpers and palette.
//! Extra history is kept only for the open device; the sensors read the device's deep
//! facts only while its page is on screen.

use super::*;
use crate::insights::Tone;
use crate::sensors::deep::{battery, display, net, space, AppNet, DeepLive, DeepStatic, Dev};

/// Samples of per-second app history kept for chart hover (one hour).
const TOPS: usize = HIST;
/// Chart height, unscaled.
const CHART_H: i32 = 250;
/// Tallest the chart grows on a wide window, unscaled.
const CHART_MAX_H: i32 = 380;
/// Narrowest page that puts the part card beside the chart (else above it), unscaled.
const PART_SIDE_MIN: i32 = 700;
/// Part card height when it sits above the chart, unscaled.
const PART_STACK_H: i32 = 170;
/// Widest the part card grows, unscaled.
const PART_MAX_W: i32 = 560;
/// Facts shown in the part card.
const PART_FACTS: usize = 4;
/// Narrowest drive card on the Drives page (DIP); a wider window fits more per row, to 4.
const DRIVE_MIN_W: i32 = 380;
/// Drive icon on its card (DIP).
const DRIVE_ICON: i32 = 96;
/// Read / write history on a drive card (seconds).
const DRIVE_SPARK: usize = 60;
/// Folder rows in the space card.
const SPACE_ROWS: usize = 8;
/// Rows in an apps card.
const APP_ROWS: usize = 6;

/// The busiest app of one resource at one second: (pid, title, value).
type Top = (u32, String, f64);

#[derive(Clone, Default)]
pub(super) struct Tops {
    cpu: Option<Top>,
    mem: Option<Top>,
    io: Option<Top>,
    gpu: Option<Top>,
}

/// A card on a device page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Card {
    CoreMap,
    Chip,
    Power,
    /// Top apps by a sort key (0 CPU, 1 memory, 2 disk, 3 GPU).
    Apps(u8),
    Clock,
    MemMap,
    Commit,
    Sticks,
    VramApps,
    Engines,
    GpuHealth,
    Adapters,
    Health,
    DriveFacts,
    /// Busiest apps on the open drive (ETW, admin); all disks with an unlock button otherwise.
    VolApps,
    /// What fills the drive: biggest folders, on demand.
    Space,
    Signal,
    Link,
    Hdr,
    Panel,
    Path,
    Outages,
    AdapterFacts,
    Wifi,
    /// Every adapter, connected ones first.
    NetList,
    Conns,
    /// Bytes per app (ETW; admin only, else an unlock button).
    AppTraffic,
    Traffic,
    Capacity,
    BatLive,
    /// Admin-only details are hidden: explain and offer to unlock.
    Admin,
}

#[derive(Default)]
pub(super) struct DevPage {
    /// Pointer over the page, content coordinates.
    pub hover: Option<(i32, i32)>,
    /// Extra history of the open device, newest last.
    pub(super) hist: HashMap<String, VecDeque<f32>>,
    tops: VecDeque<Tops>,
    tabs: Vec<(Dev, Rect)>,
    /// Bluetooth page pieces.
    pub(super) bt: btpage::BtLayout,
    /// Add-ons page pieces.
    pub(super) addons: addonpage::AddonLayout,
    verdict: Rect,
    /// The part itself (icon, number, name, key facts), left of the chart.
    pub(super) part: Rect,
    pub(super) chart: Rect,
    cards: Vec<(Card, Rect)>,
    /// Drives / Displays page: one card per drive or screen.
    pub(super) units: Vec<(Dev, Rect)>,
    /// "What fills this drive" scan of the open disk (runs on its own thread).
    scan: Option<space::Scan>,
    scan_root: String,
    scan_tree: Option<std::sync::Arc<space::Tree>>,
    scan_dir: space::NodeId,
    scan_rows: Vec<space::Entry>,
}

impl DevPage {
    pub fn clear(&mut self) {
        self.hist.clear();
        self.tops.clear();
        self.hover = None;
        self.scan = None;
        self.scan_tree = None;
        self.scan_rows.clear();
        self.scan_dir = 0;
    }

    pub(super) fn push(&mut self, key: &str, v: f32) {
        let q = self.hist.entry(key.to_string()).or_default();
        push(q, v);
    }

    pub(super) fn get(&self, key: &str) -> Vec<f32> {
        self.hist.get(key).map_or(Vec::new(), |q| q.iter().copied().collect())
    }
}

/// Unit of a chart's value axis.
#[derive(Clone, Copy, PartialEq)]
enum Axis {
    Pct,
    Rate,
    Ms,
    Hz,
    Watts,
}

fn axis_text(a: Axis, v: f32) -> String {
    match a {
        Axis::Pct => format!("{:.0}%", v),
        Axis::Rate => fmt::rate(v as f64),
        Axis::Ms => format!("{:.0} ms", v),
        Axis::Hz => format!("{:.0} Hz", v),
        Axis::Watts => format!("{:.0} W", v),
    }
}

/// A rounded-up axis maximum: 1, 2, 2.5 or 5 times a power of ten.
fn nice_max(v: f32) -> f32 {
    if v.is_nan() || v <= 0.0 {
        return 1.0;
    }
    let p = 10f32.powf(v.log10().floor());
    for k in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if v <= k * p {
            return k * p;
        }
    }
    10.0 * p
}

/// One trace of a chart. `data` is newest last; NaN = no sample.
struct Ser {
    label: String,
    c: Rgba,
    data: Vec<f32>,
    fill: bool,
}

/// Min, average and max of the newest `n` finite samples.
fn stats(d: &[f32], n: usize) -> Option<(f32, f32, f32)> {
    let w = &d[d.len().saturating_sub(n)..];
    let mut it = w.iter().copied().filter(|v| v.is_finite());
    let first = it.next()?;
    let (mut mn, mut mx, mut sum, mut k) = (first, first, first as f64, 1usize);
    for v in it {
        mn = mn.min(v);
        mx = mx.max(v);
        sum += v as f64;
        k += 1;
    }
    Some((mn, (sum / k as f64) as f32, mx))
}

/// Short device tab label.
fn dev_label(_m: &Monitor, d: Dev) -> String {
    match d {
        Dev::Cpu => "CPU".into(),
        Dev::Mem => "Memory".into(),
        Dev::Gpu => "GPU".into(),
        Dev::Disk(_) => "Drives".into(),
        Dev::Display(_) => "Displays".into(),
        Dev::Net => "Network".into(),
        Dev::Battery => "Battery".into(),
        Dev::Bluetooth => "Bluetooth".into(),
        Dev::Addons => "Add-ons".into(),
    }
}

/// One screen as its card on the Displays page shows it.
struct ScreenInfo {
    name: String,
    w: u32,
    h: u32,
    /// Refresh set in Windows, Hz.
    set: f32,
    /// Fastest the panel says it can go (EDID range limits), Hz.
    max: Option<f32>,
    /// Measured refresh (the open screen only).
    measured: Option<f32>,
    signal: String,
    hdr: String,
    link: String,
    primary: bool,
    diag: Option<f32>,
    glyph: Glyph,
}

impl ScreenInfo {
    /// Set noticeably below what the panel can do (a real mode, not a virtual 1 Hz one).
    fn below_max(&self) -> bool {
        self.max.is_some_and(|m| self.set >= 20.0 && m >= self.set + 5.0)
    }
}

/// The screen's own shape: a laptop panel, a TV (40 in and up), an ultrawide (21:9 and wider),
/// a portrait (rotated) monitor, else a monitor.
fn screen_glyph(connector: &str, w: u32, h: u32, diag: Option<f32>) -> Glyph {
    if connector == "Internal" {
        Glyph::Laptop
    } else if diag.is_some_and(|d| d >= 40.0) {
        Glyph::Tv
    } else if h > w {
        Glyph::Portrait
    } else if h > 0 && w as f32 / h as f32 >= 2.1 {
        Glyph::Ultrawide
    } else {
        Glyph::Display
    }
}

/// Kit speed printed in a memory part number (G.Skill F5-6000J…, Corsair …B6000C36,
/// Kingston KF560C36 = 6000, Crucial CP16G4DFRA32A = 3200), MT/s.
pub(super) fn kit_speed(part: &str) -> Option<u32> {
    let p = part.to_ascii_uppercase();
    let b = p.as_bytes();
    // Kingston: KF / HX + generation digit + two digits (hundreds of MT/s).
    for pre in ["KF", "HX"] {
        if let Some(i) = p.find(pre) {
            let d = &b[i + 2..];
            if d.len() >= 3 && d[..3].iter().all(u8::is_ascii_digit) {
                let v = u32::from(d[1] - b'0') * 10 + u32::from(d[2] - b'0');
                if (16..=96).contains(&v) {
                    return Some(v * 100);
                }
            }
        }
    }
    // Any 4-digit run that is a plausible memory speed.
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let j = (i..b.len()).find(|&k| !b[k].is_ascii_digit()).unwrap_or(b.len());
            if j - i == 4 {
                if let Ok(v) = p[i..j].parse::<u32>() {
                    if (2133..=9600).contains(&v) {
                        return Some(v);
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    // Crucial: …4DFRA32A style ("32" = 3200 after the DDR generation letters).
    if p.starts_with("CT") || p.starts_with("CP") {
        if let Some(i) = p.find("FRA").or_else(|| p.find("SFRA")) {
            let d = &b[i + 3..];
            if d.len() >= 2 && d[..2].iter().all(u8::is_ascii_digit) {
                let v = u32::from(d[0] - b'0') * 10 + u32::from(d[1] - b'0');
                if (21..=96).contains(&v) {
                    return Some(v * 100);
                }
            }
        }
    }
    None
}

impl Monitor {
    /// Open a device page (from a tile or a tab).
    pub fn open_dev(&mut self, d: Dev) {
        if self.view != Some(d) {
            self.view = Some(d);
            let keep = std::mem::take(&mut self.dp.tops);
            self.dp.clear();
            self.dp.tops = keep;
        }
    }

    /// Back to the overview.
    pub fn close_dev(&mut self) -> bool {
        let was = self.view.is_some();
        self.view = None;
        self.dp.hist.clear();
        self.dp.hover = None;
        was
    }

    fn st(&self) -> &DeepStatic {
        &self.det.deep.st
    }

    /// Drive letters on PhysicalDrive `n` (b'C'), in order.
    pub(super) fn disk_letters(&self, n: u32) -> Vec<u8> {
        let mut v: Vec<u8> = match self.det.disks.iter().find(|x| x.num == Some(n)) {
            Some(x) => x.letters.split_whitespace().filter(|t| crate::sensors::detail::is_letter(t)).map(|t| t.as_bytes()[0].to_ascii_uppercase()).collect(),
            None => self.det.hw.vols.iter().filter(|v| v.disk == Some(n) && crate::sensors::detail::is_letter(&v.letter)).map(|v| v.letter.as_bytes()[0].to_ascii_uppercase()).collect(),
        };
        v.sort_unstable();
        v.dedup();
        v
    }

    /// The physical drive open on the Drives page.
    fn view_disk(&self) -> Option<u32> {
        match self.view {
            Some(Dev::Disk(n)) => Some(n),
            _ => None,
        }
    }

    /// PhysicalDrive numbers, in order: one card each on the Drives page.
    pub(super) fn drive_nums(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.det.disks.iter().filter_map(|x| x.num).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// "C: D:" of disk `n`.
    fn letters_text(&self, n: u32) -> String {
        self.disk_letters(n).into_iter().map(|c| format!("{}:", c as char)).collect::<Vec<_>>().join(" ")
    }

    fn live(&self) -> &DeepLive {
        &self.det.deep
    }

    /// A click on the space card.
    pub fn scan_click(&mut self, h: Hit) {
        match h {
            Hit::Scan => {
                if self.dp.scan.as_ref().is_some_and(|s| !s.progress().done) {
                    return;
                }
                let Some(root) = self.dev_vols().first().map(|v| format!("{}\\", v.letter)) else { return };
                self.dp.scan_tree = None;
                self.dp.scan_rows.clear();
                self.dp.scan_dir = 0;
                self.dp.scan = Some(space::start(&root, true));
                self.dp.scan_root = root;
            }
            Hit::Folder(id) => self.scan_go(id),
            Hit::FolderUp => {
                if let Some(p) = self.dp.scan_tree.as_ref().and_then(|t| t.parent(self.dp.scan_dir)) {
                    self.scan_go(p);
                }
            }
            _ => {}
        }
    }

    fn scan_go(&mut self, dir: space::NodeId) {
        if let Some(t) = &self.dp.scan_tree {
            self.dp.scan_dir = dir;
            self.dp.scan_rows = t.top(Some(dir), SPACE_ROWS);
        }
    }

    /// Pick the finished scan up (once a second, from `feed`).
    fn scan_poll(&mut self) {
        if self.dp.scan_tree.is_none() {
            if let Some(t) = self.dp.scan.as_ref().and_then(space::Scan::result) {
                self.dp.scan_tree = Some(t);
                self.scan_go(0);
            }
        }
    }

    /// Pointer moved over the page (content coordinates, None = left). True = redraw.
    pub fn pointer(&mut self, p: Option<(i32, i32)>) -> bool {
        if self.view.is_none() {
            return false;
        }
        let fact = |p: Option<(i32, i32)>| p.and_then(|(x, y)| self.fact_tiles.iter().position(|t| t.0.contains(x, y)));
        let was_fact = fact(self.dp.hover);
        let was = self.dp.hover.filter(|(x, y)| self.dp.chart.contains(*x, *y));
        let now_fact = fact(p);
        self.dp.hover = p;
        let now = p.filter(|(x, y)| self.dp.chart.contains(*x, *y));
        was.is_some() || now.is_some() || was_fact != now_fact
    }

    /// Record the open device's history (called from `feed`).
    pub(super) fn feed_dev(&mut self) {
        // Busiest app per resource, every second while the Monitor page is open.
        let mut t = Tops::default();
        let pick = |v: f64, cur: &Option<Top>| cur.as_ref().is_none_or(|c| v > c.2);
        for p in &self.det.procs {
            let title = || self.title_of(&p.name, &p.name.to_lowercase());
            if pick(f64::from(p.cpu), &t.cpu) {
                t.cpu = Some((p.pid, title(), f64::from(p.cpu)));
            }
            if pick(p.mem as f64, &t.mem) {
                t.mem = Some((p.pid, title(), p.mem as f64));
            }
            if pick(p.io, &t.io) {
                t.io = Some((p.pid, title(), p.io));
            }
            if pick(f64::from(p.gpu), &t.gpu) {
                t.gpu = Some((p.pid, title(), f64::from(p.gpu)));
            }
        }
        if self.dp.tops.len() >= TOPS {
            self.dp.tops.pop_front();
        }
        self.dp.tops.push_back(t);

        self.scan_poll();
        // The Drives page opened on a disk that is not there (RESMON_DEV=drives): the first one.
        if let (Some(Dev::Disk(n)), Some(first)) = (self.view, self.drive_nums().first().copied()) {
            if !self.drive_nums().contains(&n) {
                self.open_dev(Dev::Disk(first));
            }
        }
        if let Some(dev) = self.view {
            self.push_dev(dev);
        }
    }

    /// One more sample of `dev`'s own history.
    pub(super) fn push_dev(&mut self, dev: Dev) {
        let lv = self.det.deep.clone();
        match dev {
            Dev::Cpu => {
                let mhz = if lv.core_mhz.is_empty() { cur_mhz(&self.snap, &self.det) } else { lv.core_mhz.iter().sum::<f32>() / lv.core_mhz.len() as f32 };
                self.dp.push("mhz", mhz);
                let top = lv.core_mhz.iter().copied().fold(0.0, f32::max);
                self.dp.push("mhz_max", if top > 0.0 { top } else { mhz });
            }
            Dev::Mem => {
                let d = &self.det;
                let c = if d.commit_limit > 0 { (d.commit as f64 / d.commit_limit as f64 * 100.0) as f32 } else { f32::NAN };
                self.dp.push("commit", c);
            }
            Dev::Gpu => {
                let sh = self.det.vram_shared.map_or(f32::NAN, |v| v as f32);
                self.dp.push("shared", sh);
            }
            Dev::Disk(n) => {
                let a = self.det.disks.iter().find(|x| x.num == Some(n)).map_or(f32::NAN, |x| x.active);
                self.dp.push("active", a);
            }
            Dev::Display(_) => {
                let hz = if lv.measured_hz > 0.0 { lv.measured_hz } else { f32::NAN };
                self.dp.push("hz", hz);
            }
            Dev::Net | Dev::Bluetooth => {}
            Dev::Addons => {
                let t = self.addons().hottest().map_or(f32::NAN, |z| z.celsius);
                self.dp.push(addonpage::ZONE_KEY, t);
            }
            Dev::Battery => {
                let b = lv.batteries.first();
                let w = b.and_then(|b| b.rate_mw).map_or(f32::NAN, |r| r as f32 / 1000.0);
                self.dp.push("watts", w.abs());
                let pct = self.snap.battery.as_ref().map_or(f32::NAN, |b| b.percent as f32);
                self.dp.push("pct", pct);
            }
        }
    }

    /// Devices that have a page, in tab order.
    pub(super) fn devices(&self) -> Vec<Dev> {
        let mut v = vec![Dev::Cpu, Dev::Mem];
        if self.has_gpu() {
            v.push(Dev::Gpu);
        }
        // One Drives page: every drive is a card on it, the open one's tab stands for all.
        if let Some(n) = self.view_disk().or_else(|| self.drive_nums().first().copied()) {
            v.push(Dev::Disk(n));
        }
        // One Displays page: every screen is a card on it, the open one's tab stands for all.
        if self.screen_count() > 0 || matches!(self.view, Some(Dev::Display(_))) {
            v.push(match self.view {
                Some(d @ Dev::Display(_)) => d,
                _ => Dev::Display(0),
            });
        }
        v.push(Dev::Net);
        if self.snap.battery.is_some() {
            v.push(Dev::Battery);
        }
        if self.has_bt() || self.view == Some(Dev::Bluetooth) {
            v.push(Dev::Bluetooth);
        }
        // Always there: add-ons that are off wait on its shelf to be switched on.
        v.push(Dev::Addons);
        v
    }

    pub(super) fn cards_for(&self, d: Dev) -> Vec<Card> {
        match d {
            Dev::Cpu => vec![Card::CoreMap, Card::Power, Card::Apps(0), Card::Clock, Card::Chip],
            Dev::Mem => vec![Card::MemMap, Card::Apps(1), Card::Commit, Card::Sticks],
            Dev::Gpu => {
                let mut v = vec![Card::VramApps, Card::GpuHealth, Card::Engines, Card::Apps(3)];
                if self.st().gpus.len() > 1 {
                    v.push(Card::Adapters);
                }
                v
            }
            Dev::Disk(_) => {
                let mut v = vec![Card::VolApps, Card::Health, Card::Space, Card::DriveFacts];
                let n = self.view_disk().unwrap_or(u32::MAX);
                let nvme = self.st().disk(n).is_some_and(|x| x.extra.nvme);
                if !nvme && !self.st().admin && self.st().disk(n).is_none_or(|x| x.health.is_none()) {
                    v.push(Card::Admin);
                }
                v
            }
            Dev::Display(_) => vec![Card::Signal, Card::Link, Card::Hdr, Card::Panel],
            Dev::Net => vec![Card::Path, Card::Outages, Card::AdapterFacts, Card::Wifi, Card::AppTraffic, Card::Conns, Card::Traffic, Card::NetList],
            Dev::Battery => vec![Card::Capacity, Card::BatLive],
            Dev::Bluetooth | Dev::Addons => Vec::new(),
        }
    }

    /// Height a card needs at width `w`.
    pub(super) fn card_h(&self, c: Card, w: i32) -> i32 {
        let s = |v: i32| self.sc(v);
        let head = s(46);
        let foot = s(16);
        let kv_rows = |n: usize, w: i32| {
            let cols = ((w - s(32)) / s(150)).clamp(1, 3) as usize;
            // One row at least: "Not reported on this PC".
            n.max(1).div_ceil(cols) as i32 * s(56)
        };
        let body = match c {
            Card::CoreMap => {
                let n = self.det.core_pct.len().max(1) as i32;
                let cols = ((w - s(32)) / s(58)).clamp(1, 16);
                (n + cols - 1) / cols * s(58) + s(30)
            }
            Card::Chip => kv_rows(self.chip_facts().len(), w),
            Card::Power => kv_rows(self.power_facts().len(), w),
            Card::Apps(_) => APP_ROWS as i32 * s(30),
            Card::Clock => s(150),
            Card::MemMap => s(36 + 18) + 4 * s(24),
            Card::Commit => kv_rows(self.commit_facts().len(), w) + s(12 + 80),
            Card::Sticks => self.dimm_h(w - s(32)) + s(10) + if self.xmp_note().is_some() { s(40) } else { 0 },
            Card::VramApps => APP_ROWS as i32 * s(30) + s(40),
            Card::Engines => self.det.engines.len().max(1) as i32 * s(26),
            Card::GpuHealth => kv_rows(self.gpu_facts().len(), w),
            Card::Adapters => self.st().gpus.len().max(1) as i32 * s(44),
            Card::Health => s(120) + s(8),
            Card::DriveFacts => kv_rows(self.drive_facts().len(), w),
            Card::VolApps => APP_ROWS as i32 * s(30) + if self.live().vol_apps_state == AppNet::NeedsAdmin { s(44) } else { 0 },
            Card::Space => s(34) + SPACE_ROWS as i32 * s(30),
            Card::Signal => s(72),
            Card::Link => kv_rows(self.link_facts().len(), w),
            Card::Hdr => s(150),
            Card::Panel => kv_rows(self.panel_facts().len(), w),
            Card::Path => s(56 + 8) + 5 * s(22),
            Card::Outages => self.outages().len().clamp(1, 8) as i32 * s(26) + s(40),
            Card::AdapterFacts => kv_rows(self.net_facts().len(), w),
            Card::Wifi => kv_rows(self.wifi_facts().len().max(1), w) + s(24),
            Card::Conns => APP_ROWS as i32 * s(30),
            Card::AppTraffic => APP_ROWS as i32 * s(30),
            Card::Traffic => s(130),
            Card::NetList => self.det.adapters.len().max(1) as i32 * s(84) - s(8),
            Card::Capacity => s(40 + 28) + kv_rows(self.bat_facts().len(), w),
            Card::BatLive => kv_rows(self.bat_live().len(), w),
            Card::Admin => s(96),
        };
        head + body + foot
    }

    // ------------------------------------------------------------------ layout

    /// Lay a device page out; returns the bottom.
    pub(super) fn layout_dev(&mut self, l: i32, r: i32, y0: i32) -> i32 {
        let Some(dev) = self.view else { return y0 };
        let gap = self.sc(12);
        let w = r - l;
        let mut y = y0;
        // Tabs row: Overview, then every device; the range control on the right.
        let th = self.sc(30);
        let bt = dev == Dev::Bluetooth;
        let ad = dev == Dev::Addons;
        // The Bluetooth page has no chart: its layout switch takes the range control's place.
        // The Add-ons page has neither.
        let segw = self.sc(if bt { 54 } else { 40 });
        let nseg = if bt { btpage::BT_LAYOUTS.len() } else if ad { 0 } else { RANGES.len() } as i32;
        let rx = r - segw * nseg - self.sc(4);
        let mut x = rx;
        let segs: Vec<Hit> = if bt { (0..nseg as u8).map(Hit::BtLayout).collect() } else if ad { Vec::new() } else { RANGES.iter().map(|x| Hit::Range(x.1)).collect() };
        for h in segs {
            self.hits.push((Rect { l: x, t: y + self.sc(3), r: x + segw, b: y + th - self.sc(3) }, h));
            x += segw;
        }
        // Not elevated: a standing way to unlock the admin-only details, left of the range control.
        let first_r = if is_admin() {
            rx - self.sc(12)
        } else {
            let aw = self.fit_w(172, "Run as administrator", self.sc(26 + 4));
            let b = Rect { l: rx - self.sc(12) - aw, t: y + self.sc(2), r: rx - self.sc(12), b: y + th - self.sc(2) };
            self.hits.push((b, Hit::RunAdmin(0)));
            b.l - self.sc(12)
        };
        self.dp.tabs.clear();
        let mut tx = l;
        let mut ty = y;
        let back_w = self.sc(104);
        self.hits.push((Rect { l: tx, t: ty, r: tx + back_w, b: ty + th }, Hit::Overview));
        tx += back_w + self.sc(8);
        let devs = self.devices();
        for d in devs {
            let label = dev_label(self, d);
            let tw = crate::render::measure_text(self.tab_font, &label).0 + self.sc(24);
            let limit = if ty == y0 { first_r } else { r };
            if tx + tw > limit && tx > l {
                tx = l;
                ty += th + self.sc(6);
            }
            let rc = Rect { l: tx, t: ty, r: tx + tw, b: ty + th };
            self.dp.tabs.push((d, rc));
            self.hits.push((rc, Hit::Open(d)));
            tx += tw + self.sc(6);
        }
        y = ty + th + gap;
        // Verdict.
        self.dp.verdict = Rect { l, t: y, r, b: y + self.sc(78) };
        y += self.dp.verdict.h() + gap;
        self.dp.bt = btpage::BtLayout::default();
        self.dp.addons = addonpage::AddonLayout::default();
        if ad {
            self.dp.chart = Rect::default();
            self.dp.cards.clear();
            self.dp.units.clear();
            self.dp.part = Rect::default();
            return self.layout_addons(l, r, y);
        }
        if bt {
            self.dp.chart = Rect::default();
            self.dp.cards.clear();
            let v = self.dp.verdict;
            let bw = self.fit_w(150, "Bluetooth settings", self.sc(8));
            let bs = Rect { l: v.r - self.sc(16) - bw, t: v.t + self.sc(24), r: v.r - self.sc(16), b: v.t + self.sc(54) };
            self.hits.push((bs, Hit::BtSettings));
            // Debug report button left of it, when the card is wide enough for both.
            let dw = self.sc(120);
            let mut x = bs.l;
            if x - self.sc(8) - dw > v.l + self.sc(260) {
                self.hits.push((Rect { l: x - self.sc(8) - dw, r: x - self.sc(8), ..bs }, Hit::BtDebug));
                x -= self.sc(8) + dw;
            }
            // The earbud fix, left of those.
            if self.bt_action().is_some() && x - self.sc(8) - dw > v.l + self.sc(260) {
                self.hits.push((Rect { l: x - self.sc(8) - dw, r: x - self.sc(8), ..bs }, Hit::BtFix));
                x -= self.sc(8) + dw;
            }
            let mw = self.sc(140);
            if self.bt_module_label().is_some() && x - self.sc(8) - mw > v.l + self.sc(260) {
                self.hits.push((Rect { l: x - self.sc(8) - mw, r: x - self.sc(8), ..bs }, Hit::BtModule));
            }
            return self.layout_bt(l, r, y);
        }
        // Chart.
        // The chart grows taller on a wide window (11 % of the width, to 380 DIP).
        let ch = if w < self.sc(560) { self.sc(200) } else { self.sc(CHART_H).max((w * 11 / 100).min(self.sc(CHART_MAX_H))) };
        self.dp.units.clear();
        match dev {
            Dev::Disk(_) => {
                let units = self.drive_nums().into_iter().map(Dev::Disk).collect();
                let h = self.drive_card_h();
                return self.layout_units(l, r, y, units, h, ch);
            }
            Dev::Display(_) => {
                let units = (0..self.screen_count() as u32).map(Dev::Display).collect();
                let h = self.screen_card_h();
                return self.layout_units(l, r, y, units, h, ch);
            }
            _ => {}
        }
        // The part itself left of the chart, as wide as its content (it differs per page);
        // the chart takes the rest. A narrow window puts it above the chart.
        self.dp.part = Rect::default();
        let mut chart_l = l;
        if self.part_info().is_some() {
            if w >= self.sc(PART_SIDE_MIN) {
                let pw = self.part_w(ch).min(w / 2);
                self.dp.part = Rect { l, t: y, r: l + pw, b: y + ch };
                chart_l = l + pw + gap;
            } else {
                let ph = self.sc(PART_STACK_H);
                self.dp.part = Rect { l, t: y, r, b: y + ph };
                y += ph + gap;
            }
        }
        if !self.dp.part.is_empty() {
            let part = self.dp.part;
            self.pin_card(hover::Item::Part(dev), part);
        }
        self.dp.chart = Rect { l: chart_l, t: y, r, b: y + ch };
        self.pin_card(hover::Item::Chart(dev), self.dp.chart);
        self.hits.push((self.dp.chart, Hit::Spike));
        y += ch + gap;
        let cards = self.cards_for(dev);
        self.masonry(l, r, y, cards)
    }

    /// Drives / Displays page: a card per unit in rows of equal cards `h` tall (1-4 a row, by
    /// width); the open one's chart and cards right under its row, then the remaining rows.
    fn layout_units(&mut self, l: i32, r: i32, y0: i32, nums: Vec<Dev>, h: i32, ch: i32) -> i32 {
        let gap = self.sc(12);
        let w = r - l;
        self.dp.part = Rect::default();
        let sel = self.view;
        let n = nums.len().max(1) as i32;
        let fit = ((w + gap) / (self.sc(DRIVE_MIN_W) + gap)).clamp(1, 4);
        // Balanced rows: 5 drives in a 4-wide window are 3 + 2, not 4 + 1.
        let rows = (n + fit - 1) / fit;
        let cols = ((n + rows - 1) / rows).max(1) as usize;
        let mut y = y0;
        let mut detail = false;
        for chunk in nums.chunks(cols) {
            let k = chunk.len() as i32;
            let cw = (w - gap * (k - 1)) / k;
            for (i, &d) in chunk.iter().enumerate() {
                let x0 = l + i as i32 * (cw + gap);
                let x1 = if i as i32 == k - 1 { r } else { x0 + cw };
                let rc = Rect { l: x0, t: y, r: x1, b: y + h };
                self.dp.units.push((d, rc));
                match d {
                    Dev::Disk(n) => self.pin_card(hover::Item::Drive(n), rc),
                    Dev::Display(i) => self.pin_card(hover::Item::Screen(i), rc),
                    _ => {}
                }
                self.hits.push((rc, Hit::Open(d)));
            }
            y += h + gap;
            if sel.is_some_and(|s| chunk.contains(&s)) {
                y = self.layout_drive_detail(l, r, y, ch);
                detail = true;
            }
        }
        if !detail {
            y = self.layout_drive_detail(l, r, y, ch);
        }
        y
    }

    /// The open drive's chart and cards, from `y`; returns the bottom.
    fn layout_drive_detail(&mut self, l: i32, r: i32, y: i32, ch: i32) -> i32 {
        self.dp.chart = Rect { l, t: y, r, b: y + ch };
        if let Some(d) = self.view {
            self.pin_card(hover::Item::Chart(d), self.dp.chart);
        }
        self.hits.push((self.dp.chart, Hit::Spike));
        let cards = self.view.map_or(Vec::new(), |d| self.cards_for(d));
        self.masonry(l, r, y + ch + self.sc(12), cards)
    }

    /// Height of every drive card: room for the most drive letters any drive has (2 at least),
    /// so the cards of a row line up.
    pub(super) fn drive_card_h(&self) -> i32 {
        self.sc(16 + DRIVE_ICON + 14) + self.drive_vrows() * self.sc(22) + self.sc(14 + 48 + 30 + 48 + 12 + 14 + 16)
    }

    /// Letter rows every drive card keeps room for: the most any drive has, 2 to 4.
    fn drive_vrows(&self) -> i32 {
        let most = self.drive_nums().into_iter().map(|n| self.disk_vols(n).len()).max().unwrap_or(0);
        most.clamp(2, 4) as i32
    }

    /// Volumes of disk `n`, by letter.
    fn disk_vols(&self, n: u32) -> Vec<&crate::sensors::hw::Vol> {
        let mut v: Vec<_> = self.det.hw.vols.iter().filter(|v| v.disk == Some(n)).collect();
        v.sort_by(|a, b| a.letter.cmp(&b.letter));
        v
    }

    /// Read and write history of disk `n` (bytes/s, newest last).
    fn disk_hist(&self, n: u32) -> (Vec<f32>, Vec<f32>) {
        let key = format!("Disk {n}");
        let s = self.disks.iter().find(|s| s.key == key).or_else(|| self.det.disks.iter().position(|x| x.num == Some(n)).and_then(|i| self.disks.get(i)));
        s.map_or((Vec::new(), Vec::new()), |s| (s.a.iter().copied().collect(), s.b.iter().copied().collect()))
    }

    /// Drives whose icon moves at their activity now.
    pub(super) fn moving_drives(&self) -> Vec<u32> {
        self.drive_nums()
            .into_iter()
            .filter(|&n| {
                let act = self.det.disks.iter().find(|x| x.num == Some(n)).map_or(0.0, |x| x.active);
                self.disk_glyph(n).moves(&Live { v: act, ..Live::default() })
            })
            .collect()
    }

    /// Drives page: the band of the drive cards whose icons move (the host repaints just it).
    pub(super) fn drives_band(&self) -> Option<Rect> {
        let moving = self.moving_drives();
        let mut it = self.dp.units.iter().filter(|x| matches!(x.0, Dev::Disk(n) if moving.contains(&n))).map(|x| x.1);
        let first = it.next()?;
        Some(it.fold(first, |a, b| Rect { l: a.l.min(b.l), t: a.t.min(b.t), r: a.r.max(b.r), b: a.b.max(b.b) }))
    }

    /// Cards in masonry from `y`: 1-4 columns, 6 on a wide window (each card goes to the
    /// shortest column); returns the bottom.
    fn masonry(&mut self, l: i32, r: i32, y: i32, cards: Vec<Card>) -> i32 {
        let gap = self.sc(12);
        let w = r - l;
        let cols = sec_cols(w, self.dpi);
        let colw = (w - gap * (cols - 1)) / cols;
        let mut tops = vec![y; cols as usize];
        self.dp.cards.clear();
        // Fewer cards than columns: they share the width.
        let cols_used = cols.min(cards.len().max(1) as i32);
        let colw = if cols_used < cols { (w - gap * (cols_used - 1)) / cols_used } else { colw };
        for c in cards {
            let (ci, _) = tops.iter().enumerate().take(cols_used as usize).min_by_key(|(_, t)| **t).unwrap_or((0, &y));
            let x0 = l + ci as i32 * (colw + gap);
            let x1 = if ci as i32 == cols_used - 1 { r } else { x0 + colw };
            let h = self.card_h(c, x1 - x0);
            let rc = Rect { l: x0, t: tops[ci], r: x1, b: tops[ci] + h };
            tops[ci] = rc.b + gap;
            self.dp.cards.push((c, rc));
        }
        // Even out the column bottoms: the last card of each column grows to the tallest.
        let bottom = tops.iter().copied().max().unwrap_or(y);
        for ci in 0..cols_used as usize {
            let x0 = l + ci as i32 * (colw + gap);
            if let Some(last) = self.dp.cards.iter_mut().filter(|(_, rc)| rc.l == x0).last() {
                last.1.b = bottom - gap;
            }
        }
        let cards = self.dp.cards.clone();
        for (c, rc) in cards {
            self.card_hits(c, rc);
        }
        bottom
    }

    fn card_hits(&mut self, c: Card, r: Rect) {
        let dpi = self.dpi as i32;
        let s = move |v: i32| (v * dpi + 48) / 96;
        if let Some(d) = self.view {
            self.pin_card(hover::Item::Card(d, c), r);
            self.pin_facts(d, c, r);
        }
        match c {
            Card::NetList => {
                for i in 0..self.det.adapters.len() {
                    self.pin(hover::Item::Net(i), r.r - s(12), r.t + s(46) + i as i32 * s(84));
                }
            }
            Card::Apps(k) => {
                let rows = self.app_rows(k);
                for (i, row) in rows.iter().enumerate() {
                    let t = r.t + s(46) + i as i32 * s(30);
                    self.hits.push((Rect { l: r.l + s(8), t, r: r.r - s(8), b: t + s(30) }, Hit::Proc(row.0)));
                }
            }
            Card::VramApps => {
                for (i, row) in self.vram_rows().iter().enumerate() {
                    let t = r.t + s(46) + i as i32 * s(30);
                    self.hits.push((Rect { l: r.l + s(8), t, r: r.r - s(8), b: t + s(30) }, Hit::Proc(row.0)));
                }
            }
            Card::Conns => {
                for (i, row) in self.conn_rows().iter().enumerate() {
                    let t = r.t + s(46) + i as i32 * s(30);
                    self.hits.push((Rect { l: r.l + s(8), t, r: r.r - s(8), b: t + s(30) }, Hit::Proc(row.0)));
                }
            }
            Card::Outages => {
                let cw = self.fit_w(120, "Copy for my ISP", s(12));
                let b = Rect { l: r.r - s(16 + 28) - cw, t: r.t + s(12), r: r.r - s(16 + 28), b: r.t + s(36) };
                self.hits.push((b, Hit::CopyOutages));
            }
            Card::Admin => {
                let b = Rect { l: r.l + s(16), t: r.b - s(16) - s(32), r: r.l + s(16) + s(200), b: r.b - s(16) };
                self.hits.push((b, Hit::Elevate));
            }
            Card::Space => {
                // Scan / rescan button in the header, an "up" row, then the folders.
                self.hits.push((Rect { l: r.r - s(16) - s(96), t: r.t + s(12), r: r.r - s(16), b: r.t + s(36) }, Hit::Scan));
                if self.dp.scan.is_none() && !is_admin() {
                    self.hits.push((Rect { l: r.l + s(16), t: r.t + s(46 + 30), r: r.l + s(16) + s(200), b: r.t + s(46 + 30 + 32) }, Hit::RunAdmin(1)));
                }
                if self.dp.scan_tree.is_some() {
                    if self.dp.scan_dir != 0 {
                        self.hits.push((Rect { l: r.l + s(8), t: r.t + s(46), r: r.r - s(8), b: r.t + s(46 + 28) }, Hit::FolderUp));
                    }
                    let rows: Vec<(u32, bool)> = self.dp.scan_rows.iter().map(|e| (e.id, e.is_files_here)).collect();
                    for (i, (id, files)) in rows.into_iter().enumerate() {
                        if !files {
                            let t = r.t + s(46 + 34) + i as i32 * s(30);
                            self.hits.push((Rect { l: r.l + s(8), t, r: r.r - s(8), b: t + s(30) }, Hit::Folder(id)));
                        }
                    }
                }
            }
            Card::VolApps => {
                for (i, row) in self.vol_app_rows().iter().enumerate() {
                    let t = r.t + s(46) + i as i32 * s(30);
                    self.hits.push((Rect { l: r.l + s(8), t, r: r.r - s(8), b: t + s(30) }, Hit::Proc(row.0)));
                }
                if self.live().vol_apps_state == AppNet::NeedsAdmin {
                    let b = Rect { l: r.l + s(16), t: r.b - s(16) - s(32), r: r.l + s(16) + s(200), b: r.b - s(16) };
                    self.hits.push((b, Hit::RunAdmin(2)));
                }
            }
            Card::AppTraffic => {
                if self.live().app_net_state == AppNet::NeedsAdmin {
                    let b = Rect { l: r.l + s(16), t: r.b - s(16) - s(32), r: r.l + s(16) + s(200), b: r.b - s(16) };
                    self.hits.push((b, Hit::Elevate));
                } else {
                    for (i, row) in self.traffic_rows().iter().enumerate() {
                        let t = r.t + s(46) + i as i32 * s(30);
                        self.hits.push((Rect { l: r.l + s(8), t, r: r.r - s(8), b: t + s(30) }, Hit::Proc(row.0)));
                    }
                }
            }
            _ => {}
        }
    }

    /// The facts a card lists, in order.
    pub(super) fn card_facts(&self, c: Card) -> Vec<(&'static str, String)> {
        match c {
            Card::Chip => self.chip_facts(),
            Card::Power => self.power_facts(),
            Card::Commit => self.commit_facts(),
            Card::GpuHealth => self.gpu_facts(),
            Card::DriveFacts => self.drive_facts(),
            Card::Health => self.health_facts(),
            Card::Link => self.link_facts(),
            Card::Hdr => self.hdr_facts(),
            Card::Panel => self.panel_facts(),
            Card::AdapterFacts => self.net_facts(),
            Card::Wifi => self.wifi_facts(),
            Card::Capacity => self.bat_facts(),
            Card::BatLive => self.bat_live(),
            _ => Vec::new(),
        }
    }

    /// Where a card's fact tiles are, with their labels (as `dev_card` draws them).
    pub(super) fn fact_rects(&self, c: Card, r: Rect) -> Vec<(Rect, &'static str)> {
        let facts = self.card_facts(c);
        if facts.is_empty() {
            return Vec::new();
        }
        let (l, rr) = (r.l + self.sc(16), r.r - self.sc(16));
        let y = r.t + self.sc(46);
        let (l, y, w, cols, n) = match c {
            Card::Health => {
                let (l, cols) = self.health_grid(r);
                (l, y, rr - l, cols, facts.len().min(cols as usize * 2))
            }
            Card::Hdr => {
                let w = rr - l - self.hdr_tri(rr - l);
                (l, y, w, (w / self.sc(120)).clamp(1, 2), facts.len())
            }
            _ => {
                let y = match c {
                    Card::Wifi if self.live().wifi.as_ref().is_none_or(|w| w.location_blocked) => y + self.sc(24),
                    Card::Capacity => y + self.sc(40),
                    _ => y,
                };
                (l, y, rr - l, ((rr - l) / self.sc(150)).clamp(1, 3), facts.len())
            }
        };
        self.kv_rects(l, y, w, cols, n).into_iter().zip(facts).map(|(r, f)| (r, f.0)).collect()
    }

    /// Whose fact it is, for the hover window's label ("CPU", "C:", "LG ULTRAGEAR").
    pub(super) fn fact_owner(&self, d: Dev) -> String {
        match d {
            Dev::Disk(n) => self.disk_letters(n).first().map_or_else(|| self.drive_name(n), |c| format!("{}:", *c as char)),
            Dev::Display(i) => self.screen_info(i).name,
            d => dev_label(self, d).to_uppercase(),
        }
    }

    /// Health facts of the open drive.
    fn health_facts(&self) -> Vec<(&'static str, String)> {
        let Some(h) = self.view_disk().and_then(|n| self.st().disk(n)).and_then(|x| x.health.as_ref()) else { return Vec::new() };
        let days = (h.power_on_hours as f64 / 24.0).max(1.0);
        let daily = h.written_bytes as f64 / days;
        let mut items: Vec<(&'static str, String)> = Vec::new();
        if let Some(t) = h.temp_c {
            items.push(("TEMPERATURE", format!("{t} \u{00B0}C")));
        }
        items.push(("WRITTEN", fmt::bytes(h.written_bytes.min(u128::from(u64::MAX)) as u64)));
        items.push(("PER DAY", fmt::bytes(daily as u64)));
        items.push(("POWERED ON", format!("{} h", group(h.power_on_hours))));
        items.push(("SPARE", format!("{}%", h.spare)));
        items.push(("ERRORS", h.media_errors.to_string()));
        if let Some(y2) = crate::sensors::deep::disk::forecast(h, daily) {
            items.push(("YEARS LEFT", format!("about {:.0}", y2.min(99.0))));
        }
        items.push(("UNSAFE OFFS", h.unsafe_shutdowns.to_string()));
        items
    }

    /// Left edge and columns of the health card's facts (right of its ring).
    fn health_grid(&self, r: Rect) -> (i32, i32) {
        let kx = r.l + self.sc(16) + self.sc(124);
        (kx, ((r.r - self.sc(16) - kx) / self.sc(130)).clamp(1, 3))
    }

    /// Brightness and colour of the open screen.
    fn hdr_facts(&self) -> Vec<(&'static str, String)> {
        let Some(s) = self.screen() else { return Vec::new() };
        let mut items: Vec<(&'static str, String)> = Vec::new();
        if let Some(n) = s.max_nits.filter(|n| *n > 0.0) {
            items.push(("PEAK", format!("{:.0} nits", n)));
        }
        if let Some(n) = s.max_full_frame_nits.filter(|n| *n > 0.0) {
            items.push(("FULL SCREEN", format!("{:.0} nits", n)));
        }
        if let Some(n) = s.min_nits.filter(|n| *n > 0.0) {
            items.push(("BLACK", format!("{:.3} nits", n)));
        }
        if let Some(p) = s.primaries {
            let (srgb, p3) = display::gamut_cover(&p);
            items.push(("SRGB", format!("{:.0}%", srgb)));
            items.push(("DCI-P3", format!("{:.0}%", p3)));
        }
        items
    }

    /// Width the colour triangle takes of `w` px (0 = none).
    fn hdr_tri(&self, w: i32) -> i32 {
        if self.screen().is_some_and(|s| s.primaries.is_some()) && w > self.sc(320) {
            self.sc(110) + self.sc(16)
        } else {
            0
        }
    }

    // ------------------------------------------------------------------ data helpers

    /// Top apps by sort key (0 CPU, 1 memory, 2 disk, 3 GPU): (pid, title, value text, fraction).
    fn app_rows(&self, k: u8) -> Vec<(u32, String, String, f32)> {
        let mut by: HashMap<String, (u32, f64, u32)> = HashMap::new();
        for p in &self.det.procs {
            let v = match k {
                0 => f64::from(p.cpu),
                1 => p.mem as f64,
                2 => p.io,
                _ => f64::from(p.gpu),
            };
            let e = by.entry(p.name.to_lowercase()).or_insert((p.pid, 0.0, 0));
            e.1 += v;
            e.2 += 1;
            if e.2 == 1 {
                e.0 = p.pid;
            }
        }
        let mut v: Vec<(String, (u32, f64, u32))> = by.into_iter().filter(|(_, x)| x.1 > 0.0).collect();
        v.sort_by(|a, b| b.1 .1.partial_cmp(&a.1 .1).unwrap_or(std::cmp::Ordering::Equal));
        v.truncate(APP_ROWS);
        let max = match k {
            0 | 3 => 100.0,
            _ => v.first().map_or(1.0, |x| x.1 .1).max(1.0),
        };
        v.into_iter()
            .map(|(key, (pid, val, n))| {
                let name = self.names.get(&key).cloned().unwrap_or_else(|| appname::bare(&key).to_string());
                let name = if n > 1 { format!("{name} ({n})") } else { name };
                let t = match k {
                    0 | 3 => format!("{:.1}%", val.min(100.0)),
                    1 => fmt::bytes(val as u64),
                    _ => fmt::rate(val),
                };
                (pid, name, t, (val / max) as f32)
            })
            .collect()
    }

    /// Apps reading or writing the open drive letter (ETW), grouped by app like `app_rows`;
    /// all-disk totals while the per-drive counter is not running.
    fn vol_app_rows(&self) -> Vec<(u32, String, String, f32)> {
        let (Some(n), AppNet::On) = (self.view_disk(), self.live().vol_apps_state) else { return self.app_rows(2) };
        let letters = self.disk_letters(n);
        let mut by: HashMap<String, (u32, f64, u32)> = HashMap::new();
        for a in self.live().vol_apps.iter().filter(|a| letters.contains(&a.letter)) {
            let key = self.det.procs.iter().find(|p| p.pid == a.pid).map_or_else(|| if a.pid == 4 { "system".to_string() } else { format!("pid {}", a.pid) }, |p| p.name.to_lowercase());
            let e = by.entry(key).or_insert((a.pid, 0.0, 0));
            e.1 += a.read_bps + a.write_bps;
            e.2 += 1;
        }
        let mut v: Vec<(String, (u32, f64, u32))> = by.into_iter().filter(|(_, x)| x.1 > 0.0).collect();
        v.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1));
        v.truncate(APP_ROWS);
        let max = v.first().map_or(1.0, |x| x.1 .1).max(1.0);
        v.into_iter()
            .map(|(key, (pid, val, n))| {
                let name = if self.det.procs.iter().any(|p| p.pid == pid) { self.names.get(&key).cloned().unwrap_or_else(|| appname::bare(&key).to_string()) } else { self.proc_title(pid) };
                let name = if n > 1 { format!("{name} ({n})") } else { name };
                (pid, name, fmt::rate(val), (val / max) as f32)
            })
            .collect()
    }

    fn proc_title(&self, pid: u32) -> String {
        self.det.procs.iter().find(|p| p.pid == pid).map_or(format!("PID {pid}"), |p| self.title_of(&p.name, &p.name.to_lowercase()))
    }

    /// Apps by dedicated video memory: (pid, title, dedicated, shared).
    fn vram_rows(&self) -> Vec<(u32, String, u64, u64)> {
        let mut v: Vec<(u32, u64, u64)> = Vec::new();
        for (pid, _, ded, sh) in &self.live().gpu_mem {
            match v.iter_mut().find(|x| x.0 == *pid) {
                Some(x) => {
                    x.1 += ded;
                    x.2 += sh;
                }
                None => v.push((*pid, *ded, *sh)),
            }
        }
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v.truncate(APP_ROWS);
        v.into_iter().filter(|x| x.1 + x.2 > 0).map(|(pid, d, s)| (pid, self.proc_title(pid), d, s)).collect()
    }

    /// Apps by network bytes: (pid, title, "down / up" text, fraction of the busiest).
    fn traffic_rows(&self) -> Vec<(u32, String, String, f32)> {
        let v = &self.live().app_net;
        let top = v.first().map_or(0.0, |a| a.down_bps + a.up_bps).max(1.0);
        v.iter()
            .filter(|a| a.down_bps + a.up_bps > 0.0)
            .take(APP_ROWS)
            .map(|a| (a.pid, self.proc_title(a.pid), format!("\u{25BC} {}  \u{25B2} {}", fmt::rate(a.down_bps), fmt::rate(a.up_bps)), ((a.down_bps + a.up_bps) / top) as f32))
            .collect()
    }

    /// Apps with network connections: (pid, title, established, remote hosts).
    fn conn_rows(&self) -> Vec<(u32, String, usize, String)> {
        let mut v = net::by_app(&self.live().conns);
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v.truncate(APP_ROWS);
        v.into_iter().map(|(pid, n, hosts)| (pid, self.proc_title(pid), n, hosts.join(", "))).collect()
    }

    fn outages(&self) -> Vec<net::Outage> {
        self.live().ping.as_ref().map_or(Vec::new(), |p| p.outages.clone())
    }

    /// Text for the "copy for my provider" button.
    pub fn outage_text(&self) -> String {
        net::outage_text(&self.outages())
    }

    fn screen(&self) -> Option<&display::Screen> {
        match self.view {
            Some(Dev::Display(i)) => self.st().screens.get(i as usize),
            _ => None,
        }
    }

    fn dev_vols(&self) -> Vec<&crate::sensors::hw::Vol> {
        match self.view {
            Some(Dev::Disk(n)) => self.det.hw.vols.iter().filter(|v| v.disk == Some(n)).collect(),
            _ => Vec::new(),
        }
    }

    fn chip_facts(&self) -> Vec<(&'static str, String)> {
        let d = &self.det;
        let mut v: Vec<(&'static str, String)> = vec![("CORES / THREADS", format!("{} / {}", d.cores, d.logical))];
        if d.base_mhz > 0.0 {
            v.push(("BASE SPEED", ghz(d.base_mhz)));
        }
        if let Some(t) = &self.st().topo {
            for c in &t.caches {
                let k = match (c.level, c.kind) {
                    (1, "Data") => "L1 DATA",
                    (1, "Instruction") => "L1 CODE",
                    (2, _) => "L2 PER CORE",
                    (3, _) => "L3",
                    _ => continue,
                };
                v.push((k, fmt::bytes(c.size)));
            }
            if t.sockets > 1 {
                v.push(("SOCKETS", t.sockets.to_string()));
            }
            if t.hybrid {
                let p = t.cores.iter().filter(|c| c.efficiency_class == t.cores.iter().map(|x| x.efficiency_class).max().unwrap_or(0)).count();
                v.push(("CORE TYPES", format!("{} P + {} E", p, t.cores.len() - p)));
            }
            if let Some(i) = t.vcache_group {
                let mb = t.l3.get(i).map_or(0, |x| x.0);
                v.push(("3D V-CACHE", format!("CCD {} \u{00B7} {}", i, fmt::bytes(mb))));
            }
            if let Some(vt) = t.virtualization {
                v.push(("VIRTUALIZATION", if vt { "On".into() } else { "Off".into() }));
            }
        } else if d.l3 > 0 {
            v.push(("L3", fmt::bytes(d.l3)));
        }
        v
    }

    fn power_facts(&self) -> Vec<(&'static str, String)> {
        let s = &self.snap;
        let lv = self.live();
        let mut v: Vec<(&'static str, String)> = Vec::new();
        if let Some(p) = &self.st().power {
            v.push(("POWER MODE", p.overlay.to_string()));
            if !p.plan.is_empty() {
                v.push(("POWER PLAN", p.plan.clone()));
            }
        }
        v.push(("SPEED LIMIT", s.cpu_perf_limit.map_or("\u{2013}".into(), |l| if l >= 99.0 { "None".into() } else { format!("{:.0}%", l) })));
        if let Some(t) = s.thermal_passive_limit.filter(|t| *t < 99.0) {
            v.push(("HEAT LIMIT", format!("{:.0}%", t)));
        }
        v.push(("PERFORMANCE", s.cpu_perf_pct.map_or("\u{2013}".into(), |p| format!("{:.0}%", p))));
        if let Some(i) = lv.interrupt_pct {
            v.push(("INTERRUPTS", format!("{:.1}%", i)));
        }
        if let Some(i) = lv.dpc_pct {
            v.push(("DPC", format!("{:.1}%", i)));
        }
        if let Some(c) = lv.ctx_switches {
            v.push(("SWITCHES", format!("{} /s", group(c as u64))));
        }
        if let Some(q) = lv.queue {
            v.push(("WAITING", format!("{:.0} threads", q)));
        }
        v
    }

    fn commit_facts(&self) -> Vec<(&'static str, String)> {
        let d = &self.det;
        let s = &self.snap;
        let mut v = vec![
            ("COMMITTED", of(&fmt::bytes(d.commit), &fmt::bytes(d.commit_limit))),
            ("AVAILABLE", fmt::bytes(s.ram_total.saturating_sub(s.ram_used))),
            ("HARD FAULTS", d.hard_faults.map_or("\u{2013}".into(), |v| format!("{:.0} /s", v))),
            ("PAGED POOL", fmt::bytes(d.paged)),
            ("NON-PAGED", fmt::bytes(d.nonpaged)),
        ];
        let installed = self.det.hw.dimms.iter().map(|x| x.size).sum::<u64>();
        if installed > s.ram_total {
            v.push(("RESERVED", fmt::bytes(installed - s.ram_total)));
        }
        v
    }

    /// "Running 4800, kit rated 6000" when the fast memory profile looks off.
    fn xmp_note(&self) -> Option<(u32, u32)> {
        let hw = &self.det.hw;
        let cur = hw.dimms.iter().filter(|d| d.size > 0).map(|d| d.speed).max()?;
        if cur == 0 {
            return None;
        }
        let rated = hw.dimms.iter().filter(|d| d.size > 0).map(|d| d.rated.max(kit_speed(&d.part).unwrap_or(0))).max()?;
        (rated > cur + 100).then_some((cur, rated))
    }

    fn gpu_facts(&self) -> Vec<(&'static str, String)> {
        let mut v: Vec<(&'static str, String)> = Vec::new();
        let d = &self.det;
        if d.vram_total > 0 {
            v.push(("VIDEO MEMORY", fmt::bytes(d.vram_total)));
        }
        if let Some(a) = self.main_gpu() {
            if let Some(p) = a.pcie {
                let ok = p.gen >= p.max_gen && p.width >= p.max_width;
                let t = format!("Gen{} x{} of Gen{} x{}", p.gen, p.width, p.max_gen, p.max_width);
                v.push(("SLOT LINK", if ok { t } else { format!("{t} (idle?)") }));
            }
            if let Some(h) = a.hags {
                v.push(("GPU SCHEDULING", if h { "On".into() } else { "Off".into() }));
            }
            if !a.driver_version.is_empty() {
                v.push(("DRIVER", a.driver_version.clone()));
            }
            if !a.driver_date.is_empty() {
                v.push(("DRIVER DATE", a.driver_date.clone()));
            }
            if let Some(p) = self.live().gpu_perf.iter().find(|x| x.0 == a.luid).map(|x| &x.1) {
                if let Some(t) = p.temp_c {
                    v.push(("TEMPERATURE", format!("{:.0} \u{00B0}C", t)));
                }
                if let Some(f) = p.fan_rpm.filter(|f| *f > 0) {
                    v.push(("FAN", format!("{} rpm", group(u64::from(f)))));
                }
                if let Some(pw) = p.power_pct {
                    v.push(("POWER", format!("{:.0}% of limit", pw)));
                }
                if let Some(mh) = p.mem_mhz.filter(|m| *m > 0.0) {
                    v.push(("MEMORY CLOCK", format!("{:.0} MHz", mh)));
                }
            }
        }
        if let Some(t) = self.snap.gpu_temp.filter(|_| !v.iter().any(|x| x.0 == "TEMPERATURE")) {
            v.push(("TEMPERATURE", format!("{:.0} \u{00B0}C", t)));
        }
        v
    }

    /// The adapter the GPU page is about: the busiest discrete one, else the first.
    fn main_gpu(&self) -> Option<&crate::sensors::deep::gpu::Adapter> {
        let g = &self.st().gpus;
        g.iter().find(|a| !a.integrated).or_else(|| g.first())
    }

    fn wrong_gpu(&self) -> Vec<(u32, u64)> {
        crate::sensors::deep::gpu::wrong_gpu(&self.live().gpu_3d, &self.st().gpus)
    }

    fn drive_facts(&self) -> Vec<(&'static str, String)> {
        let Some(n) = self.view_disk() else { return Vec::new() };
        let mut v: Vec<(&'static str, String)> = Vec::new();
        if let Some(d) = self.det.hw.drive(n) {
            if !d.model.is_empty() {
                v.push(("MODEL", d.model.clone()));
            }
            let kind = match d.ssd {
                Some(true) => " SSD",
                Some(false) => " HDD",
                None => "",
            };
            v.push(("TYPE", format!("{}{}", d.bus, kind).trim().to_string()));
            if d.size > 0 {
                v.push(("SIZE", fmt::bytes(d.size)));
            }
        }
        if let Some(x) = self.st().disk(n) {
            let e = &x.extra;
            if let Some((g, w, mg, mw)) = e.pcie {
                let busy = self.det.disks.iter().find(|d| d.num == Some(n)).is_some_and(|d| d.active > 30.0);
                let full = g >= mg && w >= mw;
                let t = format!("Gen{g} x{w} of Gen{mg} x{mw}");
                v.push(("LINK", if full { format!("{t} \u{2713}") } else if busy { format!("{t} \u{26A0}") } else { t }));
            }
            if !e.firmware.is_empty() {
                v.push(("FIRMWARE", e.firmware.clone()));
            }
            if let Some(t) = e.trim {
                v.push(("TRIM", if t { "On".into() } else { "Off".into() }));
            }
            if !e.serial.is_empty() {
                v.push(("SERIAL", e.serial.clone()));
            }
        }
        if let Some(x) = self.det.disks.iter().find(|d| d.num == Some(n)) {
            v.push(("RESPONSE", format!("{:.1} ms", x.latency_ms)));
            v.push(("QUEUE", format!("{:.1}", x.queue)));
        }
        v
    }

    fn link_facts(&self) -> Vec<(&'static str, String)> {
        let Some(s) = self.screen() else { return self.basic_display_facts() };
        let mut v: Vec<(&'static str, String)> = vec![("RESOLUTION", format!("{} \u{00D7} {}", s.w, s.h)), ("REFRESH, SET", format!("{:.0} Hz", s.hz))];
        let mh = self.live().measured_hz;
        if mh > 0.0 {
            v.push(("REFRESH, MEASURED", format!("{:.1} Hz", mh)));
        }
        if let Some(b) = s.bits {
            v.push(("BIT DEPTH", format!("{b}-bit")));
        }
        if !s.encoding.is_empty() {
            v.push(("COLOUR FORMAT", s.encoding.to_string()));
        }
        v.push(("HDR", if s.hdr_on { "On".into() } else if s.hdr_supported { "Off (supported)".into() } else { "Not supported".into() }));
        if let Some(n) = s.sdr_white_nits.filter(|_| s.hdr_on) {
            v.push(("SDR WHITE", format!("{:.0} nits", n)));
        }
        if let Some(dsc) = display::dsc_guess(s) {
            v.push(("COMPRESSION (DSC)", if dsc { "Probably on".into() } else { "Not needed".into() }));
        }
        if let Some(p) = s.dpi_scale {
            v.push(("SCALING", format!("{p}%")));
        }
        v
    }

    fn basic_display_facts(&self) -> Vec<(&'static str, String)> {
        let i = match self.view {
            Some(Dev::Display(i)) => i as usize,
            _ => return Vec::new(),
        };
        let Some(d) = self.det.hw.displays.get(i) else { return Vec::new() };
        vec![("RESOLUTION", format!("{} \u{00D7} {}", d.w, d.h)), ("REFRESH", format!("{:.0} Hz", d.hz)), ("CONNECTION", d.link.clone())]
    }

    fn panel_facts(&self) -> Vec<(&'static str, String)> {
        let Some(s) = self.screen() else { return Vec::new() };
        let mut v: Vec<(&'static str, String)> = Vec::new();
        if let Some(e) = &s.edid {
            if !e.model.is_empty() {
                v.push(("MODEL", e.model.clone()));
            }
            if !e.maker.is_empty() {
                v.push(("MAKER", e.maker.clone()));
            }
            if e.year > 0 {
                v.push(("BUILT", if e.week > 0 && e.week <= 53 { format!("{}, week {}", e.year, e.week) } else { e.year.to_string() }));
            }
            if e.diag_in > 0.0 {
                v.push(("SIZE", format!("{:.1} in", e.diag_in)));
                if e.width_cm > 0 && s.w > 0 {
                    let ppi = s.w as f32 / (f32::from(e.width_cm) / 2.54);
                    v.push(("SHARPNESS", format!("{:.0} ppi", ppi)));
                }
            }
            if let Some((lo, hi)) = e.range {
                v.push(("REFRESH RANGE", format!("{lo}\u{2013}{hi} Hz")));
            }
        }
        v.push(("CONNECTOR", s.connector.to_string()));
        if let Some(g) = self.st().gpus.iter().find(|g| g.luid == s.adapter_luid) {
            v.push(("DRIVEN BY", g.name.clone()));
        }
        v
    }

    fn net_facts(&self) -> Vec<(&'static str, String)> {
        let Some(a) = self.st().adapters.iter().find(|a| a.up && !a.gateway.is_empty()).or_else(|| self.st().adapters.iter().find(|a| a.up)) else {
            return Vec::new();
        };
        let mut v: Vec<(&'static str, String)> = vec![("ADAPTER", a.alias.clone()), ("KIND", a.kind.to_string())];
        if a.link_down_bps > 0 {
            v.push(("LINK", link(a.link_down_bps)));
        }
        if let Some(ip) = a.ipv4.first() {
            v.push(("ADDRESS", ip.clone()));
        }
        if let Some(g) = a.gateway.first() {
            v.push(("ROUTER", g.clone()));
        }
        if !a.dns.is_empty() {
            v.push(("DNS", a.dns.iter().take(2).cloned().collect::<Vec<_>>().join(", ")));
        }
        if let Some(ip6) = a.ipv6.first() {
            v.push(("IPV6", ip6.clone()));
        }
        if !a.mac.is_empty() {
            v.push(("MAC", a.mac.clone()));
        }
        v.push(("SETUP", if a.dhcp { "Automatic (DHCP)".into() } else { "Manual".into() }));
        if self.st().adapters.iter().any(|x| x.up && x.kind == "VPN") {
            v.push(("VPN", "Connected".into()));
        }
        v
    }

    fn wifi_facts(&self) -> Vec<(&'static str, String)> {
        let Some(w) = &self.live().wifi else { return Vec::new() };
        let mut v: Vec<(&'static str, String)> = Vec::new();
        if let Some(s) = &w.ssid {
            v.push(("NETWORK", s.clone()));
        }
        if let Some(p) = w.signal_pct {
            v.push(("SIGNAL", match w.rssi_dbm {
                Some(d) => format!("{p}% \u{00B7} {d} dBm"),
                None => format!("{p}%"),
            }));
        }
        if let Some(b) = w.band {
            v.push(("BAND", b.to_string()));
        }
        if let Some(c) = w.channel {
            v.push(("CHANNEL", c.to_string()));
        }
        if let Some(p) = w.phy {
            v.push(("STANDARD", p.to_string()));
        }
        if let Some(r) = w.rx_mbps {
            v.push(("LINK RATE", format!("{r} Mbps")));
        }
        v
    }

    fn bat_facts(&self) -> Vec<(&'static str, String)> {
        let Some(b) = self.live().batteries.first() else { return Vec::new() };
        let mut v: Vec<(&'static str, String)> = Vec::new();
        v.push(("HOLDS NOW", format!("{:.1} Wh", b.full_mwh as f32 / 1000.0)));
        v.push(("WHEN NEW", format!("{:.1} Wh", b.design_mwh as f32 / 1000.0)));
        if let Some(c) = b.cycles {
            v.push(("CYCLES", c.to_string()));
        }
        if !b.chemistry.is_empty() {
            v.push(("CHEMISTRY", b.chemistry.clone()));
        }
        if !b.maker.is_empty() {
            v.push(("MAKER", b.maker.clone()));
        }
        if !b.name.is_empty() {
            v.push(("MODEL", b.name.clone()));
        }
        v
    }

    fn bat_live(&self) -> Vec<(&'static str, String)> {
        let Some(b) = self.live().batteries.first() else { return Vec::new() };
        let mut v: Vec<(&'static str, String)> = Vec::new();
        if let Some(r) = b.rate_mw {
            let w = r.unsigned_abs() as f32 / 1000.0;
            v.push((if r > 0 { "CHARGING AT" } else if r < 0 { "DRAINING AT" } else { "POWER" }, format!("{:.1} W", w)));
        }
        if let Some(mn) = b.minutes_left {
            v.push((if b.charging { "FULL IN" } else { "TIME LEFT" }, fmt::duration(u64::from(mn) * 60)));
        }
        if let Some(n) = b.now_mwh {
            v.push(("CHARGE", format!("{:.1} Wh", n as f32 / 1000.0)));
        }
        if let Some(mv) = b.voltage_mv {
            v.push(("VOLTAGE", format!("{:.2} V", mv as f32 / 1000.0)));
        }
        if let Some(t) = b.temp_c {
            v.push(("TEMPERATURE", format!("{:.0} \u{00B0}C", t)));
        }
        v.push(("POWER SOURCE", if b.on_ac { "Plugged in".into() } else { "Battery".into() }));
        v
    }

    // ------------------------------------------------------------------ verdicts

    /// Tone, headline and detail line for the open page.
    fn verdict(&self) -> (Tone, String, String) {
        let s = &self.snap;
        let d = &self.det;
        match self.view {
            Some(Dev::Bluetooth) => self.bt_verdict(),
            Some(Dev::Addons) => self.addons_verdict(),
            Some(Dev::Cpu) => {
                let mhz = cur_mhz(s, d);
                let parked = self.live().parked.len();
                let mut sub = Vec::new();
                if mhz > 0.0 {
                    sub.push(format!("{} now", ghz(mhz)));
                }
                if d.base_mhz > 0.0 {
                    sub.push(format!("base {}", ghz(d.base_mhz)));
                }
                if parked > 0 {
                    sub.push(format!("{parked} cores parked"));
                }
                let limit = s.cpu_perf_limit.filter(|l| *l < 95.0);
                let heat = s.thermal_passive_limit.filter(|l| *l < 95.0);
                if let Some(h) = heat {
                    return (Tone::Bad, format!("Held back to {:.0}% by heat.", h), "Windows is slowing the CPU to cool it. Check fans and airflow.".into());
                }
                if let Some(l) = limit {
                    let why = if s.battery.as_ref().is_some_and(|b| !b.on_ac) { "on battery" } else { "by the power settings" };
                    return (Tone::Warn, format!("Held back to {:.0}% {why}.", l), sub.join(" \u{00B7} "));
                }
                if s.cpu >= 90.0 {
                    let top = self.app_rows(0).into_iter().next().map_or(String::new(), |r| format!(" {} is using {}.", r.1, r.2));
                    return (Tone::Warn, format!("Busy at {:.0}%.{top}", s.cpu), sub.join(" \u{00B7} "));
                }
                (Tone::Good, "Running at full speed.".into(), sub.join(" \u{00B7} "))
            }
            Some(Dev::Mem) => {
                let avail = s.ram_total.saturating_sub(s.ram_used);
                let cache = d.standby.unwrap_or(0);
                let commit = if d.commit_limit > 0 { d.commit as f64 / d.commit_limit as f64 * 100.0 } else { 0.0 };
                let faults = d.hard_faults.unwrap_or(0.0);
                if commit >= 90.0 || (avail < s.ram_total / 20 && faults > 300.0) {
                    let top = self.app_rows(1).into_iter().next().map_or(String::new(), |r| format!(" {} holds {}.", r.1, r.2));
                    return (Tone::Bad, "Real memory pressure.".into(), format!("Commit {:.0}%, {:.0} page reads a second.{top}", commit, faults));
                }
                if s.ram_pct >= 70.0 && cache > s.ram_total / 10 {
                    return (Tone::Good, format!("Normal. {:.0}% looks high, {} of it is cache.", s.ram_pct, fmt::bytes(cache)), "Windows hands cache back the moment an app needs it.".into());
                }
                if s.ram_pct >= 85.0 {
                    return (Tone::Warn, format!("Getting full: {} free.", fmt::bytes(avail)), "Closing the top app below frees the most.".into());
                }
                (Tone::Good, format!("Plenty free: {} available.", fmt::bytes(avail)), format!("Commit {:.0}% of the limit.", commit))
            }
            Some(Dev::Gpu) => {
                if let Some((pid, luid)) = self.wrong_gpu().first().copied() {
                    let on = self.st().gpus.iter().find(|g| g.luid == luid).map_or("the built-in GPU".to_string(), |g| g.name.clone());
                    let other = self.st().gpus.iter().find(|g| !g.integrated).map_or(String::new(), |g| format!(", not {}", g.name));
                    return (Tone::Warn, format!("{} is on {on}{other}.", self.proc_title(pid)), "Pick the fast GPU for it in Settings > Display > Graphics.".into());
                }
                let shared = d.vram_shared.unwrap_or(0);
                let vram_pct = if d.vram_total > 0 { s.vram_used.unwrap_or(0) as f64 / d.vram_total as f64 * 100.0 } else { 0.0 };
                if vram_pct >= 90.0 && shared > 512 << 20 {
                    return (Tone::Warn, "Video memory is full and spilling.".into(), format!("{} moved to system RAM, which is much slower.", fmt::bytes(shared)));
                }
                match self.vram_rows().first() {
                    Some((_, name, ded, _)) if *ded > 0 => (Tone::Good, format!("{name} holds the most video memory: {}.", fmt::bytes(*ded)), format!("{} of {} in use.", fmt::bytes(s.vram_used.unwrap_or(0)), fmt::bytes(d.vram_total))),
                    _ => (Tone::Good, format!("GPU at {:.0}%.", s.gpu.unwrap_or(0.0)), "Nothing is spilling into shared memory.".into()),
                }
            }
            Some(Dev::Disk(_)) => self.drives_verdict(),
            Some(Dev::Display(_)) => self.displays_verdict(),
            Some(Dev::Net) => {
                let p = self.live().ping.as_ref();
                let (gl, nl) = p.map_or((0.0, 0.0), |p| (net::loss(&p.gw[p.gw.len().saturating_sub(20)..]), net::loss(&p.net[p.net.len().saturating_sub(20)..])));
                let ms = p.and_then(|p| p.net.iter().rev().flatten().next().copied());
                match p.map(|p| p.verdict) {
                    Some(net::Verdict::Good) => (Tone::Good, "Connection is clean.".into(), ms.map_or(String::new(), |m| format!("Internet {:.0} ms, no loss in the last 20 seconds.", m))),
                    Some(net::Verdict::IspLoss) => (Tone::Bad, "Router is fine. Your provider is losing packets.".into(), format!("Router loss {:.0}%, internet loss {:.0}%. This is not your Wi-Fi.", gl, nl)),
                    Some(net::Verdict::LocalLoss) => (Tone::Bad, "Your local link is dropping packets.".into(), format!("Router loss {:.0}%. Move closer to the router or try a cable.", gl)),
                    // Data still flows: the network just drops pings (offices, VPNs, cloud PCs).
                    Some(net::Verdict::Offline) if self.snap.net_down + self.snap.net_up > 0.0 && !self.live().conns.is_empty() => {
                        (Tone::Info, "Online. This network blocks ping.".into(), "Data is flowing, so the connection works. Latency and drops can't be measured here.".into())
                    }
                    Some(net::Verdict::Offline) => (Tone::Bad, "No internet.".into(), "Neither the router nor the internet answers.".into()),
                    Some(net::Verdict::NoGateway) => (Tone::Warn, "No router found.".into(), "This PC has no default gateway.".into()),
                    _ => (Tone::Info, "Checking the connection\u{2026}".into(), "Pinging the router and the internet once a second.".into()),
                }
            }
            Some(Dev::Battery) => match self.live().batteries.first() {
                Some(b) => {
                    let h = b.health_pct.map_or(String::new(), |h| format!("Battery health {:.0}%.", h.min(100.0)));
                    let cyc = b.cycles.map_or(String::new(), |c| format!(" after {c} cycles"));
                    let rate = b.rate_mw.map_or(String::new(), |r| if r < 0 { format!(" Draining at {:.1} W.", -r as f32 / 1000.0) } else if r > 0 { format!(" Charging at {:.1} W.", r as f32 / 1000.0) } else { String::new() });
                    let pct = s.battery.as_ref().map_or(0, |b| b.percent);
                    if let Some(l) = battery::limit_hint(pct, b.on_ac, b.charging, b.rate_mw, self.dp.hist.get("pct").map_or(0, |q| q.len() as u32 / 60)) {
                        return (Tone::Info, format!("Charge limit looks active at {l}%."), format!("{h}{rate}"));
                    }
                    let tone = match b.health_pct {
                        Some(x) if x < 60.0 => Tone::Warn,
                        _ => Tone::Good,
                    };
                    (tone, if h.is_empty() { "Battery".into() } else { h }, format!("Normal wear{cyc}.{rate}"))
                }
                None => (Tone::Info, "Reading the battery\u{2026}".into(), String::new()),
            },
            None => (Tone::Info, String::new(), String::new()),
        }
    }

    /// Verdict of the open screen: what the cable carries and whether anything is cut down.
    fn screen_verdict(&self) -> (Tone, String, String) {
        let Some(sc) = self.screen() else { return (Tone::Info, "Reading the display\u{2026}".into(), String::new()) };
        let bits = sc.bits.map_or(String::new(), |b| format!("{b}-bit "));
        let hdr = if sc.hdr_on { ", HDR on" } else { "" };
        let head = format!("Sending {bits}{} at {:.0} Hz{hdr}.", if sc.encoding.is_empty() { "video" } else { sc.encoding }, sc.hz);
        let mh = self.live().measured_hz;
        // A virtual or remote display reports no real mode (1 Hz): only the measurement counts.
        if sc.hz < 20.0 {
            let sub = if mh > 0.0 { format!("Measured {:.0} Hz. Windows reports no fixed refresh for this screen.", mh) } else { "Windows reports no fixed refresh for this screen.".to_string() };
            return (Tone::Info, format!("{} \u{00D7} {} on a virtual or remote screen.", sc.w, sc.h), sub);
        }
        if mh > 0.0 && (mh - sc.hz).abs() > sc.hz * 0.15 {
            return (Tone::Info, "Refresh rate is following the content.".into(), format!("Measured {:.0} Hz against {:.0} Hz set. Variable refresh is working.", mh, sc.hz));
        }
        if sc.hdr_on && sc.bits.is_some_and(|b| b < 10) {
            return (Tone::Warn, head, "HDR at 8-bit can band. A lower refresh may free 10-bit.".into());
        }
        if !sc.encoding.is_empty() && sc.encoding.contains("4:2") {
            return (Tone::Warn, head, "Colour detail is cut down on the cable. Text may look soft.".into());
        }
        (Tone::Good, head, "Nothing is being cut down on the way to the panel.".into())
    }

    /// Verdict of the Displays page: a screen running below what its panel can do first,
    /// then the open screen's own verdict.
    fn displays_verdict(&self) -> (Tone, String, String) {
        let all: Vec<ScreenInfo> = (0..self.screen_count() as u32).map(|i| self.screen_info(i)).collect();
        let slow: Vec<&ScreenInfo> = all.iter().filter(|x| x.below_max()).collect();
        // The furthest below its panel first.
        if let Some(x) = slow.iter().max_by(|a, b| (a.max.unwrap_or(a.set) / a.set).total_cmp(&(b.max.unwrap_or(b.set) / b.set))) {
            let max = x.max.unwrap_or(x.set);
            let others = match (slow.len(), all.len() - 1) {
                (1, 0) => String::new(),
                (1, 1) => " The other screen runs at full speed.".to_string(),
                (1, n) => format!(" The other {n} run at full speed."),
                (k, _) => format!(" {} screens run below their best.", k),
            };
            let fix = "Pick it in Settings > Display > Advanced display; if it is missing, the cable or port holds it back.";
            // 60 of 75 Hz is a nudge; 60 of 120 Hz is half the smoothness gone.
            let tone = if max >= x.set * 1.4 { Tone::Warn } else { Tone::Info };
            return (tone, format!("{} runs at {:.0} Hz, made for {:.0} Hz.", x.name, x.set, max), format!("{fix}{others}"));
        }
        self.screen_verdict()
    }

    /// Screens on the Displays page.
    pub(super) fn screen_count(&self) -> usize {
        self.st().screens.len().max(self.det.hw.displays.len())
    }

    /// What a screen card shows of screen `i` (Windows' screen list, else the basic one).
    fn screen_info(&self, i: u32) -> ScreenInfo {
        let mh = self.live().measured_hz;
        let measured = (self.live().measured == Some(i) && mh > 0.0).then_some(mh);
        let hw = self.det.hw.displays.get(i as usize);
        match self.st().screens.get(i as usize) {
            Some(sc) => {
                let e = sc.edid.as_ref();
                let name = e.map(|e| e.model.trim()).filter(|m| !m.is_empty()).map_or_else(|| sc.name.clone(), str::to_string);
                let diag = e.map(|e| e.diag_in).filter(|d| *d > 0.0);
                let max = e.and_then(|e| e.range).map(|r| r.1 as f32).filter(|m| *m >= 24.0 && *m <= 1000.0);
                let glyph = screen_glyph(sc.connector, sc.w, sc.h, diag);
                ScreenInfo {
                    name: if name.is_empty() { format!("Display {}", i + 1) } else { name },
                    w: sc.w,
                    h: sc.h,
                    set: sc.hz,
                    max,
                    measured,
                    signal: match (sc.bits, sc.encoding) {
                        (Some(b), "") => format!("{b}-bit"),
                        (Some(b), enc) => format!("{b}-bit {enc}"),
                        (None, "") => "\u{2013}".into(),
                        (None, enc) => enc.to_string(),
                    },
                    hdr: if sc.hdr_on { "On".into() } else if sc.hdr_supported { "Off \u{00B7} can".into() } else { "No".into() },
                    link: sc.connector.to_string(),
                    primary: sc.primary,
                    diag,
                    glyph,
                }
            }
            None => {
                let (w, h, hz, link, primary, name) = hw.map_or((0, 0, 0.0, String::new(), false, String::new()), |x| (x.w, x.h, x.hz, x.link.clone(), x.primary, x.name.clone()));
                ScreenInfo {
                    name: if name.is_empty() { format!("Display {}", i + 1) } else { name },
                    w,
                    h,
                    set: hz,
                    max: None,
                    measured,
                    signal: "\u{2013}".into(),
                    hdr: "\u{2013}".into(),
                    glyph: screen_glyph(if link == "Built-in" { "Internal" } else { "" }, w, h, None),
                    link: if link.is_empty() { "\u{2013}".into() } else { link },
                    primary,
                    diag: None,
                }
            }
        }
    }

    /// Height of every screen card.
    pub(super) fn screen_card_h(&self) -> i32 {
        self.sc(16 + DRIVE_ICON + 14) + 2 * self.sc(22) + self.sc(14 + 48 + 30 + 48 + 12 + 14 + 16)
    }

    /// Model of disk `n` ("Disk 1" when unknown).
    pub(super) fn drive_name(&self, n: u32) -> String {
        self.det.hw.drive(n).map(|d| d.model.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or_else(|| format!("Disk {n}"))
    }

    /// Verdict of one drive: a problem, wear, a slow link or a busy drive; else how it is.
    fn disk_verdict(&self, n: u32) -> (Tone, String, String) {
        let x = self.st().disk(n);
        let act = self.det.disks.iter().find(|x| x.num == Some(n)).map_or(0.0, |x| x.active);
        if let Some(h) = x.and_then(|x| x.health.as_ref()) {
            if h.critical_warning != 0 || h.media_errors > 0 && h.life_left < 50 {
                return (Tone::Bad, "reports a problem.".into(), "Back up what matters on it now.".into());
            }
            if h.life_left < 10 {
                return (Tone::Warn, format!("{}% life left.", h.life_left), "Plan a replacement and keep backups.".into());
            }
            let slow = x.and_then(|x| x.extra.pcie).filter(|(g, w, mg, mw)| (g < mg || w < mw) && act > 30.0);
            if let Some((g, w, mg, mw)) = slow {
                return (Tone::Warn, format!("running at Gen{g} x{w}, made for Gen{mg} x{mw}."), "The slot or a BIOS setting holds it back.".into());
            }
        }
        if act >= 90.0 {
            let top = self.app_rows(2).into_iter().next().map_or(String::new(), |r| format!("{} is the busiest app at {}.", r.1, r.2));
            return (Tone::Warn, format!("busy {:.0}% of the time.", act), top);
        }
        (Tone::Good, String::new(), String::new())
    }

    /// Verdict of the Drives page: the worst drive first, then a letter running out of room.
    fn drives_verdict(&self) -> (Tone, String, String) {
        let nums = self.drive_nums();
        if nums.is_empty() {
            return (Tone::Info, "Reading the drives\u{2026}".into(), String::new());
        }
        let rank = |t: Tone| match t {
            Tone::Bad => 0,
            Tone::Warn => 1,
            _ => 2,
        };
        let worst = nums.iter().map(|&n| (n, self.disk_verdict(n))).filter(|x| rank(x.1 .0) < 2).min_by_key(|x| rank(x.1 .0));
        if let Some((n, (t, head, sub))) = worst {
            return (t, format!("{} {head}", self.drive_name(n)), sub);
        }
        let vols: Vec<&crate::sensors::hw::Vol> = self.det.hw.vols.iter().filter(|v| v.disk.is_some_and(|d| nums.contains(&d)) && v.total > 0).collect();
        let low: Vec<&&crate::sensors::hw::Vol> = vols.iter().filter(|v| v.free < v.total / 10 || v.free < 10 << 30).collect();
        if let Some(v) = low.iter().min_by_key(|v| v.free) {
            let names: Vec<&str> = low.iter().map(|v| v.letter.as_str()).collect();
            let rest = if vols.len() > low.len() { " The rest have room." } else { "" };
            return (Tone::Warn, format!("{} almost full: {} left.", names.join(" "), fmt::bytes(v.free)), format!("Scan below to see what fills it.{rest}"));
        }
        let count = if nums.len() == 1 { "1 drive".to_string() } else { format!("{} drives", nums.len()) };
        let all_health = nums.iter().all(|n| self.st().disk(*n).is_some_and(|x| x.health.is_some()));
        let head = if all_health { format!("{count}, all healthy.") } else { format!("{count}, no problems reported.") };
        let free: u64 = vols.iter().map(|v| v.free).sum();
        let sub = if vols.is_empty() { String::new() } else { format!("{} free on {}. Click a drive for its apps, health and space.", fmt::bytes(free), vols.iter().map(|v| v.letter.as_str()).collect::<Vec<_>>().join(" ")) };
        (Tone::Good, head, sub)
    }

    // ------------------------------------------------------------------ hover

    /// Sample index from the newest (0) under the chart pointer.
    fn hover_back(&self) -> Option<usize> {
        let (x, y) = self.dp.hover?;
        let r = self.chart_plot();
        if !self.dp.chart.contains(x, y) || x < r.l || x > r.r {
            return None;
        }
        let n = self.n();
        let f = (r.r - x) as f32 / r.w().max(1) as f32;
        Some(((f * (n - 1) as f32).round() as usize).min(n - 1))
    }

    /// The app that was busiest at the hovered second (for the chart click).
    pub fn spike_pid(&self) -> Option<u32> {
        let back = self.hover_back()?;
        self.top_at(back).map(|t| t.0)
    }

    fn top_at(&self, back: usize) -> Option<&Top> {
        let i = self.dp.tops.len().checked_sub(1 + back)?;
        let t = self.dp.tops.get(i)?;
        match self.view {
            Some(Dev::Mem) => t.mem.as_ref(),
            Some(Dev::Disk(_)) => t.io.as_ref(),
            Some(Dev::Gpu) => t.gpu.as_ref(),
            _ => t.cpu.as_ref(),
        }
    }

    /// Plot area inside the chart card (right of the value axis).
    fn chart_plot(&self) -> Rect {
        let r = self.dp.chart;
        Rect { l: r.l + self.sc(16 + 56), t: r.t + self.sc(46), r: r.r - self.sc(16), b: r.b - self.sc(36) }
    }

    /// Series of the open page's chart: traces, axis maximum, unit, title.
    fn chart_series(&self, dark: bool) -> (Vec<Ser>, f32, Axis, &'static str) {
        let ser = |label: &str, c: Rgba, data: Vec<f32>, fill: bool| Ser { label: label.into(), c, data, fill };
        let acc = |m: Metric| accent(m, dark);
        let n = self.n();
        match self.view {
            Some(Dev::Cpu) => (
                vec![ser("Total", acc(Metric::Cpu), self.h_cpu.clone(), true), ser("Kernel", acc(Metric::Cpu).mix(Rgba::rgb(128, 128, 128), 0.5), self.kern.iter().copied().collect(), false)],
                100.0,
                Axis::Pct,
                "CPU use",
            ),
            Some(Dev::Mem) => (
                vec![ser("In use", acc(Metric::Ram), self.h_ram.clone(), true), ser("Commit", acc(Metric::Ram).mix(Rgba::rgb(255, 170, 60), 0.5), self.dp.get("commit"), false)],
                100.0,
                Axis::Pct,
                "Memory",
            ),
            Some(Dev::Gpu) => {
                let vram: Vec<f32> = self.h_vram.iter().map(|v| v / self.det.vram_total.max(1) as f32 * 100.0).collect();
                let mut v = vec![ser("GPU", acc(Metric::Gpu), self.h_gpu.clone(), true)];
                if self.det.vram_total > 0 {
                    v.push(ser("Video memory", acc(Metric::Vram), vram, false));
                }
                (v, 100.0, Axis::Pct, "GPU use")
            }
            Some(Dev::Disk(n0)) => {
                let key = format!("Disk {n0}");
                let s = self.disks.iter().find(|s| s.key == key).or_else(|| self.det.disks.iter().position(|x| x.num == Some(n0)).and_then(|i| self.disks.get(i)));
                let a: Vec<f32> = s.map_or(Vec::new(), |s| s.a.iter().copied().collect());
                let b: Vec<f32> = s.map_or(Vec::new(), |s| s.b.iter().copied().collect());
                let peak = a[a.len().saturating_sub(n)..].iter().chain(b[b.len().saturating_sub(n)..].iter()).copied().fold(1024.0 * 1024.0, f32::max);
                (vec![ser("Read", acc(Metric::DiskRead), a, true), ser("Write", acc(Metric::DiskWrite).mix(Rgba::rgb(255, 120, 60), 0.4), b, false)], nice_max(peak), Axis::Rate, "Read and write")
            }
            Some(Dev::Display(_)) => {
                let hz = self.dp.get("hz");
                let set = self.screen().map_or(60.0, |s| s.hz);
                let peak = hz.iter().copied().filter(|v| v.is_finite()).fold(set, f32::max);
                (vec![ser("Measured", accent(Metric::Cpu, dark), hz, true)], nice_max(peak * 1.05), Axis::Hz, "Measured refresh")
            }
            Some(Dev::Net) => {
                let (gw, nt) = self.live().ping.as_ref().map_or((Vec::new(), Vec::new()), |p| {
                    let f = |v: &Vec<Option<f32>>| v.iter().map(|x| x.unwrap_or(f32::NAN)).collect::<Vec<f32>>();
                    (f(&p.gw), f(&p.net))
                });
                let peak = gw.iter().chain(nt.iter()).copied().filter(|v| v.is_finite()).fold(20.0, f32::max);
                (vec![ser("Internet", acc(Metric::Up), nt, true), ser("Router", acc(Metric::Down), gw, false)], nice_max(peak), Axis::Ms, "Ping")
            }
            Some(Dev::Battery) => {
                let w = self.dp.get("watts");
                let peak = w.iter().copied().filter(|v| v.is_finite()).fold(10.0, f32::max);
                (vec![ser("Power", Rgba::rgb(108, 203, 95), w, true)], nice_max(peak), Axis::Watts, "Battery power")
            }
            None | Some(Dev::Bluetooth) | Some(Dev::Addons) => (Vec::new(), 1.0, Axis::Pct, ""),
        }
    }

    // ------------------------------------------------------------------ drawing

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_dev(&self, cv: &mut Canvas, f: &Fonts, col: &Colors, dy: i32, vt: i32, vb: i32, hot: Option<usize>) {
        let d = Draw { m: self, f, col: *col, dx: 0, dy, hot, track: col.line, sub: col.fg.with_a(if col.dark { 10 } else { 14 }) };
        let vis = |r: Rect| r.b + dy >= vt && r.t + dy <= vb;
        let sh = |r: Rect| Rect { t: r.t + dy, b: r.b + dy, ..r };
        d.dev_tabs(cv);
        if vis(self.dp.verdict) {
            d.verdict_card(cv, sh(self.dp.verdict));
        }
        if self.view == Some(Dev::Bluetooth) {
            d.draw_bt(cv, &vis);
            return;
        }
        if self.view == Some(Dev::Addons) {
            d.draw_addons(cv, &vis);
            return;
        }
        if vis(self.dp.part) && !self.dp.part.is_empty() {
            d.part_card(cv, sh(self.dp.part));
            d.pins(cv, sh(self.dp.part));
        }
        for (u, r) in &self.dp.units {
            if vis(*r) {
                match *u {
                    Dev::Disk(n) => d.drive_card(cv, n, sh(*r), *r),
                    Dev::Display(i) => d.screen_card(cv, i, sh(*r), *r),
                    _ => {}
                }
                d.pins(cv, sh(*r));
            }
        }
        if vis(self.dp.chart) {
            d.hero_chart(cv, sh(self.dp.chart));
            d.pins(cv, sh(self.dp.chart));
        }
        for (c, r) in &self.dp.cards {
            if vis(*r) {
                let r = sh(*r);
                d.card(cv, r);
                d.dev_card(cv, *c, r);
                d.pins(cv, r);
            }
        }
    }
}

impl Draw<'_> {
    fn dev_tabs(&self, cv: &mut Canvas) {
        let m = self.m;
        // Back to the overview.
        if let Some(b) = self.hit_rect(Hit::Overview) {
            let hot = self.is_hot(Hit::Overview);
            cv.fill_round(b, b.h() as f32 / 2.0, if hot { self.col.fg.with_a(if self.dark() { 30 } else { 24 }) } else { self.sub });
            let cy = (b.t + b.b) / 2;
            chevron_left(cv, b.l + self.s(14), cy, self.s(8), self.col.fg);
            text_mid(cv, self.f.small, "Overview", b.l + self.s(24), cy, self.col.fg);
        }
        for (dv, tr) in &m.dp.tabs {
            let Some(t) = self.hit_rect(Hit::Open(*dv)) else { continue };
            let on = m.view == Some(*dv);
            // The open drive's card is an Open hit too: only the tab itself lights the tab.
            let hot = self.hot_open(*dv, *tr);
            let bg = if on { self.col.fg.with_a(if self.dark() { 44 } else { 34 }) } else if hot { self.col.fg.with_a(if self.dark() { 24 } else { 18 }) } else { self.col.card };
            cv.fill_round(t, t.h() as f32 / 2.0, bg);
            if !on {
                cv.stroke_round(t, t.h() as f32 / 2.0, self.col.card_border);
            }
            let label = dev_label(m, *dv);
            self.text_c(cv, self.f.small, &label, (t.l + t.r) / 2, (t.t + t.b) / 2, if on || hot { self.col.fg } else { self.col.dim });
        }
        if let Some(b) = self.hit_rect(Hit::RunAdmin(0)) {
            self.admin_button(cv, b, Hit::RunAdmin(0));
        }
        // Bluetooth layout switch (in the range control's place).
        if let (Some(first), Some(last)) = (self.hit_rect(Hit::BtLayout(0)), self.hit_rect(Hit::BtLayout(2))) {
            let r = Rect { l: first.l - self.s(2), t: first.t - self.s(2), r: last.r + self.s(2), b: last.b + self.s(2) };
            cv.fill_round(r, r.h() as f32 / 2.0, self.col.card);
            cv.stroke_round(r, r.h() as f32 / 2.0, self.col.card_border);
            for (i, label) in btpage::BT_LAYOUTS.iter().enumerate() {
                let h = Hit::BtLayout(i as u8);
                let Some(seg) = self.hit_rect(h) else { continue };
                let on = m.bt_layout as usize == i;
                if on {
                    cv.fill_round(seg, seg.h() as f32 / 2.0, self.col.fg.with_a(if self.dark() { 40 } else { 30 }));
                }
                let c = if on || self.is_hot(h) { self.col.fg } else { self.col.dim };
                self.text_c(cv, self.f.small, label, (seg.l + seg.r) / 2, (seg.t + seg.b) / 2, c);
            }
        }
        // Range control.
        if let (Some(first), Some(last)) = (self.hit_rect(Hit::Range(RANGES[0].1)), self.hit_rect(Hit::Range(RANGES[2].1))) {
            let r = Rect { l: first.l - self.s(2), t: first.t - self.s(2), r: last.r + self.s(2), b: last.b + self.s(2) };
            cv.fill_round(r, r.h() as f32 / 2.0, self.col.card);
            cv.stroke_round(r, r.h() as f32 / 2.0, self.col.card_border);
            for (label, secs) in RANGES {
                let Some(seg) = self.hit_rect(Hit::Range(secs)) else { continue };
                let on = m.range == secs;
                if on {
                    cv.fill_round(seg, seg.h() as f32 / 2.0, self.col.fg.with_a(if self.dark() { 40 } else { 30 }));
                }
                let c = if on || self.is_hot(Hit::Range(secs)) { self.col.fg } else { self.col.dim };
                self.text_c(cv, self.f.small, label, (seg.l + seg.r) / 2, (seg.t + seg.b) / 2, c);
            }
        }
    }

    fn verdict_card(&self, cv: &mut Canvas, r: Rect) {
        let (tone, head, sub) = self.m.verdict();
        let c = self.col.tone(tone);
        cv.fill_round(r, self.sf(8.0), c.with_a(if self.dark() { 30 } else { 22 }));
        cv.stroke_round(r, self.sf(8.0), c.with_a(110));
        let x = r.l + self.s(20);
        let dot = self.s(10);
        let cy = r.t + self.s(26);
        cv.fill_round(Rect { l: x, t: cy - dot / 2, r: x + dot, b: cy - dot / 2 + dot }, dot as f32 / 2.0, c);
        let tx = x + dot + self.s(12);
        // Bluetooth page: a button to Windows' own Bluetooth settings on the right.
        let mut r = r;
        let fix = self.m.bt_action().map_or("", |a| a.label);
        let module = self.m.bt_module_label().unwrap_or("");
        for (hit, label) in [(Hit::BtSettings, "Bluetooth settings"), (Hit::BtDebug, "Debug report"), (Hit::BtFix, fix), (Hit::BtModule, module)] {
            let Some(b) = self.hit_rect(hit) else { continue };
            let hot = self.is_hot(hit);
            // The fix is the one action that changes something: drawn in the verdict's colour.
            let prime = hit == Hit::BtFix || hit == Hit::BtModule;
            let fill = if prime { c.with_a(if hot { 90 } else { 60 }) } else if hot { self.col.fg.with_a(if self.dark() { 40 } else { 30 }) } else { self.col.card };
            cv.fill_round(b, b.h() as f32 / 2.0, fill);
            cv.stroke_round(b, b.h() as f32 / 2.0, if prime { c } else { self.col.card_border });
            self.text_c(cv, self.f.small, label, (b.l + b.r) / 2, (b.t + b.b) / 2, self.col.fg);
            r.r = r.r.min(b.l - self.s(4));
        }
        let h = cv.ellipsize(self.f.head, &head, r.r - tx - self.s(16));
        let hh = cv.measure(self.f.head, &h).1;
        cv.text(self.f.head, &h, tx, cy - hh / 2, self.col.fg);
        if !sub.is_empty() {
            let st = cv.ellipsize(self.f.small, &sub, r.r - tx - self.s(16));
            cv.text(self.f.small, &st, tx, r.t + self.s(48), self.col.dim);
        }
    }

    pub(super) fn hero_chart(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        self.card(cv, r);
        let (sers, max, axis, title) = m.chart_series(self.dark());
        let n = m.n();
        cv.text(self.f.semi, title, r.l + self.s(16), r.t + self.s(14), self.col.fg);
        // Legend with min / average / max on the title line.
        let mut lx = r.l + self.s(16) + cv.measure(self.f.semi, title).0 + self.s(20);
        let ly = r.t + self.s(17);
        let key = "min \u{00B7} avg \u{00B7} max";
        let key_r = r.r - self.s(16) - self.pin_w();
        let key_l = key_r - cv.measure(self.f.tiny, key).0;
        // Whole entries only, each ending before the key on the right.
        let mut shown = 0;
        for s in &sers {
            let val = stats(&s.data, n).map_or("\u{2013}".into(), |(a, b, c)| format!("{} \u{00B7} {} \u{00B7} {}", axis_text(axis, a), axis_text(axis, b), axis_text(axis, c)));
            if lx + self.legend_w(cv, &s.label, &val) > key_l - self.s(12) {
                break;
            }
            self.legend(cv, &mut lx, ly, s.c, &s.label, &val);
            shown += 1;
        }
        if shown > 0 {
            cv.text_right(self.f.tiny, key, key_r, ly + self.s(1), self.col.dim);
        } else if m.in_hover {
            // Too narrow for the legend: each trace's value now.
            let mut x = key_r;
            for s in sers.iter().rev() {
                let Some(v) = s.data.last().filter(|v| v.is_finite()) else { continue };
                let t = axis_text(axis, *v);
                let w = cv.measure(self.f.cap, &t).0;
                cv.text(self.f.cap, &t, x - w, ly, self.col.legible(s.c, self.col.card));
                x -= w + self.s(10);
            }
        }
        let p = m.chart_plot();
        let p = Rect { t: p.t - m.dp.chart.t + r.t, b: p.b - m.dp.chart.t + r.t, ..p };
        // Grid + value axis.
        for k in 0..=4 {
            let y = p.b - (p.h() as f32 * k as f32 / 4.0).round() as i32;
            if k > 0 {
                self.guides(cv, Rect { l: p.l, t: y, r: p.r, b: y + 1 }, &[0.0]);
            } else {
                cv.fill_rect(Rect { l: p.l, t: y, r: p.r, b: y + 1 }, self.track);
            }
            let t = axis_text(axis, max * k as f32 / 4.0);
            let th = cv.measure(self.f.tiny, &t).1;
            cv.text_right(self.f.tiny, &t, p.l - self.s(8), y - th / 2, self.col.dim);
        }
        cv.text(self.f.tiny, range_label(m.range), p.l, p.b + self.s(6), self.col.dim);
        cv.text_right(self.f.tiny, "now", p.r, p.b + self.s(6), self.col.dim);
        // Traces.
        let cols = (p.w() / self.s(2).max(1)).max(2) as usize;
        for s in &sers {
            let have = s.data.len().min(n);
            if have < 2 {
                continue;
            }
            let pts_v = reduce_nan(&s.data, n, cols);
            if pts_v.len() < 2 {
                continue;
            }
            let w = (p.w() as f64 * have as f64 / n as f64).round() as i32;
            let x0 = p.r - w.max(2);
            let k = pts_v.len();
            let own = crate::look::tokens(self.dark()).look.is_new();
            if s.fill || own {
                let v: Vec<f32> = pts_v.iter().map(|v| if v.is_finite() { (v / max).clamp(0.0, 1.0) } else { 0.0 }).collect();
                cv.spark(Rect { l: x0, ..p }, &v, s.c);
            }
            if own {
                // A 2.32 look's chart hook draws the line as well as the area.
                continue;
            }
            // Line, split at gaps.
            let mut run: Vec<(f32, f32)> = Vec::new();
            for (i, v) in pts_v.iter().enumerate() {
                let x = x0 as f32 + (p.r - x0) as f32 * i as f32 / (k - 1) as f32;
                if v.is_finite() {
                    run.push((x, p.b as f32 - p.h() as f32 * (v / max).clamp(0.0, 1.0)));
                } else if !run.is_empty() {
                    let c = s.c;
                    cv.stroke_poly(&run, self.sf(1.6), |_, _| c);
                    run.clear();
                }
            }
            if run.len() >= 2 {
                let c = s.c;
                cv.stroke_poly(&run, self.sf(1.6), |_, _| c);
            }
        }
        if sers.iter().all(|s| s.data.iter().filter(|v| v.is_finite()).count() < 2) {
            self.text_c(cv, self.f.small, "Collecting\u{2026}", (p.l + p.r) / 2, (p.t + p.b) / 2, self.col.dim);
        }
        // Hover: crosshair, values, and the busiest app at that second.
        let Some(back) = m.hover_back() else { return };
        let x = p.r - (p.w() as f32 * back as f32 / (n - 1).max(1) as f32).round() as i32;
        cv.fill_rect(Rect { l: x, t: p.t, r: x + 1, b: p.b }, self.col.fg.with_a(120));
        let mut lines: Vec<(Rgba, String)> = vec![(self.col.dim, if back == 0 { "now".into() } else { format!("{} ago", fmt::duration((back * m.ms / 1000) as u64)) })];
        for s in &sers {
            let i = s.data.len().checked_sub(1 + back);
            if let Some(v) = i.and_then(|i| s.data.get(i)).filter(|v| v.is_finite()) {
                lines.push((s.c, format!("{}  {}", s.label, axis_text(axis, *v))));
                let y = p.b - (p.h() as f32 * (v / max).clamp(0.0, 1.0)).round() as i32;
                cv.fill_disc(x as f32 + 0.5, y as f32, self.sf(3.5), s.c);
            }
        }
        let app = match m.view {
            Some(Dev::Cpu | Dev::Mem | Dev::Gpu | Dev::Disk(_)) => m.top_at(back).map(|t| {
                let v = match m.view {
                    Some(Dev::Mem) => fmt::bytes(t.2 as u64),
                    Some(Dev::Disk(_)) => fmt::rate(t.2),
                    _ => format!("{:.0}%", t.2),
                };
                format!("Busiest: {} {}", t.1, v)
            }),
            _ => None,
        };
        if let Some(a) = &app {
            lines.push((self.col.fg, a.clone()));
            lines.push((self.col.dim, "Click for this app's menu".into()));
        }
        let lh = self.s(18);
        // Never wider than the plot: a long app name is shortened.
        let max_t = p.w() - self.s(24 + 20);
        for (_, t) in lines.iter_mut() {
            if cv.measure(self.f.small, t).0 > max_t {
                *t = cv.ellipsize(self.f.small, t, max_t);
            }
        }
        let bw = lines.iter().map(|(_, t)| cv.measure(self.f.small, t).0).max().unwrap_or(0) + self.s(20);
        let bh = lines.len() as i32 * lh + self.s(12);
        let bx = if x + self.s(12) + bw < p.r { x + self.s(12) } else { (x - self.s(12) - bw).max(p.l) };
        let b = Rect { l: bx, t: p.t + self.s(4), r: bx + bw, b: p.t + self.s(4) + bh };
        cv.fill_round(b, self.sf(6.0), self.col.bubble);
        cv.stroke_round(b, self.sf(6.0), self.col.card_border);
        for (i, (c, t)) in lines.iter().enumerate() {
            cv.text(self.f.small, t, b.l + self.s(10), b.t + self.s(6) + i as i32 * lh, self.col.legible(*c, self.col.bubble));
        }
    }

    /// Card title + subtitle; returns the y below.
    fn card_head(&self, cv: &mut Canvas, r: Rect, title: &str, sub: &str) -> i32 {
        self.header(cv, r, title, sub, 0)
    }

    /// Key/value tiles in up to 3 columns.
    fn facts(&self, cv: &mut Canvas, r: Rect, y: i32, items: &[(&str, String)]) {
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        if items.is_empty() {
            self.note_line(cv, "Not reported on this PC", l, y + self.s(14), rr);
            return;
        }
        let cols = ((rr - l) / self.s(150)).clamp(1, 3);
        self.kv_grid(cv, l, y, rr - l, cols, items);
    }

    pub(super) fn dev_card(&self, cv: &mut Canvas, c: Card, r: Rect) {
        let m = self.m;
        match c {
            Card::NetList => {
                let up = m.det.adapters.iter().filter(|a| a.connected).count();
                let mut y = self.card_head(cv, r, "Adapters", &format!("{up} connected"));
                let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
                for i in 0..m.det.adapters.len() {
                    if i > 0 {
                        cv.fill_rect(Rect { l, t: y - self.s(6), r: rr, b: y - self.s(5) }, self.col.card_border);
                    }
                    self.adapter_row(cv, i, l, rr, y);
                    y += self.s(84);
                }
            }
            Card::CoreMap => self.core_map(cv, r),
            Card::Chip => {
                let y = self.card_head(cv, r, "Chip", &m.det.cpu_name);
                self.facts(cv, r, y, &m.chip_facts());
            }
            Card::Power => {
                let y = self.card_head(cv, r, "Why it runs at this speed", "");
                self.facts(cv, r, y, &m.power_facts());
            }
            Card::Apps(k) => self.apps_card(cv, r, k),
            Card::VolApps => self.vol_apps_card(cv, r),
            Card::Clock => {
                let y = self.card_head(cv, r, "Clock", "average and fastest core");
                let a = m.dp.get("mhz");
                let b = m.dp.get("mhz_max");
                let cr = Rect { l: r.l + self.s(16), t: y, r: r.r - self.s(16), b: r.b - self.s(16) };
                let peak = b.iter().copied().filter(|v| v.is_finite()).fold(m.det.base_mhz.max(1000.0), f32::max) * 1.1;
                self.guides(cv, cr, &[0.25, 0.5, 0.75]);
                self.area(cv, cr, &b, peak, self.acc(Metric::Cpu).with_a(140), false, false);
                self.area(cv, cr, &a, peak, self.acc(Metric::Cpu), false, false);
                if let Some(v) = a.last() {
                    cv.text_right(self.f.cap, &ghz(*v), cr.r, cr.t, self.col.fg);
                }
            }
            Card::MemMap => self.mem_map(cv, r),
            Card::Commit => {
                let y = self.card_head(cv, r, "Commit and paging", "");
                self.facts(cv, r, y, &m.commit_facts());
                let rows = ((r.w() - self.s(32)) / self.s(150)).clamp(1, 3) as usize;
                let cy = y + m.commit_facts().len().div_ceil(rows) as i32 * self.s(56) + self.s(12);
                let cr = Rect { l: r.l + self.s(16), t: cy, r: r.r - self.s(16), b: r.b - self.s(16) };
                self.guides(cv, cr, &[0.5]);
                self.area(cv, cr, &m.dp.get("commit"), 100.0, self.acc(Metric::Ram), false, false);
            }
            Card::Sticks => self.sticks(cv, r),
            Card::VramApps => self.vram_card(cv, r),
            Card::Engines => {
                let y = self.card_head(cv, r, "Engines", "busiest one per type");
                let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
                let base = self.acc(Metric::Gpu);
                let mut y = y;
                for (i, (ty, v)) in m.det.engines.iter().enumerate() {
                    let cy = y + self.s(13);
                    let label = engine_label(ty);
                    let lab_w = self.engine_lab_w(cv, rr - l);
                    let (f, label) = cv.fit_text(&[self.f.small, self.f.tiny], &label, lab_w - self.s(6));
                    text_mid(cv, f, &label, l, cy, self.col.fg);
                    let cr = Rect { l: l + lab_w, t: y + self.s(3), r: rr - self.s(48), b: y + self.s(23) };
                    if let Some(sr) = m.engines.get(i) {
                        self.area(cv, cr, &sr.a.iter().copied().collect::<Vec<_>>(), 100.0, base, false, false);
                    }
                    cv.text_right(self.f.cap, &format!("{:.0}%", v), rr, cy - self.s(8), self.col.fg);
                    y += self.s(26);
                }
            }
            Card::GpuHealth => {
                let name = m.main_gpu().map_or(m.det.gpu_name.clone(), |g| g.name.clone());
                let y = self.card_head(cv, r, "Health", &name);
                self.facts(cv, r, y, &m.gpu_facts());
            }
            Card::Adapters => {
                let mut y = self.card_head(cv, r, "Graphics adapters", "");
                let l = r.l + self.s(16);
                let w = r.r - self.s(16) - l;
                for g in &m.st().gpus {
                    let nm = cv.ellipsize(self.f.cap, &g.name, w);
                    cv.text(self.f.cap, &nm, l, y, self.col.fg);
                    let kind = if g.integrated { "Built-in" } else { "Dedicated" };
                    let t = format!("{kind} \u{00B7} {} video memory \u{00B7} {} shared", fmt::bytes(g.dedicated), fmt::bytes(g.shared));
                    let (f, t) = cv.fit_text(&[self.f.small, self.f.tiny], &t, w);
                    cv.text(f, &t, l, y + self.s(18), self.col.dim);
                    y += self.s(44);
                }
            }
            Card::Health => self.health_card(cv, r),
            Card::DriveFacts => {
                let y = self.card_head(cv, r, "Drive", &m.view_disk().map_or(String::new(), |n| m.letters_text(n)));
                self.facts(cv, r, y, &m.drive_facts());
            }
            Card::Signal => self.signal_card(cv, r),
            Card::Link => {
                let y = self.card_head(cv, r, "What the cable carries", "");
                self.facts(cv, r, y, &m.link_facts());
            }
            Card::Hdr => self.hdr_card(cv, r),
            Card::Panel => {
                let y = self.card_head(cv, r, "Panel", m.screen().map_or("", |s| s.name.as_str()));
                self.facts(cv, r, y, &m.panel_facts());
            }
            Card::Path => self.path_card(cv, r),
            Card::Outages => self.outage_card(cv, r),
            Card::AdapterFacts => {
                let y = self.card_head(cv, r, "Connection", "");
                self.facts(cv, r, y, &m.net_facts());
            }
            Card::Wifi => {
                let mut y = self.card_head(cv, r, "Wi-Fi", "");
                let w = m.live().wifi.as_ref();
                let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
                if w.is_some_and(|w| w.location_blocked) {
                    // The short wording before a smaller size or an ellipsis.
                    let long = "Windows hides the network name and band until location is on.";
                    let short = "Turn on location to see the network name and band.";
                    let (f, t) = cv.fit_first(&[(self.f.small, long), (self.f.small, short), (self.f.tiny, short)], rr - l);
                    cv.text(f, &t, l, y, self.col.dim);
                    y += self.s(24);
                } else if w.is_none() {
                    cv.text(self.f.small, "Not on Wi-Fi.", l, y, self.col.dim);
                    y += self.s(24);
                }
                self.facts(cv, r, y, &m.wifi_facts());
            }
            Card::Conns => self.conns_card(cv, r),
            Card::AppTraffic => self.traffic_card(cv, r),
            Card::Space => self.space_card(cv, r),
            Card::Traffic => {
                let y = self.card_head(cv, r, "Traffic", "all adapters");
                let cr = Rect { l: r.l + self.s(16), t: y, r: r.r - self.s(16), b: r.b - self.s(16) };
                self.mirror(cv, cr, &m.h_down, &m.h_up, self.acc(Metric::Down), self.acc(Metric::Up));
                cv.text_right(self.f.cap, &format!("\u{25BC} {}  \u{25B2} {}", fmt::rate(m.snap.net_down), fmt::rate(m.snap.net_up)), cr.r, cr.t, self.col.fg);
            }
            Card::Capacity => self.capacity_card(cv, r),
            Card::BatLive => {
                let y = self.card_head(cv, r, "Right now", "");
                self.facts(cv, r, y, &m.bat_live());
            }
            Card::Admin => self.admin_card(cv, r),
        }
    }

    fn apps_card(&self, cv: &mut Canvas, r: Rect, k: u8) {
        let title = ["Busiest apps", "Biggest apps", "Busiest apps, all disks", "Busiest apps"][k as usize % 4];
        let y = self.card_head(cv, r, title, if self.m.in_hover { "" } else { "click for its menu" });
        let rows = self.m.app_rows(k);
        let c = [self.acc(Metric::Cpu), self.acc(Metric::Ram), self.acc(Metric::DiskRead), self.acc(Metric::Gpu)][k as usize % 4];
        self.bar_rows(cv, r, y, rows.iter().map(|x| (x.0, x.1.clone(), x.2.clone(), x.3, c)).collect());
    }

    fn vol_apps_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let st = m.live().vol_apps_state;
        let (title, sub) = match (st, m.view) {
            (AppNet::On, Some(Dev::Disk(n))) => (format!("Busiest apps on {}", m.letters_text(n)).trim_end().to_string(), if m.in_hover { "" } else { "click for its menu" }),
            (AppNet::NeedsAdmin, _) => ("Busiest apps, all disks".to_string(), "per drive needs admin"),
            (AppNet::Failed, _) => ("Busiest apps, all disks".to_string(), "per-drive counter unavailable"),
            _ => ("Busiest apps, all disks".to_string(), "starting per-drive counter\u{2026}"),
        };
        let y = self.card_head(cv, r, &title, sub);
        let rows = m.vol_app_rows();
        let c = self.acc(Metric::DiskRead);
        if rows.is_empty() && st == AppNet::On {
            let l = r.l + self.s(16);
            self.note_line(cv, "Nothing is reading or writing this drive right now", l, y + self.s(14), r.r - self.s(16));
        } else {
            self.bar_rows(cv, r, y, rows.into_iter().map(|x| (x.0, x.1, x.2, x.3, c)).collect());
        }
        if let Some(b) = self.hit_rect(Hit::RunAdmin(2)) {
            self.admin_button(cv, b, Hit::RunAdmin(2));
        }
    }

    /// Rows of name, bar, value; hover highlights (hit = Proc(pid)).
    fn bar_rows(&self, cv: &mut Canvas, r: Rect, y: i32, rows: Vec<(u32, String, String, f32, Rgba)>) {
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        if rows.is_empty() {
            self.note_line(cv, "Nothing busy right now", l, y + self.s(14), rr);
            return;
        }
        let nw = ((rr - l) as f32 * 0.42) as i32;
        let widest = rows.iter().map(|x| cv.measure(self.f.cap, &x.2).0).max().unwrap_or(0);
        let vw = (widest + self.s(4)).clamp(self.s(76), (rr - l) / 2);
        for (i, (pid, name, val, frac, c)) in rows.into_iter().enumerate() {
            let t = y + i as i32 * self.s(30);
            let cy = t + self.s(15);
            if self.is_hot(Hit::Proc(pid)) {
                cv.fill_round(Rect { l: r.l + self.s(8), t, r: r.r - self.s(8), b: t + self.s(30) }, self.sf(5.0), self.sub);
            }
            let ac = avatar_col(&name);
            cv.fill_round(Rect { l, t: cy - self.s(8), r: l + self.s(16), b: cy + self.s(8) }, self.sf(4.0), ac);
            let initial: String = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            self.text_c(cv, self.f.tiny, &initial, l + self.s(8), cy, self.col.on(ac));
            let nm = cv.ellipsize(self.f.small, &name, nw - self.s(24));
            text_mid(cv, self.f.small, &nm, l + self.s(24), cy, self.col.fg);
            let br = Rect { l: l + nw, t: cy - self.s(4), r: rr - vw - self.s(8), b: cy + self.s(4) };
            if br.w() > self.s(20) {
                self.hbar(cv, br, frac, c);
            }
            let vwid = cv.measure(self.f.cap, &val).0;
            text_mid(cv, self.f.cap, &val, rr - vwid, cy, self.col.fg);
        }
    }

    fn core_map(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let topo = m.st().topo.as_ref();
        let sub = match topo {
            Some(t) if t.hybrid => "performance and efficiency cores",
            Some(t) if t.vcache_group.is_some() => "cache groups",
            _ => "every logical processor",
        };
        let y = self.card_head(cv, r, "Core map", sub);
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let n = m.det.core_pct.len();
        if n == 0 {
            text_mid(cv, self.f.small, "Collecting\u{2026}", l, y + self.s(14), self.col.dim);
            return;
        }
        let cols = ((rr - l) / self.s(58)).clamp(1, 16);
        let g = self.s(6);
        let tw = (rr - l - g * (cols - 1)) / cols;
        let th = self.s(52);
        let base = self.acc(Metric::Cpu);
        let eff = self.acc(Metric::Ram);
        let lv = m.live();
        for (i, v) in m.det.core_pct.iter().enumerate() {
            let (cx, cy) = (i as i32 % cols, i as i32 / cols);
            let t = Rect { l: l + cx * (tw + g), t: y + cy * (th + g), r: l + cx * (tw + g) + tw, b: y + cy * (th + g) + th };
            let kind = topo.map(|tp| crate::sensors::deep::cpu::core_kind(tp, i as u32));
            let e = matches!(kind, Some(crate::sensors::deep::cpu::Kind::Efficiency));
            let parked = lv.parked.contains(&(i as u32));
            cv.fill_round(t, self.sf(5.0), self.sub);
            let c = if e { eff } else { base };
            let tile = crate::look::over(self.sub, self.col.card);
            let (mut fill_top, mut level) = (t.b, tile);
            if !parked {
                let fh = (th as f32 * v / 100.0).round() as i32;
                if fh > 0 {
                    let fill = self.heat(c, *v).with_a(200);
                    cv.fill_round(Rect { t: t.b - fh.max(2), ..t }, self.sf(4.0), fill);
                    fill_top = t.b - fh.max(2);
                    level = crate::look::over(fill, tile);
                }
            }
            // Where the load fill has risen behind a label, that part takes its ink from the fill.
            let on = self.col.on(level);
            let n = i.to_string();
            self.split_ink(cv, t, fill_top, self.col.dim, on, |cv, ink| {
                cv.text(self.f.tiny, &n, t.l + self.s(5), t.t + self.s(3), ink);
            });
            let lab = if parked {
                "zz".to_string()
            } else {
                lv.core_mhz.get(i).filter(|f| **f > 0.0).map_or(format!("{:.0}%", v), |f| format!("{:.1}", f / 1000.0))
            };
            let lab_c = if parked { self.col.dim } else { self.col.fg };
            self.split_ink(cv, t, fill_top, lab_c, on, |cv, ink| self.text_c(cv, self.f.cap, &lab, (t.l + t.r) / 2, t.b - self.s(14), ink));
            if e {
                self.split_ink(cv, t, fill_top, self.col.legible(eff, tile), on, |cv, ink| cv.text_right(self.f.tiny, "E", t.r - self.s(5), t.t + self.s(3), ink));
            }
        }
        let rows = (n as i32 + cols - 1) / cols;
        let ly = y + rows * (th + g) + self.s(4);
        let mut lx = l;
        let hybrid = topo.is_some_and(|t| t.hybrid);
        self.legend(cv, &mut lx, ly, base, if hybrid { "Performance" } else { "Core" }, "");
        if hybrid {
            self.legend(cv, &mut lx, ly, eff, "Efficiency", "");
        }
        let tail = if lv.core_mhz.is_empty() { "% busy" } else { "GHz now \u{00B7} dim = parked" };
        let tail = cv.ellipsize(self.f.tiny, tail, rr - lx);
        cv.text(self.f.tiny, &tail, lx, ly + self.s(1), self.col.dim);
    }

    fn mem_map(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let s = &m.snap;
        let d = &m.det;
        let y = self.card_head(cv, r, "Memory map", &fmt::bytes(s.ram_total));
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let base = self.acc(Metric::Ram);
        let modified = d.modified.unwrap_or(0).min(s.ram_used);
        let in_use = s.ram_used.saturating_sub(modified);
        let standby = d.standby.unwrap_or(0);
        let free = d.free.unwrap_or_else(|| s.ram_total.saturating_sub(s.ram_used + standby));
        let parts = [
            (in_use, base, "In use", "apps and Windows"),
            (modified, base.mix(self.col.warn, 0.45), "Modified", "waiting to be written to disk"),
            (standby, base.with_a(if self.dark() { 110 } else { 120 }), "Standby", "cache, handed back on demand"),
            (free, self.track, "Free", "not used at all"),
        ];
        let br = Rect { l, t: y, r: rr, b: y + self.s(36) };
        cv.fill_round(br, self.sf(6.0), self.track);
        let total = s.ram_total.max(1) as f64;
        let mut x = br.l as f64;
        let prev = cv.clip();
        cv.set_clip(Some(clip_and(prev, br)));
        for (v, c, _, _) in parts.iter().take(3) {
            let w = br.w() as f64 * *v as f64 / total;
            let x1 = (x + w).round() as i32;
            if x1 > x.round() as i32 {
                cv.fill_round(Rect { l: x.round() as i32, r: (x1 - self.s(1)).max(x.round() as i32 + 1), ..br }, self.sf(2.0), *c);
            }
            x += w;
        }
        cv.set_clip(prev);
        let mut ty = br.b + self.s(18);
        for (v, c, label, what) in parts {
            let cy = ty + self.s(8);
            cv.fill_round(Rect { l, t: cy - self.s(5), r: l + self.s(10), b: cy + self.s(5) }, self.sf(2.0), c);
            text_mid(cv, self.f.cap, label, l + self.s(18), cy, self.col.fg);
            text_mid(cv, self.f.small, &fmt::bytes(v), l + self.s(110), cy, self.col.fg);
            if rr - (l + self.s(190)) > self.s(80) {
                let t = cv.ellipsize(self.f.small, what, rr - l - self.s(190));
                text_mid(cv, self.f.small, &t, l + self.s(190), cy, self.col.dim);
            }
            ty += self.s(24);
        }
    }

    fn sticks(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let mut y = self.card_head(cv, r, "Memory sticks", "");
        if let Some((cur, rated)) = m.xmp_note() {
            let b = Rect { l: r.l + self.s(16), t: y, r: r.r - self.s(16), b: y + self.s(32) };
            cv.fill_round(b, self.sf(6.0), self.col.warn.with_a(if self.dark() { 40 } else { 30 }));
            let t = format!("Running {cur} MT/s, kit rated {rated}. The fast profile (XMP / EXPO) looks off.");
            let t = cv.ellipsize(self.f.small, &t, b.w() - self.s(20));
            text_mid(cv, self.f.small, &t, b.l + self.s(10), (b.t + b.b) / 2, self.col.fg);
            y += self.s(40);
        }
        self.dimms(cv, r.l + self.s(16), r.r - self.s(16), y);
    }

    fn vram_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let d = &m.det;
        let y = self.card_head(cv, r, "Who is using video memory", &format!("{} card", fmt::bytes(d.vram_total)));
        let rows = m.vram_rows();
        let max = rows.first().map_or(1, |x| x.2.max(1)) as f32;
        let c = self.acc(Metric::Vram);
        if rows.is_empty() && m.live().gpu_mem.is_empty() {
            text_mid(cv, self.f.small, "Collecting\u{2026}", r.l + self.s(16), y + self.s(14), self.col.dim);
        } else {
            self.bar_rows(cv, r, y, rows.iter().map(|x| (x.0, x.1.clone(), fmt::bytes(x.2), x.2 as f32 / max, c)).collect());
        }
        // Dedicated vs shared at the bottom.
        let by = r.b - self.s(16) - self.s(24);
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let used = m.snap.vram_used.unwrap_or(0);
        let t = format!("Dedicated {} of {} \u{00B7} shared {}", fmt::bytes(used), fmt::bytes(d.vram_total), fmt::bytes(d.vram_shared.unwrap_or(0)));
        cv.text(self.f.small, &t, l, by, self.col.dim);
        self.hbar(cv, Rect { l, t: by + self.s(18), r: rr, b: by + self.s(24) }, used as f32 / d.vram_total.max(1) as f32, c);
    }

    fn health_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let Some(n) = m.view_disk() else { return };
        let x = m.st().disk(n);
        let h = x.and_then(|x| x.health.as_ref());
        let y = self.card_head(cv, r, "Health", h.map_or("", |h| h.source));
        let l = r.l + self.s(16);
        let Some(h) = h else {
            let msg = if m.st().disks.is_empty() { "Reading the drive\u{2026}" } else { if m.st().admin { "This drive does not share health data (virtual, RAID or USB bridge)." } else { "This drive does not report health without admin rights." } };
            self.note_line(cv, msg, l, y + self.s(14), r.r - self.s(16));
            return;
        };
        let (cx, cy) = ((l + self.s(56)) as f32, (y + self.s(56)) as f32);
        let life = f32::from(h.life_left) / 100.0;
        let c = if h.life_left < 10 { self.col.crit } else if h.life_left < 30 { self.col.warn } else { self.col.good };
        self.ring(cv, cx, cy, self.sf(50.0), self.sf(10.0), life, c);
        self.text_c(cv, self.f.head, &format!("{}%", h.life_left), cx as i32, cy as i32 - self.s(6), self.col.fg);
        self.text_c(cv, self.f.tiny, "life left", cx as i32, cy as i32 + self.s(14), self.col.dim);
        let items = m.health_facts();
        let (kx, cols) = m.health_grid(r);
        let shown = (cols * 2) as usize;
        self.kv_grid(cv, kx, y, r.r - self.s(16) - kx, cols, &items[..items.len().min(shown)]);
    }

    fn signal_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let y = self.card_head(cv, r, "Signal chain", "");
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let sc = m.screen();
        let gpu = sc.and_then(|s| m.st().gpus.iter().find(|g| g.luid == s.adapter_luid)).map_or(m.det.gpu_name.clone(), |g| g.name.clone());
        let conn = sc.map_or(String::new(), |s| s.connector.to_string());
        let panel = sc.map_or(String::new(), |s| s.edid.as_ref().filter(|e| !e.model.is_empty()).map_or(s.name.clone(), |e| e.model.clone()));
        let boxes = [("GPU", gpu), ("CABLE", conn), ("PANEL", panel)];
        let g = self.s(22);
        let bw = (rr - l - g * 2) / 3;
        for (i, (k, v)) in boxes.iter().enumerate() {
            let x = l + i as i32 * (bw + g);
            let b = Rect { l: x, t: y, r: x + bw, b: y + self.s(44) };
            cv.fill_round(b, self.sf(6.0), self.sub);
            self.cap(cv, k, b.l + self.s(10), b.t + self.s(6));
            let t = cv.ellipsize(self.f.cap, v, bw - self.s(20));
            cv.text(self.f.cap, &t, b.l + self.s(10), b.t + self.s(22), self.col.fg);
            if i < 2 {
                let ax = b.r + self.s(4);
                let cy = (b.t + b.b) / 2;
                cv.fill_rect(Rect { l: ax, t: cy, r: ax + g - self.s(8), b: cy + self.s(2) }, self.col.accent);
                chevron(cv, ax + g - self.s(10), cy + 1, self.s(5), false, self.col.accent);
            }
        }
    }

    fn hdr_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let y = self.card_head(cv, r, "Brightness and colour", "");
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let Some(s) = m.screen() else { return };
        let items = m.hdr_facts();
        // Gamut triangle against sRGB, if the panel reports its primaries.
        let tri = self.s(110);
        let tw = m.hdr_tri(rr - l);
        if let Some(p) = s.primaries {
            if tw > 0 {
                let b = Rect { l: rr - tri, t: y, r: rr, b: y + tri - self.s(10) };
                let map = |(x, yy): (f32, f32)| (b.l as f32 + x / 0.8 * b.w() as f32, b.b as f32 - yy / 0.9 * b.h() as f32);
                let srgb_p = [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06), (0.64, 0.33)];
                let pts: Vec<(f32, f32)> = srgb_p.iter().map(|q| map(*q)).collect();
                let dim = self.col.dim;
                cv.stroke_poly(&pts, self.sf(1.0), |_, _| dim);
                let pts: Vec<(f32, f32)> = [p[0], p[1], p[2], p[0]].iter().map(|q| map(*q)).collect();
                let acc = self.col.accent;
                cv.stroke_poly(&pts, self.sf(2.0), |_, _| acc);
                cv.text(self.f.tiny, "panel vs sRGB", b.l, b.b + self.s(2), self.col.dim);
            }
        }
        if items.is_empty() {
            self.note_line(cv, "The panel does not report brightness or colour data", l, y + self.s(14), rr);
            return;
        }
        let w = rr - l - tw;
        let cols = (w / self.s(120)).clamp(1, 2);
        self.kv_grid(cv, l, y, w, cols, &items);
    }

    fn path_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let y = self.card_head(cv, r, "Path check", "pinged once a second");
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let p = m.live().ping.as_ref();
        let (gl, nl) = p.map_or((None, None), |p| {
            let n = |v: &Vec<Option<f32>>| (!v.is_empty()).then(|| net::loss(&v[v.len().saturating_sub(20)..]));
            (n(&p.gw), n(&p.net))
        });
        let state = |l: Option<f32>| match l {
            None => self.col.off,
            Some(x) if x >= 0.5 => self.col.crit,
            Some(x) if x >= 0.1 => self.col.warn,
            _ => self.col.good,
        };
        let hops = [("This PC", self.col.good), ("Router", state(gl)), ("Internet", state(nl))];
        let g = self.s(22);
        let bw = (rr - l - g * 2) / 3;
        for (i, (k, c)) in hops.iter().enumerate() {
            let x = l + i as i32 * (bw + g);
            let b = Rect { l: x, t: y, r: x + bw, b: y + self.s(40) };
            cv.fill_round(b, self.sf(6.0), self.sub);
            let cy = (b.t + b.b) / 2;
            cv.fill_disc((b.l + self.s(14)) as f32, cy as f32, self.sf(5.0), *c);
            let t = cv.ellipsize(self.f.cap, k, bw - self.s(34));
            text_mid(cv, self.f.cap, &t, b.l + self.s(26), cy, self.col.fg);
            if i < 2 {
                let link = if i == 0 { hops[1].1 } else { hops[2].1 };
                cv.fill_rect(Rect { l: b.r + self.s(3), t: cy - self.s(1), r: b.r + g - self.s(3), b: cy + self.s(1) }, link);
            }
        }
        let mut ty = y + self.s(56);
        let last = |v: &Vec<Option<f32>>| v.iter().rev().flatten().next().copied();
        let rows: Vec<(&str, String)> = match p {
            Some(p) => vec![
                ("Router", format!("{} \u{00B7} {} \u{00B7} loss {:.0}%", p.gateway, last(&p.gw).map_or("\u{2013}".into(), |v| format!("{:.0} ms", v)), gl.unwrap_or(0.0))),
                ("Internet", format!("{} \u{00B7} {} \u{00B7} loss {:.0}%", p.target, last(&p.net).map_or("\u{2013}".into(), |v| format!("{:.0} ms", v)), nl.unwrap_or(0.0))),
                ("Jitter", format!("{:.1} ms", net::jitter(&p.net[p.net.len().saturating_sub(30)..]))),
            ],
            None => vec![("Status", "Starting\u{2026}".into())],
        };
        for (k, v) in rows {
            let k = cv.ellipsize(self.f.small, k, self.s(84));
            text_mid(cv, self.f.small, &k, l, ty + self.s(10), self.col.dim);
            let t = cv.ellipsize(self.f.small, &v, rr - l - self.s(90));
            text_mid(cv, self.f.small, &t, l + self.s(90), ty + self.s(10), self.col.fg);
            ty += self.s(22);
        }
    }

    fn outage_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let list = m.outages();
        let y = self.card_head(cv, r, "Drops", &format!("{} since the page opened", list.len()));
        if let Some(b) = self.hit_rect(Hit::CopyOutages) {
            let hot = self.is_hot(Hit::CopyOutages);
            cv.fill_round(b, b.h() as f32 / 2.0, if hot { self.col.accent.with_a(70) } else { self.sub });
            let (f, t) = cv.fit_text(&[self.f.small, self.f.tiny], "Copy for my ISP", b.w() - self.s(12));
            self.text_c(cv, f, &t, (b.l + b.r) / 2, (b.t + b.b) / 2, if list.is_empty() { self.col.dim } else { self.col.fg });
        }
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        if list.is_empty() {
            self.note_line(cv, "No drops. Leave this page open to log them.", l, y + self.s(12), rr);
            return;
        }
        let mut ty = y;
        for o in list.iter().rev().take(8) {
            let when = clock_time(o.start);
            let cause = match o.cause {
                net::Verdict::LocalLoss => "local link",
                net::Verdict::IspLoss => "provider",
                net::Verdict::Offline => "offline",
                net::Verdict::NoGateway => "no router",
                _ => "drop",
            };
            let c = if matches!(o.cause, net::Verdict::IspLoss) { self.col.warn } else { self.col.crit };
            cv.fill_disc((l + self.s(5)) as f32, (ty + self.s(11)) as f32, self.sf(4.0), c);
            let (wf, when) = cv.fit_text(&[self.f.small, self.f.tiny], &when, self.s(100 - 16 - 6));
            text_mid(cv, wf, &when, l + self.s(16), ty + self.s(11), self.col.fg);
            let t = format!("{} \u{00B7} {}", fmt::duration(u64::from(o.secs.max(1))), cause);
            let t = cv.ellipsize(self.f.small, &t, rr - l - self.s(100));
            text_mid(cv, self.f.small, &t, l + self.s(100), ty + self.s(11), self.col.dim);
            ty += self.s(26);
        }
    }

    fn conns_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let rows = m.conn_rows();
        let total: usize = rows.iter().map(|x| x.2).sum();
        let y = self.card_head(cv, r, "Apps talking to the internet", &format!("{total} open connections"));
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        if rows.is_empty() {
            text_mid(cv, self.f.small, "Collecting\u{2026}", l, y + self.s(14), self.col.dim);
            return;
        }
        for (i, (pid, name, n, hosts)) in rows.iter().enumerate() {
            let t = y + i as i32 * self.s(30);
            let cy = t + self.s(15);
            if self.is_hot(Hit::Proc(*pid)) {
                cv.fill_round(Rect { l: r.l + self.s(8), t, r: r.r - self.s(8), b: t + self.s(30) }, self.sf(5.0), self.sub);
            }
            let nm = cv.ellipsize(self.f.small, name, (rr - l) / 3);
            text_mid(cv, self.f.small, &nm, l, cy, self.col.fg);
            let ct = format!("{n}");
            let cw = cv.measure(self.f.cap, &ct).0;
            text_mid(cv, self.f.cap, &ct, rr - cw, cy, self.col.fg);
            let hx = l + (rr - l) / 3 + self.s(10);
            let h = cv.ellipsize(self.f.small, hosts, rr - cw - self.s(12) - hx);
            text_mid(cv, self.f.small, &h, hx, cy, self.col.dim);
        }
    }

    fn space_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let dp = &m.dp;
        let prog = dp.scan.as_ref().map(space::Scan::progress);
        let sub = match (&dp.scan_tree, &prog) {
            (Some(t), p) => format!("{} \u{00B7} {} files{}", fmt::bytes(t.total()), t.total_files(), if p.as_ref().is_some_and(|p| p.fast) { "" } else { " \u{00B7} folder walk" }),
            (None, Some(p)) if !p.done => format!("scanning\u{2026} {} files, {}", p.files, fmt::bytes(p.bytes)),
            _ => String::new(),
        };
        let y = self.card_head(cv, r, "What fills this drive", &sub);
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let busy = prog.as_ref().is_some_and(|p| !p.done);
        if let Some(b) = self.hit_rect(Hit::Scan).filter(|_| !busy) {
            let hot = self.is_hot(Hit::Scan);
            cv.fill_round(b, self.sf(5.0), if hot { self.col.fg.with_a(40) } else { self.sub });
            let (f, t) = cv.fit_text(&[self.f.semi, self.f.small, self.f.tiny], if dp.scan_tree.is_some() { "Scan again" } else { "Scan" }, b.w() - self.s(12));
            self.text_c(cv, f, &t, (b.l + b.r) / 2, (b.t + b.b) / 2, self.col.fg);
        }
        let note = |cv: &mut Canvas, t: &str| {
            let (f, t) = cv.fit_text(&[self.f.small, self.f.tiny], t, rr - l);
            cv.text(f, &t, l, y, self.col.dim);
        };
        let Some(tree) = &dp.scan_tree else {
            match prog {
                Some(p) if p.done => note(cv, p.error.as_deref().unwrap_or("The scan found nothing.")),
                Some(_) => note(cv, "Reading the drive. Other pages stay live meanwhile."),
                None if m.st().admin => note(cv, "Find the biggest folders. Takes a few seconds."),
                None => {
                    note(cv, "Find the biggest folders. Much faster when the app runs as administrator.");
                    if let Some(b) = self.hit_rect(Hit::RunAdmin(1)) {
                        self.admin_button(cv, b, Hit::RunAdmin(1));
                    }
                }
            }
            return;
        };
        // Where we are; click to go up.
        let here = if dp.scan_dir == 0 { dp.scan_root.clone() } else { tree.path(dp.scan_dir) };
        let cy = y + self.s(14);
        let mut x = l;
        if let Some(b) = self.hit_rect(Hit::FolderUp) {
            if self.is_hot(Hit::FolderUp) {
                cv.fill_round(b, self.sf(5.0), self.sub);
            }
            chevron_left(cv, l + self.s(6), cy, self.s(8), self.col.fg);
            x += self.s(18);
        }
        let ht = cv.ellipsize(self.f.small, &here, rr - x);
        text_mid(cv, self.f.small, &ht, x, cy, self.col.fg);
        let top = dp.scan_rows.first().map_or(1, |e| e.bytes).max(1) as f32;
        let c = self.acc(Metric::DiskRead);
        let nw = ((rr - l) as f32 * 0.42) as i32;
        for (i, e) in dp.scan_rows.iter().enumerate() {
            let t = y + self.s(34) + i as i32 * self.s(30);
            let cy = t + self.s(15);
            if !e.is_files_here && self.is_hot(Hit::Folder(e.id)) {
                cv.fill_round(Rect { l: r.l + self.s(8), t, r: r.r - self.s(8), b: t + self.s(30) }, self.sf(5.0), self.sub);
            }
            let name = if e.is_files_here { "Files in this folder" } else { e.name.as_str() };
            let nm = cv.ellipsize(self.f.small, name, nw - self.s(8));
            text_mid(cv, self.f.small, &nm, l, cy, if e.is_files_here { self.col.dim } else { self.col.fg });
            let val = fmt::bytes(e.bytes);
            let vw = self.s(76);
            let br = Rect { l: l + nw, t: cy - self.s(4), r: rr - vw - self.s(8), b: cy + self.s(4) };
            if br.w() > self.s(20) {
                self.hbar(cv, br, e.bytes as f32 / top, c);
            }
            let vwid = cv.measure(self.f.cap, &val).0;
            text_mid(cv, self.f.cap, &val, rr - vwid, cy, self.col.fg);
        }
    }

    /// Accent button that restarts the app elevated, with a small shield.
    fn admin_button(&self, cv: &mut Canvas, b: Rect, h: Hit) {
        let hot = self.is_hot(h);
        let fill = if hot { self.col.accent_fill.mix(self.col.fg, 0.15) } else { self.col.accent_fill };
        cv.fill_round(b, b.h() as f32 / 2.0, fill);
        // Ink from the fill: the accent is bright in some looks (Lime, Bento), deep in others.
        let ink = self.col.on(fill);
        // Shield: a rounded block narrowing to a point.
        let (sx, cy) = (b.l + self.s(14), (b.t + b.b) / 2);
        let (hw, top, mid, bot) = (self.s(5), cy - self.s(6), cy + self.s(1), cy + self.s(7));
        cv.fill_round(Rect { l: sx - hw, t: top, r: sx + hw, b: mid }, self.sf(1.5), ink);
        for k in 0..(bot - mid) {
            let w = hw - hw * k / (bot - mid).max(1);
            cv.fill_rect(Rect { l: sx - w, t: mid + k, r: sx + w, b: mid + k + 1 }, ink);
        }
        let (f, t) = cv.fit_text(&[self.f.semi, self.f.small, self.f.tiny], "Run as administrator", b.r - self.s(4) - (b.l + self.s(26)));
        text_mid(cv, f, &t, b.l + self.s(26), cy, ink);
    }

    fn traffic_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let st = m.live().app_net_state;
        let y = self.card_head(cv, r, "Traffic by app", if st == AppNet::On && !m.in_hover { "click for its menu" } else { "" });
        let l = r.l + self.s(16);
        let note = |cv: &mut Canvas, t: &str| {
            let (f, t) = cv.fit_text(&[self.f.small, self.f.tiny], t, r.r - l - self.s(16));
            cv.text(f, &t, l, y, self.col.dim);
        };
        match st {
            AppNet::On => {
                let c = self.acc(Metric::Down);
                let rows = m.traffic_rows();
                if rows.is_empty() {
                    note(cv, "No app is using the network right now.");
                } else {
                    self.bar_rows(cv, r, y, rows.into_iter().map(|x| (x.0, x.1, x.2, x.3, c)).collect());
                }
            }
            AppNet::NeedsAdmin => {
                note(cv, "Windows shares bytes per app only with an administrator.");
                if let Some(b) = self.hit_rect(Hit::Elevate) {
                    let hot = self.is_hot(Hit::Elevate);
                    let fill = if hot { self.col.accent_fill.mix(self.col.fg, 0.15) } else { self.col.accent_fill };
                    cv.fill_round(b, self.sf(5.0), fill);
                    let (f, t) = cv.fit_text(&[self.f.semi, self.f.small, self.f.tiny], "Restart as administrator", b.w() - self.s(12));
            self.text_c(cv, f, &t, (b.l + b.r) / 2, (b.t + b.b) / 2, self.col.on(fill));
                }
            }
            AppNet::Failed => note(cv, "Windows would not start the traffic counter."),
            AppNet::Starting | AppNet::Off => note(cv, "Starting the traffic counter\u{2026}"),
        }
    }

    fn capacity_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let y = self.card_head(cv, r, "Capacity", "");
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let Some(b) = m.live().batteries.first() else {
            text_mid(cv, self.f.small, "Reading the battery\u{2026}", l, y + self.s(14), self.col.dim);
            return;
        };
        let frac = if b.design_mwh > 0 { b.full_mwh as f32 / b.design_mwh as f32 } else { 0.0 };
        let br = Rect { l, t: y, r: rr, b: y + self.s(30) };
        let c = if frac < 0.6 { self.col.warn } else { self.col.good };
        cv.meter(br, frac, c, self.track);
        let t = format!("{:.0}% of new", frac * 100.0);
        text_mid(cv, self.f.cap, &t, br.l + self.s(10), (br.t + br.b) / 2, self.col.fg);
        self.facts(cv, r, y + self.s(40), &m.bat_facts());
    }

    fn admin_card(&self, cv: &mut Canvas, r: Rect) {
        let y = self.card_head(cv, r, "More with admin rights", "");
        let l = r.l + self.s(16);
        let (f, t) = cv.fit_text(&[self.f.small, self.f.tiny], "SATA and USB drives only share health with an administrator.", r.r - l - self.s(16));
        cv.text(f, &t, l, y, self.col.dim);
        if let Some(b) = self.hit_rect(Hit::Elevate) {
            let hot = self.is_hot(Hit::Elevate);
            let fill = if hot { self.col.accent_fill.mix(self.col.fg, 0.15) } else { self.col.accent_fill };
            cv.fill_round(b, self.sf(5.0), fill);
            let (f, t) = cv.fit_text(&[self.f.semi, self.f.small, self.f.tiny], "Restart as administrator", b.w() - self.s(12));
            self.text_c(cv, f, &t, (b.l + b.r) / 2, (b.t + b.b) / 2, self.col.on(fill));
        }
    }
}

/// Average `n` newest samples into `cols` points (NaN stays NaN when a bucket has no data).
fn reduce_nan(h: &[f32], n: usize, cols: usize) -> Vec<f32> {
    let have = h.len().min(n);
    if have == 0 || cols == 0 {
        return Vec::new();
    }
    let data = &h[h.len() - have..];
    let m = ((cols as f64 * have as f64 / n as f64).round() as usize).clamp(1, have);
    (0..m)
        .map(|k| {
            let lo = k * have / m;
            let hi = ((k + 1) * have / m).max(lo + 1);
            let (sum, cnt) = data[lo..hi].iter().filter(|v| v.is_finite()).fold((0.0f32, 0u32), |a, v| (a.0 + v, a.1 + 1));
            if cnt == 0 {
                f32::NAN
            } else {
                sum / cnt as f32
            }
        })
        .collect()
}

fn chevron_left(cv: &mut Canvas, cx: i32, cy: i32, h: i32, c: Rgba) {
    let half = h / 2;
    for k in 0..=half {
        cv.fill_rect(Rect { l: cx - half + k, t: cy - k, r: cx - half + k + 2, b: cy - k + 1 }, c);
        cv.fill_rect(Rect { l: cx - half + k, t: cy + k, r: cx - half + k + 2, b: cy + k + 1 }, c);
    }
}

/// The app runs elevated (checked once).
fn is_admin() -> bool {
    static A: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *A.get_or_init(crate::sensors::deep::reader::elevated)
}

/// Local time minus UTC, seconds (DST included).
fn local_offset_secs() -> i64 {
    use windows_sys::Win32::System::SystemInformation::GetSystemTime;
    let l = crate::util::local_time();
    // SAFETY: plain out struct.
    let mut u: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetSystemTime(&mut u) };
    let secs = |t: &windows_sys::Win32::Foundation::SYSTEMTIME| i64::from(t.wDay) * 86_400 + i64::from(t.wHour) * 3600 + i64::from(t.wMinute) * 60;
    let mut d = secs(&l) - secs(&u);
    // Across a month boundary the day numbers jump: fold into +-14 h.
    if d > 14 * 3600 {
        d -= ((d + 12 * 3600) / 86_400) * 86_400;
    } else if d < -14 * 3600 {
        d += ((-d + 12 * 3600) / 86_400) * 86_400;
    }
    // Offsets are whole quarter hours.
    (d as f64 / 900.0).round() as i64 * 900
}

/// Local clock time of a unix timestamp, "14:05".
fn clock_time(unix: u64) -> String {
    let local = local_offset_secs();
    let t = (unix as i64 + local).rem_euclid(86_400);
    format!("{:02}:{:02}", t / 3600, t / 60 % 60)
}

// ------------------------------------------------------------------ the part card

/// Text of the part card: what the part is and how it is doing.
pub(super) struct PartInfo {
    title: &'static str,
    /// The live number and its unit ("28.4", "GB").
    num: String,
    unit: String,
    /// Colour cue for the number: a percentage that can run hot.
    heat: Option<f32>,
    name: String,
    sub: String,
    facts: Vec<(&'static str, String)>,
    /// Small extra icons beside the main one (GPU: video memory, temperature).
    extra: usize,
}

/// "28.4 GB" -> ("28.4", "GB").
fn split_unit(t: &str) -> (String, String) {
    match t.split_once(' ') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (t.to_string(), String::new()),
    }
}

/// The same text with every digit an 8: the widest the number gets at this many digits.
fn widest(t: &str) -> String {
    t.chars().map(|c| if c.is_ascii_digit() { '8' } else { c }).collect()
}

impl Monitor {
    /// What the part card of the open page shows; None where there is none (Bluetooth).
    pub(super) fn part_info(&self) -> Option<PartInfo> {
        let s = &self.snap;
        let d = &self.det;
        let without = |v: Vec<(&'static str, String)>, skip: &[&str]| -> Vec<(&'static str, String)> {
            v.into_iter().filter(|x| !skip.contains(&x.0)).take(PART_FACTS).collect()
        };
        let pct = |v: f32| format!("{:.0}", v);
        Some(match self.view? {
            Dev::Cpu => PartInfo {
                title: "Processor",
                num: pct(s.cpu),
                unit: "%".into(),
                heat: Some(s.cpu),
                name: d.cpu_name.clone(),
                sub: if d.base_mhz > 0.0 { format!("{} now \u{00B7} {} cores / {} threads", ghz(cur_mhz(s, d)), d.cores, d.logical) } else { format!("{} cores / {} threads", d.cores, d.logical) },
                facts: without(self.chip_facts(), &["CORES / THREADS"]),
                extra: 0,
            },
            Dev::Mem => {
                let (num, unit) = split_unit(&fmt::bytes(s.ram_used));
                let hw = &d.hw;
                let sticks: Vec<_> = hw.dimms.iter().filter(|x| x.size > 0).collect();
                let installed: u64 = sticks.iter().map(|x| x.size).sum();
                let mut facts: Vec<(&'static str, String)> = Vec::new();
                if !hw.mem_type.is_empty() {
                    facts.push(("TYPE", hw.mem_type.clone()));
                }
                if let Some(sp) = sticks.iter().map(|x| x.speed).max().filter(|v| *v > 0) {
                    facts.push(("SPEED", format!("{sp} MT/s")));
                }
                let form = liticon::MEM_CHOICES.iter().zip([Glyph::Dimm, Glyph::Dimm, Glyph::SoDimm, Glyph::Camm, Glyph::Soldered, Glyph::OnPackage]).skip(1).find(|x| x.1 == self.picks().mem).map(|x| x.0 .1);
                if let Some(f) = form {
                    facts.push(("FORM", f.split(" (").next().unwrap_or(f).to_string()));
                }
                if !sticks.is_empty() {
                    facts.push(("MODULES", format!("{} \u{00D7} {}", sticks.len(), fmt::bytes(sticks[0].size))));
                }
                let total = if installed > 0 { installed } else { s.ram_total };
                PartInfo {
                    title: "Memory",
                    num,
                    unit,
                    heat: Some(s.ram_pct),
                    name: format!("{} {}", fmt::bytes(total), hw.mem_type).trim().to_string(),
                    sub: format!("{:.0}% in use \u{00B7} {} free", s.ram_pct, fmt::bytes(s.ram_total.saturating_sub(s.ram_used))),
                    facts: facts.into_iter().take(PART_FACTS).collect(),
                    extra: 0,
                }
            }
            Dev::Gpu => {
                let g = s.gpu.unwrap_or(0.0);
                let kind = if self.picks().gpu == Glyph::GpuBuiltIn { "built-in GPU" } else { "graphics" };
                PartInfo {
                    title: "Graphics",
                    num: pct(g),
                    unit: "%".into(),
                    heat: Some(g),
                    name: d.gpu_name.clone(),
                    sub: match s.gpu_temp {
                        Some(t) => format!("{kind} \u{00B7} {:.0} \u{00B0}C", t),
                        None => kind.to_string(),
                    },
                    facts: without(self.gpu_facts(), &["TEMPERATURE"]),
                    extra: if s.gpu_temp.is_some() { 2 } else { 1 },
                }
            }
            // The Drives page has a card per drive instead.
            Dev::Disk(_) => return None,
            // The Displays page has a card per screen instead.
            Dev::Display(_) => return None,
            Dev::Net => {
                let (num, unit) = split_unit(&fmt::rate(s.net_down));
                let nf = self.net_facts();
                let get = |k: &str| nf.iter().find(|x| x.0 == k).map(|x| x.1.clone());
                PartInfo {
                    title: "Connection",
                    num: format!("\u{2193} {num}"),
                    unit,
                    heat: None,
                    name: get("ADAPTER").unwrap_or_else(|| "Network".into()),
                    sub: format!("\u{2191} {} \u{00B7} {}", fmt::rate(s.net_up), get("KIND").unwrap_or_default()).trim_end_matches(" \u{00B7} ").to_string(),
                    facts: without(nf, &["ADAPTER", "KIND"]),
                    extra: 0,
                }
            }
            Dev::Battery => {
                let b = s.battery.as_ref()?;
                let bf = self.bat_facts();
                PartInfo {
                    title: "Battery",
                    num: format!("{}", b.percent),
                    unit: "%".into(),
                    heat: None,
                    name: bf.iter().find(|x| x.0 == "MODEL").map_or_else(|| "Battery".into(), |x| x.1.clone()),
                    sub: match (b.charging, b.on_ac, b.secs_left) {
                        (true, _, _) => "charging".to_string(),
                        (false, true, _) => "plugged in".to_string(),
                        (false, false, Some(t)) => format!("{} left", fmt::duration(t as u64)),
                        _ => "on battery".to_string(),
                    },
                    facts: without(bf, &["MODEL"]),
                    extra: 0,
                }
            }
            Dev::Bluetooth | Dev::Addons => return None,
        })
    }

    /// Icon size of the part card for a card `h` tall.
    fn part_icon(&self, h: i32) -> i32 {
        (h - self.sc(14 + 20 + 12) - self.sc(16)).clamp(self.sc(56), self.sc(150))
    }

    /// Width the part card needs: icon, its extras, and the longest line of text.
    fn part_w(&self, h: i32) -> i32 {
        let Some(p) = self.part_info() else { return 0 };
        let m = |f: HFONT, t: &str| crate::render::measure_text(f, t).0;
        let isz = self.part_icon(h);
        let extra = if p.extra > 0 { (isz as f32 * 0.42) as i32 + self.sc(10) } else { 0 };
        // The number at its widest for this many digits, so the card does not twitch as it changes.
        let num = m(self.num_font, &widest(&p.num)).max(m(self.num_font, "888")) + self.sc(6) + m(self.tab_font, &p.unit);
        let name = m(self.semi_font, &p.name).min(self.sc(280));
        let sub = m(self.tab_font, &p.sub).min(self.sc(300));
        let kw = p.facts.iter().map(|f| m(self.tab_font, f.0)).max().unwrap_or(0);
        let vw = p.facts.iter().map(|f| m(self.tab_font, &f.1)).max().unwrap_or(0).min(self.sc(220));
        let facts = if p.facts.is_empty() { 0 } else { kw * 85 / 100 + self.sc(14) + vw };
        let text = num.max(name).max(sub).max(facts);
        (self.sc(16) + isz + extra + self.sc(18) + text + self.sc(16)).min(self.sc(PART_MAX_W))
    }

    /// The open page's part icon moves (charging, packets, fans): the host repaints just the card.
    pub(super) fn part_moving(&self) -> bool {
        let s = &self.snap;
        let pk = self.picks();
        let lv = |v: f32| Live { v, ..Live::default() };
        match self.view {
            Some(Dev::Gpu) => pk.gpu.moves(&lv(s.gpu.unwrap_or(0.0))) || Glyph::Temp.moves(&lv(s.gpu_temp.unwrap_or(0.0))),
            Some(Dev::Disk(_)) => !self.moving_drives().is_empty(),
            Some(Dev::Net) => pk.net.moves(&Live { down: log_frac(s.net_down), up: log_frac(s.net_up), ..Live::default() }),
            Some(Dev::Battery) => s.battery.as_ref().is_some_and(|b| Glyph::Battery.moves(&Live { v: b.percent as f32, charging: b.charging, on_ac: b.on_ac, ..Live::default() })),
            _ => false,
        }
    }

    /// The words of a drive, screen or part in a narrow cell of the hover window.
    pub(super) fn mini_dev(&self, it: &hover::Item) -> Option<hover::Mini> {
        Some(match it {
            hover::Item::Drive(n) => {
                let vols = self.disk_vols(*n);
                let (free, total) = vols.iter().fold((0, 0), |a, v| (a.0 + v.free, a.1 + v.total));
                let act = self.det.disks.iter().find(|x| x.num == Some(*n)).map_or(0.0, |x| x.active);
                let letters = self.letters_text(*n);
                let (big, unit) = if total > 0 {
                    let (a, b) = split_unit(&fmt::bytes(free));
                    (a, format!("{b} free"))
                } else {
                    split_unit(&self.det.hw.drive(*n).map_or("--".into(), |d| fmt::bytes(d.size)))
                };
                let low = total > 0 && (free < total / 10);
                hover::Mini { big, unit, sub: format!("{act:.0}% busy"), name: if letters.is_empty() { self.drive_name(*n) } else { letters }, warn: low }
            }
            hover::Item::Screen(i) => {
                let x = self.screen_info(*i);
                let now = x.measured.unwrap_or(x.set);
                hover::Mini { big: format!("{now:.0}"), unit: "Hz".into(), sub: if x.w > 0 { format!("{} \u{00D7} {}", x.w, x.h) } else { x.link.clone() }, name: x.name.clone(), warn: x.below_max() }
            }
            hover::Item::Part(_) => {
                let p = self.part_info()?;
                hover::Mini { big: p.num, unit: p.unit, sub: p.sub.split(" \u{00B7} ").next().unwrap_or("").to_string(), name: p.title.to_string(), warn: false }
            }
            _ => return None,
        })
    }

    /// Drive icon of disk `n`: the user's pick, else this drive's own bus.
    fn disk_glyph(&self, n: u32) -> Glyph {
        if self.icon_picks[2] > 0 {
            return self.picks().disk;
        }
        self.det.hw.drive(n).map_or(self.picks().disk, |d| liticon::disk_glyph(liticon::disk_kind(d)))
    }
}

impl Draw<'_> {
    /// One screen on the Displays page: its shape as the icon, refresh as the big number, set
    /// against what the panel can do, frame pacing (the open screen), signal / HDR / link.
    pub(super) fn screen_card(&self, cv: &mut Canvas, i: u32, r: Rect, rc: Rect) {
        let m = self.m;
        let x = m.screen_info(i);
        let open = m.view == Some(Dev::Display(i));
        let ringed = open && !m.in_hover;
        let rad = self.sf(crate::look::current_card_radius() as f32);
        self.card(cv, r);
        let ring = self.acc(Metric::Cpu);
        if ringed {
            cv.stroke_round(r, rad, ring);
            cv.stroke_round(Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 }, (rad - 1.0).max(0.0), ring);
        } else if self.hot_open(Dev::Display(i), rc) {
            self.open_ring(cv, r);
        }
        let pad = self.s(16);
        let (l, rr) = (r.l + pad, r.r - pad);
        let mut y = r.t + pad;
        let max = x.max.unwrap_or(x.set).max(x.set).max(1.0);
        let now = x.measured.unwrap_or(x.set);
        let tk = crate::look::tokens(self.dark());
        let isz = self.s(DRIVE_ICON);
        liticon::draw(cv, x.glyph, l as f32, y as f32, isz as f32, &Live { v: (now / max * 100.0).min(100.0), warn: m.warn, crit: m.crit, ..Live::default() }, &m.ianim, &tk);
        let tx = l + isz + self.s(18);
        let tw = rr - tx;
        let slow = x.below_max();
        if tw > self.s(40) {
            let name = cv.ellipsize(self.f.semi, &x.name, tw - self.pin_w());
            cv.text(self.f.semi, &name, tx, y + self.s(2), self.col.fg);
            let mut ty = y + self.s(26);
            let num = if now >= 100.0 || x.measured.is_none() { format!("{:.0}", now) } else { format!("{:.1}", now) };
            let (_, nh) = cv.measure(m.num_font, &num);
            let nw = cv.numeral(m.num_font, &num, tx, ty, self.col.fg).max(cv.measure(m.num_font, &num).0);
            let u = if x.measured.is_some() { "Hz measured" } else { "Hz" };
            let (_, uh) = cv.measure(self.f.small, u);
            cv.text(self.f.small, u, tx + nw + self.s(5), ty + nh - uh - self.s(6), self.col.dim);
            ty += nh + self.s(4);
            let mut parts: Vec<String> = Vec::new();
            if slow {
                parts.push(format!("{:.0} of {:.0} Hz", x.set, max));
            }
            if x.w > 0 {
                parts.push(format!("{} \u{00D7} {}", x.w, x.h));
            }
            if let Some(d) = x.diag {
                parts.push(format!("{:.0}\u{2033}", d));
            }
            if x.max.is_some() && !slow {
                parts.push("full speed".into());
            }
            if x.primary {
                parts.push("main".into());
            }
            let sub = cv.ellipsize(self.f.small, &parts.join(" \u{00B7} "), tw);
            cv.text(self.f.small, &sub, tx, ty, if slow { self.col.warn } else { self.col.dim });
        }
        y += isz + self.s(14);
        // Refresh set against the panel's best, and sharpness.
        let lw = self.s(78);
        let rows: [(&str, f32, String, Rgba); 2] = [
            (
                "REFRESH",
                (x.set / max).clamp(0.0, 1.0),
                match x.max {
                    Some(_) if slow => format!("{:.0} of {:.0} Hz", x.set, max),
                    Some(_) => format!("{:.0} Hz, the most", x.set),
                    None => format!("{:.0} Hz set", x.set),
                },
                if slow { self.col.warn } else { self.acc(Metric::Cpu) },
            ),
            {
                let ppi = m.st().screens.get(i as usize).and_then(|sc| sc.edid.as_ref()).filter(|e| e.width_cm > 0).map(|e| x.w as f32 / (f32::from(e.width_cm) / 2.54));
                ("SHARPNESS", ppi.map_or(0.0, |p| (p / 220.0).clamp(0.0, 1.0)), ppi.map_or("\u{2013}".to_string(), |p| format!("{:.0} ppi", p)), self.acc(Metric::Cpu))
            },
        ];
        for (k, frac, t, c) in rows {
            let cy = y + self.s(11);
            text_mid(cv, self.f.tiny, k, l, cy, self.col.dim);
            let t = cv.ellipsize(self.f.small, &t, (rr - l) * 40 / 100);
            let tw = cv.measure(self.f.small, &t).0;
            text_mid(cv, self.f.small, &t, rr - tw, cy, self.col.dim);
            let bl = l + lw;
            if rr - tw - self.s(12) - bl > self.s(40) {
                self.cells(cv, bl, rr - tw - self.s(12), cy, frac, c);
            }
            y += self.s(22);
        }
        y += self.s(14);
        // Frame pacing of the open screen (measured each second); the others are not measured.
        let half = self.s(44);
        if open {
            let hz = m.dp.get("hz");
            let tail = &hz[hz.len().saturating_sub(DRIVE_SPARK)..];
            let lo = max * 0.55;
            let top = max * 1.04;
            let norm: Vec<f32> = tail.iter().map(|v| if v.is_finite() { ((v - lo) / (top - lo)).clamp(0.0, 1.0) } else { 0.0 }).collect();
            let my = y + half - ((max - lo) / (top - lo) * half as f32) as i32;
            cv.fill_round(Rect { l, t: my, r: rr, b: my + 1 }, 0.0, self.track);
            cv.spark(Rect { l, t: y, r: rr, b: y + half }, &norm, self.acc(Metric::Cpu));
        } else {
            self.note_line(cv, if m.in_hover { "Open Displays to measure it" } else { "Measured when you open it" }, l, y + half / 2, rr);
        }
        y += half + self.s(4);
        let line = if open { format!("Frame pacing, last minute \u{00B7} line = {:.0} Hz", max) } else { format!("{:.0} Hz set in Windows", x.set) };
        let line = cv.ellipsize(self.f.small, &line, rr - l);
        cv.text(self.f.small, &line, l, y, self.col.dim);
        y += self.s(18 + 12);
        self.kv_grid(cv, l, y, rr - l, 3, &[("SIGNAL", x.signal.clone()), ("HDR", x.hdr.clone()), ("LINK", x.link.clone())]);
        if m.in_hover {
            return;
        }
        let hint = if open { "Its signal, cable and panel are below" } else { "Click for its signal, cable and panel" };
        let cy = r.b - pad - self.s(7);
        let (f, t) = cv.fit_text(&[self.f.tiny], hint, rr - l);
        let tw = cv.measure(f, &t).0;
        text_mid(cv, f, &t, (l + rr - tw) / 2, cy, if open { ring } else { self.col.dim });
    }

    /// One drive on the Drives page: live icon, free space, a bar per drive letter, read and
    /// write, health / temperature / link. `r` on screen, `rc` the same in content coordinates.
    pub(super) fn drive_card(&self, cv: &mut Canvas, n: u32, r: Rect, rc: Rect) {
        let m = self.m;
        let open = m.view == Some(Dev::Disk(n));
        let rad = self.sf(crate::look::current_card_radius() as f32);
        self.card(cv, r);
        let ring = self.acc(Metric::DiskRead);
        if open {
            cv.stroke_round(r, rad, ring);
            cv.stroke_round(Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 }, (rad - 1.0).max(0.0), ring);
        } else if self.hot_open(Dev::Disk(n), rc) {
            self.open_ring(cv, r);
        }
        let pad = self.s(16);
        let (l, rr) = (r.l + pad, r.r - pad);
        let mut y = r.t + pad;
        let stat = m.det.disks.iter().find(|x| x.num == Some(n));
        let act = stat.map_or(0.0, |x| x.active);
        let tk = crate::look::tokens(self.dark());
        let isz = self.s(DRIVE_ICON);
        liticon::draw(cv, m.disk_glyph(n), l as f32, y as f32, isz as f32, &Live { v: act, warn: m.warn, crit: m.crit, ..Live::default() }, &m.ianim, &tk);
        // Name, free space, size / kind / letters.
        let tx = l + isz + self.s(18);
        let tw = rr - tx;
        let vols = m.disk_vols(n);
        let free: u64 = vols.iter().map(|v| v.free).sum();
        let total: u64 = vols.iter().map(|v| v.total).sum();
        let drive = m.det.hw.drive(n);
        if tw > self.s(40) {
            let name = cv.ellipsize(self.f.semi, &m.drive_name(n), tw - self.pin_w());
            cv.text(self.f.semi, &name, tx, y + self.s(2), self.col.fg);
            let mut ty = y + self.s(26);
            if total > 0 {
                let (num, unit) = split_unit(&fmt::bytes(free));
                let used = 100.0 - free as f32 / total as f32 * 100.0;
                let (_, nh) = cv.measure(m.num_font, &num);
                let nw = cv.numeral(m.num_font, &num, tx, ty, self.heat_text(used)).max(cv.measure(m.num_font, &num).0);
                let u = format!("{unit} free");
                let (_, uh) = cv.measure(self.f.small, &u);
                cv.text(self.f.small, &u, tx + nw + self.s(5), ty + nh - uh - self.s(6), self.col.dim);
                ty += nh + self.s(4);
            }
            let kind = drive.map_or(String::new(), |d| {
                let k = match d.ssd {
                    Some(true) => " SSD",
                    Some(false) => " HDD",
                    None => "",
                };
                format!("{}{k}", d.bus).trim().to_string()
            });
            let size = if total > 0 { format!("of {}", fmt::bytes(total)) } else { drive.map_or(String::new(), |d| fmt::bytes(d.size)) };
            let letters = m.letters_text(n);
            let sub: Vec<&str> = [size.as_str(), kind.as_str(), if letters.is_empty() { "no drive letter" } else { letters.as_str() }].into_iter().filter(|t| !t.is_empty()).collect();
            let sub = cv.ellipsize(self.f.small, &sub.join(" \u{00B7} "), tw);
            cv.text(self.f.small, &sub, tx, ty, self.col.dim);
        }
        y += isz + self.s(14);
        // A row per drive letter: letter, space cells, free and name.
        let base = self.acc(Metric::DiskFree);
        for v in vols.iter().take(m.drive_vrows() as usize) {
            let cy = y + self.s(11);
            text_mid(cv, self.f.cap, &v.letter, l, cy, self.col.fg);
            let t = if v.label.is_empty() { format!("{} free", fmt::bytes(v.free)) } else { format!("{} free \u{00B7} {}", fmt::bytes(v.free), v.label) };
            let t = cv.ellipsize(self.f.small, &t, (rr - l) * 45 / 100);
            let tw = cv.measure(self.f.small, &t).0;
            text_mid(cv, self.f.small, &t, rr - tw, cy, self.col.dim);
            let used = 1.0 - v.free as f32 / v.total.max(1) as f32;
            let bl = l + self.s(30);
            if rr - tw - self.s(12) - bl > self.s(40) {
                self.cells(cv, bl, rr - tw - self.s(12), cy, used, self.heat(base, used * 100.0));
            }
            y += self.s(22);
        }
        if vols.is_empty() {
            self.note_line(cv, "No drive letters on this drive", l, y + self.s(11), rr);
        }
        // Every card keeps room for the same number of letter rows, so the rows below line up.
        y = r.t + pad + isz + self.s(14) + m.drive_vrows() * self.s(22) + self.s(14);
        // Read up, write down, last minute, on one scale.
        let (a, b) = m.disk_hist(n);
        let tail = |v: &[f32]| v[v.len().saturating_sub(DRIVE_SPARK)..].to_vec();
        let (a, b) = (tail(&a), tail(&b));
        let peak = a.iter().chain(b.iter()).copied().filter(|v| v.is_finite()).fold(1024.0 * 1024.0, f32::max);
        let norm = |v: &[f32]| v.iter().map(|x| if x.is_finite() { x / peak } else { 0.0 }).collect::<Vec<f32>>();
        let half = self.s(22);
        let mid = y + half;
        cv.fill_round(Rect { l, t: mid, r: rr, b: mid + 1 }, 0.0, self.track);
        cv.spark_dir(Rect { l, t: y, r: rr, b: mid }, &norm(&a), self.acc(Metric::DiskRead), false);
        cv.spark_dir(Rect { l, t: mid + 1, r: rr, b: mid + 1 + half }, &norm(&b), self.acc(Metric::DiskWrite), true);
        y += 2 * half + self.s(4);
        let rate = stat.map_or(String::new(), |x| format!("{} read \u{00B7} {} write \u{00B7} {:.0}% busy", fmt::rate(x.read), fmt::rate(x.write), x.active));
        let rate = cv.ellipsize(self.f.small, &rate, rr - l);
        cv.text(self.f.small, &rate, l, y, self.col.dim);
        y += self.s(18 + 12);
        // Health, temperature, link.
        let deep = m.st().disk(n);
        let h = deep.and_then(|x| x.health.as_ref());
        let health = match h {
            Some(h) => format!("{}%", h.life_left),
            None if !m.st().admin && deep.is_none_or(|x| !x.extra.nvme) => "Needs admin".into(),
            None => "Not shared".into(),
        };
        let temp = h.and_then(|h| h.temp_c).map_or("\u{2013}".to_string(), |t| format!("{t} \u{00B0}C"));
        let link = match deep.and_then(|x| x.extra.pcie) {
            Some((g, w, _, _)) => format!("Gen{g} x{w}"),
            None => drive.map_or("\u{2013}".to_string(), |d| if d.bus.is_empty() { "\u{2013}".to_string() } else { d.bus.clone() }),
        };
        self.kv_grid(cv, l, y, rr - l, 3, &[("HEALTH", health), ("TEMPERATURE", temp), ("LINK", link)]);
        // What a click does.
        if m.in_hover {
            return;
        }
        let hint = if open { "Its apps, health and space are below" } else { "Click for its apps, health and space" };
        let cy = r.b - pad - self.s(7);
        let (f, t) = cv.fit_text(&[self.f.tiny], hint, rr - l);
        let tw = cv.measure(f, &t).0;
        text_mid(cv, f, &t, (l + rr - tw) / 2, cy, if open { ring } else { self.col.dim });
    }

    /// The part card: the live icon on the left, the number, name, a sub line and the key facts beside it.
    pub(super) fn part_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let Some(p) = m.part_info() else { return };
        self.card(cv, r);
        let y = self.card_head(cv, r, p.title, "");
        let isz = m.part_icon(r.h()).min(r.w() / 3);
        let ix = r.l + self.s(16);
        let iy = y + ((r.b - self.s(16) - y) - isz) / 2;
        self.part_glyph(cv, ix as f32, iy.max(y) as f32, isz as f32);
        let mut tx = ix + isz + self.s(18);
        if p.extra > 0 {
            let es = (isz as f32 * 0.42) as i32;
            let tk = crate::look::tokens(self.dark());
            let s = &m.snap;
            let d = &m.det;
            let pk = m.picks();
            let base = Live { warn: m.warn, crit: m.crit, ..Live::default() };
            let vram = if pk.vram == Glyph::VramShared {
                d.vram_shared.map_or(0.0, |u| u as f32 / d.shared_total.max(1) as f32 * 100.0)
            } else {
                s.vram_used.map_or(0.0, |u| u as f32 / d.vram_total.max(1) as f32 * 100.0)
            };
            let ex = ix + isz + self.s(10);
            let cy = (iy.max(y) + isz / 2) as f32;
            let top = if p.extra > 1 { cy - es as f32 - self.sf(2.0) } else { cy - es as f32 / 2.0 };
            liticon::draw(cv, pk.vram, ex as f32, top, es as f32, &Live { v: vram, v2: s.ram_pct, ..base }, &m.ianim, &tk);
            if p.extra > 1 {
                liticon::draw(cv, Glyph::Temp, ex as f32, top + es as f32 + self.sf(4.0), es as f32, &Live { v: s.gpu_temp.unwrap_or(0.0), ..base }, &m.ianim, &tk);
            }
            tx = ex + es + self.s(18);
        }
        let rr = r.r - self.s(16);
        let tw = rr - tx;
        if tw < self.s(40) {
            return;
        }
        // Number and unit.
        let numc = p.heat.map_or(self.col.fg, |h| self.heat_text(h));
        let (_, nh) = cv.measure(m.num_font, &p.num);
        let nw = cv.numeral(m.num_font, &p.num, tx, y, numc).max(cv.measure(m.num_font, &p.num).0);
        let (_, uh) = cv.measure(self.f.small, &p.unit);
        cv.text(self.f.small, &p.unit, tx + nw + self.s(5), y + nh - uh - self.s(6), self.col.dim);
        let mut ty = y + nh + self.s(6);
        let name = cv.ellipsize(self.f.semi, &p.name, tw);
        cv.text(self.f.semi, &name, tx, ty, self.col.fg);
        ty += self.s(20);
        let sub = cv.ellipsize(self.f.small, &p.sub, tw);
        cv.text(self.f.small, &sub, tx, ty, self.col.dim);
        ty += self.s(26);
        // Facts: key and value columns, as many as fit.
        let kw = p.facts.iter().map(|f| cv.measure(self.f.tiny, f.0).0).max().unwrap_or(0);
        let vx = tx + kw + self.s(14);
        for (k, v) in &p.facts {
            if ty + self.s(16) > r.b - self.s(12) {
                break;
            }
            let (_, kh) = cv.measure(self.f.tiny, k);
            let (_, vh) = cv.measure(self.f.small, v);
            cv.text(self.f.tiny, k, tx, ty + (vh - kh) / 2, self.col.dim);
            let v = cv.ellipsize(self.f.small, v, rr - vx);
            cv.text(self.f.small, &v, vx, ty, self.col.fg);
            ty += self.s(18);
        }
    }

    /// A drive's, screen's or part's picture in a narrow cell of the hover window.
    pub(super) fn mini_glyph(&self, cv: &mut Canvas, it: &hover::Item, sq: Rect) {
        let m = self.m;
        let tk = crate::look::tokens(self.dark());
        let base = Live { warn: m.warn, crit: m.crit, ..Live::default() };
        let (g, v) = match it {
            hover::Item::Drive(n) => (m.disk_glyph(*n), m.det.disks.iter().find(|x| x.num == Some(*n)).map_or(0.0, |x| x.active)),
            hover::Item::Screen(i) => {
                let x = m.screen_info(*i);
                let max = x.max.unwrap_or(x.set).max(x.set).max(1.0);
                (x.glyph, (x.measured.unwrap_or(x.set) / max * 100.0).min(100.0))
            }
            _ => return self.part_glyph(cv, sq.l as f32, sq.t as f32, sq.w() as f32),
        };
        liticon::draw(cv, g, sq.l as f32, sq.t as f32, sq.w() as f32, &Live { v, ..base }, &m.ianim, &tk);
    }

    /// The open page's part, live, in the square of side `size` at (x, y).
    fn part_glyph(&self, cv: &mut Canvas, x: f32, y: f32, size: f32) {
        let m = self.m;
        let s = &m.snap;
        let d = &m.det;
        let tk = crate::look::tokens(self.dark());
        let pk = m.picks();
        let base = Live { warn: m.warn, crit: m.crit, ..Live::default() };
        let (g, lv) = match m.view {
            Some(Dev::Cpu) => (Glyph::Cpu, Live { v: s.cpu, cores: &d.core_pct, ..base }),
            Some(Dev::Mem) => (pk.mem, Live { v: s.ram_pct, ..base }),
            Some(Dev::Gpu) => {
                let vram = s.vram_used.map_or(0.0, |u| u as f32 / d.vram_total.max(1) as f32 * 100.0);
                (pk.gpu, Live { v: s.gpu.unwrap_or(0.0), v2: vram, ..base })
            }
            Some(Dev::Display(_)) => {
                let set = m.screen().map_or(0.0, |sc| sc.hz);
                let got = m.live().measured_hz;
                let v = if set > 0.0 && got > 0.0 { (got / set * 100.0).min(100.0) } else { 100.0 };
                (Glyph::Display, Live { v, ..base })
            }
            Some(Dev::Net) => (pk.net, Live { down: log_frac(s.net_down), up: log_frac(s.net_up), ..base }),
            Some(Dev::Battery) => {
                let Some(b) = &s.battery else { return };
                (Glyph::Battery, Live { v: b.percent as f32, charging: b.charging, on_ac: b.on_ac, ..base })
            }
            _ => return,
        };
        liticon::draw(cv, g, x, y, size, &lv, &m.ianim, &tk);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_speeds_from_part_numbers() {
        assert_eq!(kit_speed("F5-6000J3038F16G"), Some(6000));
        assert_eq!(kit_speed("CMK32GX5M2B6000C36"), Some(6000));
        assert_eq!(kit_speed("KF560C36-16"), Some(6000));
        assert_eq!(kit_speed("KF432C16BB/8"), Some(3200));
        assert_eq!(kit_speed("CP16G4DFRA32A"), Some(3200));
        assert_eq!(kit_speed("M425R1GB4BB0-CQKOL"), None);
    }

    #[test]
    fn nice_axis_maximum() {
        assert_eq!(nice_max(73.0), 100.0);
        assert_eq!(nice_max(180.0), 200.0);
        assert_eq!(nice_max(2.2), 2.5);
        assert_eq!(nice_max(0.0), 1.0);
    }

    #[test]
    fn stats_skip_gaps() {
        let d = [1.0, f32::NAN, 3.0, 5.0];
        assert_eq!(stats(&d, 4), Some((1.0, 3.0, 5.0)));
        assert_eq!(stats(&[f32::NAN], 4), None);
    }

    #[test]
    fn reduce_keeps_gaps() {
        let d = [1.0, 1.0, f32::NAN, f32::NAN];
        let r = reduce_nan(&d, 4, 2);
        assert_eq!(r[0], 1.0);
        assert!(r[1].is_nan());
    }
    // ---- text fit: every look's own fonts, at the narrowest boxes the layouts make

    use crate::insights::view::Fonts as ViewFonts;
    use crate::look::Look;
    use crate::sensors::hw::Dimm;
    use windows_sys::Win32::Graphics::Gdi::HFONT;

    fn tw(f: HFONT, s: &str) -> i32 {
        crate::render::measure_text(f, s).0
    }

    /// `s` whole in one of `fonts` within `w`.
    fn whole(fonts: &[HFONT], s: &str, w: i32) -> bool {
        fonts.iter().any(|&f| tw(f, s) <= w)
    }

    /// The window's real fonts for every look (the bundled faces, through
    /// `faces_for` and `fonts::pick`) at 100 / 125 / 150 / 200 %.
    fn each_look(mut f: impl FnMut(Look, u32, &ViewFonts)) {
        assert!(crate::fonts::ready(), "bundled fonts did not load");
        for dpi in [96u32, 120, 144, 192] {
            for look in Look::ALL {
                let fs = crate::settings_ui::Fonts::for_look(dpi, look);
                f(look, dpi, &fs.view());
                fs.free();
            }
        }
    }

    /// Content widths of the Monitor page (DIP): the narrowest (720 DIP window,
    /// compact pane), both sides of every column break, and the widest.
    /// 3112 DIP is the owner's maximized 3456 px window at 100 % (less the pane and margins).
    const WIDTHS: [i32; 19] = [624, 640, 660, 700, 719, 720, 760, 840, 1000, 1239, 1240, 1500, 1719, 1720, 2400, 2599, 2600, 3112, 3600];

    /// Every window width a live resize passes through (2 DIP apart, plus the
    /// layout breakpoints on both sides), from the narrowest window to 3600 DIP
    /// (a maximized window on an ultrawide screen).
    fn resize_sweep() -> impl Iterator<Item = i32> {
        (624..=3600).step_by(2).chain(WIDTHS)
    }

    /// A laptop with soldered LPDDR5: eight "slots" that differ only in the middle.
    fn lpddr(n: usize) -> Vec<Dimm> {
        let ch = ["A", "B", "C", "D"];
        (0..n)
            .map(|i| Dimm { slot: format!("Controller{}-Channel{}-DIMM0", i / 4, ch[i % 4]), size: 12 << 30, maker: "Samsung".into(), part: "K3KL9L90CM-MGCT".into(), speed: 6400, rated: 6400, form: 0x0B })
            .collect()
    }

    #[test]
    fn slot_labels_keep_the_part_that_differs() {
        assert_eq!(slot_labels(&["ChannelA-DIMM0", "ChannelA-DIMM1", "ChannelB-DIMM0", "ChannelB-DIMM1"]), ["A0", "A1", "B0", "B1"]);
        assert_eq!(slot_labels(&["DIMM_A1", "DIMM_A2", "DIMM_B1", "DIMM_B2"]), ["A1", "A2", "B1", "B2"]);
        assert_eq!(slot_labels(&["Controller0-ChannelA-DIMM0", "Controller0-ChannelB-DIMM0", "Controller1-ChannelA-DIMM0", "Controller1-ChannelB-DIMM0"]), ["0A", "0B", "1A", "1B"]);
        assert_eq!(slot_labels(&["ChannelA-DIMM0", "ChannelB-DIMM0"]), ["A", "B"]);
        assert_eq!(slot_labels(&["DIMM 0", "DIMM 1"]), ["0", "1"]);
        assert_eq!(slot_labels(&["DIMM_A1"]), ["A1"]);
        // Soldered LPDDR: every device locator "DIMM 0", told apart by bank or number (hw::unique_slots).
        assert_eq!(slot_labels(&["P0 CHANNEL A DIMM 0", "P0 CHANNEL B DIMM 0", "P0 CHANNEL C DIMM 0"]), ["A", "B", "C"]);
        assert_eq!(slot_labels(&["DIMM 0 #1", "DIMM 0 #2", "DIMM 0 #3"]), ["1", "2", "3"]);
        assert_eq!(size_short("12.0 GB"), ("12 GB".to_string(), "12G".to_string()));
        assert_eq!(size_short("1.00 TB"), ("1 TB".to_string(), "1T".to_string()));
    }

    /// The reported bug: 8 LPDDR5 slots in the Memory page's column drew
    /// "12.0 GB" wider than its 45 px tile, over the next one, in every look.
    /// Now the tiles wrap into rows before they get narrower than the widest
    /// size in the look's semibold face, and the card / "This PC" grow for them.
    #[test]
    fn memory_slots_fit_every_look() {
        each_look(|look, dpi, f| {
            let s = |v: i32| (v * dpi as i32 + 48) / 96;
            for n in [1usize, 2, 4, 6, 8] {
                let mut m = Monitor::new();
                m.tab_font = f.small;
                m.semi_font = f.semi;
                let hw = std::sync::Arc::make_mut(&mut m.det.hw);
                hw.dimms = lpddr(n);
                hw.mem_type = "LPDDR5".into();
                let slots: Vec<&str> = m.det.hw.dimms.iter().map(|d| d.slot.as_str()).collect();
                let short = slot_labels(&slots);
                for dip in resize_sweep() {
                    let w = s(dip);
                    let mut cols_w = Vec::new();
                    m.view = None;
                    m.layout(dpi, 0, w, 0);
                    let sys = m.boxes.iter().find(|b| b.0 == Sec::Sys).expect("This PC card").1;
                    assert!(sys.h() >= m.need_h(Sec::Sys, sys.w()));
                    cols_w.push(("This PC", m.sys_mem_w(sys.w() - s(32)), None));
                    m.view = Some(Dev::Mem);
                    m.layout(dpi, 0, w, 0);
                    let st = m.dp.cards.iter().find(|c| c.0 == Card::Sticks).expect("Memory sticks card").1;
                    cols_w.push(("Memory sticks", st.w() - s(32), Some(st)));
                    for (what, mw, card) in cols_w {
                        let (cols, rows, bw) = m.dimm_grid(mw);
                        let ctx = format!("{look:?} {dpi} dpi, {n} slots, {dip} DIP, {what} ({mw} px): {cols}x{rows} tiles of {bw} px");
                        assert!(cols * rows >= n as i32 && (rows - 1) * cols < n as i32, "{ctx}: rows");
                        assert!(cols * bw + (cols - 1) * s(8) <= mw, "{ctx}: tiles run past the column");
                        let avail = bw - s(8);
                        assert!(tw(f.semi, DIMM_WORST) <= avail, "{ctx}: {DIMM_WORST} is {} px", tw(f.semi, DIMM_WORST));
                        assert!(tw(f.tiny, "Empty") <= avail, "{ctx}: Empty");
                        for l in &short {
                            assert!(tw(f.tiny, l) <= avail, "{ctx}: slot {l}");
                        }
                        // The caption and the facts beside it.
                        assert!(tw(f.tiny, "MEMORY SLOTS") + s(12) + s(30) <= mw, "{ctx}: caption");
                        if let Some(card) = card {
                            // Every row of tiles is inside the card.
                            assert!(card.h() >= s(46) + m.dimm_h(mw) + s(10) + s(16), "{ctx}: card too short for {rows} rows");
                        }
                    }
                }
            }
        });
    }

    /// The reported inconsistency: at a narrow window the slot tiles were
    /// wide enough for "P0 CHANNEL A DIMM 0" and drew it in full, while wider
    /// layouts drew "A". Every layout (This PC and the Memory page, every
    /// width, look and scale) now draws the short label, whole.
    #[test]
    fn slot_tiles_use_short_labels_in_every_layout() {
        let want = ["A", "B", "C", "D", "E", "F", "G", "H"];
        each_look(|look, dpi, f| {
            let s = |v: i32| (v * dpi as i32 + 48) / 96;
            for n in [2usize, 4, 8] {
                let mut m = Monitor::new();
                m.tab_font = f.small;
                m.semi_font = f.semi;
                let hw = std::sync::Arc::make_mut(&mut m.det.hw);
                hw.dimms = (0..n)
                    .map(|i| Dimm { slot: format!("P0 CHANNEL {} DIMM 0", want[i]), size: 4 << 30, maker: "Micron".into(), part: "MT62F1G32D2DS".into(), speed: 6400, rated: 6400, form: 0x0B })
                    .collect();
                hw.mem_type = "LPDDR5".into();
                for dip in resize_sweep() {
                    let w = s(dip);
                    let mut widths = Vec::new();
                    m.view = None;
                    m.layout(dpi, 0, w, 0);
                    let sys = m.boxes.iter().find(|b| b.0 == Sec::Sys).expect("This PC card").1;
                    widths.push(("This PC", m.sys_mem_w(sys.w() - s(32))));
                    m.view = Some(Dev::Mem);
                    m.layout(dpi, 0, w, 0);
                    let st = m.dp.cards.iter().find(|c| c.0 == Card::Sticks).expect("Memory sticks card").1;
                    widths.push(("Memory sticks", st.w() - s(32)));
                    for (what, mw) in widths {
                        let (_, _, bw) = m.dimm_grid(mw);
                        let avail = bw - s(8);
                        for (i, w) in want.iter().take(n).enumerate() {
                            assert_eq!(m.slot_label(i, f.tiny, avail), *w, "{look:?} {dpi} dpi, {n} slots, {dip} DIP, {what}: slot {i}");
                        }
                    }
                }
            }
        });
    }

    /// Fixed-width controls of the Monitor pages: the label whole (in the
    /// first face that fits, as the drawing picks it) inside the control.
    #[test]
    fn fixed_controls_fit_every_look() {
        each_look(|look, dpi, f| {
            let s = |v: i32| (v * dpi as i32 + 48) / 96;
            let ctx = |what: &str| format!("{look:?} {dpi} dpi: {what}");
            let up = |t: &str| if look.family() == Look::Bento { t.to_string() } else { t.to_uppercase() };
            // The widths the layout gives the three buttons whose label is the widest of its row: the
            // fixed width, or more where the look's face needs it (`fit_w`); the old looks never do.
            let mut m = Monitor::new();
            m.tab_font = f.small;
            m.dpi = dpi;
            let (admin_w, bt_w, isp_w) = (m.fit_w(172, "Run as administrator", s(26 + 4)), m.fit_w(150, "Bluetooth settings", s(8)), m.fit_w(120, "Copy for my ISP", s(12)));
            if look == look.family() {
                assert_eq!((admin_w, bt_w, isp_w), (s(172), s(150), s(120)), "{}", ctx("old looks keep their widths"));
            }
            // Sort tabs (60 DIP when the Processes card is narrow): dot, gap, label.
            for t in SORTS {
                assert!(whole(&[f.small, f.tiny], t, s(60) - s(6) - s(5 + 4)), "{}", ctx(t));
            }
            for (t, _) in RANGES {
                assert!(tw(f.small, t) + s(8) <= s(40), "{}", ctx(t));
            }
            for t in btpage::BT_LAYOUTS {
                assert!(tw(f.small, t) + s(8) <= s(54), "{}", ctx(t));
            }
            assert!(tw(f.small, "Overview") + s(24) + s(6) <= s(104), "{}", ctx("Overview"));
            assert!(tw(f.small, "Resume") + s(8 + 6) <= s(84), "{}", ctx("Resume"));
            assert!(tw(f.small, "Show all 999 apps") <= s(150), "{}", ctx("Show all"));
            for t in ["Task Manager", "Resource Monitor"] {
                assert!(tw(f.small, t) <= s(130), "{}", ctx(t));
            }
            assert!(tw(f.small, "Bluetooth settings") + s(8) <= bt_w, "{}", ctx("Bluetooth settings"));
            assert!(tw(f.small, "Debug report") + s(8) <= s(120), "{}", ctx("Debug report"));
            assert!(whole(&[f.semi, f.small, f.tiny], "Run as administrator", admin_w - s(26) - s(4)), "{}", ctx("Run as administrator"));
            assert!(whole(&[f.semi, f.small, f.tiny], "Restart as administrator", s(200) - s(12)), "{}", ctx("Restart as administrator"));
            assert!(whole(&[f.small, f.tiny], "Copy for my ISP", isp_w - s(12)), "{}", ctx("Copy for my ISP"));
            assert!(whole(&[f.semi, f.small, f.tiny], "Scan again", s(96) - s(12)), "{}", ctx("Scan again"));
            // Full speed page buttons (labels upper case outside Bento).
            assert!(whole(&[f.semi, f.small, f.tiny], &up("Scan"), s(96) - s(16)), "{}", ctx("Scan"));
            for t in ["Get driver", "Working\u{2026}", "Scan again", "Windows Update", "Open NVIDIA app", "Open Intel app"] {
                assert!(whole(&[f.semi, f.small, f.tiny], &up(t), s(150) - s(16)), "{}", ctx(t));
            }
            for t in ["Get driver", "Set 144 Hz", "Set 240 Hz"] {
                assert!(whole(&[f.semi, f.small, f.tiny], &up(t), s(148) - s(16)), "{}", ctx(t));
            }
            // GPU engine names in their column, on the narrowest GPU card
            // (one of two columns at 720 DIP) and the page's Engines card.
            let card_in = (s(720) - s(12)) / 2 - s(32);
            let lab_w = (tw(f.small, ENGINE_WORST) + s(8)).max(s(92)).min(card_in * 2 / 5);
            for t in ["Video Decode", "Video Encode", "Video Processing", "Compute 0", "Graphics 1", "Copy"] {
                assert!(whole(&[f.small, f.tiny], t, lab_w - s(6)), "{} in {lab_w} px", ctx(t));
            }
        });
    }

    /// Fact tiles at the narrowest the grids make them: the key whole, the
    /// value whole or (fit_text) shortened, never past the tile.
    #[test]
    fn fact_tiles_fit_every_look() {
        each_look(|look, dpi, f| {
            let s = |v: i32| (v * dpi as i32 + 48) / 96;
            let mut m = Monitor::new();
            m.det.core_pct = vec![1.0; 16];
            for dip in resize_sweep() {
                m.view = None;
                m.layout(dpi, 0, s(dip), 0);
                let bx = |k: Sec| m.boxes.iter().find(|b| b.0 == k).map(|b| b.1).expect("card");
                // Memory: two columns right of the commit dial.
                let mr = bx(Sec::Mem);
                let gw = mr.w() - s(32) - s(86 + 12);
                let mem_tile = (gw - s(8)) / 2;
                // CPU: two columns in the right 40 % past 640 DIP, else the full width.
                let cr = bx(Sec::Cpu);
                let inner = cr.w() - s(32);
                let cpu_w = if cr.w() >= s(640) { inner - ((inner - s(16)) as f32 * 0.6) as i32 - s(16) } else { inner };
                let cpu_tile = (cpu_w - s(8)) / 2;
                let grids: [(i32, &[(&str, &str)]); 2] = [
                    (mem_tile, &[("COMMITTED", "88.8 / 88.8 GB"), ("CACHED", "88.8 GB"), ("AVAILABLE", "88.8 GB"), ("PAGED POOL", "888 MB"), ("NON-PAGED", "888 MB"), ("HARD FAULTS", "8888 /s")]),
                    (cpu_tile, &[("BASE SPEED", "8.88 GHz"), ("CORES / THREADS", "88 / 888"), ("L3 CACHE", "888 MB"), ("PERFORMANCE", "888%")]),
                ];
                for (tile, items) in grids {
                    let room = tile - s(20);
                    for (k, v) in items {
                        let ctx = format!("{look:?} {dpi} dpi, {dip} DIP, {tile} px tile: {k} = {v}");
                        // Whole, closed up around " / " where needed (as `kv` draws it).
                        let closed = k.replace(" / ", "/");
                        let short = crate::monitor::short_key(&closed).unwrap_or(&closed);
                        assert!(tw(f.tiny, k) <= room || tw(f.tiny, &closed) <= room || tw(f.tiny, short) <= room, "{ctx}: key");
                        let (vf, vt) = crate::render::fit_text(&[f.semi, f.small, f.tiny], v, room);
                        assert!(tw(vf, &vt) <= room, "{ctx}: value drawn as {vt}");
                    }
                }
            }
        });
    }

    // ---- wide windows: every Monitor page fills the width it is given

    fn overlaps(a: &Rect, b: &Rect) -> bool {
        a.l < b.r && b.l < a.r && a.t < b.b && b.t < a.b
    }

    /// Cards that tile `0..w`: inside it, reaching both edges, every row ending
    /// at the right edge (no empty band beside the last card), never overlapping.
    fn assert_fills(ctx: &str, cards: &[Rect], w: i32, rows_full: bool) {
        assert!(!cards.is_empty(), "{ctx}: no cards");
        for c in cards {
            assert!(c.l >= 0 && c.r <= w && c.r > c.l && c.b > c.t, "{ctx}: card {c:?} outside 0..{w}");
        }
        assert_eq!(cards.iter().map(|c| c.l).min(), Some(0), "{ctx}: left edge");
        assert_eq!(cards.iter().map(|c| c.r).max(), Some(w), "{ctx}: right edge");
        if rows_full {
            for c in cards {
                let right = cards.iter().filter(|o| o.t == c.t).map(|o| o.r).max().unwrap();
                assert_eq!(right, w, "{ctx}: row at y {} ends at {right}", c.t);
            }
        }
        for (i, a) in cards.iter().enumerate() {
            for b in &cards[i + 1..] {
                assert!(!overlaps(a, b), "{ctx}: {a:?} overlaps {b:?}");
            }
        }
    }

    /// A machine with a bit of everything, so every page has its cards.
    fn full_machine(dpi: u32, f: &ViewFonts) -> Monitor {
        let mut m = Monitor::new();
        m.tab_font = f.small;
        m.semi_font = f.semi;
        m.num_font = f.small;
        m.num_sm_font = f.small;
        m.dpi = dpi;
        m.det.core_pct = vec![1.0; 16];
        m.det.engines = vec![("3D".into(), 1.0), ("Copy".into(), 0.0), ("Video Decode".into(), 0.0)];
        m.snap.gpu = Some(1.0);
        m.det.disks = (0..2).map(|i| crate::sensors::detail::DiskStat { name: format!("Disk {i}"), num: Some(i), ..Default::default() }).collect();
        m.det.disks[1].letters = "C: D:".into();
        m.det.adapters = vec![Default::default(); 2];
        let hw = std::sync::Arc::make_mut(&mut m.det.hw);
        hw.dimms = lpddr(4);
        hw.displays = vec![
            crate::sensors::hw::Display { name: "Display 1".into(), w: 2560, h: 1440, hz: 165.0, link: "DisplayPort".into(), primary: true },
            crate::sensors::hw::Display { name: "Display 2".into(), w: 1080, h: 1920, hz: 60.0, link: "HDMI".into(), primary: false },
        ];
        m
    }

    /// One Displays tab for every screen; each is a card shaped like the screen, the open one's
    /// chart and cards under its row.
    #[test]
    fn one_displays_tab_with_a_card_per_screen() {
        let fs = crate::settings_ui::Fonts::for_look(96, Look::Lime);
        let f = fs.view();
        let mut m = full_machine(96, &f);
        let tabs = |m: &Monitor| m.devices().into_iter().filter(|d| matches!(d, Dev::Display(_))).collect::<Vec<_>>();
        assert_eq!(tabs(&m), vec![Dev::Display(0)]);
        m.open_dev(Dev::Display(1));
        assert_eq!(tabs(&m), vec![Dev::Display(1)]);
        assert_eq!(dev_label(&m, Dev::Display(1)), "Displays");
        assert!(m.part_info().is_none());
        assert_eq!(m.screen_info(0).glyph, Glyph::Display);
        assert_eq!(m.screen_info(1).glyph, Glyph::Portrait);
        for dip in [400, 900, 1600] {
            m.layout(96, 0, dip, 0);
            let u = &m.dp.units;
            assert_eq!(u.iter().map(|x| x.0).collect::<Vec<_>>(), vec![Dev::Display(0), Dev::Display(1)], "{dip}");
            let rects: Vec<Rect> = u.iter().map(|x| x.1).collect();
            assert_fills(&format!("screen cards at {dip}"), &rects, dip, true);
            assert!(rects.iter().all(|r| r.h() == rects[0].h()), "{dip}");
            let open = u[1].1;
            assert_eq!(m.dp.chart.t, open.b + 12, "{dip}: chart under the open screen's row");
        }
    }

    #[test]
    fn screen_shapes_and_full_speed() {
        assert_eq!(screen_glyph("Internal", 2880, 1800, Some(14.0)), Glyph::Laptop);
        assert_eq!(screen_glyph("HDMI", 3840, 2160, Some(64.5)), Glyph::Tv);
        assert_eq!(screen_glyph("DisplayPort", 3440, 1440, Some(34.0)), Glyph::Ultrawide);
        assert_eq!(screen_glyph("DisplayPort", 1080, 1920, Some(24.0)), Glyph::Portrait);
        assert_eq!(screen_glyph("DisplayPort", 2560, 1440, Some(27.0)), Glyph::Display);
        let x = |set: f32, max: Option<f32>| ScreenInfo { name: String::new(), w: 1, h: 1, set, max, measured: None, signal: String::new(), hdr: String::new(), link: String::new(), primary: false, diag: None, glyph: Glyph::Display };
        assert!(x(60.0, Some(120.0)).below_max());
        assert!(!x(165.0, Some(165.0)).below_max());
        assert!(!x(59.94, Some(60.0)).below_max(), "59.94 is 60");
        assert!(!x(1.0, Some(60.0)).below_max(), "a virtual screen's 1 Hz is not a real mode");
        assert!(!x(60.0, None).below_max());
    }

    /// One Drives tab for every drive; each drive is a card on it, the open one's chart and
    /// cards sit right under its row, and every card in a row is as tall as the others.
    #[test]
    fn one_drives_tab_with_a_card_per_drive() {
        let fs = crate::settings_ui::Fonts::for_look(96, Look::Lime);
        let f = fs.view();
        let mut m = full_machine(96, &f);
        m.det.disks = (0..6).map(|i| crate::sensors::detail::DiskStat { name: format!("Disk {i}"), num: Some(i), ..Default::default() }).collect();
        m.det.disks[0].letters = "C: D:".into();
        let hw = std::sync::Arc::make_mut(&mut m.det.hw);
        hw.vols = ["C:", "D:", "E:"].iter().enumerate().map(|(i, l)| crate::sensors::hw::Vol { letter: (*l).into(), total: 100 << 30, free: 5 << 30, disk: Some(if i < 2 { 0 } else { 2 }), ..Default::default() }).collect();
        let tabs = |m: &Monitor| m.devices().into_iter().filter(|d| matches!(d, Dev::Disk(_))).collect::<Vec<_>>();
        assert_eq!(tabs(&m), vec![Dev::Disk(0)]);
        m.open_dev(Dev::Disk(4));
        assert_eq!(tabs(&m), vec![Dev::Disk(4)]);
        assert_eq!(dev_label(&m, Dev::Disk(4)), "Drives");
        assert_eq!(m.letters_text(0), "C: D:");
        assert!(m.part_info().is_none());
        for dip in [400, 700, 1000, 1300, 1700, 2600] {
            m.layout(96, 0, dip, 0);
            let d = &m.dp.units;
            assert_eq!(d.iter().map(|x| x.0).collect::<Vec<_>>(), (0..6).map(Dev::Disk).collect::<Vec<_>>(), "{dip}");
            let rects: Vec<Rect> = d.iter().map(|x| x.1).collect();
            assert_fills(&format!("drive cards at {dip}"), &rects, dip, true);
            assert!(rects.iter().all(|r| r.h() == rects[0].h()), "{dip}: drive cards differ in height");
            // The chart starts right under the open drive's row; later rows come after its cards.
            let open = d.iter().find(|x| x.0 == Dev::Disk(4)).unwrap().1;
            assert_eq!(m.dp.chart.t, open.b + 12, "{dip}: chart under the open drive's row");
            let below = m.dp.cards.iter().map(|c| c.1.b).max().unwrap();
            assert!(rects.iter().filter(|r| r.t > open.t).all(|r| r.t >= below), "{dip}: rows after the detail");
        }
        // Two low letters: the page says so before anything else.
        assert!(m.drives_verdict().1.starts_with("C: D: E: almost full"), "{}", m.drives_verdict().1);
    }

    /// The reported case: the Monitor page maximized on a 3456 px wide window
    /// (and every other width to 3600 DIP, at 100 / 150 / 200 %): the
    /// Overview's tiles and cards, every device page's chart and cards, and the
    /// Bluetooth page in each layout reach the right edge of the content, with
    /// no card overlapping another.
    #[test]
    fn monitor_pages_fill_wide_windows() {
        assert!(crate::fonts::ready(), "bundled fonts did not load");
        for dpi in [96u32, 144, 192] {
            let s = |v: i32| (v * dpi as i32 + 48) / 96;
            let fs = crate::settings_ui::Fonts::for_look(dpi, Look::Lime);
            let f = fs.view();
            let mut m = full_machine(dpi, &f);
            let pages = [Dev::Cpu, Dev::Mem, Dev::Gpu, Dev::Disk(0), Dev::Disk(1), Dev::Display(0), Dev::Net, Dev::Battery];
            for dip in (624..=3600).step_by(4).chain(WIDTHS) {
                let w = s(dip);
                let ctx = |what: &str| format!("{what}, {dip} DIP at {dpi} dpi");
                m.view = None;
                m.det.deep.bt = Default::default();
                m.layout(dpi, 0, w, 0);
                let vits: Vec<Rect> = m.vits.iter().map(|v| v.1).collect();
                assert_fills(&ctx("Overview tiles"), &vits, w, true);
                let boxes: Vec<Rect> = m.boxes.iter().map(|b| b.1).collect();
                assert_fills(&ctx("Overview cards"), &boxes, w, true);
                if dip >= 2600 {
                    // CPU, memory, GPU, disks and network side by side
                    let t = m.boxes.iter().find(|b| b.0 == Sec::Cpu).unwrap().1.t;
                    assert_eq!(m.boxes.iter().filter(|b| b.1.t == t).count(), 5, "{}", ctx("one row of devices"));
                }
                for d in pages {
                    m.view = Some(d);
                    m.layout(dpi, 0, w, 0);
                    let c = m.dp.chart;
                    let pc = m.dp.part;
                    assert_eq!(pc.is_empty(), m.part_info().is_none(), "{}", ctx(&format!("{d:?} part card")));
                    if pc.is_empty() {
                        assert_eq!((c.l, c.r), (0, w), "{}", ctx(&format!("{d:?} chart")));
                    } else if pc.t == c.t {
                        // Beside the chart: together they span the row, the part as wide as its content.
                        assert_eq!((pc.l, pc.b, c.r), (0, c.b, w), "{}", ctx(&format!("{d:?} part card and chart")));
                        assert_eq!(c.l, pc.r + s(12), "{}", ctx(&format!("{d:?} chart right of the part card")));
                        assert!(pc.w() >= s(120) && pc.w() <= s(PART_MAX_W), "{}", ctx(&format!("{d:?} part card width {}", pc.w())));
                    } else {
                        assert_eq!((pc.l, pc.r, c.l, c.r), (0, w, 0, w), "{}", ctx(&format!("{d:?} part card above the chart")));
                        assert!(pc.b <= c.t, "{}", ctx(&format!("{d:?} part card above the chart")));
                    }
                    let cards: Vec<Rect> = m.dp.cards.iter().map(|c| c.1).collect();
                    assert_fills(&ctx(&format!("{d:?} cards")), &cards, w, false);
                    if matches!(d, Dev::Disk(_) | Dev::Display(_)) {
                        let units: Vec<Rect> = m.dp.units.iter().map(|x| x.1).collect();
                        assert_fills(&ctx(&format!("{d:?} unit cards")), &units, w, true);
                    }
                    assert!(cards.iter().all(|r| r.t >= c.b), "{}", ctx(&format!("{d:?} cards under the chart")));
                }
                for n in [1usize, 3, 7] {
                    let devs = (0..n).map(|i| crate::sensors::deep::bluetooth::BtDevice { name: format!("Device {i}"), battery: Some(50), connected: true, ..Default::default() });
                    m.det.deep.bt = std::sync::Arc::new(devs.collect());
                    m.view = Some(Dev::Bluetooth);
                    for lay in 0..btpage::BT_LAYOUTS.len() as u8 {
                        m.bt_layout = lay;
                        m.layout(dpi, 0, w, 0);
                        let b = &m.dp.bt;
                        let mut cards: Vec<Rect> = b.tiles.iter().map(|t| t.1).collect();
                        cards.extend(b.list);
                        cards.extend(b.hero.map(|h| h.1));
                        assert_fills(&ctx(&format!("Bluetooth layout {lay}, {n} devices")), &cards, w, true);
                    }
                }
                // Add-ons: the shelf fills every row, an open tile spans the page and holds its
                // device cards; the Overview's Add-ons card keeps the cards filling.
                {
                    use crate::sensors::deep::addons::{Addon, Addons, On, Reboot, Zone, ALL};
                    m.addons_on = On([true; ALL.len()]);
                    m.det.deep.addons = std::sync::Arc::new(Addons {
                        on: m.addons_on,
                        usb: (0..5).map(|i| crate::sensors::deep::speed::UsbDev { name: format!("USB {i}"), ..Default::default() }).collect(),
                        zones: vec![Zone { name: "TZ00".into(), celsius: 60.0, ..Default::default() }; 2],
                        reboot: Some(Reboot::default()),
                        ..Default::default()
                    });
                    m.view = Some(Dev::Addons);
                    for open in [None, Some(Addon::Usb), Some(Addon::Privacy), Some(Addon::Thermal), Some(Addon::Reboot)] {
                        m.addon_open = open;
                        m.layout(dpi, 0, w, 0);
                        let a = &m.dp.addons;
                        let tiles: Vec<Rect> = a.tiles.iter().map(|t| t.1).collect();
                        assert_eq!(tiles.len(), ALL.len(), "{}", ctx("one tile per add-on"));
                        assert_fills(&ctx(&format!("Add-on tiles, {open:?} open")), &tiles, w, true);
                        if let Some(o) = open {
                            let t = a.tiles.iter().find(|t| t.0 == o).unwrap().1;
                            assert_eq!((t.l, t.r), (0, w), "{}", ctx("open tile spans the page"));
                            for (_, c) in &a.cards {
                                assert!(c.l > t.l && c.r < t.r && c.t > t.t && c.b < t.b, "{}", ctx(&format!("{o:?} card {c:?} inside {t:?}")));
                            }
                            for (i, (_, c)) in a.cards.iter().enumerate() {
                                for (_, d) in &a.cards[i + 1..] {
                                    assert!(!overlaps(c, d), "{}", ctx("device cards overlap"));
                                }
                            }
                        }
                    }
                    m.view = None;
                    m.layout(dpi, 0, w, 0);
                    assert!(m.boxes.iter().any(|b| b.0 == Sec::Addons), "{}", ctx("Add-ons card on the Overview"));
                    let boxes: Vec<Rect> = m.boxes.iter().map(|b| b.1).collect();
                    assert_fills(&ctx("Overview cards with add-ons"), &boxes, w, true);
                    m.addons_on = On::default();
                }
            }
            fs.free();
        }
    }
}
