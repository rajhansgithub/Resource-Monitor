//! "Lit parts" icons: the Monitor tiles' icon view (and the details popup's).
//!
//! Each glyph is a small drawing of the real part (CPU package, memory stick,
//! graphics card, drive, RJ45 port, Wi-Fi fan, monitor) whose own parts light
//! up with the live value: CPU cores one cell per core, memory chips one by
//! one, GPU fans spin with load, flash cells flicker with disk activity, a hard
//! disk spins and seeks, packets run in and out of the network port.
//!
//! Glyphs are drawn in a 100 x 100 unit box scaled to the tile, in the current
//! look: Lime lights square dot rows, Tactile glowing LED segments, Bento soft
//! rounded cells. Numbers are never drawn here: callers put them under or
//! beside the icon.
//!
//! Cost: only filled rectangles, discs, arcs and short polylines (no paths, no
//! per-pixel shaders). Moving parts read `Anim`, which the caller steps each
//! frame (or leaves still, as the popup does).

use crate::look::{Bars, Tokens};
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use std::f32::consts::{PI, TAU};

/// Which drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Cpu,
    // memory form factors
    Dimm,
    SoDimm,
    Camm,
    Soldered,
    OnPackage,
    // graphics
    GpuCard,
    GpuBuiltIn,
    GpuChip,
    VramChips,
    VramShared,
    Temp,
    // drives
    Nvme,
    Ssd,
    Hdd,
    Usb,
    // network: Ethernet A / B / D, Wi-Fi W1 / W2 / W3
    EthLanes,
    EthPins,
    EthCable,
    WifiPackets,
    WifiRipple,
    WifiFan,
    /// Liquid battery (see `liquid`).
    Battery,
    /// A monitor: the screen lights with how close the measured refresh is to the set one.
    Display,
    /// A laptop's built-in panel, a TV, an ultrawide and a portrait (rotated) monitor: lit like `Display`.
    Laptop,
    Tv,
    Ultrawide,
    Portrait,
}

impl Glyph {
    /// Narrow drawing (the duplex cable): big on the left, numbers right of its cable.
    pub fn beside(self) -> bool {
        self == Glyph::EthCable
    }

    /// Something in this glyph moves at these values (packets, fans, flicker,
    /// charging). When nothing does, the caller stops stepping and repainting:
    /// an idle page draws once per sample.
    pub fn moves(self, v: &Live) -> bool {
        match self {
            Glyph::GpuCard => v.v > GPU_IDLE,
            Glyph::Temp => v.v >= 70.0,
            Glyph::Nvme | Glyph::Ssd | Glyph::Hdd | Glyph::Usb => v.v > DISK_IDLE,
            Glyph::EthLanes | Glyph::EthPins | Glyph::EthCable | Glyph::WifiPackets | Glyph::WifiRipple => net_busy(v),
            Glyph::Battery => v.charging || v.v < 15.0 || v.on_ac && v.v >= 99.0,
            _ => false,
        }
    }
}

// Idle thresholds: a desktop at rest still shows ~10% GPU (compositor, apps)
// and a few KB/s of background traffic; that must not keep the page animating.
/// GPU load (%) at or under which the card's fans stand still.
const GPU_IDLE: f32 = 20.0;
/// Disk activity (%) at or under which a drive glyph stands still.
const DISK_IDLE: f32 = 2.0;

/// Traffic over ~32 KB/s either way (0.25 on the log scale) moves the network glyphs.
fn net_busy(v: &Live) -> bool {
    v.down > 0.25 || v.up > 0.25
}

/// Memory icon choice: 0 auto, then the form factors.
pub const MEM_CHOICES: [(&str, &str); 6] =
    [("auto", "Auto"), ("dimm", "DIMM (desktop stick)"), ("sodimm", "SO-DIMM (laptop, mini PC)"), ("camm", "CAMM2 (flat module)"), ("soldered", "Soldered (LPDDR on the board)"), ("onpkg", "On-package (beside the CPU die)")];
pub const GPU_CHOICES: [(&str, &str); 4] = [("auto", "Auto"), ("card", "Graphics card"), ("builtin", "Built-in GPU"), ("chip", "Laptop GPU chip")];
pub const DISK_CHOICES: [(&str, &str); 5] = [("auto", "Auto"), ("nvme", "NVMe M.2"), ("ssd", "SATA SSD"), ("hdd", "Hard disk"), ("usb", "USB drive")];
/// Network icon kind: auto follows the connection in use.
pub const NET_CHOICES: [(&str, &str); 3] = [("auto", "Auto"), ("ethernet", "Ethernet"), ("wifi", "Wi-Fi")];
pub const ETH_CHOICES: [(&str, &str); 3] = [("lanes", "A \u{00B7} Packet lanes"), ("pins", "B \u{00B7} Pin meter"), ("cable", "D \u{00B7} Duplex cable")];
pub const WIFI_CHOICES: [(&str, &str); 3] = [("packets", "W1 \u{00B7} Signal + packets"), ("ripple", "W2 \u{00B7} Split ripple"), ("fan", "W3 \u{00B7} Split fan")];

pub fn mem_glyph(i: u8) -> Glyph {
    [Glyph::Dimm, Glyph::Dimm, Glyph::SoDimm, Glyph::Camm, Glyph::Soldered, Glyph::OnPackage][(i as usize).min(5)]
}
pub fn gpu_glyph(i: u8) -> Glyph {
    [Glyph::GpuCard, Glyph::GpuCard, Glyph::GpuBuiltIn, Glyph::GpuChip][(i as usize).min(3)]
}
pub fn disk_glyph(i: u8) -> Glyph {
    [Glyph::Nvme, Glyph::Nvme, Glyph::Ssd, Glyph::Hdd, Glyph::Usb][(i as usize).min(4)]
}
pub fn eth_glyph(i: u8) -> Glyph {
    [Glyph::EthLanes, Glyph::EthPins, Glyph::EthCable][(i as usize).min(2)]
}
pub fn wifi_glyph(i: u8) -> Glyph {
    [Glyph::WifiPackets, Glyph::WifiRipple, Glyph::WifiFan][(i as usize).min(2)]
}

/// Memory icon index (into `MEM_CHOICES`) for an SMBIOS type 17 form factor.
pub fn mem_from_smbios(form: u8) -> u8 {
    match form {
        0x0D => 2,        // SODIMM
        0x11 => 3,        // CAMM (SMBIOS 3.7)
        0x05 | 0x0B => 4, // chip, row of chips
        0x10 => 5,        // die
        _ => 1,           // DIMM and everything older
    }
}

/// Memory icon index for the first fitted module. LPDDR is never a socketed
/// stick, but firmware often labels it "DIMM" (form 0x09) or "Other": unless
/// it says CAMM or die, LPDDR is soldered, and on-package on the chips that
/// carry it inside the CPU package (Intel Lunar Lake, "Core Ultra ...V").
pub fn mem_kind(form: u8, mem_type: &str, cpu: &str) -> u8 {
    let lp = mem_type.to_ascii_uppercase().starts_with("LPDDR");
    match mem_from_smbios(form) {
        3 | 5 => mem_from_smbios(form),
        _ if lp && lunar_lake(cpu) => 5,
        _ if lp => 4,
        k => k,
    }
}

/// Intel Core Ultra 200V series ("Intel(R) Core(TM) Ultra 7 258V"): memory on the package.
fn lunar_lake(cpu: &str) -> bool {
    let c = cpu.to_ascii_lowercase();
    c.contains("ultra")
        && c.split_whitespace()
            .any(|w| w.len() == 4 && w.starts_with('2') && w.ends_with('v') && w[..3].bytes().all(|b| b.is_ascii_digit()))
}

/// GPU icon index (into `GPU_CHOICES`) from the adapter name; `vram` = its own
/// memory, `laptop` = a battery is present. Built-in GPUs on big APUs carve a
/// large "dedicated" share out of system memory, so the name decides first.
pub fn gpu_kind(name: &str, vram: u64, laptop: bool) -> u8 {
    let n = name.to_ascii_lowercase().replace("(tm)", "").replace("(r)", "");
    let words: Vec<&str> = n.split_whitespace().collect();
    // Intel discrete: "Arc A770", "Arc B580", "Arc Pro A60". Built in: "Arc Graphics", "Arc 140V", UHD, Iris.
    let arc_card = words.windows(2).any(|w| {
        w[0] == "arc" && {
            let x = if w[1] == "pro" { "" } else { w[1] };
            let x = x.as_bytes();
            x.len() >= 2 && matches!(x[0], b'a' | b'b') && x[1].is_ascii_digit()
        }
    }) || words.windows(3).any(|w| w[0] == "arc" && w[1] == "pro");
    let builtin = if n.contains("intel") {
        !arc_card
    } else if n.contains("radeon") {
        // Discrete Radeons are "RX ...", "Pro W...", "VII"; built-in ones end in "Graphics".
        !words.contains(&"rx") && n.contains("graphics")
    } else if n.contains("adreno") || n.contains("qualcomm") || n.contains("mali") {
        true
    } else if n.contains("nvidia") || n.contains("geforce") || n.contains("quadro") || n.contains("rtx") {
        false
    } else {
        vram < (1 << 30)
    };
    let mobile = n.contains("laptop")
        || n.contains("max-q")
        || words
            .iter()
            .any(|w| w.len() > 3 && w.starts_with(|c: char| c.is_ascii_digit()) && (w.ends_with('m') || w.ends_with('s')) && words.contains(&"rx"));
    match () {
        _ if builtin => 2,
        _ if mobile || laptop => 3,
        _ => 1,
    }
}

/// The glyphs a machine shows: picks from the settings, auto ones detected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picks {
    pub mem: Glyph,
    pub gpu: Glyph,
    pub vram: Glyph,
    pub disk: Glyph,
    pub net: Glyph,
    /// The network glyph is Wi-Fi (detected or the Wi-Fi style picked).
    pub wifi: bool,
}

/// Detected kinds (indexes into the choice tables, 0 = not known yet), kept
/// once seen: the inventory and adapter lists are read only while a page
/// that needs them is open.
static SEEN: [std::sync::atomic::AtomicU8; 4] = [const { std::sync::atomic::AtomicU8::new(0) }; 4];

/// What auto picks on this machine: memory, GPU, disk, Wi-Fi (1 = yes, 2 = no).
pub fn detect(det: &crate::sensors::detail::Detail, snap: &crate::sensors::Snapshot) -> [u8; 4] {
    use std::sync::atomic::Ordering::Relaxed;
    let hw = &det.hw;
    let mem = hw.dimms.iter().find(|d| d.size > 0).map(|d| mem_kind(d.form, &hw.mem_type, &det.cpu_name));
    let gpu = (!det.gpu_name.is_empty()).then(|| gpu_kind(&det.gpu_name, det.vram_total, snap.battery.is_some()));
    let sys = hw.vols.iter().find(|v| v.letter.eq_ignore_ascii_case("C:")).and_then(|v| v.disk).unwrap_or(0);
    let disk = hw.drive(sys).map(disk_kind);
    // The busiest connected adapter carries the traffic.
    let wifi = det
        .adapters
        .iter()
        .filter(|a| a.connected)
        .max_by(|a, b| (a.down + a.up).total_cmp(&(b.down + b.up)))
        .map(|a| if a.wifi { 1 } else { 2 });
    let mut out = [0u8; 4];
    for (i, v) in [mem, gpu, disk, wifi].into_iter().enumerate() {
        if let Some(v) = v {
            SEEN[i].store(v, Relaxed);
        }
        out[i] = SEEN[i].load(Relaxed);
    }
    out
}

/// Drive icon kind (1 NVMe, 2 SATA SSD, 3 hard disk, 4 USB) from its bus and medium.
pub fn disk_kind(d: &crate::sensors::hw::Drive) -> u8 {
    match () {
        _ if d.bus.eq_ignore_ascii_case("USB") => 4,
        _ if d.ssd == Some(false) => 3,
        _ if d.bus.eq_ignore_ascii_case("NVMe") => 1,
        _ if d.bus.eq_ignore_ascii_case("SATA") || d.ssd == Some(true) => 2,
        _ => 1,
    }
}

/// The glyphs to draw. `picks` = settings (memory, GPU, disk, Ethernet style, Wi-Fi style, network kind).
pub fn resolve(picks: [u8; 6], seen: [u8; 4]) -> Picks {
    let pick = |p: u8, d: u8| if p > 0 { p } else { d.max(1) };
    let gpu = gpu_glyph(pick(picks[1], seen[1]));
    let wifi = match picks[5] {
        1 => false,
        2 => true,
        _ => seen[3] == 1,
    };
    Picks {
        mem: mem_glyph(pick(picks[0], seen[0])),
        gpu,
        vram: if gpu == Glyph::GpuBuiltIn { Glyph::VramShared } else { Glyph::VramChips },
        disk: disk_glyph(pick(picks[2], seen[2])),
        net: if wifi { wifi_glyph(picks[4]) } else { eth_glyph(picks[3]) },
        wifi,
    }
}

/// Moving parts, stepped by the caller once per frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Anim {
    /// Packet phases 0..1 (download, upload).
    pub pd: f32,
    pub pu: f32,
    /// GPU fan angle.
    pub fan: f32,
    /// Hard disk platter angle.
    pub spin: f32,
    /// Seconds since start (blinks, charging loop, shimmer).
    pub t: f32,
    /// Changes ~11 times a second: flash cell flicker and pin meter jitter.
    pub seed: u32,
    tick: f32,
}

impl Anim {
    /// Advance by `dt` seconds. `down` / `up` are 0..1 on the log rate scale,
    /// `gpu` and `disk` 0..100.
    pub fn step(&mut self, dt: f32, down: f32, up: f32, gpu: f32, _disk: f32) {
        let dt = dt.clamp(0.0, 0.1);
        self.t += dt;
        self.pd = (self.pd + dt * (0.15 + 1.4 * down * down)).fract();
        self.pu = (self.pu + dt * (0.15 + 1.4 * up * up)).fract();
        self.fan = (self.fan + dt * (0.4 + gpu / 100.0 * 9.0)) % TAU;
        self.spin = (self.spin + dt * 7.0) % TAU;
        self.tick += dt;
        if self.tick >= 0.09 {
            self.tick = 0.0;
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        }
    }
}

/// Live values of one glyph.
#[derive(Clone, Copy, Debug)]
pub struct Live<'a> {
    /// Main value 0..100 (load, memory, VRAM, activity, battery, temperature °C for `Temp`).
    pub v: f32,
    /// Second value 0..100: VRAM for `GpuChip`, memory in use for `VramShared`.
    pub v2: f32,
    /// Per-core load 0..100 (`Cpu`).
    pub cores: &'a [f32],
    /// Network rates 0..1 on the log scale.
    pub down: f32,
    pub up: f32,
    /// Wi-Fi signal 0..1 (1 when unknown).
    pub signal: f32,
    pub charging: bool,
    pub on_ac: bool,
    /// Heat thresholds (percent).
    pub warn: f32,
    pub crit: f32,
}

impl Default for Live<'_> {
    fn default() -> Self {
        Live { v: 0.0, v2: 0.0, cores: &[], down: 0.0, up: 0.0, signal: 1.0, charging: false, on_ac: false, warn: 75.0, crit: 90.0 }
    }
}

/// Draw `g` in the square of side `size` whose top-left is (x, y).
pub fn draw(cv: &mut Canvas, g: Glyph, x: f32, y: f32, size: f32, v: &Live, an: &Anim, tk: &Tokens) {
    if size < 8.0 {
        return;
    }
    let mut p = Pen { cv, x, y, k: size / 100.0, tk, warn: v.warn, crit: v.crit };
    match g {
        Glyph::Cpu => p.cpu(v),
        Glyph::Dimm => p.dimm(v.v),
        Glyph::SoDimm => p.sodimm(v.v),
        Glyph::Camm => p.camm(v.v),
        Glyph::Soldered => p.soldered(v.v),
        Glyph::OnPackage => p.onpkg(v.v),
        Glyph::GpuCard => p.gpu_card(v.v, an),
        Glyph::GpuBuiltIn => p.gpu_builtin(v.v),
        Glyph::GpuChip => p.gpu_chip(v.v, v.v2),
        Glyph::VramChips => p.vram_chips(v.v),
        Glyph::VramShared => p.vram_shared(v.v, v.v2),
        Glyph::Temp => p.temp(v.v, an),
        Glyph::Nvme => p.nvme(v.v, an),
        Glyph::Ssd => p.ssd(v.v, an),
        Glyph::Hdd => p.hdd(v.v, an),
        Glyph::Usb => p.usb(v.v, an),
        Glyph::EthLanes => p.eth_lanes(v, an),
        Glyph::EthPins => p.eth_pins(v, an),
        Glyph::EthCable => p.eth_cable(v, an),
        Glyph::WifiPackets => p.wifi_packets(v, an),
        Glyph::WifiRipple => p.wifi_ripple(v, an),
        Glyph::WifiFan => p.wifi_fan(v),
        Glyph::Battery => {
            let st = battery_state(v);
            let th = p.th() as f32;
            crate::liquid::draw(p.cv, crate::liquid::Dev::Battery, x, y, size / 100.0, [v.v; 3], st, an.t, tk, th);
        }
        Glyph::Display => p.display(v.v),
        Glyph::Laptop => p.laptop(v.v),
        Glyph::Tv => p.tv(v.v),
        Glyph::Ultrawide => p.ultrawide(v.v),
        Glyph::Portrait => p.portrait(v.v),
    }
}

/// The liquid battery's state from the live values.
pub fn battery_state(v: &Live) -> crate::liquid::St {
    use crate::liquid::St;
    if v.charging {
        St::Charging
    } else if v.v < 15.0 && !v.on_ac {
        St::Low
    } else if v.on_ac && v.v >= 99.0 {
        St::Full
    } else {
        St::Normal
    }
}

/// Cells of a `cols` x `rows` grid inside (x0, y0)-(x1, y1), bottom row first.
fn grid(x0: f32, y0: f32, x1: f32, y1: f32, cols: usize, rows: usize, g: f32) -> Vec<[f32; 4]> {
    let w = (x1 - x0 - g * (cols as f32 - 1.0)) / cols as f32;
    let h = (y1 - y0 - g * (rows as f32 - 1.0)) / rows as f32;
    let mut v = Vec::with_capacity(cols * rows);
    for r in (0..rows).rev() {
        for c in 0..cols {
            v.push([x0 + c as f32 * (w + g), y0 + r as f32 * (h + g), w, h]);
        }
    }
    v
}

/// Pseudo-random 0..1 for cell `i` under `seed` (flash flicker).
fn rnd(seed: u32, i: usize) -> f32 {
    let mut h = seed ^ (i as u32).wrapping_mul(0x9E37_79B9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

struct Pen<'c, 't> {
    cv: &'c mut Canvas,
    x: f32,
    y: f32,
    k: f32,
    tk: &'t Tokens,
    warn: f32,
    crit: f32,
}

impl Pen<'_, '_> {
    // ---------------------------------------------------------------- mapping
    fn px(&self, ux: f32) -> f32 {
        self.x + ux * self.k
    }
    fn py(&self, uy: f32) -> f32 {
        self.y + uy * self.k
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { l: self.px(x).round() as i32, t: self.py(y).round() as i32, r: self.px(x + w).round() as i32, b: self.py(y + h).round() as i32 }
    }
    /// Outline thickness in pixels.
    fn th(&self) -> i32 {
        (1.6 * self.preset().stroke * self.k).round().max(1.0) as i32
    }
    /// The look's icon theme (`looks::icon_preset`); the old three get the plain family one.
    fn preset(&self) -> crate::looks::IconPreset {
        crate::looks::icon_preset(self.tk.look).unwrap_or(crate::looks::IconPreset::FAMILY)
    }
    fn ink(&self) -> Rgba {
        self.tk.fg.with_a(225)
    }
    fn faint(&self) -> Rgba {
        self.tk.fg.with_a(95)
    }
    fn heat(&self, pct: f32) -> Rgba {
        if pct >= self.crit {
            self.tk.crit
        } else if pct >= self.warn {
            self.tk.warn
        } else {
            self.tk.accent_fill
        }
    }
    fn track(&self) -> Rgba {
        match self.tk.bars.base() {
            Bars::Dots => self.tk.off.with_a(90),
            _ => self.tk.track,
        }
    }

    // ---------------------------------------------------------------- shapes
    fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: Rgba) {
        let r = self.rect(x, y, w, h);
        let rad = rad * self.k;
        for i in 0..self.th() {
            let q = Rect { l: r.l + i, t: r.t + i, r: r.r - i, b: r.b - i };
            if q.is_empty() {
                break;
            }
            self.cv.stroke_round(q, (rad - i as f32).max(0.0), c);
        }
    }
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: Rgba) {
        let r = self.rect(x, y, w, h);
        self.cv.fill_round(r, rad * self.k, c);
    }
    fn line(&mut self, pts: &[(f32, f32)], th: f32, c: Rgba) {
        let v: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (self.px(x), self.py(y))).collect();
        self.cv.stroke_poly(&v, (th * self.k).max(1.0), |_, _| c);
    }
    fn stroke(&mut self, pts: &[(f32, f32)], c: Rgba) {
        let th = self.th() as f32 / self.k;
        self.line(pts, th, c);
    }
    fn disc(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        self.cv.fill_disc(self.px(x), self.py(y), r * self.k, c);
    }
    fn ring(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        let th = self.th() as f32;
        self.cv.stroke_arc(self.px(x), self.py(y), r * self.k, th, 0.0, TAU, c);
    }
    fn arc(&mut self, x: f32, y: f32, r: f32, th: f32, a0: f32, a1: f32, c: Rgba) {
        if a1 > a0 {
            self.cv.stroke_arc(self.px(x), self.py(y), r * self.k, (th * self.k).max(1.0), a0, a1, c);
        }
    }

    /// One lit part: its unlit track, then the lit share (`frac` 0..1) from the
    /// bottom (or from the left when `horiz`), in the look's own style.
    fn cell(&mut self, c4: [f32; 4], frac: f32, col: Rgba, horiz: bool) {
        let [x, y, w, h] = c4;
        let r = self.rect(x, y, w, h);
        if r.is_empty() {
            return;
        }
        let pr = self.preset();
        let rad = match self.tk.bars.base() {
            Bars::Pill => (2.2 * 2.0 * pr.corner * self.k).min(r.w() as f32 / 2.0).min(r.h() as f32 / 2.0),
            Bars::Ladder => self.k.min(1.5),
            _ => 0.0,
        };
        let tr = self.track();
        self.cv.fill_round(r, rad, tr);
        let f = frac.clamp(0.0, 1.0);
        if f <= 0.0 {
            return;
        }
        let lit = if horiz {
            Rect { r: r.l + ((r.w() as f32 * f).round() as i32).max(1), ..r }
        } else {
            Rect { t: r.b - ((r.h() as f32 * f).round() as i32).max(1), ..r }
        };
        match self.tk.bars.base() {
            Bars::Ladder => {
                // A soft halo one pixel out (`glow` px for a look that asks for more), then the lit segment.
                let g = if pr.glow > 0.0 { (pr.glow * self.k).round().max(1.0) as i32 } else { 1 };
                let halo = Rect { l: lit.l - g, t: lit.t - g, r: lit.r + g, b: lit.b + g };
                self.cv.fill_round(halo, rad + 1.0, col.with_a(70));
                self.cv.fill_round(lit, rad, col);
            }
            Bars::Dots => {
                // Rows of dots: lit in bands with a one pixel gap.
                let band = ((2.6 * self.k).round() as i32).max(2);
                let mut t = lit.t;
                if !horiz {
                    // Bands anchored to the cell bottom so they don't crawl as the level moves.
                    let off = (r.b - lit.t) % (band + 1);
                    t = lit.t + off - if off > 0 { band + 1 } else { 0 };
                }
                while t < lit.b {
                    let row = Rect { t: t.max(lit.t), b: (t + band).min(lit.b), ..lit };
                    if !row.is_empty() {
                        self.cv.fill_rect(row, col);
                    }
                    t += band + 1;
                }
            }
            _ => self.cv.fill_round(lit, rad, col),
        }
    }
    /// Light `cells` in order, the last one partly.
    fn seq(&mut self, cells: &[[f32; 4]], frac: f32, col: Rgba, horiz: bool) {
        let n = cells.len() as f32 * frac.clamp(0.0, 1.0);
        for (i, c) in cells.iter().enumerate() {
            self.cell(*c, (n - i as f32).clamp(0.0, 1.0), col, horiz);
        }
    }
    /// Flash cells: each lit when its random draw is under `act` (0..1).
    fn flicker(&mut self, cells: &[[f32; 4]], act: f32, col: Rgba, seed: u32, salt: usize) {
        for (i, c) in cells.iter().enumerate() {
            let on = rnd(seed, i + salt * 31) < act;
            self.cell(*c, if on { 1.0 } else { 0.0 }, col, false);
        }
    }
    fn pins_cpu(&mut self, c: Rgba) {
        for p in [31.0, 44.0, 56.0, 69.0] {
            self.stroke(&[(p, 7.0), (p, 17.0)], c);
            self.stroke(&[(p, 83.0), (p, 93.0)], c);
            self.stroke(&[(7.0, p), (17.0, p)], c);
            self.stroke(&[(83.0, p), (93.0, p)], c);
        }
    }
    fn stick_pins(&mut self, x0: f32, x1: f32, y: f32, gap: (f32, f32), step: f32) {
        let c = self.ink().with_a(150);
        let mut x = x0;
        while x <= x1 {
            if !(x > gap.0 && x < gap.1) {
                self.line(&[(x, y), (x, y + 6.0)], 1.0, c);
            }
            x += step;
        }
    }

    // ---------------------------------------------------------------- CPU
    fn cpu(&mut self, v: &Live) {
        let cells = grid(30.0, 30.0, 70.0, 70.0, 4, 4, 3.0);
        let n = v.cores.len();
        for (i, c) in cells.iter().enumerate() {
            // Up to 16 cells; more cores share a cell (busiest wins), fewer leave cells dark.
            let (lo, hi) = (i * n.max(16) / 16, ((i + 1) * n.max(16) / 16).max(i * n.max(16) / 16 + 1));
            let load = if n == 0 {
                v.v
            } else if n >= 16 {
                v.cores[lo.min(n - 1)..hi.min(n)].iter().copied().fold(0.0, f32::max)
            } else if i < n {
                v.cores[i]
            } else {
                -1.0
            };
            if load < 0.0 {
                self.cell(*c, 0.0, self.tk.accent_fill, false);
            } else {
                let col = self.heat(load);
                self.cell(*c, load / 100.0, col, false);
            }
        }
        let ink = self.ink();
        self.outline(17.0, 17.0, 66.0, 66.0, 7.0, ink);
        self.pins_cpu(ink);
        let f = self.faint();
        self.outline(27.0, 27.0, 46.0, 46.0, 3.0, f);
    }

    // ---------------------------------------------------------------- memory
    fn dimm(&mut self, pct: f32) {
        let cells: Vec<[f32; 4]> = (0..8).map(|i| [9.5 + i as f32 * 10.4, 36.0, 8.4, 22.0]).collect();
        let col = self.heat(pct);
        self.seq(&cells, pct / 100.0, col, false);
        let ink = self.ink();
        self.outline(5.0, 30.0, 90.0, 34.0, 3.0, ink);
        self.stick_pins(9.0, 91.0, 64.0, (56.0, 63.0), 3.4);
    }
    fn sodimm(&mut self, pct: f32) {
        let cells: Vec<[f32; 4]> = (0..4).map(|i| [24.0 + i as f32 * 13.5, 35.0, 11.0, 24.0]).collect();
        let col = self.heat(pct);
        self.seq(&cells, pct / 100.0, col, false);
        let ink = self.ink();
        self.outline(18.0, 28.0, 64.0, 38.0, 3.0, ink);
        // Side notches.
        let bg = self.tk.panel;
        self.disc(18.0, 47.0, 3.0, bg);
        self.disc(82.0, 47.0, 3.0, bg);
        self.stick_pins(21.0, 79.0, 66.0, (45.0, 51.0), 3.0);
    }
    fn camm(&mut self, pct: f32) {
        let col = self.heat(pct);
        self.seq(&grid(14.0, 32.0, 86.0, 60.0, 4, 2, 3.0), pct / 100.0, col, false);
        let ink = self.ink();
        self.outline(8.0, 20.0, 84.0, 58.0, 3.0, ink);
        for x in [14.0, 50.0, 86.0] {
            self.ring(x, 26.0, 2.2, ink);
        }
        // Compression connector pad.
        let f = self.faint();
        self.outline(14.0, 64.0, 72.0, 9.0, 1.5, f);
        let mut x = 17.0;
        while x < 84.0 {
            self.line(&[(x, 65.5), (x, 71.5)], 0.8, f);
            x += 2.6;
        }
    }
    fn soldered(&mut self, pct: f32) {
        let cells: Vec<[f32; 4]> = (0..4).map(|i| [12.0 + i as f32 * 20.5, 36.0, 14.0, 28.0]).collect();
        let col = self.heat(pct);
        self.seq(&cells, pct / 100.0, col, false);
        let ink = self.ink();
        for i in 0..4 {
            self.outline(10.0 + i as f32 * 20.5, 34.0, 18.0, 32.0, 2.0, ink);
        }
        // The board around them, dashed.
        let f = self.faint();
        let mut x = 6.0;
        while x < 94.0 {
            self.line(&[(x, 24.0), ((x + 3.0).min(94.0), 24.0)], 1.0, f);
            self.line(&[(x, 76.0), ((x + 3.0).min(94.0), 76.0)], 1.0, f);
            x += 6.0;
        }
        let mut y = 27.0;
        while y < 74.0 {
            self.line(&[(4.0, y), (4.0, (y + 3.0).min(74.0))], 1.0, f);
            self.line(&[(96.0, y), (96.0, (y + 3.0).min(74.0))], 1.0, f);
            y += 6.0;
        }
    }
    fn onpkg(&mut self, pct: f32) {
        let col = self.heat(pct);
        self.seq(&[[65.0, 54.0, 18.0, 20.0], [65.0, 26.0, 18.0, 20.0]], pct / 100.0, col, false);
        let ink = self.ink();
        self.outline(8.0, 14.0, 84.0, 72.0, 7.0, ink);
        self.outline(63.0, 24.0, 22.0, 24.0, 2.5, ink);
        self.outline(63.0, 52.0, 22.0, 24.0, 2.5, ink);
        let f = self.faint();
        self.outline(15.0, 24.0, 42.0, 52.0, 3.0, f);
    }

    // ---------------------------------------------------------------- graphics
    fn gpu_card(&mut self, pct: f32, an: &Anim) {
        let col = self.heat(pct);
        let cells: Vec<[f32; 4]> = (0..14).map(|i| [15.0 + i as f32 * 5.7, 62.0, 4.3, 4.5]).collect();
        self.seq(&cells, pct / 100.0, col, true);
        let blade = if pct > 2.0 { col } else { self.track() };
        let a = (0.3 + 0.7 * (pct / 40.0 + 0.2).min(1.0)) * 255.0;
        for (fx, fy) in [(33.0, 45.0), (73.0, 45.0)] {
            for b in 0..7 {
                let ang = an.fan + b as f32 * TAU / 7.0;
                // Each blade: a short bent stroke from the hub to the rim.
                let p0 = (fx + 3.0 * ang.cos(), fy + 3.0 * ang.sin());
                let mid = ang + 0.35;
                let p1 = (fx + 7.5 * mid.cos(), fy + 7.5 * mid.sin());
                let tip = ang + 0.75;
                let p2 = (fx + 11.5 * tip.cos(), fy + 11.5 * tip.sin());
                self.line(&[p0, p1, p2], 2.6, blade.with_a(a as u8));
            }
            let ink = self.ink();
            self.disc(fx, fy, 3.0, ink);
            let f = self.faint();
            self.ring(fx, fy, 14.0, f);
        }
        let ink = self.ink();
        self.stroke(&[(5.0, 18.0), (5.0, 82.0)], ink);
        self.stroke(&[(5.0, 22.0), (11.0, 22.0)], ink);
        self.outline(11.0, 26.0, 84.0, 44.0, 4.0, ink);
        self.outline(36.0, 70.0, 38.0, 6.0, 1.0, ink);
    }
    fn gpu_builtin(&mut self, pct: f32) {
        // CPU half stays dark; the GPU block lights with GPU load.
        for c in grid(27.0, 27.0, 45.0, 73.0, 2, 4, 2.4) {
            self.cell(c, 0.0, self.tk.accent_fill, false);
        }
        let col = self.heat(pct);
        self.seq(&grid(49.0, 27.0, 73.0, 73.0, 3, 4, 2.4), pct / 100.0, col, false);
        let ink = self.ink();
        self.outline(17.0, 17.0, 66.0, 66.0, 7.0, ink);
        self.pins_cpu(ink);
        let f = self.faint();
        self.stroke(&[(47.0, 26.0), (47.0, 74.0)], f);
    }
    fn gpu_chip(&mut self, pct: f32, vram: f32) {
        let col = self.heat(pct);
        self.seq(&grid(36.0, 34.0, 64.0, 62.0, 3, 3, 2.4), pct / 100.0, col, false);
        let vc = [[10.0, 24.0], [10.0, 60.0], [74.0, 24.0], [74.0, 60.0]];
        let cells: Vec<[f32; 4]> = vc.iter().map(|p| [p[0] + 2.0, p[1] + 2.0, 12.0, 12.0]).collect();
        let vcol = self.heat(vram);
        self.seq(&cells, vram / 100.0, vcol, false);
        let ink = self.ink();
        self.outline(31.0, 29.0, 38.0, 38.0, 3.0, ink);
        for p in vc {
            self.outline(p[0], p[1], 16.0, 16.0, 2.0, ink);
        }
    }
    fn vram_chips(&mut self, pct: f32) {
        let col = self.heat(pct);
        self.seq(&[[16.0, 57.0, 27.0, 27.0], [57.0, 57.0, 27.0, 27.0], [16.0, 16.0, 27.0, 27.0], [57.0, 16.0, 27.0, 27.0]], pct / 100.0, col, false);
        let ink = self.ink();
        for (x, y) in [(13.0, 13.0), (54.0, 13.0), (13.0, 54.0), (54.0, 54.0)] {
            self.outline(x, y, 33.0, 33.0, 3.0, ink);
            self.disc(x + 6.0, y + 6.0, 1.6, ink);
        }
    }
    fn vram_shared(&mut self, share: f32, mem: f32) {
        // A memory stick: the GPU's share lit in the accent, the rest of what is in use dim.
        let cells: Vec<[f32; 4]> = (0..8).map(|i| [9.5 + i as f32 * 10.4, 36.0, 8.4, 22.0]).collect();
        let (g, m) = (share / 100.0 * 8.0, mem / 100.0 * 8.0);
        let dim = self.tk.dim.with_a(130);
        for (i, c) in cells.iter().enumerate() {
            let f = (g - i as f32).clamp(0.0, 1.0);
            if f > 0.0 {
                self.cell(*c, f, self.tk.accent_fill, false);
            } else {
                self.cell(*c, (m - i as f32).clamp(0.0, 1.0), dim, false);
            }
        }
        let ink = self.ink();
        self.outline(5.0, 30.0, 90.0, 34.0, 3.0, ink);
        self.stick_pins(9.0, 91.0, 64.0, (56.0, 63.0), 3.4);
        // GPU tag.
        self.fill(9.0, 16.0, 20.0, 9.0, 2.0, ink);
        let bg = self.tk.panel;
        self.fill(12.0, 19.0, 4.0, 3.0, 0.5, bg);
        self.fill(18.0, 19.0, 4.0, 3.0, 0.5, bg);
    }
    fn temp(&mut self, c_deg: f32, an: &Anim) {
        let p = ((c_deg - 20.0) / 80.0).clamp(0.0, 1.0);
        let col = if c_deg >= 85.0 {
            self.tk.crit
        } else if c_deg >= 75.0 {
            self.tk.warn
        } else {
            self.tk.accent_fill
        };
        let cells: Vec<[f32; 4]> = (0..7).map(|i| [45.0, 62.0 - i as f32 * 8.2, 10.0, 6.4]).rev().collect::<Vec<_>>().into_iter().rev().collect();
        self.seq(&cells, p, col, false);
        self.disc(50.0, 80.0, 9.5, col);
        if c_deg >= 70.0 {
            // Heat shimmer beside the tube.
            let a = (((c_deg - 70.0) / 12.0).min(1.0) * 255.0) as u8;
            for j in 0..3 {
                let x = 26.0 + j as f32 * 6.0;
                let ph = an.t * 3.0 + j as f32;
                let pts: Vec<(f32, f32)> = (0..14).map(|s| {
                    let y = 40.0 - s as f32 * 2.0;
                    (x + (y * 0.35 + ph).sin() * 2.0, y)
                }).collect();
                self.line(&pts, 1.4, col.with_a(a));
            }
        }
        let ink = self.ink();
        let gap = (9.0f32 / 14.0).asin();
        let th = self.th() as f32;
        self.cv.stroke_arc(self.px(50.0), self.py(80.0), 14.0 * self.k, th, -PI / 2.0 + gap, 1.5 * PI - gap, ink);
        let y0 = 80.0 - 14.0 * gap.cos();
        self.stroke(&[(41.0, y0), (41.0, 14.0)], ink);
        self.stroke(&[(59.0, y0), (59.0, 14.0)], ink);
        self.cv.stroke_arc(self.px(50.0), self.py(14.0), 9.0 * self.k, th, PI, TAU, ink);
        let f = self.ink().with_a(140);
        let mut y = 16.0;
        while y <= 64.0 {
            let len = if (y as i32) % 16 == 0 { 7.0 } else { 4.0 };
            self.line(&[(63.0, y), (63.0 + len, y)], 1.2, f);
            y += 8.0;
        }
    }

    // ---------------------------------------------------------------- drives
    fn nvme(&mut self, act: f32, an: &Anim) {
        let col = self.heat(act);
        let a = (act / 100.0 * 1.2).min(1.0);
        let ctl = if act > DISK_IDLE { (act / 30.0 + 0.05).min(1.0) } else { 0.0 };
        self.flicker(&[[17.0, 44.0, 10.0, 12.0]], ctl, self.tk.accent_fill, an.seed, 0);
        let mut cells = Vec::new();
        for i in 0..4 {
            for (dx, dy) in [(0.0, 0.0), (6.0, 0.0), (0.0, 8.0), (6.0, 8.0)] {
                cells.push([33.0 + i as f32 * 15.0 + dx, 42.0 + dy, 5.0, 7.0]);
            }
        }
        self.flicker(&cells, a, col, an.seed, 1);
        let ink = self.ink();
        self.stroke(&[(13.0, 36.0), (93.0, 36.0)], ink);
        self.stroke(&[(13.0, 64.0), (93.0, 64.0)], ink);
        let th = self.th() as f32;
        self.cv.stroke_arc(self.px(93.0), self.py(50.0), 4.0 * self.k, th, PI / 2.0, 1.5 * PI, ink);
        self.stroke(&[(93.0, 36.0), (93.0, 46.0)], ink);
        self.stroke(&[(93.0, 54.0), (93.0, 64.0)], ink);
        self.outline(5.0, 36.0, 8.0, 28.0, 1.0, ink);
        let f = self.faint();
        let mut y = 39.0;
        while y < 62.0 {
            self.line(&[(5.0, y), (9.0, y)], 0.8, f);
            y += 2.6;
        }
        self.outline(15.0, 42.0, 14.0, 16.0, 2.0, f);
        for i in 0..4 {
            self.outline(32.0 + i as f32 * 15.0, 40.0, 13.0, 19.0, 1.5, f);
        }
    }
    fn ssd(&mut self, act: f32, an: &Anim) {
        let col = self.heat(act);
        self.flicker(&grid(25.0, 46.0, 75.0, 82.0, 2, 3, 4.0), (act / 100.0 * 1.2).min(1.0), col, an.seed, 2);
        let ink = self.ink();
        self.outline(17.0, 11.0, 66.0, 78.0, 6.0, ink);
        self.outline(33.0, 89.0, 34.0, 5.0, 1.0, ink);
        let f = self.faint();
        self.outline(27.0, 19.0, 46.0, 20.0, 3.0, f);
        for (x, y) in [(22.0, 16.0), (78.0, 16.0), (22.0, 84.0), (78.0, 84.0)] {
            self.disc(x, y, 1.6, f);
        }
    }
    fn hdd(&mut self, act: f32, an: &Anim) {
        let n = 16;
        let lit = (act / 100.0 * n as f32 * 1.4).round() as usize;
        let col = self.heat(act);
        let tr = self.track();
        for i in 0..n {
            let a0 = an.spin + i as f32 * TAU / n as f32;
            let a1 = a0 + TAU / n as f32 * 0.55;
            self.arc(46.0, 44.0, 24.5, 6.0, a0, a1, if i < lit { col } else { tr });
        }
        let on = act > 3.0 && (an.t * 30.0).sin() > 0.0;
        self.disc(22.0, 84.0, 2.6, if on { self.tk.accent_fill } else { tr });
        let ink = self.ink();
        self.outline(12.0, 6.0, 76.0, 88.0, 6.0, ink);
        self.ring(46.0, 44.0, 31.0, ink);
        self.ring(46.0, 44.0, 5.0, ink);
        // Actuator arm: seeks while busy.
        let busy = (act / 10.0 + 0.1).min(1.0);
        let ang = -2.2 + 0.3 + 0.35 * (an.t * (2.0 + act / 8.0)).sin() * busy;
        let (px, py) = (76.0, 78.0);
        let tip = (px + 36.0 * ang.cos(), py + 36.0 * ang.sin());
        self.line(&[(px, py), tip], 3.0, ink);
        self.disc(tip.0, tip.1, 3.0, ink);
        self.disc(px, py, 4.5, ink);
    }
    fn usb(&mut self, act: f32, an: &Anim) {
        let col = self.heat(act);
        self.flicker(&grid(40.0, 40.0, 60.0, 82.0, 2, 4, 2.4), (act / 100.0 * 1.2).min(1.0), col, an.seed, 3);
        let ink = self.ink();
        self.outline(34.0, 32.0, 32.0, 58.0, 7.0, ink);
        self.outline(39.0, 8.0, 22.0, 24.0, 2.0, ink);
        self.outline(44.0, 14.0, 4.0, 5.0, 0.5, ink);
        self.outline(52.0, 14.0, 4.0, 5.0, 0.5, ink);
    }

    // ---------------------------------------------------------------- network
    fn socket_track(&mut self) {
        let tr = self.track();
        self.fill(22.0, 30.0, 56.0, 34.0, 0.0, tr);
        self.fill(37.0, 64.0, 26.0, 10.0, 0.0, tr);
    }
    fn socket_frame(&mut self, pins: bool) {
        let ink = self.ink();
        self.outline(10.0, 16.0, 80.0, 70.0, 7.0, ink);
        self.stroke(&[(22.0, 30.0), (78.0, 30.0), (78.0, 64.0), (63.0, 64.0), (63.0, 74.0), (37.0, 74.0), (37.0, 64.0), (22.0, 64.0), (22.0, 30.0)], ink);
        if pins {
            for i in 0..8 {
                let x = 29.0 + i as f32 * 6.0;
                self.line(&[(x, 31.0), (x, 40.0)], 2.4, ink);
            }
        }
    }
    /// Link LED (always on) and activity LED (blinks with traffic).
    fn leds(&mut self, v: &Live, an: &Anim) {
        let fill = self.tk.accent_fill;
        self.fill(14.0, 20.0, 10.0, 6.0, 1.5, fill);
        let rate = 2.0 + 12.0 * (v.down - 0.2).max(0.0) + 8.0 * v.up;
        let on = net_busy(v) && (an.t * rate).sin() > 0.0;
        if on {
            let w = self.tk.warn;
            self.fill(75.0, 19.0, 12.0, 8.0, 2.0, w.with_a(70));
            self.fill(76.0, 20.0, 10.0, 6.0, 1.5, w);
        } else {
            let tr = self.track();
            self.fill(76.0, 20.0, 10.0, 6.0, 1.5, tr);
        }
    }
    fn eth_lanes(&mut self, v: &Live, an: &Anim) {
        self.socket_track();
        let f = self.faint();
        let mut y = 31.0;
        while y < 73.0 {
            self.line(&[(50.0, y), (50.0, y + 2.0)], 0.8, f);
            y += 4.0;
        }
        let lane = |p: &mut Self, x0: f32, x1: f32, lv: f32, ph: f32, inward: bool, col: Rgba| {
            let n = (2.0 + lv * 12.0).round() as usize;
            for i in 0..n {
                let mut t = (ph + i as f32 / n as f32).fract();
                if !inward {
                    t = 1.0 - t;
                }
                let y = 28.0 + t * 48.0;
                let row = (i % 3) as f32;
                let x = x0 + 3.0 + row * ((x1 - x0 - 10.0) / 2.0);
                let a = ((t * PI).sin() * 245.0) as u8;
                // Keep packets inside the socket shape.
                let inside = y > 30.0 && (y < 61.0 || (x > 37.0 && x + 5.0 < 63.0 && y < 71.0));
                if inside {
                    p.fill(x, y, 5.0, 3.2, 1.0, col.with_a(a));
                }
            }
        };
        let (fill, up) = (self.tk.accent_fill, self.tk.fg);
        lane(self, 23.0, 49.0, v.down, an.pd, true, fill);
        lane(self, 51.0, 77.0, v.up, an.pu, false, up);
        self.socket_frame(true);
        self.leds(v, an);
    }
    fn eth_pins(&mut self, v: &Live, an: &Anim) {
        self.socket_track();
        for i in 0..8 {
            let x = 29.0 + i as f32 * 6.0;
            let up = i >= 4;
            let jit = 0.82 + rnd(an.seed, i) * 0.3;
            let lv = ((if up { v.up } else { v.down }) * jit).clamp(0.04, 1.0);
            let col = if up { self.tk.fg } else { self.tk.accent_fill };
            self.cell([x - 1.7, 31.0, 3.4, 33.0], lv, col, false);
        }
        self.socket_frame(false);
        let ink = self.ink();
        for i in 0..8 {
            let x = 29.0 + i as f32 * 6.0;
            self.line(&[(x, 30.5), (x, 33.0)], 2.4, ink);
        }
        // Little down / up arrows in the latch notch.
        self.line(&[(43.0, 66.0), (43.0, 72.0)], 1.4, ink);
        self.line(&[(40.5, 69.5), (43.0, 72.0), (45.5, 69.5)], 1.4, ink);
        self.line(&[(57.0, 72.0), (57.0, 66.0)], 1.4, ink);
        self.line(&[(54.5, 68.5), (57.0, 66.0), (59.5, 68.5)], 1.4, ink);
        self.leds(v, an);
    }
    fn eth_cable(&mut self, v: &Live, an: &Anim) {
        // Plug on a short straight cable (0..80 of the box): drawn big on the left
        // of its tile, numbers right of the cable.
        let fill = self.tk.accent_fill;
        let fg = self.tk.fg;
        // Plug body: download column (accent) beside upload column (ink), as in A and B.
        self.seq(&grid(33.0, 18.0, 49.0, 37.0, 1, 5, 1.6), v.down, fill, false);
        self.seq(&grid(51.0, 18.0, 67.0, 37.0, 1, 5, 1.6), v.up, fg, false);
        let ink = self.ink();
        self.outline(30.0, 6.0, 40.0, 34.0, 4.0, ink);
        self.outline(43.0, 2.0, 14.0, 4.0, 1.0, ink);
        for i in 0..8 {
            let x = 34.9 + i as f32 * 4.3;
            self.line(&[(x, 7.0), (x, 15.0)], 2.0, ink);
        }
        self.stroke(&[(36.0, 40.0), (64.0, 40.0), (57.2, 53.0), (42.8, 53.0), (36.0, 40.0)], ink);
        // A cut length of cable: straight sides, square ends, solid.
        let tr = self.track();
        self.fill(42.8, 53.0, 14.4, 25.0, 0.0, tr);
        self.stroke(&[(42.8, 53.0), (42.8, 78.0), (57.2, 78.0), (57.2, 53.0)], ink);
        // Packets run the whole length and are cut off by its ends (no fading).
        let old = self.cv.clip();
        let cr = self.rect(42.8, 53.0, 14.4, 25.0);
        let cr = old.map_or(cr, |o| Rect { l: cr.l.max(o.l), t: cr.t.max(o.t), r: cr.r.min(o.r), b: cr.b.min(o.b) });
        self.cv.set_clip(Some(cr));
        let mut pts = |lv: f32, ph: f32, off: f32, col: Rgba, inward: bool| {
            let n = (2.0 + lv * 4.0).round() as usize;
            for i in 0..n {
                let mut t = (ph + i as f32 / n as f32).fract();
                if inward {
                    t = 1.0 - t;
                }
                self.disc(50.0 + off, 50.5 + t * 30.0, 2.1, col);
            }
        };
        pts(v.down, an.pd, -3.6, fill, true);
        pts(v.up, an.pu, 3.6, fg, false);
        self.cv.set_clip(old);
    }

    // Wi-Fi: a 108° fan of three bands over a dot at (50, 80).
    const WC: (f32, f32) = (50.0, 80.0);
    const BANDS: [(f32, f32); 3] = [(17.0, 25.0), (32.0, 40.0), (47.0, 55.0)];
    fn band(&mut self, b: (f32, f32), a0: f32, a1: f32, c: Rgba) {
        // A thick arc; its round caps keep the ends soft in every look.
        let (r, w) = ((b.0 + b.1) / 2.0, b.1 - b.0);
        let pad = (w / 2.0) / r;
        self.arc(Self::WC.0, Self::WC.1, r, w, a0 + pad, a1 - pad, c);
    }
    fn wifi_frame(&mut self) {
        let ink = self.ink();
        self.disc(Self::WC.0, Self::WC.1, 6.0, ink);
    }
    fn wifi_packets(&mut self, v: &Live, an: &Anim) {
        let (a0, a1) = (-PI * 0.8, -PI * 0.2);
        let bars = (v.signal * 3.0).round() as usize;
        for (i, b) in Self::BANDS.iter().enumerate() {
            let c = if i < bars { self.tk.dim.with_a(120) } else { self.track() };
            self.band(*b, a0, a1, c);
        }
        let lane = |p: &mut Self, ang: f32, lv: f32, ph: f32, inward: bool, col: Rgba| {
            let n = (2.0 + lv * 9.0).round() as usize;
            for i in 0..n {
                let mut t = (ph + i as f32 / n as f32).fract();
                if inward {
                    t = 1.0 - t;
                }
                let r = 10.0 + t * 50.0;
                let a = ((t * PI).sin() * 255.0) as u8;
                p.disc(Self::WC.0 + ang.cos() * r, Self::WC.1 + ang.sin() * r, 2.6, col.with_a(a));
            }
        };
        let (fill, up) = (self.tk.accent_fill, self.tk.fg);
        lane(self, -PI * 0.62, v.down, an.pd, true, fill);
        lane(self, -PI * 0.38, v.up, an.pu, false, up);
        self.wifi_frame();
    }
    fn wifi_ripple(&mut self, v: &Live, an: &Anim) {
        let (a0, a1, mid) = (-PI * 0.8, -PI * 0.2, -PI / 2.0);
        let rings = |p: &mut Self, lv: f32, ph: f32, inward: bool, s0: f32, s1: f32, col: Rgba| {
            let n = (1.0 + lv * 5.0).round() as usize;
            for i in 0..n {
                let mut t = (ph + i as f32 / n as f32).fract();
                if inward {
                    t = 1.0 - t;
                }
                let r = 10.0 + t * 46.0;
                let a = ((t * PI).sin() * 245.0) as u8;
                p.arc(Self::WC.0, Self::WC.1, r, 3.2 + lv * 2.5, s0, s1, col.with_a(a));
            }
        };
        let (fill, up) = (self.tk.accent_fill, self.tk.fg);
        rings(self, v.down, an.pd, true, a0 + 0.1, mid - 0.1, fill);
        rings(self, v.up, an.pu, false, mid + 0.1, a1 - 0.1, up);
        let f = self.faint();
        for a in [a0, a1] {
            self.line(&[Self::WC, (Self::WC.0 + a.cos() * 58.0, Self::WC.1 + a.sin() * 58.0)], 1.0, f);
        }
        self.line(&[(50.0, 72.0), (50.0, 22.0)], 1.0, f);
        self.wifi_frame();
    }
    fn wifi_fan(&mut self, v: &Live) {
        let (a0, a1, mid) = (-PI * 0.8, -PI * 0.2, -PI / 2.0);
        let tr = self.track();
        for (i, b) in Self::BANDS.iter().enumerate() {
            for side in [0, 1] {
                let (s0, s1) = if side == 0 { (a0, mid - 0.04) } else { (mid + 0.04, a1) };
                self.band(*b, s0, s1, tr);
                let lv = if side == 0 { v.down } else { v.up };
                let f = (lv * 3.0 - i as f32).clamp(0.0, 1.0);
                if f > 0.0 {
                    let col = if side == 0 { self.tk.accent_fill } else { self.tk.fg };
                    let span = (s1 - s0) * f;
                    // Download fills from the centre line outward to the left, upload to the right.
                    let (f0, f1) = if side == 0 { (s1 - span, s1) } else { (s0, s0 + span) };
                    self.band(*b, f0, f1, col);
                }
            }
        }
        let f = self.ink().with_a(150);
        self.line(&[(50.0, 72.0), (50.0, 20.0)], 1.2, f);
        self.wifi_frame();
    }

    // ---------------------------------------------------------------- display
    fn display(&mut self, pct: f32) {
        // Screen rows light from the bottom; the frame, neck and foot in ink.
        let rows: Vec<[f32; 4]> = grid(15.0, 21.0, 85.0, 61.0, 1, 6, 2.2);
        let col = self.tk.accent_fill;
        self.seq(&rows, pct.clamp(0.0, 100.0) / 100.0, col, false);
        let ink = self.ink();
        self.outline(8.0, 14.0, 84.0, 54.0, 6.0, ink);
        self.stroke(&[(50.0, 68.0), (50.0, 79.0)], ink);
        self.outline(33.0, 79.0, 34.0, 6.0, 3.0, ink);
    }

    fn laptop(&mut self, pct: f32) {
        let rows: Vec<[f32; 4]> = grid(21.0, 23.0, 79.0, 59.0, 1, 5, 2.2);
        let col = self.tk.accent_fill;
        self.seq(&rows, pct.clamp(0.0, 100.0) / 100.0, col, false);
        let ink = self.ink();
        self.outline(14.0, 16.0, 72.0, 50.0, 5.0, ink);
        self.stroke(&[(6.0, 72.0), (94.0, 72.0), (88.0, 81.0), (12.0, 81.0), (6.0, 72.0)], ink);
        self.stroke(&[(42.0, 76.5), (58.0, 76.5)], ink);
    }

    fn tv(&mut self, pct: f32) {
        let rows: Vec<[f32; 4]> = grid(10.0, 21.0, 90.0, 67.0, 1, 7, 2.2);
        let col = self.tk.accent_fill;
        self.seq(&rows, pct.clamp(0.0, 100.0) / 100.0, col, false);
        let ink = self.ink();
        self.outline(4.0, 15.0, 92.0, 58.0, 2.0, ink);
        self.stroke(&[(22.0, 73.0), (15.0, 86.0)], ink);
        self.stroke(&[(78.0, 73.0), (85.0, 86.0)], ink);
    }

    fn ultrawide(&mut self, pct: f32) {
        let rows: Vec<[f32; 4]> = grid(9.0, 29.0, 91.0, 59.0, 1, 4, 2.2);
        let col = self.tk.accent_fill;
        self.seq(&rows, pct.clamp(0.0, 100.0) / 100.0, col, false);
        let ink = self.ink();
        self.outline(3.0, 23.0, 94.0, 42.0, 5.0, ink);
        self.stroke(&[(50.0, 65.0), (50.0, 77.0)], ink);
        self.outline(35.0, 77.0, 30.0, 6.0, 3.0, ink);
    }

    fn portrait(&mut self, pct: f32) {
        let rows: Vec<[f32; 4]> = grid(35.0, 11.0, 65.0, 69.0, 1, 9, 2.0);
        let col = self.tk.accent_fill;
        self.seq(&rows, pct.clamp(0.0, 100.0) / 100.0, col, false);
        let ink = self.ink();
        self.outline(29.0, 5.0, 42.0, 70.0, 5.0, ink);
        self.stroke(&[(50.0, 75.0), (50.0, 84.0)], ink);
        self.outline(36.0, 84.0, 28.0, 6.0, 3.0, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smbios_form_factors_map_to_icons() {
        assert_eq!(mem_glyph(mem_from_smbios(0x09)), Glyph::Dimm);
        assert_eq!(mem_glyph(mem_from_smbios(0x0D)), Glyph::SoDimm);
        assert_eq!(mem_glyph(mem_from_smbios(0x11)), Glyph::Camm);
        assert_eq!(mem_glyph(mem_from_smbios(0x0B)), Glyph::Soldered);
        assert_eq!(mem_glyph(mem_from_smbios(0x10)), Glyph::OnPackage);
        assert_eq!(mem_glyph(mem_from_smbios(0x02)), Glyph::Dimm, "unknown reads as a stick");
    }

    #[test]
    fn lpddr_is_never_a_stick() {
        let strix = "AMD RYZEN AI MAX+ 395 w/ Radeon 8060S";
        assert_eq!(mem_glyph(mem_kind(0x09, "LPDDR5", strix)), Glyph::Soldered, "firmware says DIMM");
        assert_eq!(mem_glyph(mem_kind(0x02, "LPDDR4", "Intel(R) Core(TM) i7-1165G7")), Glyph::Soldered);
        assert_eq!(mem_glyph(mem_kind(0x09, "LPDDR5", "Intel(R) Core(TM) Ultra 7 258V")), Glyph::OnPackage);
        assert_eq!(mem_glyph(mem_kind(0x11, "LPDDR5", "Intel(R) Core(TM) Ultra 7 155H")), Glyph::Camm, "LPCAMM2");
        assert_eq!(mem_glyph(mem_kind(0x09, "DDR5", strix)), Glyph::Dimm);
        assert_eq!(mem_glyph(mem_kind(0x0D, "DDR5", "")), Glyph::SoDimm);
    }

    #[test]
    fn gpu_kind_reads_the_name() {
        const GB: u64 = 1 << 30;
        // Big APU: a 32 GB carve-out still means built in.
        assert_eq!(gpu_kind("AMD Radeon(TM) 8060S Graphics", 32 * GB, false), 2);
        assert_eq!(gpu_kind("AMD Radeon 780M Graphics", 512 << 20, true), 2);
        assert_eq!(gpu_kind("AMD Radeon RX 7900 XTX", 24 * GB, false), 1);
        assert_eq!(gpu_kind("AMD Radeon RX 7600M XT", 8 * GB, false), 3);
        assert_eq!(gpu_kind("Intel(R) UHD Graphics 770", 128 << 20, false), 2);
        assert_eq!(gpu_kind("Intel(R) Arc(TM) Graphics", 128 << 20, true), 2);
        assert_eq!(gpu_kind("Intel(R) Arc(TM) 140V GPU (16GB)", 128 << 20, true), 2);
        assert_eq!(gpu_kind("Intel(R) Arc(TM) A770 Graphics", 16 * GB, false), 1);
        assert_eq!(gpu_kind("Intel(R) Arc(TM) B580 Graphics", 12 * GB, false), 1);
        assert_eq!(gpu_kind("NVIDIA GeForce RTX 4090", 24 * GB, false), 1);
        assert_eq!(gpu_kind("NVIDIA GeForce RTX 4070 Laptop GPU", 8 * GB, true), 3);
        assert_eq!(gpu_kind("Qualcomm(R) Adreno(TM) X1-85 GPU", 0, true), 2);
    }

    #[test]
    fn idle_glyphs_stand_still() {
        let idle = Live::default();
        for g in [
            Glyph::GpuCard,
            Glyph::Nvme,
            Glyph::Hdd,
            Glyph::EthLanes,
            Glyph::EthCable,
            Glyph::WifiPackets,
            Glyph::Cpu,
            Glyph::Dimm,
        ] {
            assert!(!g.moves(&idle), "{g:?}");
        }
        assert!(Glyph::Battery.moves(&Live {
            v: 50.0,
            charging: true,
            ..Live::default()
        }));
        assert!(!Glyph::Battery.moves(&Live { v: 50.0, ..Live::default() }));
        assert!(Glyph::EthLanes.moves(&Live { down: 0.3, ..Live::default() }));
        assert!(Glyph::GpuCard.moves(&Live { v: 40.0, ..Live::default() }));
        // A desktop at rest: ~12% GPU, a few KB/s of background traffic.
        assert!(!Glyph::GpuCard.moves(&Live { v: 12.0, ..Live::default() }));
        let kbs = |b: f64| crate::popup::log_frac(b * 1024.0);
        assert!(!Glyph::EthLanes.moves(&Live { down: kbs(6.0), up: kbs(16.0), ..Live::default() }));
    }

    #[test]
    fn grid_is_bottom_row_first() {
        let g = grid(0.0, 0.0, 10.0, 10.0, 2, 2, 0.0);
        assert_eq!(g.len(), 4);
        assert!(g[0][1] > g[2][1], "first cells are the bottom row");
    }

    #[test]
    fn anim_phases_stay_in_range() {
        let mut a = Anim::default();
        for _ in 0..1000 {
            a.step(0.016, 1.0, 1.0, 100.0, 100.0);
        }
        assert!((0.0..1.0).contains(&a.pd) && (0.0..1.0).contains(&a.pu));
        assert!(a.fan < TAU && a.spin < TAU);
    }
}
