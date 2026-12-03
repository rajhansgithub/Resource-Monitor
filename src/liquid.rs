//! "Liquid" device icons (P2): the battery and Bluetooth devices drawn as their real
//! shape, filled with a liquid level that follows the outline.
//!
//! Each device is a few regions (a mouse body, two earbuds and their case, a keyboard)
//! drawn in a 100 x 100 unit box. A region's fill is cut to its outline with an even
//! inset (the outline itself stays clear), and the level rises from the bottom (or from
//! the left for flat shapes) with a soft surface. Charging moves energy in through the
//! device's own port, low sloshes red, full gets one glint; at rest nothing moves, so an
//! idle page draws once per sample.
//!
//! Cost: a region's coverage (shape, inset and clip) is rasterised once per size and
//! cached; a frame then only shades the cached pixels with the level.

use crate::look::{Bars, Tokens};
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

/// Which device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dev {
    Battery,
    Headphones,
    /// Round earbuds: left, case, right.
    Earbuds,
    /// Stem earbuds (AirPods style): left, case, right.
    Pods,
    Speaker,
    Mouse,
    Keyboard,
    Gamepad,
    Pen,
}

/// What the device is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    Normal,
    Charging,
    /// Full and plugged in.
    Full,
    Low,
}

/// At or below this a part of a low device is drawn low.
pub const LOW: f32 = 20.0;

impl St {
    /// Something moves: the caller keeps repainting only while this is true.
    pub fn moves(self) -> bool {
        self != St::Normal
    }
}

impl Dev {
    /// Left, case and right levels (`vals[0..3]`) instead of one.
    pub fn three(self) -> bool {
        matches!(self, Dev::Earbuds | Dev::Pods)
    }
    /// Tall shape: drawn full height on the left with its number on the right.
    pub fn tall(self) -> bool {
        matches!(self, Dev::Speaker | Dev::Mouse)
    }
    /// The drawing's extent in units (x0, y0, x1, y1), for fitting it to a box.
    pub fn frame(self) -> [f32; 4] {
        match self {
            Dev::Battery => [6.0, 28.0, 100.0, 72.0],
            Dev::Headphones => [4.0, 18.0, 96.0, 98.0],
            Dev::Earbuds => [2.0, 48.0, 98.0, 75.0],
            Dev::Pods => [12.0, 38.0, 88.0, 78.0],
            Dev::Speaker => [14.0, 5.0, 86.0, 100.0],
            Dev::Mouse => [20.0, 0.0, 80.0, 94.0],
            Dev::Keyboard => [1.0, 28.0, 99.0, 69.0],
            Dev::Gamepad => [3.0, 19.0, 97.0, 88.0],
            Dev::Pen => [8.0, 12.0, 92.0, 92.0],
        }
    }
    /// Unit x of the left, case and right numbers under a three-level drawing.
    pub fn cols(self) -> [f32; 3] {
        match self {
            Dev::Pods => [22.0, 50.0, 78.0],
            _ => [11.0, 50.0, 89.0],
        }
    }
}

type P = (f32, f32);

// ------------------------------------------------------------------ path builder

/// Builds closed polygons (curves flattened) under an affine transform, like a canvas path.
struct Pb {
    polys: Vec<Vec<P>>,
    cur: Vec<P>,
    last: P,
    /// x' = a x + c y + e, y' = b x + d y + f.
    m: [f32; 6],
}

impl Pb {
    fn new() -> Self {
        Pb { polys: Vec::new(), cur: Vec::new(), last: (0.0, 0.0), m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] }
    }
    /// Translate, then rotate, then scale (canvas order).
    fn tf(&mut self, tx: f32, ty: f32, rot: f32, sx: f32, sy: f32) -> &mut Self {
        let (c, s) = (rot.cos(), rot.sin());
        self.m = [c * sx, s * sx, -s * sy, c * sy, tx, ty];
        self
    }
    fn reset(&mut self) -> &mut Self {
        self.m = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        self
    }
    fn map(&self, x: f32, y: f32) -> P {
        let m = &self.m;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }
    fn flush(&mut self) {
        if self.cur.len() >= 2 {
            self.polys.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
    fn mv(&mut self, x: f32, y: f32) -> &mut Self {
        self.flush();
        self.cur.push(self.map(x, y));
        self.last = (x, y);
        self
    }
    fn ln(&mut self, x: f32, y: f32) -> &mut Self {
        if self.cur.is_empty() {
            return self.mv(x, y);
        }
        self.cur.push(self.map(x, y));
        self.last = (x, y);
        self
    }
    fn cubic(&mut self, c1: P, c2: P, p: P) -> &mut Self {
        let p0 = self.last;
        for i in 1..=14 {
            let t = i as f32 / 14.0;
            let u = 1.0 - t;
            let x = u * u * u * p0.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * p.0;
            let y = u * u * u * p0.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * p.1;
            self.cur.push(self.map(x, y));
        }
        self.last = p;
        self
    }
    fn quad(&mut self, c: P, p: P) -> &mut Self {
        let p0 = self.last;
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            let x = u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p.0;
            let y = u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p.1;
            self.cur.push(self.map(x, y));
        }
        self.last = p;
        self
    }
    /// Arc from angle `a0` to `a1` (radians, clockwise on screen when a1 > a0), joined to the path.
    fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> &mut Self {
        let n = (((a1 - a0).abs() / 0.12).ceil() as usize).max(2);
        for i in 0..=n {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
            if i == 0 && self.cur.is_empty() {
                self.mv(x, y);
            } else {
                self.ln(x, y);
            }
        }
        self
    }
    fn close(&mut self) -> &mut Self {
        self.flush();
        self
    }
    /// Rounded rectangle as its own closed subpath (clockwise from the top edge).
    fn rr(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) -> &mut Self {
        let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
        self.mv(x + r, y);
        self.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
        self.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
        self.arc(x + r, y + h - r, r, PI / 2.0, PI);
        self.arc(x + r, y + r, r, PI, PI * 1.5);
        self.close()
    }
    fn circ(&mut self, x: f32, y: f32, r: f32) -> &mut Self {
        self.flush();
        self.arc(x, y, r, 0.0, TAU);
        self.close()
    }
    fn done(&mut self) -> Vec<Vec<P>> {
        self.flush();
        std::mem::take(&mut self.polys)
    }
}

fn rr(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Vec<P>> {
    Pb::new().rr(x, y, w, h, r).done()
}
fn circ(x: f32, y: f32, r: f32) -> Vec<Vec<P>> {
    Pb::new().circ(x, y, r).done()
}
fn seg(a: P, b: P) -> Vec<P> {
    vec![a, b]
}

/// Round earbud and its ear tip as ONE silhouette: body r 8.5, the tip a rounded nozzle
/// pointing down toward the case; `f` = -1 mirrors.
fn bud(b: &mut Pb, x: f32, y: f32, f: f32) {
    let (r, th, hw, l) = (8.5f32, 0.5f32, 4.2f32, 2.2f32);
    let g = (hw / r).asin();
    let d = (th.cos(), th.sin());
    let n = (-d.1, d.0);
    let tc = (d.0 * (r + l), d.1 * (r + l));
    b.tf(x, y, 0.0, f, 1.0);
    b.flush();
    b.arc(0.0, 0.0, r, th + g, th - g + TAU);
    b.ln(tc.0 - n.0 * hw, tc.1 - n.1 * hw);
    b.arc(tc.0, tc.1, hw, th - PI / 2.0, th + PI / 2.0);
    b.close();
    b.reset();
}

/// AirPods-style pod (head + stem) at scale `s` from `y0`; `f` = -1 mirrors.
fn pod(b: &mut Pb, x: f32, f: f32, s: f32, y0: f32) {
    b.tf(x, y0, 0.0, f * s, s);
    b.mv(4.5, 22.0).ln(4.5, 53.0).quad((4.5, 58.0), (0.0, 58.0)).quad((-4.5, 58.0), (-4.5, 53.0)).ln(-4.5, 28.0);
    b.cubic((-12.0, 27.0), (-15.0, 18.0), (-12.0, 11.0)).cubic((-9.0, 3.0), (2.0, 2.0), (6.5, 7.5)).cubic((10.0, 12.0), (9.0, 19.0), (4.5, 22.0));
    b.close();
    b.reset();
}

fn mouse() -> Vec<Vec<P>> {
    let mut b = Pb::new();
    b.mv(50.0, 8.0).cubic((74.0, 8.0), (79.0, 30.0), (79.0, 54.0)).cubic((79.0, 80.0), (65.0, 93.0), (50.0, 93.0));
    b.cubic((35.0, 93.0), (21.0, 80.0), (21.0, 54.0)).cubic((21.0, 30.0), (26.0, 8.0), (50.0, 8.0)).close();
    b.done()
}

fn pad(holes: bool) -> Vec<Vec<P>> {
    let mut b = Pb::new();
    b.mv(30.0, 30.0).ln(70.0, 30.0).cubic((85.0, 30.0), (92.0, 41.0), (95.0, 60.0)).cubic((98.0, 79.0), (89.0, 88.0), (81.0, 83.0));
    b.cubic((75.0, 80.0), (72.0, 70.0), (64.0, 69.0)).ln(36.0, 69.0).cubic((28.0, 70.0), (25.0, 80.0), (19.0, 83.0));
    b.cubic((11.0, 88.0), (2.0, 79.0), (5.0, 60.0)).cubic((8.0, 41.0), (15.0, 30.0), (30.0, 30.0)).close();
    if holes {
        let (cx, cy, a, l) = (23.0, 47.0, 3.0, 8.0);
        b.mv(cx - a, cy - l).ln(cx + a, cy - l).ln(cx + a, cy - a).ln(cx + l, cy - a).ln(cx + l, cy + a).ln(cx + a, cy + a);
        b.ln(cx + a, cy + l).ln(cx - a, cy + l).ln(cx - a, cy + a).ln(cx - l, cy + a).ln(cx - l, cy - a).ln(cx - a, cy - a).close();
        for (x, y) in [(77.0, 41.0), (83.0, 47.0), (77.0, 53.0), (71.0, 47.0)] {
            b.circ(x, y, 2.8);
        }
        b.circ(38.0, 58.0, 6.5).circ(62.0, 58.0, 6.5);
    }
    b.done()
}

/// The pen's local frame: centred at (50, 53), turned 0.72 rad anticlockwise.
const PEN_XF: (f32, f32, f32) = (50.0, 53.0, -0.72);

fn pen_body() -> Vec<Vec<P>> {
    let mut b = Pb::new();
    b.tf(PEN_XF.0, PEN_XF.1, PEN_XF.2, 1.0, 1.0);
    b.mv(-34.0, -6.5).ln(30.0, -6.5).ln(42.0, -1.6).quad((44.5, 0.0), (42.0, 1.6)).ln(30.0, 6.5).ln(-34.0, 6.5);
    b.quad((-40.0, 6.5), (-40.0, 0.0)).quad((-40.0, -6.5), (-34.0, -6.5)).close();
    b.done()
}

fn pen_pts(pts: &[P]) -> Vec<P> {
    let mut b = Pb::new();
    b.tf(PEN_XF.0, PEN_XF.1, PEN_XF.2, 1.0, 1.0);
    pts.iter().map(|&(x, y)| b.map(x, y)).collect()
}

/// Keyboard keys (x, y, w, h): three staggered rows and a bottom row with the space bar.
fn kbd_keys() -> Vec<[f32; 4]> {
    let kw = 86.0 / 14.0;
    let g = 1.4;
    let mut out = Vec::new();
    let mut row = |a: f32, b: f32, xs: &[f32]| {
        let mut e = vec![7.0];
        e.extend(xs.iter().copied().filter(|&x| x > 7.0 && x < 93.0));
        e.push(93.0);
        for i in 0..e.len() - 1 {
            out.push([e[i] + g / 2.0, a + g / 2.0, e[i + 1] - e[i] - g, b - a - g]);
        }
    };
    for (a, b, o) in [(42.0, 47.5, 0.0), (47.5, 53.0, kw * 0.5), (53.0, 58.5, kw * 0.75)] {
        let mut xs = Vec::new();
        let mut x = 7.0 + o + kw;
        while x < 93.0 {
            xs.push(x);
            x += kw;
        }
        row(a, b, &xs);
    }
    row(58.5, 64.0, &[7.0 + kw, 7.0 + kw * 2.0, 7.0 + kw * 3.0, 7.0 + kw * 10.0, 7.0 + kw * 11.0, 7.0 + kw * 12.0, 7.0 + kw * 13.0]);
    out
}

// ------------------------------------------------------------------ regions

/// One filled part of a device.
struct Region {
    polys: Vec<Vec<P>>,
    evenodd: bool,
    /// Extra edges the fill keeps clear of (a case lid, the mouse buttons line).
    seams: Vec<Vec<P>>,
    /// The fill is also cut to this polygon.
    clip: Option<Vec<Vec<P>>>,
    /// Level axis extent in the region's local frame (x0, y0, x1, y1).
    bb: [f32; 4],
    /// Level rises to the right instead of up.
    right: bool,
    /// Inset from the outline, units.
    m: f32,
    /// Which of the three values fills it.
    vi: usize,
    /// Local frame (translate x, y, rotation) when the level runs along a turned shape.
    local: Option<(f32, f32, f32)>,
    /// Lime keyboard: each key lights as one LED cell instead of the liquid.
    keys: bool,
}

impl Region {
    fn new(polys: Vec<Vec<P>>, bb: [f32; 4], m: f32) -> Self {
        Region { polys, evenodd: false, seams: Vec::new(), clip: None, bb, right: false, m, vi: 0, local: None, keys: false }
    }
}

fn regions(d: Dev) -> Vec<Region> {
    match d {
        Dev::Battery => vec![Region { right: true, ..Region::new(rr(7.0, 29.0, 80.0, 42.0, 7.0), [7.0, 29.0, 87.0, 71.0], 3.4) }],
        Dev::Headphones => vec![
            Region::new(rr(10.0, 50.0, 22.0, 38.0, 9.0), [10.0, 50.0, 32.0, 88.0], 2.8),
            Region::new(rr(68.0, 50.0, 22.0, 38.0, 9.0), [68.0, 50.0, 90.0, 88.0], 2.8),
        ],
        Dev::Earbuds => {
            let mut b = Pb::new();
            bud(&mut b, 11.0, 58.0, 1.0);
            let l = b.done();
            bud(&mut b, 89.0, 58.0, -1.0);
            let r = b.done();
            vec![
                Region { vi: 0, ..Region::new(l, [2.0, 49.0, 24.0, 68.0], 1.7) },
                Region { vi: 2, ..Region::new(r, [76.0, 49.0, 98.0, 68.0], 1.7) },
                Region { vi: 1, seams: vec![seg((20.0, 53.0), (80.0, 53.0))], ..Region::new(rr(28.0, 42.0, 44.0, 32.0, 14.0), [28.0, 42.0, 72.0, 74.0], 2.4) },
            ]
        }
        Dev::Pods => {
            let mut b = Pb::new();
            pod(&mut b, 23.0, 1.0, 0.56, 40.0);
            let l = b.done();
            pod(&mut b, 77.0, -1.0, 0.56, 40.0);
            let r = b.done();
            vec![
                Region { vi: 0, ..Region::new(l, [14.0, 41.0, 29.0, 73.0], 1.6) },
                Region { vi: 2, ..Region::new(r, [71.0, 41.0, 86.0, 73.0], 1.6) },
                Region { vi: 1, seams: vec![seg((24.0, 50.0), (76.0, 50.0))], ..Region::new(rr(31.0, 40.0, 38.0, 35.0, 11.0), [31.0, 40.0, 69.0, 75.0], 2.4) },
            ]
        }
        Dev::Speaker => {
            let mut p = rr(24.0, 6.0, 52.0, 88.0, 13.0);
            p.extend(circ(50.0, 59.0, 20.0));
            p.extend(circ(50.0, 24.0, 7.5));
            vec![Region { evenodd: true, ..Region::new(p, [24.0, 6.0, 76.0, 94.0], 2.8) }]
        }
        Dev::Mouse => vec![Region {
            clip: Some(rr(0.0, 41.0, 100.0, 60.0, 0.0)),
            seams: vec![seg((0.0, 41.0), (100.0, 41.0))],
            ..Region::new(mouse(), [21.0, 41.0, 79.0, 93.0], 2.8)
        }],
        Dev::Keyboard => vec![Region { right: true, keys: true, ..Region::new(rr(2.0, 38.0, 96.0, 30.0, 6.0), [6.0, 42.0, 94.0, 64.0], 4.0) }],
        Dev::Gamepad => vec![Region { evenodd: true, ..Region::new(pad(true), [4.0, 30.0, 96.0, 86.0], 2.2) }],
        Dev::Pen => {
            let mut b = Pb::new();
            b.tf(PEN_XF.0, PEN_XF.1, PEN_XF.2, 1.0, 1.0).rr(-41.0, -8.0, 71.0, 16.0, 0.0);
            vec![Region {
                right: true,
                local: Some(PEN_XF),
                clip: Some(b.done()),
                seams: vec![pen_pts(&[(30.0, -9.0), (30.0, 9.0)])],
                ..Region::new(pen_body(), [-40.0, -6.5, 30.0, 6.5], 2.0)
            }]
        }
    }
}

// ------------------------------------------------------------------ coverage

/// Anti-aliased coverage of a region at one scale, in pixels relative to the unit origin.
struct Mask {
    l: i32,
    t: i32,
    w: i32,
    h: i32,
    cov: Vec<u8>,
}

impl Mask {
    #[inline]
    fn at(&self, x: i32, y: i32) -> u8 {
        let (x, y) = (x - self.l, y - self.t);
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return 0;
        }
        self.cov[(y * self.w + x) as usize]
    }
}

/// Pixel coverage (0..1) of closed polygons already in pixel units, over the box l,t,w,h.
/// Four sub-rows per pixel row, exact horizontal coverage per span.
fn raster(polys: &[Vec<P>], evenodd: bool, l: i32, t: i32, w: i32, h: i32) -> Vec<f32> {
    let mut acc = vec![0.0f32; (w * h).max(0) as usize];
    let mut xs: Vec<(f32, i32)> = Vec::new();
    for y in 0..h {
        let row = &mut acc[(y * w) as usize..((y + 1) * w) as usize];
        for s in 0..4 {
            let sy = (t + y) as f32 + (s as f32 + 0.5) / 4.0;
            xs.clear();
            for p in polys {
                let n = p.len();
                for i in 0..n {
                    let (a, b) = (p[i], p[(i + 1) % n]);
                    if (a.1 <= sy) != (b.1 <= sy) {
                        let x = a.0 + (sy - a.1) * (b.0 - a.0) / (b.1 - a.1);
                        xs.push((x, if b.1 > a.1 { 1 } else { -1 }));
                    }
                }
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut wind = 0;
            for i in 0..xs.len() {
                let before = if evenodd { wind & 1 != 0 } else { wind != 0 };
                wind += if evenodd { 1 } else { xs[i].1 };
                let after = if evenodd { wind & 1 != 0 } else { wind != 0 };
                if !before && after {
                    // Span starts here; find where it ends.
                    let x0 = xs[i].0;
                    let mut wv = wind;
                    let mut x1 = x0;
                    for &(x, d) in &xs[i + 1..] {
                        wv += if evenodd { 1 } else { d };
                        let inside = if evenodd { wv & 1 != 0 } else { wv != 0 };
                        if !inside {
                            x1 = x;
                            break;
                        }
                    }
                    add_span(row, x0 - l as f32, x1 - l as f32, 0.25);
                }
            }
        }
    }
    acc
}

fn add_span(row: &mut [f32], a: f32, b: f32, wt: f32) {
    let n = row.len() as f32;
    let (a, b) = (a.max(0.0), b.min(n));
    if b <= a {
        return;
    }
    let (ia, ib) = (a.floor() as usize, b.floor() as usize);
    if ia == ib {
        row[ia] += (b - a) * wt;
        return;
    }
    row[ia] += (ia as f32 + 1.0 - a) * wt;
    let end = ib.min(row.len());
    for v in &mut row[ia + 1..end] {
        *v += wt;
    }
    if ib < row.len() {
        row[ib] += (b - ib as f32) * wt;
    }
}

fn scaled(polys: &[Vec<P>], k: f32) -> Vec<Vec<P>> {
    polys.iter().map(|p| p.iter().map(|&(x, y)| (x * k, y * k)).collect()).collect()
}

fn build_mask(r: &Region, k: f32) -> Mask {
    let polys = scaled(&r.polys, k);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &polys {
        for &(x, y) in p {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    let (l, t) = (x0.floor() as i32 - 1, y0.floor() as i32 - 1);
    let (w, h) = (x1.ceil() as i32 + 2 - l, y1.ceil() as i32 + 2 - t);
    let mut cov = raster(&polys, r.evenodd, l, t, w, h);
    if let Some(c) = &r.clip {
        let cc = raster(&scaled(c, k), false, l, t, w, h);
        for (a, b) in cov.iter_mut().zip(cc) {
            *a *= b.min(1.0);
        }
    }
    // Inset: keep pixels farther than m from every edge and seam.
    let mp = r.m * k;
    let mut dist = vec![f32::MAX; cov.len()];
    let seams = scaled(&r.seams, k);
    let mut edges: Vec<(P, P)> = Vec::new();
    for p in &polys {
        for i in 0..p.len() {
            edges.push((p[i], p[(i + 1) % p.len()]));
        }
    }
    for p in &seams {
        for i in 1..p.len() {
            edges.push((p[i - 1], p[i]));
        }
    }
    let reach = mp + 1.0;
    for (a, b) in edges {
        let sx0 = (((a.0.min(b.0) - reach).floor() as i32) - l).max(0);
        let sx1 = (((a.0.max(b.0) + reach).ceil() as i32) - l + 1).min(w);
        let sy0 = (((a.1.min(b.1) - reach).floor() as i32) - t).max(0);
        let sy1 = (((a.1.max(b.1) + reach).ceil() as i32) - t + 1).min(h);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        for y in sy0..sy1 {
            let py = (y + t) as f32 + 0.5;
            for x in sx0..sx1 {
                let px = (x + l) as f32 + 0.5;
                let u = (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0);
                let (qx, qy) = (a.0 + dx * u - px, a.1 + dy * u - py);
                let d = (qx * qx + qy * qy).sqrt();
                let i = (y * w + x) as usize;
                if d < dist[i] {
                    dist[i] = d;
                }
            }
        }
    }
    let cov = cov.iter().zip(&dist).map(|(c, d)| (c.min(1.0) * (d - mp + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
    Mask { l, t, w, h, cov }
}

thread_local! {
    static REGIONS: RefCell<HashMap<Dev, Rc<Vec<Region>>>> = RefCell::new(HashMap::new());
    static MASKS: RefCell<HashMap<(Dev, usize, u32), Rc<Mask>>> = RefCell::new(HashMap::new());
}

fn regions_of(d: Dev) -> Rc<Vec<Region>> {
    REGIONS.with(|m| m.borrow_mut().entry(d).or_insert_with(|| Rc::new(regions(d))).clone())
}

fn mask_of(d: Dev, i: usize, r: &Region, k: f32) -> Rc<Mask> {
    // Sizes snap to 1/16 px per unit so a resize settles on a few cached masks.
    let q = (k * 16.0).round().max(1.0) as u32;
    MASKS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 96 {
            m.clear();
        }
        m.entry((d, i, q)).or_insert_with(|| Rc::new(build_mask(r, q as f32 / 16.0))).clone()
    })
}

// ------------------------------------------------------------------ drawing

/// Colours of one draw, from the look.
struct Ink {
    fg: Rgba,
    panel: Rgba,
    track: Rgba,
    fill: Rgba,
    warn: Rgba,
    crit: Rgba,
    on: Rgba,
    dots: bool,
}

/// Device draw state: pixel origin of unit (0, 0), pixels per unit, time.
struct Pen<'c> {
    cv: &'c mut Canvas,
    ox: i32,
    oy: i32,
    k: f32,
    t: f32,
    th: f32,
    ink: Ink,
}

fn blink(t: f32) -> f32 {
    0.3 + 0.7 * (0.5 + 0.5 * (t * 5.5).sin())
}

fn alpha(c: Rgba, a: f32) -> Rgba {
    c.with_a((c.3 as f32 * a.clamp(0.0, 1.0)).round() as u8)
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> P {
        (self.ox as f32 + x * self.k, self.oy as f32 + y * self.k)
    }
    fn stroke(&mut self, pts: &[P], c: Rgba, th: f32) {
        let v: Vec<P> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.cv.stroke_poly(&v, th, |_, _| c);
    }
    /// Outline every subpath (closed).
    fn outline(&mut self, polys: &[Vec<P>], a: f32) {
        let c = alpha(self.ink.fg, a * 0.85);
        let th = self.th;
        for p in polys {
            let mut q = p.clone();
            q.push(p[0]);
            self.stroke(&q, c, th);
        }
    }
    fn line(&mut self, pts: &[P], a: f32) {
        let c = alpha(self.ink.fg, a * 0.85);
        let th = self.th;
        self.stroke(pts, c, th);
    }
    fn disc(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        let (px, py) = self.p(x, y);
        self.cv.fill_disc(px, py, r * self.k, c);
    }
    /// Fill polygons (unit coordinates) with `c`, anti-aliased.
    fn fill(&mut self, polys: &[Vec<P>], evenodd: bool, c: Rgba) {
        let px: Vec<Vec<P>> = polys.iter().map(|p| p.iter().map(|&(x, y)| self.p(x, y)).collect()).collect();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in &px {
            for &(x, y) in p {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        if x0 > x1 {
            return;
        }
        let (l, t) = (x0.floor() as i32, y0.floor() as i32);
        let (w, h) = (x1.ceil() as i32 + 1 - l, y1.ceil() as i32 + 1 - t);
        let cov = raster(&px, evenodd, l, t, w, h);
        self.cv.shade(Rect { l, t, r: l + w, b: t + h }, |x, y| Some((c, cov[((y - t) * w + (x - l)) as usize])));
    }

    /// One region: track, then the liquid (or the lit keys), cut to the cached mask.
    fn region(&mut self, d: Dev, i: usize, r: &Region, lv: f32, st: St) {
        let mask = mask_of(d, i, r, self.k);
        let k = mask_k(self.k);
        let (ox, oy) = (self.ox, self.oy);
        let rect = Rect { l: ox + mask.l, t: oy + mask.t, r: ox + mask.l + mask.w, b: oy + mask.t + mask.h };
        let [x0, y0, x1, y1] = r.bb;
        let dots = self.ink.dots;
        // Pixel centre -> the region's local units.
        let local = r.local;
        let to_local = move |px: i32, py: i32| -> P {
            let (ux, uy) = (((px - ox) as f32 + 0.5) / k, ((py - oy) as f32 + 0.5) / k);
            match local {
                Some((tx, ty, rot)) => {
                    let (dx, dy) = (ux - tx, uy - ty);
                    let (c, s) = (rot.cos(), rot.sin());
                    (c * dx + s * dy, -s * dx + c * dy)
                }
                None => (ux, uy),
            }
        };
        // Lime's dot grid: panel-coloured lines every 3.2 units.
        let on_grid = move |u: P| dots && ((u.1 - (y0 - 10.0)).rem_euclid(3.2) < 0.8 || (u.0 - (x0 - 10.0)).rem_euclid(3.2) < 0.8);
        let track = if dots { alpha(self.ink.fg.mix(self.ink.panel, 0.55), 0.38) } else { self.ink.track };
        let col = if st == St::Low || lv < 0.15 {
            self.ink.crit
        } else if lv < 0.3 {
            self.ink.warn
        } else {
            self.ink.fill
        };
        if r.keys && dots {
            self.keys(r, lv, col, st, track);
            return;
        }
        self.cv.shade(rect, |x, y| {
            let m = mask.at(x - ox, y - oy);
            if m == 0 || on_grid(to_local(x, y)) {
                return None;
            }
            Some((track, m as f32 / 255.0))
        });
        if lv <= 0.0 {
            return;
        }
        let span = if r.right { x1 - x0 } else { y1 - y0 };
        let amp = match st {
            St::Low => 2.6,
            St::Charging => 1.7,
            St::Full => 0.35,
            St::Normal => 0.9,
        } * (span / 40.0 + 0.4).min(1.0);
        let sp = match st {
            St::Low => 5.0,
            St::Charging => 3.0,
            _ => 1.8,
        };
        // At rest the surface keeps its shape but stands still.
        let ph = if st.moves() { self.t * sp } else { 0.0 };
        let right = r.right;
        let layer = |cv: &mut Canvas, ph: f32, a: f32, al: f32| {
            let c = alpha(col, al);
            cv.shade(rect, |x, y| {
                let m = mask.at(x - ox, y - oy);
                if m == 0 {
                    return None;
                }
                let u = to_local(x, y);
                if on_grid(u) {
                    return None;
                }
                let f = if right {
                    let xl = x0 + lv * span + a * (u.1 * 0.18 + ph).sin();
                    (xl - u.0) * k + 0.5
                } else {
                    let yl = y1 - lv * span + a * (u.0 * 0.16 + ph).sin();
                    (u.1 - yl) * k + 0.5
                };
                let f = f.clamp(0.0, 1.0);
                (f > 0.0).then_some((c, f * m as f32 / 255.0))
            });
        };
        let (back, front) = if st == St::Low { (blink(self.t) * 0.5, 0.55 + 0.45 * blink(self.t)) } else { (0.45, 1.0) };
        layer(self.cv, ph + 1.9, amp * 1.3, back);
        layer(self.cv, ph, amp, front);
        if st == St::Charging && r.local.is_none() {
            // Bubbles rise through the liquid.
            for i in 0..7 {
                let tt = (self.t * 0.45 + i as f32 / 7.0).fract();
                let rad = 0.9 + (i % 3) as f32 * 0.45;
                let a = 0.65 * (tt * PI).sin();
                let (bx, by) = if right {
                    (x0 + tt * lv * span, y0 + ((i * 41) % 97) as f32 / 97.0 * (y1 - y0))
                } else {
                    (x0 + ((i * 37) % 97) as f32 / 97.0 * (x1 - x0), y1 - tt * lv * span)
                };
                let (px, py) = self.p(bx, by);
                if mask.at(px as i32 - ox, py as i32 - oy) > 200 {
                    let c = alpha(self.ink.panel, a);
                    self.cv.fill_disc(px, py, rad * k, c);
                }
            }
        }
        if st == St::Full {
            // One glint every few seconds.
            let tt = (self.t % 3.4) / 1.8;
            if tt < 1.0 {
                let c = alpha(Rgba(255, 255, 255, 255), 0.55 * (tt * PI).sin());
                let g = if right { [x1 - 3.4, y0 + tt * (y1 - y0) - 5.0, 2.2, 10.0] } else { [x0 + tt * (x1 - x0) - 5.0, y0 + 1.0, 10.0, 2.2] };
                let (gl, gt) = self.p(g[0], g[1]);
                let (gr, gb) = self.p(g[0] + g[2], g[1] + g[3]);
                self.cv.shade(Rect { l: gl.floor() as i32, t: gt.floor() as i32, r: gr.ceil() as i32, b: gb.ceil() as i32 }, |x, y| {
                    let m = mask.at(x - ox, y - oy);
                    (m > 0).then_some((c, m as f32 / 255.0))
                });
            }
        }
    }

    /// Lime keyboard: every key one LED cell, lit left to right; charging pulses the next column.
    fn keys(&mut self, r: &Region, lv: f32, col: Rgba, st: St, off: Rgba) {
        let [x0, _, x1, _] = r.bb;
        let lx = x0 + lv * (x1 - x0);
        let keys = kbd_keys();
        let mut next: Option<f32> = None;
        for q in &keys {
            let cx = q[0] + q[2] / 2.0;
            if cx > lx && next.is_none_or(|n| cx < n) {
                next = Some(cx);
            }
        }
        let lit = if st == St::Low { alpha(col, 0.4 + 0.6 * blink(self.t)) } else { col };
        let pulse = alpha(col, 0.25 + 0.6 * (0.5 + 0.5 * (self.t * 4.0).sin()));
        for q in &keys {
            let cx = q[0] + q[2] / 2.0;
            let (a, b) = (self.p(q[0], q[1]), self.p(q[0] + q[2], q[1] + q[3]));
            let rc = Rect { l: a.0.round() as i32, t: a.1.round() as i32, r: b.0.round() as i32, b: b.1.round() as i32 };
            let c = if cx <= lx { lit } else { off };
            self.cv.fill_round(rc, 0.6 * self.k, c);
            if st == St::Charging && next.is_some_and(|n| (cx - n).abs() < 4.0) {
                self.cv.fill_round(rc, 0.6 * self.k, pulse);
            }
        }
    }

    /// Cable into a port at (x, y) going out along (dx, dy); charge runs in from the cut end.
    fn cable(&mut self, x: f32, y: f32, dx: f32, dy: f32, len: f32) {
        let (ex, ey) = (x + dx * len, y + dy * len);
        let (px, py) = (-dy, dx);
        let c = alpha(self.ink.fg, 0.85);
        let th = 2.2 * self.th / 1.7;
        self.stroke(&[(x + dx * 4.0, y + dy * 4.0), (ex, ey)], c, th);
        let plug = vec![vec![
            (x + px * 3.2, y + py * 3.2),
            (x + px * 3.2 + dx * 4.5, y + py * 3.2 + dy * 4.5),
            (x - px * 3.2 + dx * 4.5, y - py * 3.2 + dy * 4.5),
            (x - px * 3.2, y - py * 3.2),
        ]];
        self.fill(&plug, false, self.ink.fg);
        for i in 0..3 {
            let t = (self.t * 1.3 + i as f32 / 3.0).fract();
            let d = len + 1.5 - (len - 3.0) * t;
            if d > 4.5 && d < len {
                let f = self.ink.fill;
                self.disc(x + dx * d + px * 2.6, y + dy * d + py * 2.6, 1.25, f);
            }
        }
    }

    /// A charging bolt in a box 12 x 20 units at (0, 0).
    fn bolt(&mut self, c: Rgba) {
        let p: Vec<P> = [(7.0, 0.0), (0.0, 12.0), (5.5, 12.0), (4.0, 20.0), (12.0, 8.0), (6.5, 8.0)].to_vec();
        self.fill(&[p], false, c);
    }

    /// Dots carried along a curve (case into the buds).
    fn flow(&mut self, p: [f32; 8]) {
        for i in 0..3 {
            let t = (self.t * 0.9 + i as f32 / 3.0).fract();
            let u = 1.0 - t;
            let x = u * u * u * p[0] + 3.0 * u * u * t * p[2] + 3.0 * u * t * t * p[4] + t * t * t * p[6];
            let y = u * u * u * p[1] + 3.0 * u * u * t * p[3] + 3.0 * u * t * t * p[5] + t * t * t * p[7];
            let c = alpha(self.ink.fill, (t * PI).sin() * 0.95);
            self.disc(x, y, 1.2, c);
        }
    }

    fn arc_pts(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<P> {
        let n = (((a1 - a0).abs() / 0.1).ceil() as usize).max(2);
        (0..=n).map(|i| a0 + (a1 - a0) * i as f32 / n as f32).map(|a| (cx + r * a.cos(), cy + r * a.sin())).collect()
    }

    /// The parts that are not fills: outlines, seams, ports, lights, charge.
    fn deco(&mut self, d: Dev, sts: [St; 3]) {
        // Earbuds: what is not a fill (the case's light, the cable) belongs to the case.
        let st = if d.three() { sts[1] } else { sts[0] };
        let chg = st == St::Charging;
        let fed = [sts[0] == St::Charging, sts[2] == St::Charging];
        match d {
            Dev::Battery => {
                self.outline(&rr(7.0, 29.0, 80.0, 42.0, 7.0), 1.0);
                let fg = self.ink.fg;
                self.fill(&rr(89.0, 42.0, 5.0, 16.0, 2.0), false, fg);
                match st {
                    St::Charging => {
                        let s = 1.25 * (1.0 + 0.08 * (self.t * 6.0).sin());
                        let bolt: Vec<P> = [(1.0, -10.0), (-6.0, 2.0), (-0.5, 2.0), (-2.0, 10.0), (6.0, -2.0), (0.5, -2.0)].iter().map(|&(x, y)| (47.0 + x * s, 50.0 + y * s)).collect();
                        let panel = self.ink.panel;
                        self.fill(std::slice::from_ref(&bolt), false, panel);
                        let mut q = bolt.clone();
                        q.push(bolt[0]);
                        let c = alpha(self.ink.fg, 0.9);
                        self.stroke(&q, c, (1.3 * self.th / 1.7).max(1.0));
                        self.cable(94.0, 50.0, 1.0, 0.0, 6.0);
                    }
                    St::Full => {
                        let on = alpha(self.ink.on, 0.9);
                        self.stroke(&[(39.0, 50.0), (45.0, 56.0), (57.0, 43.0)], on, 2.6 * self.th / 1.7);
                    }
                    St::Low => {
                        let c = alpha(self.ink.crit, blink(self.t));
                        self.fill(&rr(45.5, 37.0, 5.0, 16.0, 2.5), false, c);
                        self.disc(48.0, 60.0, 2.8, c);
                    }
                    St::Normal => {}
                }
            }
            Dev::Headphones => {
                self.line(&Self::arc_pts(50.0, 57.0, 38.0, PI * 1.05, PI * 1.95), 1.0);
                self.line(&Self::arc_pts(50.0, 57.0, 33.0, PI * 1.08, PI * 1.92), 0.4);
                let mut cups = rr(10.0, 50.0, 22.0, 38.0, 9.0);
                cups.extend(rr(68.0, 50.0, 22.0, 38.0, 9.0));
                self.outline(&cups, 1.0);
                self.line(&[(14.5, 50.0), (14.5, 44.0)], 1.0);
                self.line(&[(85.5, 50.0), (85.5, 44.0)], 1.0);
                if chg {
                    self.cable(82.0, 88.0, 0.0, 1.0, 9.0);
                }
            }
            Dev::Earbuds => {
                let mut b = Pb::new();
                bud(&mut b, 11.0, 58.0, 1.0);
                bud(&mut b, 89.0, 58.0, -1.0);
                let buds = b.done();
                self.outline(&buds, 1.0);
                self.outline(&rr(28.0, 42.0, 44.0, 32.0, 14.0), 1.0);
                self.line(&[(29.0, 53.0), (71.0, 53.0)], 0.5);
                if chg {
                    self.cable(50.0, 74.0, 0.0, 1.0, 6.0);
                }
                // The case charges the bud that says so.
                if fed[0] {
                    self.flow([29.0, 61.0, 27.0, 61.5, 25.5, 62.0, 23.5, 62.5]);
                }
                if fed[1] {
                    self.flow([71.0, 61.0, 73.0, 61.5, 74.5, 62.0, 76.5, 62.5]);
                }
            }
            Dev::Pods => {
                let mut b = Pb::new();
                pod(&mut b, 23.0, 1.0, 0.56, 40.0);
                pod(&mut b, 77.0, -1.0, 0.56, 40.0);
                let pods = b.done();
                self.outline(&pods, 1.0);
                let dot = alpha(self.ink.fg, 0.8);
                self.disc(23.0 - 3.0 * 0.56, 40.0 + 11.0 * 0.56, 1.25, dot);
                self.disc(77.0 + 3.0 * 0.56, 40.0 + 11.0 * 0.56, 1.25, dot);
                self.outline(&rr(31.0, 40.0, 38.0, 35.0, 11.0), 1.0);
                self.line(&[(32.0, 50.0), (68.0, 50.0)], 0.5);
                let panel = self.ink.panel;
                self.disc(50.0, 62.0, 2.4, panel);
                let led = if st == St::Low { self.ink.warn } else { self.ink.fill };
                let a = if chg { 0.4 + 0.6 * (0.5 + 0.5 * (self.t * 3.0).sin()) } else { 1.0 };
                self.disc(50.0, 62.0, 1.5, alpha(led, a));
                if chg {
                    self.cable(50.0, 75.0, 0.0, 1.0, 3.0);
                }
                if fed[0] {
                    self.flow([32.0, 60.0, 30.0, 60.0, 29.0, 62.0, 27.0, 64.0]);
                }
                if fed[1] {
                    self.flow([68.0, 60.0, 70.0, 60.0, 71.0, 62.0, 73.0, 64.0]);
                }
            }
            Dev::Speaker => {
                let mut o = rr(24.0, 6.0, 52.0, 88.0, 13.0);
                o.extend(circ(50.0, 59.0, 20.0));
                o.extend(circ(50.0, 24.0, 7.5));
                self.outline(&o, 1.0);
                let tr = self.ink.track;
                self.disc(50.0, 59.0, 15.0, tr);
                self.outline(&circ(50.0, 59.0, 15.0), 0.5);
                let f = alpha(self.ink.fill, 0.45);
                self.disc(50.0, 59.0, 6.0, f);
                let dot = alpha(self.ink.fg, 0.75);
                self.disc(50.0, 24.0, 3.2, dot);
                if chg {
                    self.cable(50.0, 94.0, 0.0, 1.0, 5.0);
                }
            }
            Dev::Mouse => {
                self.outline(&mouse(), 1.0);
                self.line(&[(50.0, 8.0), (50.0, 41.0)], 1.0);
                self.line(&[(22.0, 41.0), (78.0, 41.0)], 1.0);
                self.outline(&rr(46.8, 15.0, 6.4, 13.0, 3.2), 1.05);
                if chg {
                    self.cable(50.0, 8.0, 0.0, -1.0, 8.0);
                }
            }
            Dev::Keyboard => {
                // Key gaps in the panel colour over the fill.
                let kw = 86.0 / 14.0;
                let g = 1.4;
                let panel = self.ink.panel;
                let (ox, oy, k) = (self.ox as f32, self.oy as f32, self.k);
                let cv = &mut *self.cv;
                let mut gap = |x: f32, y: f32, w: f32, h: f32| {
                    let (a, b) = ((ox + x * k, oy + y * k), (ox + (x + w) * k, oy + (y + h) * k));
                    cv.fill_rect(Rect { l: a.0.round() as i32, t: a.1.round() as i32, r: (b.0.round() as i32).max(a.0.round() as i32 + 1), b: (b.1.round() as i32).max(a.1.round() as i32 + 1) }, panel);
                };
                for y in [47.5, 53.0, 58.5] {
                    gap(7.0, y - g / 2.0, 86.0, g);
                }
                for (a, b, o) in [(42.0, 47.5, 0.0), (47.5, 53.0, kw * 0.5), (53.0, 58.5, kw * 0.75)] {
                    let mut x = 7.0 + o + kw;
                    while x < 93.0 {
                        gap(x - g / 2.0, a, g, b - a);
                        x += kw;
                    }
                }
                for x in [7.0 + kw, 7.0 + kw * 2.0, 7.0 + kw * 3.0, 7.0 + kw * 10.0, 7.0 + kw * 11.0, 7.0 + kw * 12.0, 7.0 + kw * 13.0] {
                    gap(x - g / 2.0, 58.5, g, 5.5);
                }
                self.outline(&rr(2.0, 38.0, 96.0, 30.0, 6.0), 1.0);
                if chg {
                    self.cable(90.0, 38.0, 0.0, -1.0, 9.0);
                }
            }
            Dev::Gamepad => {
                self.outline(&pad(true), 1.0);
                let dot = alpha(self.ink.fg, 0.75);
                self.disc(38.0, 58.0, 3.0, dot);
                self.disc(62.0, 58.0, 3.0, dot);
                let bar = if st == St::Low { alpha(self.ink.crit, blink(self.t)) } else { self.ink.fill };
                self.fill(&rr(44.0, 36.0, 12.0, 3.0, 1.5), false, bar);
                if chg {
                    self.cable(50.0, 30.0, 0.0, -1.0, 10.0);
                }
            }
            Dev::Pen => {
                self.outline(&pen_body(), 1.0);
                self.line(&pen_pts(&[(30.0, -6.5), (30.0, 6.5)]), 0.95);
                let mut b = Pb::new();
                b.tf(PEN_XF.0, PEN_XF.1, PEN_XF.2, 1.0, 1.0).rr(6.0, -9.0, 10.0, 2.5, 1.2);
                self.outline(&b.done(), 0.95);
                if chg {
                    self.line(&pen_pts(&[(-40.0, 13.0), (30.0, 13.0)]), 0.7);
                }
            }
        }
    }
}

/// A charging bolt `h` px tall with its top left at (x, y).
pub fn bolt(cv: &mut Canvas, x: f32, y: f32, h: f32, c: Rgba, tk: &Tokens) {
    let ink = Ink { fg: tk.fg, panel: tk.panel, track: tk.track, fill: tk.accent_fill, warn: tk.warn, crit: tk.crit, on: tk.on_accent, dots: false };
    Pen { cv, ox: x.round() as i32, oy: y.round() as i32, k: h / 20.0, t: 0.0, th: 1.0, ink }.bolt(c);
}

/// The state one part of `d` is drawn in at level `v` (0..100). A low device's parts go by their
/// own level: a full case is not red because the buds are low.
pub fn part_state(d: Dev, st: St, v: f32) -> St {
    if d.three() && st == St::Low && v > LOW {
        St::Normal
    } else {
        st
    }
}

/// The scale a cached mask was built at (sizes snap to 1/16 px per unit).
fn mask_k(k: f32) -> f32 {
    (k * 16.0).round().max(1.0) / 16.0
}

/// Draw `d` with unit (0, 0) at pixel (x, y), `k` pixels per unit. `vals` are 0..100: the
/// level, or left, case and right for earbuds. `t` is seconds (motion), `th` the outline
/// width in pixels.
#[allow(clippy::too_many_arguments)]
pub fn draw(cv: &mut Canvas, d: Dev, x: f32, y: f32, k: f32, vals: [f32; 3], st: St, t: f32, tk: &Tokens, th: f32) {
    let sts = if d.three() { vals.map(|v| part_state(d, st, v)) } else { [st; 3] };
    draw_parts(cv, d, x, y, k, vals, sts, t, tk, th);
}

/// `draw` with a state for each part (left, case, right).
#[allow(clippy::too_many_arguments)]
pub fn draw_parts(cv: &mut Canvas, d: Dev, x: f32, y: f32, k: f32, vals: [f32; 3], sts: [St; 3], t: f32, tk: &Tokens, th: f32) {
    if k <= 0.05 {
        return;
    }
    let k = mask_k(k);
    let ink = Ink { fg: tk.fg, panel: tk.panel, track: tk.track, fill: tk.accent_fill, warn: tk.warn, crit: tk.crit, on: tk.on_accent, dots: tk.bars.base() == Bars::Dots };
    let mut p = Pen { cv, ox: x.round() as i32, oy: y.round() as i32, k, t, th: th.max(1.0), ink };
    let regs = regions_of(d);
    for (i, r) in regs.iter().enumerate() {
        let v = if d.three() { vals[r.vi] } else { vals[0] };
        let st = if d.three() { sts[r.vi] } else { sts[0] };
        p.region(d, i, r, (v / 100.0).clamp(0.0, 1.0), st);
    }
    p.deco(d, sts);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(d: Dev, i: usize, k: f32) -> Rc<Mask> {
        let r = regions_of(d);
        mask_of(d, i, &r[i], k)
    }

    #[test]
    fn fill_keeps_clear_of_the_outline() {
        // Battery body 7..87 x 29..71, inset 3.4 units: at 2 px per unit the edge band is empty.
        let m = mask(Dev::Battery, 0, 2.0);
        let (cx, cy) = (47 * 2, 50 * 2);
        assert_eq!(m.at(cx, cy), 255, "middle is filled");
        assert_eq!(m.at(7 * 2 + 2, cy), 0, "just inside the outline stays clear");
        assert_eq!(m.at(3 * 2, cy), 0, "outside is empty");
        assert_eq!(m.at((7.0 * 2.0 + 3.4 * 2.0 + 2.0) as i32, cy), 255, "past the inset is filled");
    }

    #[test]
    fn speaker_holes_stay_empty() {
        let m = mask(Dev::Speaker, 0, 2.0);
        assert_eq!(m.at(50 * 2, 59 * 2), 0, "the cone is a hole");
        assert_eq!(m.at(50 * 2, 24 * 2), 0, "the tweeter is a hole");
        assert_eq!(m.at(30 * 2, 85 * 2), 255, "the body is filled");
    }

    #[test]
    fn mouse_fills_only_below_the_buttons() {
        let m = mask(Dev::Mouse, 0, 2.0);
        assert_eq!(m.at(35 * 2, 30 * 2), 0, "buttons are not filled");
        assert_eq!(m.at(35 * 2, 70 * 2), 255, "the palm is filled");
    }

    #[test]
    fn case_lid_is_a_seam() {
        let m = mask(Dev::Earbuds, 2, 2.0);
        assert_eq!(m.at(50 * 2, 53 * 2), 0, "the lid line stays clear");
        assert_eq!(m.at(50 * 2, 64 * 2), 255, "the case body is filled");
    }

    #[test]
    fn every_region_has_a_fill() {
        for d in [Dev::Battery, Dev::Headphones, Dev::Earbuds, Dev::Pods, Dev::Speaker, Dev::Mouse, Dev::Keyboard, Dev::Gamepad, Dev::Pen] {
            for i in 0..regions_of(d).len() {
                let m = mask(d, i, 1.5);
                assert!(m.cov.iter().any(|&c| c == 255), "{d:?} region {i} is empty");
            }
        }
    }

    #[test]
    fn keyboard_has_staggered_rows() {
        let k = kbd_keys();
        assert!(k.len() >= 40, "{} keys", k.len());
        let rows: std::collections::BTreeSet<i32> = k.iter().map(|q| q[1].round() as i32).collect();
        assert_eq!(rows.len(), 4);
    }

    /// Buds at 10 %, case at 100 %: the buds are red, the case is not, in every look.
    #[test]
    fn each_part_has_its_own_colour() {
        for look in crate::look::Look::ALL {
            for dark in [true, false] {
                let tk = crate::look::tokens_for(look, dark);
                for d in [Dev::Earbuds, Dev::Pods] {
                    // How many pixels of a part differ between two states.
                    let shot = |vals: [f32; 3], st: St| {
                        let mut cv = Canvas::new();
                        cv.resize(400, 400);
                        cv.clear(tk.panel);
                        draw(&mut cv, d, 0.0, 0.0, 4.0, vals, st, 0.4, &tk, 1.7);
                        cv.pixels().to_vec()
                    };
                    let (low, calm) = (shot([10.0, 100.0, 10.0], St::Low), shot([10.0, 100.0, 10.0], St::Normal));
                    let diff = |x0: usize, x1: usize| (0..400).flat_map(|y| (x0..x1).map(move |x| y * 400 + x)).filter(|&i| low[i] != calm[i]).count();
                    // The case is the middle of the drawing (units 31..69), the buds its sides.
                    assert_eq!(diff(31 * 4, 69 * 4), 0, "{look:?} {d:?}: the full case changed with the low buds");
                    assert!(diff(0, 31 * 4) > 0, "{look:?} {d:?}: the low bud is not marked");
                    // A low case beside full buds: the other way round.
                    let (low, calm) = (shot([90.0, 10.0, 90.0], St::Low), shot([90.0, 10.0, 90.0], St::Normal));
                    let side = (0..400).flat_map(|y| (0..28 * 4).map(move |x| y * 400 + x)).filter(|&i| low[i] != calm[i]).count();
                    assert_eq!(side, 0, "{look:?} {d:?}: a full bud changed with the low case");
                }
            }
        }
        assert_eq!(part_state(Dev::Earbuds, St::Low, 20.0), St::Low);
        assert_eq!(part_state(Dev::Earbuds, St::Low, 21.0), St::Normal);
        assert_eq!(part_state(Dev::Earbuds, St::Charging, 90.0), St::Charging);
        assert_eq!(part_state(Dev::Mouse, St::Low, 90.0), St::Low, "a device with one level is as it was");
    }

    /// Only the part that charges changes: left bud charging leaves the right bud and the case alone.
    #[test]
    fn each_part_charges_by_itself() {
        let tk = crate::look::tokens_for(crate::look::Look::Lime, true);
        for d in [Dev::Earbuds, Dev::Pods] {
            let shot = |sts: [St; 3]| {
                let mut cv = Canvas::new();
                cv.resize(400, 400);
                cv.clear(tk.panel);
                draw_parts(&mut cv, d, 0.0, 0.0, 4.0, [50.0, 60.0, 50.0], sts, 0.4, &tk, 1.7);
                cv.pixels().to_vec()
            };
            let (n, c) = (St::Normal, St::Charging);
            let calm = shot([n, n, n]);
            let diff = |v: &[u32], x0: usize, x1: usize| (0..400).flat_map(|y| (x0..x1).map(move |x| y * 400 + x)).filter(|&i| v[i] != calm[i]).count();
            let left = shot([c, n, n]);
            assert!(diff(&left, 0, 33 * 4) > 0 && diff(&left, 50 * 4, 400) == 0, "{d:?}: left bud");
            let right = shot([n, n, c]);
            assert!(diff(&right, 67 * 4, 400) > 0 && diff(&right, 0, 50 * 4) == 0, "{d:?}: right bud");
            let case = shot([n, c, n]);
            assert!(diff(&case, 33 * 4, 67 * 4) > 0 && diff(&case, 0, 22 * 4) == 0 && diff(&case, 78 * 4, 400) == 0, "{d:?}: case");
        }
    }

    #[test]
    fn only_activity_moves() {
        assert!(!St::Normal.moves());
        assert!(St::Charging.moves() && St::Low.moves() && St::Full.moves());
    }
}
