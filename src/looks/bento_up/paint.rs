//! Warm Bento Upgraded: the squishy volume every surface shares (inset highlight, inset shade, soft
//! drop shadow), plus its meters, rings, charts, controls and `decor`.
//!
//! Everything is drawn with the canvas' own primitives; shapes are rounded boxes, so a shading pass
//! only visits the rows where it can be seen and fills the straight middle of each row as one span
//! (the same trick `Canvas::fill_round` uses): a card costs a few thousand pixel evaluations, not
//! its whole area.

use super::*;
use crate::look::Look;

// ------------------------------------------------------------------ shape maths

/// Signed distance (px) of (px, py) to the rounded box `l t r b` of radius `rad` (negative inside).
pub fn sdf(px: f32, py: f32, l: f32, t: f32, r: f32, b: f32, rad: f32) -> f32 {
    let (cx, cy) = ((l + r) * 0.5, (t + b) * 0.5);
    let (hx, hy) = ((r - l) * 0.5 - rad, (b - t) * 0.5 - rad);
    let (qx, qy) = ((px - cx).abs() - hx, (py - cy).abs() - hy);
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rad
}

pub fn fade(c: Rgba, k: f32) -> Rgba {
    c.with_a((c.3 as f32 * k.clamp(0.0, 1.0)).round() as u8)
}

/// Paint `f(px, py) -> (colour, coverage)` over `area`; the columns `mid0..mid1` are taken to look the
/// same along x (a rounded box's straight middle), so each row there is one span.
fn rows(cv: &mut Canvas, area: Rect, mid0: i32, mid1: i32, f: &dyn Fn(f32, f32) -> (Rgba, f32)) {
    if area.is_empty() {
        return;
    }
    let (m0, m1) = (mid0.clamp(area.l, area.r), mid1.clamp(area.l, area.r));
    let sides = if m0 < m1 {
        for y in area.t..area.b {
            let (c, a) = f((m0 + m1) as f32 * 0.5, y as f32 + 0.5);
            let al = (c.3 as f32 * a.clamp(0.0, 1.0)).round() as i32;
            if al > 0 {
                cv.fill_rect(Rect { l: m0, t: y, r: m1, b: y + 1 }, c.with_a(al as u8));
            }
        }
        [Rect { r: m0, ..area }, Rect { l: m1, ..area }]
    } else {
        [area, Rect { r: area.l, ..area }]
    };
    for side in sides {
        if !side.is_empty() {
            cv.shade(side, |x, y| {
                let (c, a) = f(x as f32 + 0.5, y as f32 + 0.5);
                (a > 0.0).then_some((c, a))
            });
        }
    }
}

/// An inset shadow / highlight of a rounded box, CSS `inset 0 dy blur`: `dy > 0` lights the top edge,
/// `dy < 0` shades the bottom edge. Only the rows near that edge are visited.
pub fn inset(cv: &mut Canvas, r: Rect, rad: f32, c: Rgba, dy: f32, blur: f32) {
    if c.3 == 0 || r.is_empty() {
        return;
    }
    let rad = rad.min(r.w() as f32 / 2.0).min(r.h() as f32 / 2.0).max(0.0);
    let (l, t, rr, b) = (r.l as f32, r.t as f32, r.r as f32, r.b as f32);
    let ext = rad.ceil() + dy.abs().ceil() + blur.ceil() + 1.0;
    let (y0, y1) = if dy >= 0.0 { (r.t, ((t + ext) as i32).min(r.b)) } else { (((b - ext) as i32).max(r.t), r.b) };
    let blur = blur.max(0.5);
    let ri = rad.ceil() as i32;
    rows(cv, Rect { t: y0, b: y1, ..r }, r.l + ri, r.r - ri, &|px, py| {
        let inside = (0.5 - sdf(px, py, l, t, rr, b, rad)).clamp(0.0, 1.0);
        if inside <= 0.0 {
            return (c, 0.0);
        }
        let soft = (0.5 - sdf(px, py - dy, l, t, rr, b, rad) / blur).clamp(0.0, 1.0);
        (c, inside * (1.0 - soft))
    });
}

/// A soft shadow under a rounded box (outside it only): shifted down by `dy`, `blur` wide, the shape
/// pulled in by `pull` so it never shows at the sides.
pub fn drop_shadow(cv: &mut Canvas, r: Rect, rad: f32, c: Rgba, dy: f32, blur: f32, pull: f32) {
    if c.3 == 0 || r.is_empty() {
        return;
    }
    let rad = rad.min(r.w() as f32 / 2.0).min(r.h() as f32 / 2.0).max(0.0);
    let (l, t, rr, b) = (r.l as f32, r.t as f32, r.r as f32, r.b as f32);
    let (sl, st, sr, sb) = (l + pull, t + dy + pull, rr - pull, b + dy - pull);
    let ext_x = (blur * 0.5 - pull).max(0.0).ceil() as i32 + 1;
    let area = Rect { l: r.l - ext_x, t: (b - rad).floor() as i32, r: r.r + ext_x, b: (b + dy + blur).ceil() as i32 + 1 };
    let ri = (rad + pull).ceil() as i32;
    rows(cv, area, r.l + ri, r.r - ri, &|px, py| {
        let outside = 1.0 - (0.5 - sdf(px, py, l, t, rr, b, rad)).clamp(0.0, 1.0);
        if outside <= 0.0 {
            return (c, 0.0);
        }
        let s = (0.5 - sdf(px, py, sl, st, sr, sb, rad) / blur).clamp(0.0, 1.0);
        (c, outside * s * s.sqrt())
    });
}

/// The look's volume on a shape: a lit lip on top and a soft shade at the bottom.
pub struct Bevel {
    pub hl: Rgba,
    pub hl_dy: f32,
    pub hl_blur: f32,
    pub sh: Rgba,
    pub sh_dy: f32,
    pub sh_blur: f32,
}

pub fn bevel(cv: &mut Canvas, r: Rect, rad: f32, b: &Bevel) {
    inset(cv, r, rad, b.hl, b.hl_dy, b.hl_blur);
    inset(cv, r, rad, b.sh, -b.sh_dy, b.sh_blur);
}

/// The ink of the shade: warm brown on light grounds, black on dark ones.
fn shade_ink(dark: bool, a_light: u8, a_dark: u8) -> Rgba {
    if dark {
        Rgba(0, 0, 0, a_dark)
    } else {
        Rgba(44, 30, 8, a_light)
    }
}

fn lip(dark: bool, a_light: u8, a_dark: u8) -> Rgba {
    Rgba(255, 255, 255, if dark { a_dark } else { a_light })
}

/// A card's volume (`inset 0 2px 1px hl, inset 0 -7px 14px lo`, dropped soft shadow).
pub fn card(cv: &mut Canvas, r: Rect, rad: f32, dark: bool, s: f32) {
    drop_shadow(cv, r, rad, shade_ink(dark, 54, 120), 7.0 * s, 15.0 * s, 5.0 * s);
    let b = Bevel {
        hl: lip(dark, 230, 30),
        hl_dy: 2.0 * s,
        hl_blur: 1.5 * s,
        sh: shade_ink(dark, 24, 70),
        sh_dy: 6.0 * s,
        sh_blur: 12.0 * s,
    };
    bevel(cv, r, rad, &b);
    if dark {
        // A warm sheen from the top-left corner (the prototype's radial highlight).
        glow(cv, Rect { l: r.l, t: r.t, r: (r.l + (230.0 * s) as i32).min(r.r), b: (r.t + (110.0 * s) as i32).min(r.b) }, r.l as f32 + 30.0 * s, r.t as f32 - 20.0 * s, 230.0 * s, 110.0 * s, Rgba(255, 244, 224, 14), Some((r, rad)));
    }
}

/// A radial wash of `c` (alpha = its centre strength) over `area`, optionally kept inside a rounded box.
#[allow(clippy::too_many_arguments)]
pub fn glow(cv: &mut Canvas, area: Rect, cx: f32, cy: f32, rx: f32, ry: f32, c: Rgba, within: Option<(Rect, f32)>) {
    let area = Rect { l: area.l.max((cx - rx).floor() as i32), t: area.t.max((cy - ry).floor() as i32), r: area.r.min((cx + rx).ceil() as i32 + 1), b: area.b.min((cy + ry).ceil() as i32 + 1) };
    if area.is_empty() || c.3 == 0 {
        return;
    }
    let wb = within.map(|(r, rad)| (r.l as f32, r.t as f32, r.r as f32, r.b as f32, rad.min(r.w() as f32 / 2.0).min(r.h() as f32 / 2.0)));
    cv.shade(area, |x, y| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let d = (((px - cx) / rx).powi(2) + ((py - cy) / ry).powi(2)).sqrt();
        if d >= 1.0 {
            return None;
        }
        let k = (1.0 - d) * (1.0 - d);
        let m = match wb {
            // Only the corner needs the exact distance.
            Some((l, t, r, b, rad)) if px < l + rad || py < t + rad || px > r - rad || py > b - rad => (0.5 - sdf(px, py, l, t, r, b, rad)).clamp(0.0, 1.0),
            _ => 1.0,
        };
        Some((c, k * m))
    });
}

// ------------------------------------------------------------------ meters, rings, charts

/// A liquid pill: an inset compartment with a glossy fill that ends in a round cap.
pub fn meter(cv: &mut Canvas, r: Rect, frac: f32, c: Rgba, track: Rgba) -> bool {
    let h = r.h();
    if h < 6 || r.w() < h {
        return false;
    }
    let dark = crate::look::live().dark;
    let rad = h as f32 / 2.0;
    let hf = h as f32;
    cv.fill_round(r, rad, track);
    inset(cv, r, rad, shade_ink(dark, 56, 120), hf * 0.2, hf * 0.28);
    let w = (r.w() as f32 * frac).round() as i32;
    if w > 0 {
        let fr = Rect { r: r.l + w.max(h), ..r };
        cv.fill_round(fr, rad, c);
        bevel(
            cv,
            fr,
            rad,
            &Bevel {
                hl: Rgba(255, 255, 255, 120),
                hl_dy: hf * 0.17,
                hl_blur: hf * 0.12 + 0.6,
                sh: Rgba(70, 40, 4, 70),
                sh_dy: hf * 0.28,
                sh_blur: hf * 0.34,
            },
        );
    }
    true
}

/// A thick smooth ring with a glossy lip along its outer edge. The full track ring stays plain.
pub fn ring(cv: &mut Canvas, s: RingSpec) -> bool {
    if s.frac >= 0.999 || s.frac <= 0.0 {
        return false;
    }
    cv.ring_in(s.cx, s.cy, s.r, s.thick, s.frac, s.c, Look::Bento);
    let mid = s.r - s.thick / 2.0;
    if s.thick >= 4.0 && mid > 2.0 {
        let tau = std::f32::consts::TAU;
        let cap = (s.thick * 0.5) / mid;
        let a0 = -std::f32::consts::FRAC_PI_2 + cap;
        let a1 = -std::f32::consts::FRAC_PI_2 + s.frac * tau - cap;
        if a1 > a0 {
            cv.stroke_arc(s.cx, s.cy, mid + s.thick * 0.2, (s.thick * 0.2).max(1.0), a0, a1, Rgba(255, 255, 255, 85));
        }
    }
    true
}

/// A liquid chart: a soft smooth surface, deeper colour below it, a lit crest and a bead at "now".
pub fn spark(cv: &mut Canvas, r: Rect, data: &[f32], c: Rgba, down: bool) -> bool {
    let n = data.len();
    let (rw, rh) = (r.w(), r.h());
    if n < 2 || rw < 6 || rh < 6 {
        return false;
    }
    let hf = rh as f32;
    let th = (hf / 26.0).clamp(1.8, 3.4);
    let pad = th * 0.5 + 1.0;
    // Surface y of every column (smooth between samples).
    let at = |i: i32| -> f32 {
        let pos = (n as f32 - 1.0) * (i as f32 / (rw - 1).max(1) as f32);
        let (a, b) = (data[pos.floor() as usize], data[(pos.ceil() as usize).min(n - 1)]);
        let f = pos.fract();
        let k = (1.0 - (f * std::f32::consts::PI).cos()) * 0.5;
        (a + (b - a) * k).clamp(0.0, 1.0)
    };
    let span = (hf - 2.0 * pad).max(1.0);
    let ys: Vec<f32> = (0..rw)
        .map(|i| {
            let v = at(i);
            if down {
                r.t as f32 + pad + span * v
            } else {
                r.b as f32 - pad - span * v
            }
        })
        .collect();
    // Body: sixteen steps of depth, strongest at the surface.
    const BANDS: i32 = 16;
    for (i, &y) in ys.iter().enumerate() {
        let x = r.l + i as i32;
        let (from, to) = if down { (r.t, y.round() as i32) } else { (y.round() as i32, r.b) };
        let len = (to - from).max(0);
        if len == 0 {
            continue;
        }
        let step = (len as f32 / BANDS as f32).max(1.0);
        let mut k = 0;
        loop {
            let a = (k as f32 * step) as i32;
            if a >= len {
                break;
            }
            let b = (((k + 1) as f32 * step).ceil() as i32).min(len);
            // Depth from the surface: 0 at the crest.
            let d = (k as f32 + 0.5) / BANDS as f32;
            let alpha = c.3 as f32 * (0.50 - 0.34 * d.min(1.0)) / 1.0;
            let (y0, y1) = if down { (to - b, to - a) } else { (from + a, from + b) };
            cv.fill_rect(Rect { l: x, t: y0, r: x + 1, b: y1 }, c.with_a(alpha.round() as u8));
            k += 1;
        }
    }
    // Crest: the surface line, then a light line inside it.
    let pts: Vec<(f32, f32)> = (0..rw).step_by(2).chain(std::iter::once(rw - 1)).map(|i| (r.l as f32 + i as f32 + 0.5, ys[i as usize])).collect();
    cv.stroke_poly(&pts, th, |_, _| c);
    let dy = if down { th * 0.18 } else { -th * 0.18 };
    let lit: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (x, y + dy)).collect();
    cv.stroke_poly(&lit, (th * 0.38).max(1.0), |_, _| Rgba(255, 255, 255, 110));
    // The bead at "now".
    let (bx, by) = (r.r as f32 - pad - th, *ys.last().unwrap_or(&(r.b as f32)));
    cv.fill_disc(bx, by, th * 1.55, c);
    cv.fill_disc(bx, by, th * 0.7, Rgba(255, 255, 255, 200));
    true
}

// ------------------------------------------------------------------ controls

pub fn control(cv: &mut Canvas, p: &ControlPaint) -> bool {
    let (tk, r, s) = (p.tk, p.rect, p.scale);
    if r.is_empty() || r.h() < 10 {
        return false;
    }
    let dark = tk.dark;
    match p.kind {
        ControlKind::Button { accent } => {
            let rad = r.h() as f32 / 2.0;
            // Pressed: the pill squashes (wider, flatter); hovered: lifts a hair.
            let q = if p.pressed {
                Rect { l: r.l - (s * 0.5) as i32, r: r.r + (s * 0.5) as i32, t: r.t + (r.h() as f32 * 0.10) as i32, b: r.b }
            } else {
                r
            };
            if !p.pressed {
                drop_shadow(cv, q, rad, shade_ink(dark, 60, 110), if p.hover { 4.0 * s } else { 3.0 * s }, 7.0 * s, 2.0 * s);
            }
            let fill = if accent {
                let base = tk.accent_fill;
                if p.pressed {
                    base.mix(Rgba(120, 76, 0, 255), 0.14)
                } else if p.hover {
                    base.mix(Rgba(255, 255, 255, 255), 0.22)
                } else {
                    base
                }
            } else if !p.enabled {
                tk.raised
            } else if p.pressed {
                tk.raised2.mix(tk.fg, 0.07)
            } else if p.hover {
                tk.raised2
            } else {
                tk.raised
            };
            cv.fill_round(q, rad, fill);
            if !accent {
                cv.stroke_round(q, rad, tk.border2);
            }
            let b = Bevel {
                hl: lip(dark, 200, 36),
                hl_dy: 1.6 * s,
                hl_blur: 1.2 * s,
                sh: if accent { Rgba(90, 58, 4, 48) } else { shade_ink(dark, 26, 80) },
                sh_dy: 3.0 * s,
                sh_blur: 5.0 * s,
            };
            if p.pressed {
                // Pressed in: the lip goes, the shade moves to the top.
                inset(cv, q, rad, shade_ink(dark, 40, 110), 3.0 * s, 5.0 * s);
            } else {
                bevel(cv, q, rad, &b);
            }
            true
        }
        ControlKind::Field => {
            let rad = p.radius.min(r.h() as f32 / 2.0);
            let fill = if !p.enabled {
                tk.raised
            } else if p.pressed || p.hover {
                tk.raised2
            } else {
                tk.raised
            };
            cv.fill_round(r, rad, fill);
            cv.stroke_round(r, rad, tk.border);
            inset(cv, r, rad, shade_ink(dark, 34, 90), 2.5 * s, 4.0 * s);
            true
        }
        ControlKind::Chip => {
            let rad = r.h() as f32 / 2.0;
            cv.fill_round(r, rad, p.fill);
            bevel(cv, r, rad, &Bevel { hl: lip(dark, 170, 30), hl_dy: 1.3 * s, hl_blur: 1.0 * s, sh: shade_ink(dark, 18, 60), sh_dy: 2.0 * s, sh_blur: 3.0 * s });
            true
        }
        ControlKind::Toggle { on } => {
            let rad = r.h() as f32 / 2.0;
            let gap = (3.0 * s).max(2.0);
            let hf = r.h() as f32;
            let track = if !p.enabled {
                tk.track
            } else if on {
                let base = tk.accent_fill;
                if p.pressed {
                    base.mix(Rgba(120, 76, 0, 255), 0.12)
                } else if p.hover {
                    base.mix(Rgba(255, 255, 255, 255), 0.18)
                } else {
                    base
                }
            } else if p.hover {
                tk.raised2.mix(tk.fg, 0.05)
            } else {
                tk.raised2
            };
            cv.fill_round(r, rad, track);
            if !on || !p.enabled {
                cv.stroke_round(r, rad, tk.border2);
            }
            inset(cv, r, rad, shade_ink(dark, 60, 120), hf * 0.12 + s, hf * 0.2);
            // The knob stretches while pressed (the prototype's squish), a white bead with a shadow.
            let d = hf - 2.0 * gap;
            let kw = if p.pressed && p.enabled { d * 1.3 } else { d };
            let (x0, x1) = if on { (r.r as f32 - gap - kw, r.r as f32 - gap) } else { (r.l as f32 + gap, r.l as f32 + gap + kw) };
            let k = Rect { l: x0.round() as i32, t: (r.t as f32 + gap).round() as i32, r: x1.round() as i32, b: (r.b as f32 - gap).round() as i32 };
            for (grow, a) in [(2.0 * s, 20u8), (1.0 * s, 34)] {
                let g = grow.round() as i32;
                cv.fill_round(Rect { l: k.l - g, t: k.t - g + (1.5 * s) as i32, r: k.r + g, b: k.b + g + (1.5 * s) as i32 }, (k.h() / 2 + g) as f32, shade_ink(dark, a, a + 30));
            }
            let knob = if p.enabled { Rgba(255, 255, 255, 255) } else { tk.off };
            cv.fill_round(k, k.h() as f32 / 2.0, knob);
            inset(cv, k, k.h() as f32 / 2.0, Rgba(60, 40, 10, 40), -(2.0 * s), 3.0 * s);
            true
        }
        ControlKind::Fader { pm, a, b, dragging } => {
            // A liquid rail in an inset compartment, a glossy bead that squishes when held.
            let en = p.enabled;
            let cy = (r.t + r.b) / 2;
            let th = ((6.0 * s).round() as i32).max(4);
            let rail = Rect { l: a - (3.0 * s) as i32, t: cy - th / 2, r: b + (3.0 * s) as i32, b: cy - th / 2 + th };
            let rr = th as f32 / 2.0;
            cv.fill_round(rail, rr, tk.track);
            inset(cv, rail, rr, shade_ink(dark, 56, 120), th as f32 * 0.25, th as f32 * 0.35);
            let cx = a + ((b - a) as f32 * pm as f32 / 1000.0).round() as i32;
            if en && cx > rail.l {
                let fr = Rect { r: (cx + 2).max(rail.l + th), ..rail };
                cv.fill_round(fr, rr, tk.accent_fill);
                bevel(cv, fr, rr, &Bevel { hl: Rgba(255, 255, 255, 120), hl_dy: th as f32 * 0.17, hl_blur: th as f32 * 0.12 + 0.6, sh: Rgba(70, 40, 4, 70), sh_dy: th as f32 * 0.28, sh_blur: th as f32 * 0.34 });
            }
            let d = (20.0 * s).round() as i32;
            let (bw, bh) = if dragging && en { (d + (4.0 * s) as i32, d - (3.0 * s) as i32) } else if p.hover && en { (d + (2.0 * s) as i32, d) } else { (d, d) };
            let bead = Rect { l: cx - bw / 2, t: cy - bh / 2, r: cx - bw / 2 + bw, b: cy - bh / 2 + bh };
            let br = bh as f32 / 2.0;
            drop_shadow(cv, bead, br, shade_ink(dark, 70, 120), 2.5 * s, 5.0 * s, 1.0 * s);
            cv.fill_round(bead, br, if en { Rgba(255, 255, 255, 255) } else { tk.off });
            cv.stroke_round(bead, br, tk.border2);
            inset(cv, bead, br, Rgba(60, 40, 10, 40), -(2.0 * s), 3.0 * s);
            if en {
                let dot = (bh as f32 * 0.34).round().max(3.0);
                cv.fill_disc(cx as f32, cy as f32, dot / 2.0, tk.accent_fill);
            }
            if p.focus {
                cv.stroke_round(Rect { l: bead.l - 3, t: bead.t - 3, r: bead.r + 3, b: bead.b + 3 }, br + 3.0, tk.accent_fill);
            }
            true
        }
        ControlKind::Nav => {
            // The page you are on: the inverted pill (dark on light, cream on dark) with its volume;
            // the pointer: a soft raised pill that squashes while pressed.
            let rad = r.h() as f32 / 2.0;
            let q = if p.pressed { Rect { l: r.l, r: r.r, t: r.t + (r.h() as f32 * 0.08) as i32, b: r.b } } else { r };
            if p.selected && !p.pressed {
                cv.fill_round(q, rad, tk.alt);
                bevel(cv, q, rad, &Bevel { hl: Rgba(255, 255, 255, if dark { 150 } else { 60 }), hl_dy: 1.4 * s, hl_blur: 1.0 * s, sh: Rgba(0, 0, 0, if dark { 40 } else { 90 }), sh_dy: 3.0 * s, sh_blur: 5.0 * s });
            } else {
                let f = if p.pressed { tk.raised2.mix(tk.fg, 0.06) } else { tk.raised };
                cv.fill_round(q, rad, f);
                bevel(cv, q, rad, &Bevel { hl: lip(dark, 190, 30), hl_dy: 1.4 * s, hl_blur: 1.0 * s, sh: shade_ink(dark, 20, 60), sh_dy: 2.0 * s, sh_blur: 4.0 * s });
            }
            true
        }
        ControlKind::Row | ControlKind::Card => false,
    }
}

// ------------------------------------------------------------------ decor

pub fn decor(cv: &mut Canvas, c: &DecorCtx) {
    let (tk, r, s) = (c.tk, c.rect, c.scale);
    let dark = tk.dark;
    match c.zone {
        Zone::Page(page) => {
            // The prototype's warm glow from the top-left of the ground.
            if !dark {
                glow(cv, r, r.l as f32 + r.w() as f32 * 0.12, r.t as f32 - 30.0 * s, 560.0 * s, 300.0 * s, Rgba(255, 255, 255, 90), None);
            } else {
                glow(cv, r, r.l as f32 + r.w() as f32 * 0.12, r.t as f32 - 30.0 * s, 560.0 * s, 300.0 * s, Rgba(255, 238, 210, 12), None);
            }
            // Two soft blobs in the lower right corner (they only show in the gaps between cards): the
            // yellow and orange squish of the logo, a little different on every page.
            let h = format!("{page:?}").bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let jx = ((h & 63) as f32 - 32.0) * s;
            let jy = (((h >> 6) & 31) as f32 - 16.0) * s;
            let (br, bb) = (r.r as f32, r.b as f32);
            let (ya, oa) = if dark { (13u8, 11u8) } else { (34, 22) };
            let old = cv.clip();
            cv.set_clip(Some(r));
            cv.fill_disc(br - 70.0 * s + jx, bb - 20.0 * s + jy, 150.0 * s, Rgba(255, 122, 47, oa));
            cv.fill_disc(br - 150.0 * s + jx * 0.5, bb - 6.0 * s + jy, 120.0 * s, Rgba(245, 200, 66, ya));
            cv.set_clip(old);
        }
        Zone::Card => {
            let rad = (tk.r_card as f32 * s).min(r.w() as f32 / 2.0).min(r.h() as f32 / 2.0);
            card(cv, r, rad, dark, s);
        }
        Zone::Widget => {
            let rad = (tk.r_widget as f32 * s).min(r.h() as f32 / 2.0);
            bevel(cv, r, rad, &Bevel { hl: lip(dark, 150, 34), hl_dy: 1.5 * s, hl_blur: 1.2 * s, sh: shade_ink(dark, 22, 70), sh_dy: 3.0 * s, sh_blur: 6.0 * s });
        }
        Zone::Popup => {
            glow(cv, r, r.l as f32 + r.w() as f32 * 0.15, r.t as f32 - 10.0 * s, 300.0 * s, 160.0 * s, if dark { Rgba(255, 238, 210, 12) } else { Rgba(255, 255, 255, 120) }, None);
        }
        Zone::Nav | Zone::Flyout => {}
    }
}
