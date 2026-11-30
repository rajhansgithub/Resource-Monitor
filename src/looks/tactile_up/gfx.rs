//! Small drawing helpers of Tactile Hardware Upgraded: gradients, bevels, screws, fonts.

use crate::look::{hx, Tokens};
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use std::cell::RefCell;
use windows_sys::Win32::Graphics::Gdi::HFONT;

/// Epx to px.
pub fn s(v: f32, scale: f32) -> i32 {
    (v * scale).round() as i32
}

/// Epx to px, never under 1.
pub fn s1(v: f32, scale: f32) -> i32 {
    s(v, scale).max(1)
}

pub fn lighten(c: Rgba, k: f32) -> Rgba {
    c.mix(Rgba(255, 255, 255, c.3), k)
}

pub fn darken(c: Rgba, k: f32) -> Rgba {
    c.mix(Rgba(0, 0, 0, c.3), k)
}

pub fn inflate(r: Rect, d: i32) -> Rect {
    Rect { l: r.l - d, t: r.t - d, r: r.r + d, b: r.b + d }
}

/// Coverage 0..1 of the pixel centre (px, py) in the rounded rectangle `r`.
pub fn rr_cov(r: Rect, rad: f32, px: f32, py: f32) -> f32 {
    let cx = px.clamp(r.l as f32 + rad, r.r as f32 - rad);
    let cy = py.clamp(r.t as f32 + rad, r.b as f32 - rad);
    let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
    (rad - d + 0.5).clamp(0.0, 1.0)
}

fn clamp_rad(r: Rect, rad: f32) -> f32 {
    rad.min(r.w() as f32 / 2.0).min(r.h() as f32 / 2.0).max(0.0)
}

/// A rounded rectangle filled with a vertical gradient `top` -> `bot`.
pub fn grad_round(cv: &mut Canvas, r: Rect, rad: f32, top: Rgba, bot: Rgba) {
    if r.is_empty() {
        return;
    }
    let rad = clamp_rad(r, rad);
    let hh = r.h().max(1) as f32;
    cv.shade(r, |x, y| {
        let cov = rr_cov(r, rad, x as f32 + 0.5, y as f32 + 0.5);
        (cov > 0.0).then(|| (top.mix(bot, (y - r.t) as f32 / hh), cov))
    });
}

/// A shadow cast into the top of a recess: `ink` fades out over `depth` px, inside the rounded `r`.
pub fn inner_shadow(cv: &mut Canvas, r: Rect, rad: f32, depth: i32, ink: Rgba) {
    if r.is_empty() || depth < 1 {
        return;
    }
    let rad = clamp_rad(r, rad);
    let band = Rect { b: (r.t + depth).min(r.b), ..r };
    cv.shade(band, |x, y| {
        let cov = rr_cov(r, rad, x as f32 + 0.5, y as f32 + 0.5);
        let k = 1.0 - (y - r.t) as f32 / depth as f32;
        (cov > 0.0 && k > 0.0).then(|| (ink, cov * k * k))
    });
}

/// A vertical gradient of `ink` (alpha `a0` at the top, `a1` at the bottom) across `r`, rounded.
pub fn veil(cv: &mut Canvas, r: Rect, rad: f32, ink: Rgba, a0: f32, a1: f32) {
    if r.is_empty() {
        return;
    }
    let rad = clamp_rad(r, rad);
    let hh = r.h().max(1) as f32;
    cv.shade(r, |x, y| {
        let cov = rr_cov(r, rad, x as f32 + 0.5, y as f32 + 0.5);
        let k = a0 + (a1 - a0) * ((y - r.t) as f32 / hh);
        (cov > 0.0 && k > 0.0).then(|| (ink, cov * k))
    });
}

/// A glowing lamp: a soft halo, a body and a hot highlight.
pub fn lamp(cv: &mut Canvas, cx: f32, cy: f32, rad: f32, lit: Rgba, on: bool) {
    if on {
        for (k, a) in [(2.4f32, 26u8), (1.8, 40), (1.35, 70)] {
            cv.fill_disc(cx, cy, rad * k, lit.with_a(a));
        }
        cv.fill_disc(cx, cy, rad, lit);
        cv.fill_disc(cx - rad * 0.25, cy - rad * 0.3, rad * 0.5, lighten(lit, 0.7).with_a(230));
    } else {
        cv.fill_disc(cx, cy, rad, Rgba(0x3b, 0x1b, 0x10, 255));
        cv.fill_disc(cx, cy - rad * 0.2, rad * 0.7, Rgba(0, 0, 0, 90));
        cv.fill_disc(cx - rad * 0.3, cy - rad * 0.35, rad * 0.3, Rgba(255, 255, 255, 40));
    }
}

/// A slotted screw head. `ang` is the slot's angle in degrees.
pub fn screw(cv: &mut Canvas, cx: f32, cy: f32, rad: f32, ang: f32) {
    if rad < 1.2 {
        cv.fill_disc(cx, cy, rad.max(0.8), hx(0x8c8574));
        return;
    }
    cv.fill_disc(cx, cy + rad * 0.22, rad, Rgba(0, 0, 0, 80));
    cv.fill_disc(cx, cy, rad, hx(0x5b5b57));
    cv.fill_disc(cx - rad * 0.08, cy - rad * 0.08, rad * 0.88, hx(0xa8a8a0));
    cv.fill_disc(cx - rad * 0.28, cy - rad * 0.3, rad * 0.5, hx(0xe9e9e2));
    if rad >= 2.0 {
        let a = ang.to_radians();
        let (dx, dy) = (a.cos() * rad * 0.72, a.sin() * rad * 0.72);
        let th = (rad * 0.34).max(1.0);
        cv.stroke_poly(&[(cx - dx, cy - dy), (cx + dx, cy + dy)], th, |_, _| Rgba(0x3a, 0x3a, 0x37, 235));
    }
}

/// The four corner screws of a plate (slot angles differ, as on real hardware).
pub fn corner_screws(cv: &mut Canvas, r: Rect, inset: f32, rad: f32) {
    let (l, t, rr, b) = (r.l as f32 + inset, r.t as f32 + inset, r.r as f32 - inset, r.b as f32 - inset);
    screw(cv, l, t, rad, 35.0);
    screw(cv, rr, t, rad, -20.0);
    screw(cv, l, b, rad, 70.0);
    screw(cv, rr, b, rad, 12.0);
}

/// Brushed-steel gradient (the rack ears and shutter of the prototype), vertical hairlines.
pub fn brushed(cv: &mut Canvas, r: Rect, rad: f32) {
    if r.is_empty() {
        return;
    }
    let rad = clamp_rad(r, rad);
    let ww = r.w().max(1) as f32;
    cv.shade(r, |x, y| {
        let cov = rr_cov(r, rad, x as f32 + 0.5, y as f32 + 0.5);
        if cov <= 0.0 {
            return None;
        }
        let u = (x - r.l) as f32 / ww;
        // 8e8e89 -> d4d4cf at 45 % -> 8b8b86.
        let base = if u < 0.45 { hx(0x8e8e89).mix(hx(0xd4d4cf), u / 0.45) } else { hx(0xd4d4cf).mix(hx(0x8b8b86), (u - 0.45) / 0.55) };
        let hair = if (x + (y >> 5)) & 1 == 0 { 0.05 } else { -0.04 };
        let c = if hair > 0.0 { lighten(base, hair) } else { darken(base, -hair) };
        Some((c, cov))
    });
}

/// Diagonal hazard stripes (yellow / black) in `outer` minus `inner`.
pub fn hazard_frame(cv: &mut Canvas, outer: Rect, inner: Rect, rad: f32, period: i32) {
    if outer.is_empty() {
        return;
    }
    let rad = clamp_rad(outer, rad);
    let irad = (rad - 2.0).max(0.0);
    let p = period.max(2);
    cv.shade(outer, |x, y| {
        let o = rr_cov(outer, rad, x as f32 + 0.5, y as f32 + 0.5);
        if o <= 0.0 {
            return None;
        }
        let i = rr_cov(inner, irad, x as f32 + 0.5, y as f32 + 0.5);
        let cov = (o - i).clamp(0.0, 1.0);
        if cov <= 0.0 {
            return None;
        }
        let yellow = ((x + y).rem_euclid(2 * p)) < p;
        Some((if yellow { hx(0xe8b72c) } else { hx(0x1a1a18) }, cov))
    });
}

/// A dashed horizontal rule.
pub fn dashes(cv: &mut Canvas, x0: i32, x1: i32, y: i32, on: i32, off: i32, thick: i32, c: Rgba) {
    let mut x = x0;
    while x < x1 {
        cv.fill_rect(Rect { l: x, t: y, r: (x + on).min(x1), b: y + thick }, c);
        x += on + off;
    }
}

/// Distance between two colours (RGB, 0..441).
pub fn dist(a: Rgba, b: Rgba) -> f32 {
    let d = |p: u8, q: u8| (p as f32 - q as f32).powi(2);
    (d(a.0, b.0) + d(a.1, b.1) + d(a.2, b.2)).sqrt()
}

/// Top and bottom colour of a keycap / lever in `tk`.
pub fn cap_colors(tk: &Tokens) -> (Rgba, Rgba) {
    if tk.dark {
        (tk.raised2, tk.panel)
    } else {
        (lighten(tk.panel, 0.45), tk.raised2)
    }
}

/// The key's body edge (the foot it stands on).
pub fn foot_color(tk: &Tokens) -> Rgba {
    if tk.dark {
        darken(tk.border2, 0.1)
    } else {
        tk.border2
    }
}

/// The thermal paper of a receipt, its ink and its second ink (both readable on it in either mode).
pub fn paper_cols(tk: &Tokens) -> (Rgba, Rgba, Rgba) {
    let paper = if tk.dark { hx(0xe8dfc3) } else { hx(0xf8f3e4) };
    let ink = tk.on(paper);
    (paper, ink, ink.mix(paper, 0.22))
}

// ---- fonts the painters need beyond `popup::Fonts`, cached by size.

thread_local! {
    static FONTS: RefCell<Vec<((i32, i32, &'static str), usize)>> = const { RefCell::new(Vec::new()) };
}

/// A grayscale-AA font of `px` device pixels (kept for the life of the process: a handful of sizes).
pub fn font(px: i32, weight: i32, face: &'static str) -> HFONT {
    let key = (px.max(6), weight, face);
    FONTS.with(|f| {
        let mut f = f.borrow_mut();
        if let Some((_, h)) = f.iter().find(|(k, _)| *k == key) {
            return *h as HFONT;
        }
        let h = crate::render::create_font(key.0, key.1, face, true);
        f.push((key, h as usize));
        h
    })
}

/// The pixel LCD face at `px` (only for numerals of 28 px and more).
pub fn lcd_font(px: i32) -> HFONT {
    font(px, 400, crate::fonts::LCD)
}
