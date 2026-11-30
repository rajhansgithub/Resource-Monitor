//! Drawing pieces shared by the Signal HUD painters: hatch fills, bracket corners, crosshairs,
//! ruler ticks and a small font cache. Square, 1 px lines, one signal colour.

use crate::look::Tokens;
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use windows_sys::Win32::Graphics::Gdi::HFONT;

/// The look's own tokens in the app's current mode. The instruments use these, not the current look's:
/// the Appearance card of this look draws them while another look is the current one.
pub fn tk() -> Tokens {
    super::tokens(crate::look::live().dark)
}

/// Scaled pixels, never below 1 for a positive value.
pub fn px(v: f32, scale: f32) -> i32 {
    ((v * scale).round() as i32).max(if v > 0.0 { 1 } else { 0 })
}

/// A font the HUD painters ask for by size: kept for the life of the process (a few handles).
pub fn font(px: i32, weight: i32, face: &'static str) -> HFONT {
    use std::cell::RefCell;
    thread_local! {
        static CACHE: RefCell<Vec<((i32, i32, &'static str), usize)>> = const { RefCell::new(Vec::new()) };
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(e) = c.iter().find(|e| e.0 == (px, weight, face)) {
            return e.1 as HFONT;
        }
        let f = crate::render::create_font(px, weight, face, true);
        c.push(((px, weight, face), f as usize));
        f
    })
}

/// The condensed display face of the look (numbers and headlines) at `px`.
pub fn display(px: i32, weight: i32) -> HFONT {
    font(px, weight, crate::look::faces_for(crate::look::Look::Hud).num)
}

/// The mono face of the look at `px`.
pub fn mono(px: i32, weight: i32) -> HFONT {
    font(px, weight, crate::look::faces_for(crate::look::Look::Hud).mono)
}

/// `c` with its alpha scaled by `k` (0..1).
pub fn fade(c: Rgba, k: f32) -> Rgba {
    c.with_a((c.3 as f32 * k.clamp(0.0, 1.0)).round() as u8)
}

/// The hatch of the prototype: 1 px diagonal lines (135 degrees, every 4 css px along the gradient,
/// about 5 px across a row), inside `r`. Used for empty tracks, history areas and "locked" things.
pub fn hatch(cv: &mut Canvas, r: Rect, c: Rgba, pitch: i32) {
    if r.is_empty() {
        return;
    }
    let p = pitch.max(3);
    cv.shade(r, |x, y| ((x + y).rem_euclid(p) == 0).then_some((c, 1.0)));
}

/// Hatch under a curve: only the pixels of column `x` from `top[x]` down to `r.b`.
pub fn hatch_cols(cv: &mut Canvas, r: Rect, tops: &[i32], c: Rgba, pitch: i32) {
    let p = pitch.max(3);
    cv.shade(r, |x, y| {
        let i = (x - r.l) as usize;
        match tops.get(i) {
            Some(&t) if y >= t && (x + y).rem_euclid(p) == 0 => Some((c, 1.0)),
            _ => None,
        }
    });
}

/// A 1 px (or `th` px) outline of `r`, square.
pub fn frame(cv: &mut Canvas, r: Rect, th: i32, c: Rgba) {
    if r.is_empty() {
        return;
    }
    let th = th.max(1).min(r.w() / 2).min(r.h() / 2).max(1);
    cv.fill_rect(Rect { b: r.t + th, ..r }, c);
    cv.fill_rect(Rect { t: r.b - th, ..r }, c);
    cv.fill_rect(Rect { t: r.t + th, b: r.b - th, r: r.l + th, ..r }, c);
    cv.fill_rect(Rect { t: r.t + th, b: r.b - th, l: r.r - th, ..r }, c);
}

/// Reticle brackets: an L of `arm` px and `th` px thick in each corner of `r`.
pub fn brackets(cv: &mut Canvas, r: Rect, arm: i32, th: i32, c: Rgba) {
    if r.is_empty() {
        return;
    }
    let arm = arm.min(r.w() / 2).min(r.h() / 2).max(th);
    let (l, t, rr, b) = (r.l, r.t, r.r, r.b);
    // Top left, top right, bottom left, bottom right: a horizontal and a vertical arm each.
    for (x, y, dx, dy) in [(l, t, 1, 1), (rr, t, -1, 1), (l, b, 1, -1), (rr, b, -1, -1)] {
        let hx = if dx > 0 { (x, x + arm) } else { (x - arm, x) };
        let hy = if dy > 0 { (y, y + th) } else { (y - th, y) };
        cv.fill_rect(Rect { l: hx.0, t: hy.0, r: hx.1, b: hy.1 }, c);
        let vx = if dx > 0 { (x, x + th) } else { (x - th, x) };
        let vy = if dy > 0 { (y, y + arm) } else { (y - arm, y) };
        cv.fill_rect(Rect { l: vx.0, t: vy.0, r: vx.1, b: vy.1 }, c);
    }
}

/// A "+" registration mark centred on (cx, cy).
pub fn plus(cv: &mut Canvas, cx: i32, cy: i32, arm: i32, th: i32, c: Rgba) {
    let h = th / 2;
    cv.fill_rect(Rect { l: cx - arm, t: cy - h, r: cx + arm + 1, b: cy - h + th }, c);
    cv.fill_rect(Rect { l: cx - h, t: cy - arm, r: cx - h + th, b: cy + arm + 1 }, c);
}

/// A dashed horizontal line (`on` px drawn, `off` px gap).
pub fn dash_h(cv: &mut Canvas, x0: i32, x1: i32, y: i32, on: i32, off: i32, c: Rgba) {
    let mut x = x0;
    while x < x1 {
        cv.fill_rect(Rect { l: x, t: y, r: (x + on).min(x1), b: y + 1 }, c);
        x += on + off;
    }
}

/// A dashed vertical line.
pub fn dash_v(cv: &mut Canvas, x: i32, y0: i32, y1: i32, on: i32, off: i32, c: Rgba) {
    let mut y = y0;
    while y < y1 {
        cv.fill_rect(Rect { l: x, t: y, r: x + 1, b: (y + on).min(y1) }, c);
        y += on + off;
    }
}

/// The neutral line colour of the look (prototype `--line`).
pub fn line(tk: &Tokens) -> Rgba {
    tk.border2
}

/// Hatch ink for empty tracks (prototype `--ink3`).
pub fn track_ink(tk: &Tokens) -> Rgba {
    tk.dim.with_a(150)
}

/// The bracket colour: the signal orange as a mark (3:1 is not asked of corner ticks, but they stay
/// visible on both the bone and the night ground).
pub fn signal(tk: &Tokens) -> Rgba {
    tk.accent_fill
}

/// Source-over of `c` (straight alpha) on a premultiplied BGRA pixel.
#[inline]
pub fn mix_px(dst: u32, c: Rgba, a: u32) -> u32 {
    let a = (c.3 as u32 * a.min(255) + 127) / 255;
    if a == 0 {
        return dst;
    }
    let ia = 255 - a;
    let ch = |sh: u32, v: u8| -> u32 {
        let d = (dst >> sh) & 0xff;
        ((v as u32 * a + d * ia + 127) / 255).min(255) << sh
    };
    let da = (dst >> 24) & 0xff;
    let na = (a + (da * ia + 127) / 255).min(255);
    (na << 24) | ch(16, c.0) | ch(8, c.1) | ch(0, c.2)
}

/// Set `r` as the clip (inside the clip already set) and return what to hand back to `restore`.
pub fn clip_to(cv: &mut Canvas, r: Rect) -> Option<Rect> {
    let old = cv.clip();
    let n = match old {
        Some(o) => Rect { l: r.l.max(o.l), t: r.t.max(o.t), r: r.r.min(o.r), b: r.b.min(o.b) },
        None => r,
    };
    // An empty clip draws nothing; a one pixel one keeps the call valid.
    cv.set_clip(Some(if n.is_empty() { Rect { l: n.l, t: n.t, r: n.l, b: n.t } } else { n }));
    old
}

pub fn restore(cv: &mut Canvas, old: Option<Rect>) {
    cv.set_clip(old);
}
