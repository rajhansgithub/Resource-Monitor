//! The God's Eye View page of the main window: a live top-down plan of the board the 3D view shows
//! (APU, LPDDR5X, 14-phase VRM, two SSDs, Wi-Fi, LAN, RTC cell) with data moving on its real
//! traces, the live readings beside it and the button that opens the 3D view.
//!
//! Drawn only with the look's tokens and hooks (numerals, meters, labels), so it follows every
//! look in light and dark. Rules carried over from the 3D view: download / write green, upload /
//! read red, power amber, data only on traces (never a straight jump), flat light, no glints.

use crate::app::Model;
use crate::fmt::SpeedUnit;
use crate::look::Tokens;
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use windows_sys::Win32::Graphics::Gdi::HFONT;

/// Faces the page draws with (the window's own fonts).
pub struct Fonts {
    pub num: HFONT,
    pub num_sm: HFONT,
    pub cap: HFONT,
    pub body: HFONT,
    pub small: HFONT,
    pub tiny: HFONT,
}

/// Latest readings, refreshed once per sample while the page is open.
#[derive(Default)]
pub struct Gev {
    pub down: f64,
    pub up: f64,
    pub today_down: u64,
    pub today_up: u64,
    pub ram: f32,
    pub cpu: f32,
    pub disk_r: f64,
    pub disk_w: f64,
    pub apps: Vec<String>,
    pub unit: Option<SpeedUnit>,
}

impl Gev {
    pub fn feed(&mut self, m: &Model) {
        let s = &m.snap;
        let today = m.usage.get(crate::usage::today());
        self.down = s.net_down.max(0.0);
        self.up = s.net_up.max(0.0);
        self.today_down = today.recv;
        self.today_up = today.sent;
        self.ram = s.ram_pct.clamp(0.0, 100.0);
        self.cpu = s.cpu.clamp(0.0, 100.0);
        self.disk_r = s.disk_read.max(0.0);
        self.disk_w = s.disk_write.max(0.0);
        self.unit = Some(m.s.unit);
        let src = if !s.top_io.is_empty() { &s.top_io } else { &s.top_cpu };
        self.apps.clear();
        for p in src {
            let n = p.name.trim_end_matches(".exe").trim_end_matches(".EXE");
            if !n.is_empty() && !self.apps.iter().any(|a| a.eq_ignore_ascii_case(n)) {
                self.apps.push(n.to_string());
            }
            if self.apps.len() == 3 {
                break;
            }
        }
    }
}

// ------------------------------------------------------------------ layout

/// Narrower than this (px at 96 DPI) the plan sits above the readings.
const STACK_W: f32 = 640.0;
const PAD: f32 = 24.0;
const STATS_MIN: f32 = 280.0;

/// Height of the page's hero for a content width `w` and a visible band `view_h` (px):
/// it fills the window, leaving a row of cards peeking below.
pub fn hero_h(w: i32, view_h: i32, s: f32) -> i32 {
    let px = |v: f32| (v * s).round() as i32;
    if (w as f32) < STACK_W * s {
        let board = ((w as f32 - 2.0 * PAD * s) * 0.92) as i32;
        board + px(PAD * 3.0) + px(330.0)
    } else {
        (view_h - px(120.0)).clamp(px(380.0), px(760.0))
    }
}

/// The plan's rectangle and the readings' rectangle inside the hero `r`.
pub fn split(r: Rect, s: f32) -> (Rect, Rect) {
    let p = (PAD * s).round() as i32;
    let inner = Rect { l: r.l + p, t: r.t + p, r: r.r - p, b: r.b - p };
    if (r.w() as f32) < STACK_W * s {
        let bh = (inner.w() as f32 * 0.92) as i32;
        let board = Rect { b: inner.t + bh, ..inner };
        (board, Rect { t: board.b + p, ..inner })
    } else {
        let bw = ((inner.h() as f32 * 1.1) as i32).min(inner.w() - (STATS_MIN * s) as i32 - p);
        let board = Rect { r: inner.l + bw, ..inner };
        (board, Rect { l: board.r + p * 3 / 2, ..inner })
    }
}

// ------------------------------------------------------------------ the board (units = mm)

const BX: (f32, f32) = (-88.0, 88.0);
const BZ: (f32, f32) = (-84.0, 84.0);
const APU: (f32, f32, f32, f32) = (0.0, 0.0, 46.0, 38.0);
const MEM_X: [f32; 4] = [-21.75, -7.25, 7.25, 21.75];
const MEM_Z: f32 = 34.0;
const MEM: (f32, f32) = (12.4, 15.0);
const SSD1: (f32, f32, f32, f32) = (-30.0, 58.0, 80.0, 22.0);
const SSD2: (f32, f32, f32, f32) = (57.0, 40.0, 22.0, 80.0);
const WIFI: (f32, f32, f32, f32) = (51.0, -55.0, 22.0, 30.0);
const LAN: (f32, f32, f32, f32) = (10.0, -55.0, 8.0, 8.0);
const RJ45: (f32, f32, f32, f32) = (8.0, -74.0, 16.0, 13.0);
const BAT: (f32, f32, f32) = (28.0, 62.0, 10.0);
const DC: (f32, f32, f32, f32) = (-80.0, -62.0, 12.0, 10.0);
const PHASES: usize = 14;
const BUS_X: f32 = -73.0;

/// Ethernet: RJ45 → LAN controller → PCIe 3.0 ×1 → APU.
const NET: [(f32, f32); 6] = [(8.0, -68.0), (8.0, -55.0), (30.0, -55.0), (30.0, -12.0), (26.0, -12.0), (23.0, -12.0)];
/// Wi-Fi module → PCIe → APU (idle in the 3D view, which assumes Ethernet).
const WLAN: [(f32, f32); 4] = [(51.0, -40.0), (51.0, -6.0), (30.0, -6.0), (23.0, -6.0)];
/// APU → SSD 1 (PCIe 4.0 ×4), around the memory.
/// Leaves the APU's bottom edge and runs between the APU and the memory, then left of it.
const NVME1: [(f32, f32); 4] = [(-20.0, 19.0), (-20.0, 22.0), (-30.5, 22.0), (-30.5, 47.0)];
/// APU → SSD 2.
const NVME2: [(f32, f32); 4] = [(23.0, 12.0), (38.0, 12.0), (38.0, 24.0), (46.0, 24.0)];
/// RTC cell → BAT54C → APU: one tick a second.
const RTC: [(f32, f32); 4] = [(32.0, 53.0), (32.0, 22.0), (27.0, 17.0), (23.0, 17.0)];

fn phase_z(i: usize) -> f32 {
    -32.5 + i as f32 * 5.0
}

fn stage_x(i: usize) -> f32 {
    if i % 2 == 0 {
        -54.5
    } else {
        -64.0
    }
}

/// Stage → choke → APU for phase `i`.
fn phase_path(i: usize) -> [(f32, f32); 4] {
    let z = phase_z(i);
    let za = (z * 0.45).clamp(-16.0, 16.0);
    [(stage_x(i) + 3.0, z), (-40.0, z), (-31.0, za), (-23.0, za)]
}

/// Map from board millimetres to pixels.
struct Map {
    ox: f32,
    oy: f32,
    k: f32,
}

impl Map {
    fn new(r: Rect) -> Map {
        let (bw, bh) = (BX.1 - BX.0, BZ.1 - BZ.0);
        let k = (r.w() as f32 / bw).min(r.h() as f32 / bh).max(0.1);
        let ox = r.l as f32 + (r.w() as f32 - bw * k) / 2.0 - BX.0 * k;
        let oy = r.t as f32 + (r.h() as f32 - bh * k) / 2.0 - BZ.0 * k;
        Map { ox, oy, k }
    }
    fn p(&self, x: f32, z: f32) -> (f32, f32) {
        (self.ox + x * self.k, self.oy + z * self.k)
    }
    /// A part centred at (x, z), w × d mm.
    fn rect(&self, (x, z, w, d): (f32, f32, f32, f32)) -> Rect {
        let (l, t) = self.p(x - w / 2.0, z - d / 2.0);
        let (r, b) = self.p(x + w / 2.0, z + d / 2.0);
        Rect { l: l.round() as i32, t: t.round() as i32, r: r.round() as i32, b: b.round() as i32 }
    }
    fn path(&self, pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
        pts.iter().map(|&(x, z)| self.p(x, z)).collect()
    }
}

/// The same polyline moved `d` px to its left (mitred corners): the second lane of a link.
fn offset(pts: &[(f32, f32)], d: f32) -> Vec<(f32, f32)> {
    let n = pts.len();
    let norm = |a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt().max(1e-4);
        (-dy / l, dx / l)
    };
    (0..n)
        .map(|i| {
            let n1 = if i > 0 { norm(pts[i - 1], pts[i]) } else { norm(pts[0], pts[1]) };
            let n2 = if i + 1 < n { norm(pts[i], pts[i + 1]) } else { n1 };
            let (mx, my) = (n1.0 + n2.0, n1.1 + n2.1);
            let ml = (mx * mx + my * my).sqrt().max(1e-4);
            let (mx, my) = (mx / ml, my / ml);
            let s = d / (mx * n1.0 + my * n1.1).max(0.3);
            (pts[i].0 + mx * s, pts[i].1 + my * s)
        })
        .collect()
}

/// The point `f` (0..1) of the way along a polyline.
fn along(pts: &[(f32, f32)], f: f32) -> (f32, f32) {
    let seg = |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let total: f32 = pts.windows(2).map(|w| seg(w[0], w[1])).sum();
    let mut left = f.clamp(0.0, 1.0) * total;
    for w in pts.windows(2) {
        let l = seg(w[0], w[1]);
        if left <= l && l > 0.0 {
            let t = left / l;
            return (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
        }
        left -= l;
    }
    *pts.last().unwrap_or(&(0.0, 0.0))
}

/// 0 at idle .. 1 at ~1 GB/s, on a log scale (a few KB/s already shows).
fn level(bps: f64) -> f32 {
    ((bps.max(0.0) + 1.0).log10() as f32 / 9.0).clamp(0.0, 1.0)
}

/// Packets on a lane: how many and how fast follow the rate. `t` in seconds.
fn packets(cv: &mut Canvas, pts: &[(f32, f32)], bps: f64, t: f32, r: f32, c: Rgba) {
    let lv = level(bps);
    if lv < 0.2 {
        return;
    }
    let n = (1.0 + lv * 7.0).round() as usize;
    let speed = 0.18 + lv * 0.5;
    for i in 0..n {
        let f = (t * speed + i as f32 / n as f32).fract();
        let (x, y) = along(pts, f);
        cv.fill_disc(x, y, r, c);
    }
}

fn lane(cv: &mut Canvas, pts: &[(f32, f32)], w: f32, c: Rgba) {
    cv.stroke_poly(pts, w, |_, _| c);
}

fn part(cv: &mut Canvas, r: Rect, rad: f32, fill: Rgba, edge: Rgba) {
    cv.fill_round(r, rad, fill);
    cv.stroke_round(r, rad, edge);
}

impl Gev {
    /// The hero: the board plan (left or top) and the readings (right or below). The button
    /// that opens the 3D view is a control laid out at `button`, under the readings.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, cv: &mut Canvas, hero: Rect, button: Rect, tk: &Tokens, f: &Fonts, s: f32, t: f32) {
        let (board, stats) = split(hero, s);
        self.draw_board(cv, board, tk, f, s, t);
        self.draw_stats(cv, Rect { b: button.t - (12.0 * s) as i32, ..stats }, tk, f, s);
    }

    fn draw_board(&self, cv: &mut Canvas, r: Rect, tk: &Tokens, f: &Fonts, s: f32, t: f32) {
        let m = Map::new(r);
        let k = m.k;
        let rad = (2.5 * k).min(10.0 * s);
        // PCB, then the parts, then the lanes on top of the copper.
        let pcb = m.rect(((BX.0 + BX.1) / 2.0, (BZ.0 + BZ.1) / 2.0, BX.1 - BX.0, BZ.1 - BZ.0));
        part(cv, pcb, rad * 1.6, tk.well, tk.border);
        // Mounting holes at the corners (hollow).
        for (x, z) in [(-82.0, -78.0), (82.0, -78.0), (-82.0, 78.0), (82.0, 78.0)] {
            let (cx, cy) = m.p(x, z);
            cv.fill_disc(cx, cy, 2.6 * k, tk.border);
            cv.fill_disc(cx, cy, 1.6 * k, tk.bg);
        }
        let lw = (0.55 * k).max(1.0);
        let dot = (0.85 * k).max(1.6 * s);
        let gap = (1.4 * k).max(2.0);
        let tiny = |cv: &mut Canvas, s_: &str, x: f32, z: f32, c: Rgba| {
            let (px, py) = m.p(x, z);
            let s_ = crate::look::label(s_);
            let h = cv.measure(f.tiny, &s_).1;
            cv.text_center(f.tiny, &s_, px as i32, py as i32 - h / 2, c);
        };

        // ---- power: DC in → 12 V bus → 14 stages → chokes → APU (simulated, amber).
        let cpu = self.cpu / 100.0;
        let active = ((cpu * PHASES as f32).ceil() as usize).clamp(3, PHASES);
        let step = t * (5.0 + cpu * 14.0);
        let cur = step.floor() as usize % active;
        let frac = step.fract();
        let dc = m.rect(DC);
        part(cv, dc, rad, tk.raised, tk.border2);
        let bus = m.path(&[(DC.0 + DC.2 / 2.0, DC.1), (BUS_X, DC.1), (BUS_X, phase_z(PHASES - 1))]);
        lane(cv, &bus, lw * 2.2, tk.warn.with_a(90));
        for i in 0..PHASES {
            let z = phase_z(i);
            let on = i < active;
            let age = if on { ((cur + active - i) % active) as f32 + frac } else { 99.0 };
            let glow = (-age * 0.9).exp();
            let stub = m.path(&[(BUS_X, z), (stage_x(i) - 3.0, z)]);
            lane(cv, &stub, lw, tk.warn.with_a(if on { 70 } else { 30 }));
            let pp = m.path(&phase_path(i));
            lane(cv, &pp, lw, if on { tk.warn.with_a(60 + (140.0 * glow) as u8) } else { tk.track });
            let st = m.rect((stage_x(i), z, 6.0, 3.6));
            let fill = if on { tk.raised.mix(tk.warn, 0.15 + 0.85 * glow) } else { tk.raised };
            part(cv, st, rad * 0.4, fill, if on { tk.warn.with_a(160) } else { tk.border2 });
            let ch = m.rect((-42.0, z, 4.2, 4.2));
            part(cv, ch, rad * 0.4, tk.raised2, if on && glow > 0.3 { tk.warn } else { tk.border2 });
            // The current pulse of this firing runs choke → APU.
            if on && age < 1.6 {
                let (x, y) = along(&pp, (age / 1.6).min(1.0));
                cv.fill_disc(x, y, dot, tk.warn);
            }
        }
        if active > 0 {
            let (x, y) = along(&bus, (t * 0.9).fract());
            cv.fill_disc(x, y, dot * 0.9, tk.warn.with_a(200));
        }
        tiny(cv, "VRM \u{00B7} sim", -59.0, -40.0, tk.dim);

        // ---- memory: 8 LPDDR5X packages, charge cells filled to RAM use.
        let ram = self.ram / 100.0;
        for (zi, z) in [-MEM_Z, MEM_Z].into_iter().enumerate() {
            for (xi, x) in MEM_X.into_iter().enumerate() {
                let pr = m.rect((x, z, MEM.0, MEM.1));
                part(cv, pr, rad * 0.6, tk.raised, tk.border2);
                // Cell columns: lit from the board side up to the fill level.
                let cols = 4;
                let inset = (1.2 * k) as i32;
                let cw = ((pr.w() - inset * (cols + 1)) / cols).max(1);
                let ch = pr.h() - inset * 2;
                let lit = (ch as f32 * ram).round() as i32;
                for c in 0..cols {
                    let l = pr.l + inset + c * (cw + inset);
                    let well = Rect { l, t: pr.t + inset, r: l + cw, b: pr.b - inset };
                    cv.fill_rect(well, tk.well);
                    // Upper row fills downward toward the APU, lower row upward.
                    let fill = if zi == 0 { Rect { t: well.b - lit, ..well } } else { Rect { b: well.t + lit, ..well } };
                    cv.fill_rect(fill, tk.accent.with_a(150));
                }
                // Data lanes APU ↔ package: write (into RAM) green, read red.
                let edge = if zi == 0 { -APU.3 / 2.0 } else { APU.3 / 2.0 };
                let pe = if zi == 0 { z + MEM.1 / 2.0 } else { z - MEM.1 / 2.0 };
                let base = m.path(&[(x, edge), (x, pe)]);
                let wr = offset(&base, -gap / 2.0);
                let rd = offset(&base, gap / 2.0);
                lane(cv, &wr, lw, tk.track);
                lane(cv, &rd, lw, tk.track);
                let seed = (zi * 4 + xi) as f32 * 0.137;
                // What lands in RAM (downloads by DMA, disk reads into the page cache) and what
                // leaves it (uploads, flushes to the SSD), spread over the 8 packages.
                let into = (self.down + self.disk_r) / 8.0;
                let out = (self.up + self.disk_w) / 8.0;
                packets(cv, &wr, into, t + seed, dot * 0.8, tk.good);
                let rev: Vec<_> = rd.iter().rev().copied().collect();
                packets(cv, &rev, out, t + seed * 1.7, dot * 0.8, tk.crit);
            }
        }
        tiny(cv, "LPDDR5X", 0.0, -MEM_Z - MEM.1 / 2.0 - 3.0, tk.dim);

        // ---- APU: two CCDs and the iGPU, lit by CPU load.
        let ar = m.rect(APU);
        part(cv, ar, rad, tk.raised2, tk.accent);
        let glow = tk.raised.mix(tk.accent_fill, 0.12 + 0.55 * cpu);
        for (x, z, w, d) in [(-14.0, -9.0, 13.0, 13.0), (-14.0, 8.0, 13.0, 13.0), (8.0, 0.0, 22.0, 30.0)] {
            part(cv, m.rect((x, z, w, d)), rad * 0.4, glow, tk.border2);
        }
        tiny(cv, "CCD", -14.0, -9.0, tk.dim);
        tiny(cv, "CCD", -14.0, 8.0, tk.dim);
        tiny(cv, "APU", 8.0, 0.0, tk.fg);

        // ---- storage: write green into the drive, read red out of it.
        for (rect, path, share, name) in [(SSD1, &NVME1[..], 0.85, "SSD 1"), (SSD2, &NVME2[..], 0.15, "SSD 2")] {
            let sr = m.rect(rect);
            part(cv, sr, rad, tk.raised, tk.border2);
            // NAND packages along the stick.
            let vertical = rect.3 > rect.2;
            for i in 0..3 {
                let o = -0.28 + i as f32 * 0.28;
                let (x, z, w, d) = if vertical {
                    (rect.0, rect.1 + o * rect.3, rect.2 * 0.62, rect.3 * 0.2)
                } else {
                    (rect.0 + o * rect.2, rect.1, rect.2 * 0.2, rect.3 * 0.62)
                };
                part(cv, m.rect((x, z, w, d)), rad * 0.4, tk.raised2, tk.border2);
            }
            let base = m.path(path);
            let wr = offset(&base, -gap / 2.0);
            let rd = offset(&base, gap / 2.0);
            lane(cv, &wr, lw, tk.track);
            lane(cv, &rd, lw, tk.track);
            packets(cv, &wr, self.disk_w * share, t, dot, tk.good);
            let rev: Vec<_> = rd.iter().rev().copied().collect();
            packets(cv, &rev, self.disk_r * share, t + 0.31, dot, tk.crit);
            let (lx, lz) = if vertical { (rect.0, rect.1 + rect.3 / 2.0 - 4.0) } else { (rect.0 + rect.2 / 2.0 - 8.0, rect.1) };
            tiny(cv, name, lx, lz, tk.dim);
        }

        // ---- network: RJ45 → LAN → APU. Download green in, upload red out, separate lanes.
        part(cv, m.rect(RJ45), rad * 0.5, tk.raised2, tk.border2);
        let jr = m.rect((RJ45.0, RJ45.1, RJ45.2 * 0.6, RJ45.3 * 0.5));
        cv.fill_rect(jr, tk.bg);
        part(cv, m.rect(LAN), rad * 0.4, tk.raised2, tk.border2);
        let base = m.path(&NET);
        let dn = offset(&base, -gap / 2.0);
        let upl = offset(&base, gap / 2.0);
        lane(cv, &dn, lw, tk.good.with_a(70));
        lane(cv, &upl, lw, tk.crit.with_a(70));
        packets(cv, &dn, self.down, t, dot, tk.good);
        let rev: Vec<_> = upl.iter().rev().copied().collect();
        packets(cv, &rev, self.up, t + 0.5, dot, tk.crit);
        tiny(cv, "LAN", LAN.0 + 10.0, LAN.1 - 5.0, tk.dim);

        // ---- Wi-Fi: present, idle (the view assumes the cable).
        part(cv, m.rect(WIFI), rad, tk.raised, tk.border2);
        for i in 0..2 {
            let (cx, cy) = m.p(WIFI.0 - 5.0 + i as f32 * 10.0, WIFI.1 - 10.0);
            cv.fill_disc(cx, cy, 1.6 * k, tk.border2);
        }
        let wb = m.path(&WLAN);
        lane(cv, &offset(&wb, -gap / 2.0), lw, tk.track);
        lane(cv, &offset(&wb, gap / 2.0), lw, tk.track);
        tiny(cv, "Wi-Fi", WIFI.0, WIFI.1 + 4.0, tk.dim);

        // ---- RTC cell: a tick every second on its own trace.
        let (bx, by) = m.p(BAT.0, BAT.1);
        cv.fill_disc(bx, by, BAT.2 * k, tk.border2);
        cv.fill_disc(bx, by, BAT.2 * k - lw * 1.5, tk.raised);
        cv.fill_disc(bx, by, BAT.2 * k * 0.55, tk.raised2);
        let rtc = m.path(&RTC);
        lane(cv, &rtc, lw, tk.track);
        let sec = (t + secs_now()).fract();
        if sec < 0.6 {
            let (x, y) = along(&rtc, sec / 0.6);
            cv.fill_disc(x, y, dot * 0.7, tk.accent);
        }
        tiny(cv, "RTC", BAT.0, BAT.1, tk.dim);
    }

    fn draw_stats(&self, cv: &mut Canvas, r: Rect, tk: &Tokens, f: &Fonts, s: f32) {
        if r.h() <= 0 || r.w() <= 0 {
            return;
        }
        let px = |v: f32| (v * s).round() as i32;
        let unit = self.unit.unwrap_or(SpeedUnit::AutoBytes);
        let mut y = r.t;
        let cap = |cv: &mut Canvas, txt: &str, x: i32, y: i32, c: Rgba| {
            let t = crate::look::label(txt);
            cv.text(f.cap, &t, x, y, c);
            cv.measure(f.cap, &t).1
        };
        let fits = |y: i32, h: i32| y + h <= r.b;

        // LIVE tag.
        let ch = cv.measure(f.cap, "LIVE").1;
        cv.fill_disc(r.l as f32 + 4.0 * s, y as f32 + ch as f32 / 2.0, 3.5 * s, tk.good);
        cap(cv, "Live from this PC", r.l + px(14.0), y, tk.dim);
        y += ch + px(14.0);

        // Network now: download big and green, upload beside it in red.
        let nh = cv.measure(f.num, "8").1;
        if fits(y, ch + nh) {
            cap(cv, "\u{2193} Download now", r.l, y, tk.dim);
            let half = r.l + r.w() / 2 + px(8.0);
            cap(cv, "\u{2191} Upload", half, y, tk.dim);
            y += ch + px(2.0);
            let d = crate::fmt::speed(self.down, unit);
            let u = crate::fmt::speed(self.up, unit);
            cv.numeral(f.num, &d, r.l, y, tk.good);
            cv.numeral(f.num_sm, &u, half, y + (nh - cv.measure(f.num_sm, "8").1), tk.crit);
            y += nh + px(14.0);
        }

        // Today.
        let sh = cv.measure(f.num_sm, "8").1;
        if fits(y, ch + sh) {
            cap(cv, "Today", r.l, y, tk.dim);
            y += ch + px(2.0);
            let d = format!("\u{2193} {}", crate::fmt::bytes(self.today_down));
            let u = format!("\u{2191} {}", crate::fmt::bytes(self.today_up));
            cv.numeral(f.num_sm, &d, r.l, y, tk.fg);
            cv.numeral(f.num_sm, &u, r.l + r.w() / 2 + px(8.0), y, tk.fg);
            y += sh + px(16.0);
        }

        // Meters: RAM (the charge cells) and CPU (the phases that fire).
        let bh = px(10.0);
        for (name, v, c) in [("RAM", self.ram, tk.accent), ("CPU", self.cpu, tk.warn)] {
            if !fits(y, ch + bh + px(6.0)) {
                break;
            }
            cap(cv, name, r.l, y, tk.dim);
            let val = format!("{:.0} %", v);
            let vw = cv.measure(f.cap, &val).0;
            cv.text(f.cap, &val, r.r - vw, y, tk.fg);
            y += ch + px(6.0);
            cv.meter(Rect { l: r.l, t: y, r: r.r, b: y + bh }, v / 100.0, c, tk.track);
            y += bh + px(14.0);
        }

        // Disks.
        let bh2 = cv.measure(f.body, "8").1;
        if fits(y, ch + bh2) {
            cap(cv, "Disks", r.l, y, tk.dim);
            y += ch + px(2.0);
            let wv = format!("{} {}", crate::look::label("Write"), crate::fmt::rate(self.disk_w));
            let rv = format!("{} {}", crate::look::label("Read"), crate::fmt::rate(self.disk_r));
            cv.text(f.body, &wv, r.l, y, tk.good);
            cv.text(f.body, &rv, r.l + r.w() / 2 + px(8.0), y, tk.crit);
            y += bh2 + px(14.0);
        }

        // Busiest apps.
        if !self.apps.is_empty() && fits(y, ch + bh2) {
            cap(cv, "Busiest", r.l, y, tk.dim);
            y += ch + px(2.0);
            let line = self.apps.join(" \u{00B7} ");
            let line = cv.ellipsize(f.body, &line, r.w());
            cv.text(f.body, &line, r.l, y, tk.fg);
            y += bh2 + px(10.0);
        }

        // What is not measured yet.
        let note = "Power, VRM phases and temperatures are simulated";
        let nh2 = cv.measure(f.small, "8").1;
        if fits(y, nh2) {
            let n = cv.ellipsize(f.small, note, r.w());
            cv.text(f.small, &n, r.l, r.b.max(y) - nh2, tk.dim);
        }
    }
}

/// Seconds of the wall clock, so the RTC tick lands on the real second.
fn secs_now() -> f32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.subsec_millis() as f32 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_reflows() {
        let wide = Rect { l: 0, t: 0, r: 1400, b: 600 };
        let (b, st) = split(wide, 1.0);
        assert!(b.r < st.l && st.r == 1376 && b.h() == st.h(), "side by side");
        let narrow = Rect { l: 0, t: 0, r: 500, b: hero_h(500, 700, 1.0) };
        let (b, st) = split(narrow, 1.0);
        assert!(b.b < st.t && b.w() == st.w(), "stacked");
        assert!(st.h() >= 300);
    }

    #[test]
    fn hero_fills_the_window() {
        assert_eq!(hero_h(1200, 900, 1.0), 760);
        assert_eq!(hero_h(1200, 300, 1.0), 380);
    }

    #[test]
    fn lanes_are_separate() {
        let base = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        let a = offset(&base, -1.0);
        let b = offset(&base, 1.0);
        for (p, q) in a.iter().zip(&b) {
            let d = ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
            assert!(d >= 1.9, "{p:?} {q:?}");
        }
        assert_eq!(along(&base, 0.5), (10.0, 0.0));
        assert!(level(0.0) == 0.0 && level(1e9) > 0.99 && level(5e3) > 0.3);
    }

    #[test]
    fn phase_traces_end_on_the_apu() {
        for i in 0..PHASES {
            let p = phase_path(i);
            let (x, z) = p[3];
            assert_eq!(x, -APU.2 / 2.0);
            assert!(z.abs() < APU.3 / 2.0);
        }
    }
}
