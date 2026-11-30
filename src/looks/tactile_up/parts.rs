//! Primitives of Tactile Hardware Upgraded: LCD glass numerals, VU ladders, segmented rings, the
//! scope chart and the keycap / lever / fader controls.

use super::gfx::*;
use crate::looks::{ControlKind, ControlPaint, RingSpec};
use crate::look::{hx, Tokens};
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use windows_sys::Win32::Graphics::Gdi::HFONT;

// ------------------------------------------------------------------ numerals

/// JetBrains Mono's line height / em: the font size of the caller's numeral font from its height.
const JB_LINE: f32 = 1.32;
/// Digits of JetBrains Mono: top and baseline (em from the top of the cell), and VT323's.
const JB_TOP: f32 = 0.27;
const JB_BASE: f32 = 1.02;
const VT_BASE: f32 = 0.80;
/// VT323 em that makes its digits as tall as JetBrains Mono's (0.75 / 0.56).
const VT_EM: f32 = 1.34;
/// Below this font size (px) a numeral is plain JetBrains Mono at full contrast, never the pixel face.
pub const LCD_MIN_PX: f32 = 26.0;

/// A big number on amber LCD glass (VT323, 28 px and up); smaller ones are plain mono.
pub fn numeral(cv: &mut Canvas, font: HFONT, s: &str, x: i32, y: i32, c: Rgba) -> Option<i32> {
    let (_, lh) = cv.measure(font, "0");
    if lh <= 0 {
        return None;
    }
    let em = lh as f32 / JB_LINE;
    if em < LCD_MIN_PX {
        // Small values: the caller's face, full contrast, no ghosts (READABILITY A).
        return Some(cv.text(font, s, x, y, c));
    }
    if !crate::fonts::ready_extra() {
        return None;
    }
    let tk = crate::look::live();
    let pxv = (em * VT_EM).round() as i32;
    let f = lcd_font(pxv);
    let (w, _) = cv.measure(f, s);
    if w <= 0 {
        return None;
    }
    let yv = y + (JB_BASE * em - VT_BASE * pxv as f32).round() as i32;
    let pad = ((em * 0.3).round() as i32).max(4);
    let top = y + (em * (JB_TOP - 0.22)).round() as i32;
    let bot = y + (em * (JB_BASE + 0.2)).round() as i32;
    let glass = Rect { l: x - pad, t: top, r: x + w + pad, b: bot };
    let rad = (em * 0.14).clamp(3.0, 7.0);
    // Bezel, glass, the shadow the bezel casts into the top, a faint sheen.
    cv.fill_round(inflate(glass, 1), rad + 1.0, foot_color(&tk).with_a(210));
    cv.fill_round(glass, rad, tk.lcd);
    inner_shadow(cv, glass, rad, ((em * 0.28) as i32).max(4), Rgba(0, 0, 0, 150));
    veil(cv, Rect { b: glass.t + glass.h() * 2 / 5, ..glass }, rad, Rgba(255, 255, 255, 255), 0.07, 0.0);
    // Unlit "8" segments, then the lit digits with a soft glow.
    let ghost: String = s.chars().map(|ch| if ch.is_ascii_digit() { '8' } else { ch }).collect();
    cv.text(f, &ghost, x, yv, tk.lcd_ghost);
    let ink = if dist(c, tk.fg) < 75.0 || dist(c, tk.dim) < 40.0 { tk.lcd_ink } else { tk.legible(c, tk.lcd) };
    for (dx, dy) in [(-1, 0), (1, 0), (0, 1)] {
        cv.text(f, s, x + dx, yv + dy, ink.with_a(46));
    }
    cv.text(f, s, x, yv, ink);
    Some(w + pad + 2)
}

// ------------------------------------------------------------------ meter

/// The VU ladder: lit segments with a bright top edge, unlit ones recessed, 4 on and 2 off at the
/// prototype's 9 px height.
pub fn meter(cv: &mut Canvas, r: Rect, frac: f32, c: Rgba, track: Rgba) -> bool {
    let h = r.h();
    if h < 3 || r.w() < 8 {
        return false;
    }
    let tk = crate::look::live();
    let frac = frac.clamp(0.0, 1.0);
    let pitch = ((h * 2 / 3).clamp(4, 10)) as f32;
    let gap = ((pitch / 3.0).round() as i32).max(1);
    let n = (((r.w() + gap) as f32 / pitch).floor() as i32).max(1);
    let sw = (r.w() - gap * (n - 1)) as f32 / n as f32;
    let mut lit = (frac * n as f32).round() as i32;
    if lit == 0 && frac > 0.01 {
        lit = 1;
    }
    let dark = darken(track, if tk.dark { 0.3 } else { 0.12 });
    let hi = lighten(c, 0.38);
    let lo = darken(c, 0.2);
    for k in 0..n {
        let x0 = r.l + (k as f32 * (sw + gap as f32)).round() as i32;
        let x1 = (r.l + (k as f32 * (sw + gap as f32) + sw).round() as i32).max(x0 + 1);
        let seg = Rect { l: x0, r: x1, ..r };
        if k < lit {
            cv.fill_rect(seg, c);
            if h >= 6 {
                cv.fill_rect(Rect { b: seg.t + 1, ..seg }, hi);
                cv.fill_rect(Rect { t: seg.b - 1, ..seg }, lo);
            }
            if k == lit - 1 && lit < n {
                // The leading segment is the hottest.
                cv.fill_rect(Rect { l: x0, r: x1, t: r.t, b: r.b }, lighten(c, 0.18));
                if h >= 6 {
                    cv.fill_rect(Rect { b: seg.t + 1, ..seg }, lighten(c, 0.6));
                }
            }
        } else {
            cv.fill_rect(seg, dark);
            if h >= 6 {
                cv.fill_rect(Rect { b: seg.t + 1, ..seg }, Rgba(0, 0, 0, 70));
            }
        }
    }
    true
}

// ------------------------------------------------------------------ ring

/// A ring of lamp segments (a knob's scale). The caller draws the track as a full ring in the track
/// colour, so unlit segments come out as the same ring. Small rings (the widget's) stay the family's.
pub fn ring(cv: &mut Canvas, sp: RingSpec) -> bool {
    if sp.r < 11.0 || sp.thick < 2.0 {
        return false;
    }
    let tau = std::f32::consts::TAU;
    let half = sp.thick / 2.0;
    let mid = sp.r - half;
    let n = if sp.r >= 22.0 { 40.0f32 } else { 28.0 };
    let duty = 0.64f32;
    let raw = sp.frac.clamp(0.0, 1.0);
    let mut frac = if raw < 1.0 { (raw * n).round() / n } else { 1.0 };
    if frac <= 0.0 && raw > 0.004 {
        frac = 1.0 / n;
    }
    if frac <= 0.0 {
        return true;
    }
    let end = frac * tau;
    let seg = tau / n;
    let last = ((end / seg).ceil() - 1.0).max(0.0);
    let (hot, shade) = (lighten(sp.c, 0.32), darken(sp.c, 0.12));
    let (cx, cy) = (sp.cx, sp.cy);
    // A dial's printed scale just outside the lamps (big rings only): 20 steps, every fifth longer.
    if sp.r >= 28.0 && raw >= 0.999 {
        let tk = crate::look::live();
        let ink = tk.dim.with_a(110);
        for k in 0..20 {
            let a = k as f32 / 20.0 * tau;
            let (sx, sy) = (a.sin(), -a.cos());
            let r0 = sp.r + 1.6;
            let r1 = r0 + if k % 5 == 0 { 3.6 } else { 2.0 };
            cv.stroke_poly(&[(cx + sx * r0, cy + sy * r0), (cx + sx * r1, cy + sy * r1)], 1.0, |_, _| ink);
        }
    }
    let lim = sp.r + 1.0;
    let r = Rect { l: (cx - lim).floor() as i32, t: (cy - lim).floor() as i32, r: (cx + lim).ceil() as i32 + 1, b: (cy + lim).ceil() as i32 + 1 };
    let (ri, ro) = ((mid - half - 0.5).powi(2), (mid + half + 0.5).powi(2));
    cv.shade(r, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let d2 = dx * dx + dy * dy;
        if d2 < ri || d2 > ro {
            return None;
        }
        let d = d2.sqrt();
        let radial = (half - (d - mid).abs() + 0.5).clamp(0.0, 1.0);
        let mut a = dx.atan2(-dy);
        if a < 0.0 {
            a += tau;
        }
        if a > end + 1e-4 {
            return None;
        }
        let idx = (a / seg).floor();
        let u = (a / seg).fract();
        if u >= duty {
            return None;
        }
        let edge = u.min(duty - u) * seg * d;
        let cov = radial * (edge + 0.5).clamp(0.0, 1.0);
        // The outer edge of every lamp is brighter (a lens), the leading lamp hottest.
        let t = ((d - (mid - half)) / sp.thick).clamp(0.0, 1.0);
        let base = if idx >= last { hot } else { shade.mix(sp.c, 0.5 + 0.5 * t).mix(hot, 0.25 * t * t) };
        Some((base, cov))
    });
    true
}

// ------------------------------------------------------------------ chart

/// The scope: amber-dotted graticule on glass, the trace with a glow and a translucent area.
pub fn spark(cv: &mut Canvas, r: Rect, data: &[f32], c: Rgba, down: bool) -> bool {
    let (w, h) = (r.w(), r.h());
    if data.len() < 2 || w < 12 || h < 10 {
        return false;
    }
    let tk = crate::look::live();
    let rad = if h >= 24 { 3.0 } else { 2.0 };
    cv.fill_round(r, rad, tk.lcd);
    inner_shadow(cv, r, rad, (h / 5).clamp(3, 7), Rgba(0, 0, 0, 130));
    // Graticule: quarter lines and a vertical every fifth of the width, dotted.
    let grid = tk.lcd_ink.with_a(34);
    for q in (1..4).filter(|_| h >= 22) {
        let y = r.t + h * q / 4;
        dashes(cv, r.l + 2, r.r - 2, y, 1, 3, 1, grid);
    }
    if w >= 60 {
        for q in 1..5 {
            let x = r.l + w * q / 5;
            for y in (r.t + 3..r.b - 3).step_by(4) {
                cv.fill_rect(Rect { l: x, t: y, r: x + 1, b: y + 1 }, grid);
            }
        }
    }
    let ink = tk.legible(c, tk.lcd);
    let n = data.len();
    let inner = Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
    let (iw, ih) = (inner.w(), inner.h() as f32);
    let area = ink.with_a(70);
    let glow = ink.with_a(60);
    let mut prev: Option<i32> = None;
    for i in 0..iw {
        let pos = (n as f32 - 1.0) * (i as f32 / (iw - 1).max(1) as f32);
        let a = data[pos.floor() as usize];
        let b = data[(pos.ceil() as usize).min(n - 1)];
        let v = (a + (b - a) * pos.fract()).clamp(0.0, 1.0);
        let top = ((1.0 - v) * (ih - 2.0)).round() as i32;
        let x = inner.l + i;
        // `y` is the trace's row; the area runs from it to the base (or, mirrored, to the top).
        let (ya, yb) = if down { (inner.b - 1 - top, inner.t) } else { (inner.t + top, inner.b - 1) };
        let (lo, hi) = (ya.min(yb), ya.max(yb));
        cv.fill_rect(Rect { l: x, t: lo, r: x + 1, b: hi + 1 }, area);
        // The trace joins neighbouring columns so steep changes stay a line.
        let (t0, t1) = match prev {
            Some(p) => (p.min(ya), p.max(ya)),
            None => (ya, ya),
        };
        cv.fill_rect(Rect { l: x, t: t0 - 1, r: x + 1, b: t1 + 2 }, glow);
        cv.fill_rect(Rect { l: x, t: t0, r: x + 1, b: t1 + 1 }, ink);
        prev = Some(ya);
    }
    true
}

// ------------------------------------------------------------------ controls

/// A keycap: a foot in the body colour, a cap that is lit from above and sinks when pressed.
fn key(cv: &mut Canvas, p: &ControlPaint, accent: bool) {
    let tk = p.tk;
    let (cap_t, cap_b) = if accent { (tk.accent_fill, tk.accent_fill) } else { cap_colors(tk) };
    let (mut top, mut bot) = if accent { (lighten(cap_t, 0.2), darken(cap_b, 0.1)) } else { (cap_t, cap_b) };
    let mut foot = if accent { darken(tk.accent_fill, 0.5) } else { foot_color(tk) };
    if !p.enabled {
        top = top.mix(tk.panel, 0.55);
        bot = bot.mix(tk.panel, 0.55);
        foot = foot.mix(tk.panel, 0.5);
    } else if p.hover && !p.pressed {
        top = lighten(top, 0.12);
        bot = lighten(bot, 0.08);
    }
    let rad = p.radius.max(2.0).min(s(6.0, p.scale) as f32);
    let edge = if accent { darken(tk.accent_fill, 0.4).with_a(170) } else { tk.border2.with_a(if tk.dark { 220 } else { 150 }) };
    keycap(cv, tk, p.rect, rad, p.scale, (top, bot, foot, edge), p.pressed && p.enabled, p.focus);
}

/// A keycap in `r` with the colours `(top, bottom, foot, edge)`; returns the cap's rectangle (it sits
/// 2 px lower when pressed). The label is the caller's, centred on `r`.
pub fn keycap(cv: &mut Canvas, tk: &Tokens, r: Rect, rad: f32, sc: f32, cols: (Rgba, Rgba, Rgba, Rgba), down: bool, focus: bool) -> Rect {
    let (top, bot, foot, edge) = cols;
    let d = s1(3.0, sc);
    let cap = if down { Rect { t: r.t + d - 1, ..r } } else { Rect { b: r.b - d + 1, ..r } };
    if !down {
        // The foot, a little under the cap's lower half, and its cast shadow.
        let f = Rect { t: cap.t + cap.h() / 2, ..r };
        cv.fill_round(Rect { l: f.l + 1, r: f.r - 1, b: f.b + 1, ..f }, rad, Rgba(0, 0, 0, if tk.dark { 70 } else { 36 }));
        cv.fill_round(f, rad, foot);
    }
    grad_round(cv, cap, rad, top, bot);
    // Cap: edge, top light, lower shade.
    cv.stroke_round(cap, rad, edge);
    if cap.h() >= 14 && cap.w() >= 16 {
        let in_l = cap.l + rad.round() as i32;
        let in_r = cap.r - rad.round() as i32;
        cv.fill_rect(Rect { l: in_l, t: cap.t + 1, r: in_r, b: cap.t + 2 }, Rgba(255, 255, 255, if tk.dark { 40 } else { 150 }));
        veil(cv, Rect { t: cap.b - (cap.h() / 4).max(2), ..inflate_x(cap, -1) }, rad, Rgba(0, 0, 0, 255), 0.0, if tk.dark { 0.26 } else { 0.1 });
    }
    if focus {
        cv.stroke_round(inflate(r, 2), rad + 2.0, tk.accent);
    }
    cap
}

fn inflate_x(r: Rect, d: i32) -> Rect {
    Rect { l: r.l - d, r: r.r + d, ..r }
}

/// A recessed field: a well with its top in shadow and a lit lower lip.
fn field(cv: &mut Canvas, p: &ControlPaint) {
    let tk = p.tk;
    let r = p.rect;
    let rad = p.radius.max(2.0);
    let fill = if p.enabled { p.fill.mix(tk.well, 0.5) } else { p.fill };
    cv.fill_round(r, rad, fill);
    inner_shadow(cv, r, rad, (r.h() / 3).clamp(3, 7), Rgba(0, 0, 0, if tk.dark { 120 } else { 62 }));
    cv.stroke_round(r, rad, if p.focus { tk.accent } else if p.hover && p.enabled { tk.fg.with_a(150) } else { tk.border2.with_a(if tk.dark { 255 } else { 190 }) });
    // The lit lip under the well.
    let lip = Rect { l: r.l + rad as i32, t: r.b - 1, r: r.r - rad as i32, b: r.b };
    cv.fill_rect(lip, Rgba(255, 255, 255, if tk.dark { 22 } else { 120 }));
}

/// A silkscreened tag: a flat plate with a printed outline, a lamp bar under it when selected.
fn chip(cv: &mut Canvas, p: &ControlPaint) {
    let tk = p.tk;
    let r = p.rect;
    let rad = p.radius.max(2.0).min(6.0);
    cv.fill_round(r, rad, p.fill);
    cv.stroke_round(r, rad, if p.selected { tk.accent_fill } else { tk.border2.with_a(if tk.dark { 255 } else { 190 }) });
    if p.selected {
        let bar = Rect { l: r.l + r.h() / 3, t: r.b - 2, r: r.r - r.h() / 3, b: r.b };
        cv.fill_rect(bar, tk.accent_fill);
    }
    if p.focus {
        cv.stroke_round(inflate(r, 2), rad + 2.0, tk.accent);
    }
}

/// A list row: a solid ground with a printed rule under it; the selected row has a lit bar.
fn row(cv: &mut Canvas, p: &ControlPaint) {
    let tk = p.tk;
    let r = p.rect;
    cv.fill_round(r, p.radius.min(4.0), p.fill);
    cv.fill_rect(Rect { l: r.l + 4, t: r.b - 1, r: r.r - 4, b: r.b }, tk.border.with_a(if tk.dark { 255 } else { 200 }));
    if p.selected {
        let w = s1(3.0, p.scale);
        cv.fill_round(Rect { l: r.l, t: r.t + 4, r: r.l + w, b: r.b - 4 }, 1.0, tk.accent_fill);
    }
    if p.hover && p.enabled {
        cv.fill_rect(Rect { l: r.l + 4, t: r.t, r: r.r - 4, b: r.t + 1 }, Rgba(255, 255, 255, if tk.dark { 18 } else { 110 }));
    }
    if p.focus {
        cv.stroke_round(r, p.radius.min(4.0), tk.accent);
    }
}

/// A faceplate panel.
fn card(cv: &mut Canvas, p: &ControlPaint) {
    let r = p.rect;
    cv.fill_round(r, p.radius, p.fill);
    cv.stroke_round(r, p.radius, p.border);
    super::decor::card(cv, p.tk, r, p.scale);
}

/// A lever switch: a dark well with a lamp showing on the side the lever leaves free, and a grooved
/// lever cap that slides across.
fn switch(cv: &mut Canvas, p: &ControlPaint, on: bool) {
    let tk = p.tk;
    let sc = p.scale;
    let r = p.rect;
    let rad = (r.h() as f32 * 0.28).clamp(2.0, 7.0);
    let en = p.enabled;
    // Under-glow when on.
    if on && en {
        let g = Rect { l: r.l + 2, t: r.b - 1, r: r.r - 2, b: r.b + s1(3.0, sc) };
        cv.fill_round(g, 2.0, tk.accent_fill.with_a(70));
        cv.fill_round(Rect { t: g.t, b: g.t + 1, ..g }, 1.0, tk.accent_fill.with_a(210));
    }
    let top = hx(0x0f0c09);
    let bot = hx(0x2a2219);
    grad_round(cv, r, rad, top, bot);
    cv.stroke_round(r, rad, Rgba(0, 0, 0, 120));
    let pad = s1(2.0, sc);
    let lw = (r.w() as f32 * 0.5).round() as i32;
    let lever = Rect { l: if on { r.r - pad - lw } else { r.l + pad }, t: r.t + pad, r: if on { r.r - pad } else { r.l + pad + lw }, b: r.b - pad };
    // The lamp on the free side.
    let lamp_r = ((r.h() as f32) * 0.16).max(2.0);
    let lx = if on { (r.l + lever.l) as f32 / 2.0 } else { (lever.r + r.r) as f32 / 2.0 };
    lamp(cv, lx, (r.t + r.b) as f32 / 2.0, lamp_r, tk.accent_fill, on && en);
    // The lever cap.
    let (ct, cb) = cap_colors(tk);
    let (ct, cb) = if en { (ct, cb) } else { (ct.mix(tk.panel, 0.5), cb.mix(tk.panel, 0.5)) };
    let foot = Rect { t: lever.t + lever.h() / 2, b: lever.b + 1, ..lever };
    cv.fill_round(foot, rad - 1.0, foot_color(tk));
    let cap = Rect { b: lever.b - 1, ..lever };
    let cap = if p.pressed && en { Rect { t: cap.t + 1, b: cap.b + 1, ..cap } } else { cap };
    grad_round(cv, cap, (rad - 1.0).max(1.5), if p.hover && en { lighten(ct, 0.12) } else { ct }, cb);
    cv.stroke_round(cap, (rad - 1.0).max(1.5), tk.border2.with_a(160));
    // Grip grooves.
    for k in [1, 2] {
        let gx = cap.l + cap.w() * k / 3;
        cv.fill_rect(Rect { l: gx, t: cap.t + 3, r: gx + 1, b: cap.b - 3 }, Rgba(0, 0, 0, 60));
        cv.fill_rect(Rect { l: gx + 1, t: cap.t + 3, r: gx + 2, b: cap.b - 3 }, Rgba(255, 255, 255, if tk.dark { 24 } else { 120 }));
    }
    if p.focus {
        cv.stroke_round(inflate(r, 2), rad + 2.0, tk.accent);
    }
}

/// A fader: a groove with a lit run, a printed scale above and a cap with an orange index line.
fn fader(cv: &mut Canvas, p: &ControlPaint, pm: i32, a: i32, b: i32, dragging: bool) {
    let tk = p.tk;
    let sc = p.scale;
    let r = p.rect;
    let en = p.enabled;
    let cy = (r.t + r.b) / 2;
    let th = s1(6.0, sc);
    let groove = Rect { l: a - s1(4.0, sc), t: cy - th / 2, r: b + s1(4.0, sc), b: cy - th / 2 + th };
    cv.fill_round(groove, th as f32 / 2.0, hx(0x0a0a09));
    inner_shadow(cv, groove, th as f32 / 2.0, th / 2 + 1, Rgba(0, 0, 0, 200));
    cv.fill_rect(Rect { l: groove.l + 2, t: groove.b, r: groove.r - 2, b: groove.b + 1 }, Rgba(255, 255, 255, if tk.dark { 26 } else { 120 }));
    let cx = a + ((b - a) as f32 * pm as f32 / 1000.0).round() as i32;
    if en {
        // The lit run: a thin lamp line in the groove.
        let run = Rect { l: groove.l + 2, t: cy - 1, r: cx, b: cy + 1 };
        if run.w() > 0 {
            cv.fill_round(Rect { l: run.l, t: run.t - 1, r: run.r, b: run.b + 1 }, 2.0, tk.accent_fill.with_a(70));
            cv.fill_rect(run, tk.accent_fill);
        }
    }
    // The scale above the groove: eleven ticks, the ends longer.
    let ink = tk.dim.with_a(150);
    for k in 0..=10 {
        let x = a + (b - a) * k / 10;
        let len = if k % 5 == 0 { s1(5.0, sc) } else { s1(3.0, sc) };
        cv.fill_rect(Rect { l: x, t: groove.t - s1(3.0, sc) - len, r: x + 1, b: groove.t - s1(3.0, sc) }, ink);
    }
    // The cap.
    let (cw, ch) = (s(22.0, sc), s(18.0, sc));
    let lift = if dragging && en { s1(2.0, sc) } else { 0 };
    let cap = Rect { l: cx - cw / 2, t: cy - ch / 2 - lift, r: cx - cw / 2 + cw, b: cy - ch / 2 + ch - lift };
    let (ct, cb) = cap_colors(tk);
    let (ct, cb) = if en { (ct, cb) } else { (ct.mix(tk.panel, 0.5), cb.mix(tk.panel, 0.5)) };
    let d = s1(3.0, sc);
    cv.fill_round(Rect { t: cap.t + cap.h() / 2, b: cap.b + d, ..cap }, 4.0, Rgba(0, 0, 0, 60));
    cv.fill_round(Rect { t: cap.t + cap.h() / 2, b: cap.b + d - 1, ..cap }, 4.0, foot_color(tk));
    grad_round(cv, cap, 4.0, if p.hover && en { lighten(ct, 0.12) } else { ct }, cb);
    cv.stroke_round(cap, 4.0, tk.border2.with_a(170));
    let idx = Rect { l: cap.l + 3, t: (cap.t + cap.b) / 2 - 1, r: cap.r - 3, b: (cap.t + cap.b) / 2 + 2 };
    cv.fill_round(idx, 1.0, if en { tk.accent_fill } else { tk.off });
    if p.focus {
        cv.stroke_round(inflate(cap, 2), 6.0, tk.accent);
    }
}

/// A nav row: the page you are on is a recessed key with its lamp lit; the pointer lifts a raised key.
fn nav(cv: &mut Canvas, p: &ControlPaint) {
    let (tk, sc, r) = (p.tk, p.scale, p.rect);
    let rad = s(5.0, sc) as f32;
    if p.selected && !p.pressed {
        cv.fill_round(r, rad, tk.well);
        inner_shadow(cv, r, rad, s(6.0, sc), Rgba(0, 0, 0, if tk.dark { 170 } else { 70 }));
        cv.stroke_round(r, rad, tk.border2);
        lamp(cv, (r.l + s(8.0, sc)) as f32, (r.t + r.b) as f32 / 2.0, 2.6 * sc, tk.accent_fill, p.enabled);
    } else {
        let (ct, cb) = cap_colors(tk);
        let (ct, cb) = if p.pressed { (cb, cb) } else { (ct.mix(tk.panel, 0.55), cb.mix(tk.panel, 0.55)) };
        grad_round(cv, r, rad, ct, cb);
        cv.stroke_round(r, rad, tk.border2.with_a(150));
    }
}

pub fn control(cv: &mut Canvas, p: &ControlPaint) -> bool {
    match p.kind {
        ControlKind::Button { accent } => key(cv, p, accent),
        ControlKind::Field => field(cv, p),
        ControlKind::Chip => chip(cv, p),
        ControlKind::Row => row(cv, p),
        ControlKind::Card => card(cv, p),
        ControlKind::Toggle { on } => switch(cv, p, on),
        ControlKind::Fader { pm, a, b, dragging } => fader(cv, p, pm, a, b, dragging),
        ControlKind::Nav => nav(cv, p),
    }
    true
}
