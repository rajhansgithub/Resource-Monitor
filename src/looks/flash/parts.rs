//! The parts every page is made of, in Flash's idiom: plain big numbers with a hard hue echo, segment
//! bars, slit rings with an orbit, stepped pixel charts, notched buttons.

use super::gfx::*;
use super::*;

const TAU: f32 = std::f32::consts::TAU;

// ------------------------------------------------------------------ numerals

/// Big numbers: plain Unbounded (never dithered, never pixel-broken: READABILITY A). From 36 px of line
/// height up, a hard hue echo sits two pixels down-right of the glyphs (the misregistered CRT print).
pub fn numeral(cv: &mut Canvas, font: HFONT, s: &str, x: i32, y: i32, c: Rgba) -> Option<i32> {
    let h = cv.measure(font, "0").1;
    if h >= 36 {
        let o = (h / 18).max(2);
        let hu = hue();
        cv.text(font, s, x + o, y + o, hu.hm);
    }
    Some(cv.text(font, s, x, y, c))
}

// ------------------------------------------------------------------ meters

/// A level bar of stepped segments (the prototype's `.sb`: 6 on, 2 off), beside the number, never behind it.
pub fn meter(cv: &mut Canvas, r: Rect, frac: f32, lit: Rgba, track: Rgba) -> bool {
    if r.w() < 4 || r.h() < 2 {
        return false;
    }
    let seg = ((r.h() as f32 * 0.9).round() as i32).clamp(3, 9);
    let gap = (seg / 3).max(1);
    let n = ((r.w() + gap) / (seg + gap)).max(1);
    let sw = (r.w() - gap * (n - 1)) as f32 / n as f32;
    let frac = frac.clamp(0.0, 1.0);
    let mut on = (frac * n as f32).round() as i32;
    if frac > 0.004 && on == 0 {
        on = 1;
    }
    for k in 0..n {
        let x0 = r.l + (k as f32 * (sw + gap as f32)).round() as i32;
        let x1 = r.l + (k as f32 * (sw + gap as f32) + sw).round() as i32;
        cv.fill_rect(Rect { l: x0, r: x1.max(x0 + 1), ..r }, if k < on { lit } else { track });
    }
    true
}

// ------------------------------------------------------------------ rings

/// Slit ring (the prototype's radial barcode): the value lights whole slits, from 12 o'clock clockwise.
/// A big ring gets a hairline orbit just outside, and a small square satellite at the end of its arc.
pub fn ring(cv: &mut Canvas, s: RingSpec) -> bool {
    let RingSpec { cx, cy, r, thick, frac, c } = s;
    if thick < 2.4 || r < 9.0 {
        // Too fine for slits (the taskbar meters): the plain smooth ring, square-ended look kept by the colour.
        cv.ring_in(cx, cy, r, thick, frac, c, Look::Bento);
        return true;
    }
    let half = thick / 2.0;
    let mid = r - half;
    let ri = r - thick;
    let n = ((TAU * mid) / (thick * 0.62).max(2.4)).round().clamp(18.0, 96.0);
    let ni = n as i32;
    let frac = frac.clamp(0.0, 1.0);
    let mut lit = (frac * n).round() as i32;
    if frac > 0.003 && lit == 0 {
        lit = 1;
    }
    if lit <= 0 {
        return true;
    }
    let slot = TAU * mid / n;
    let duty = 0.58f32;
    let bb = rect(
        (cx - r - 1.0).floor() as i32,
        (cy - r - 1.0).floor() as i32,
        (cx + r + 2.0).ceil() as i32,
        (cy + r + 2.0).ceil() as i32,
    );
    let (lo2, hi2) = (((ri - 1.0).max(0.0)).powi(2), (r + 1.0).powi(2));
    cv.shade(bb, |x, y| {
        let dx = x as f32 + 0.5 - cx;
        let dy = y as f32 + 0.5 - cy;
        let d2 = dx * dx + dy * dy;
        if d2 < lo2 || d2 > hi2 {
            return None;
        }
        let radial = (half - (d2.sqrt() - mid).abs() + 0.5).clamp(0.0, 1.0);
        if radial <= 0.0 {
            return None;
        }
        let a = dx.atan2(-dy);
        let a = if a < 0.0 { a + TAU } else { a };
        let t = a / TAU * n;
        let k = t.floor();
        if k as i32 >= lit.min(ni) {
            return None;
        }
        let f = t - k;
        let ang = (f.min(duty - f) * slot + 0.5).clamp(0.0, 1.0);
        (ang > 0.0).then_some((c, radial * ang))
    });
    if r >= 28.0 {
        let or = r + 3.5;
        if c.3 < 120 {
            // The track call: the faint orbit.
            cv.stroke_arc(cx, cy, or, 1.0, 0.0, TAU, c.with_a((c.3 as u32 * 2).min(255) as u8));
        } else if frac < 0.995 {
            // The value call: the satellite at the end of the arc.
            let a = frac * TAU - std::f32::consts::FRAC_PI_2;
            let (sx, sy) = (cx + or * a.cos(), cy + or * a.sin());
            let q = 2;
            cv.fill_rect(rect(sx as i32 - q, sy as i32 - q, sx as i32 + q + 1, sy as i32 + q + 1), c);
        }
    }
    true
}

// ------------------------------------------------------------------ charts

/// A stepped pixel chart: columns of square cells, the top cell bright. `data` oldest first, 0..1.
pub fn spark(cv: &mut Canvas, r: Rect, data: &[f32], c: Rgba, down: bool) -> bool {
    let (w, h) = (r.w(), r.h());
    if w < 8 || h < 6 || data.is_empty() {
        return false;
    }
    let cell = (h / 14).clamp(2, 5);
    let colw = cell + (cell / 3).max(1);
    let n = ((w + colw - 1) / colw).max(1);
    let body = alpha(c, 0.30);
    let len = data.len();
    for i in 0..n {
        let pos = if n > 1 { (len - 1) as f32 * i as f32 / (n - 1) as f32 } else { 0.0 };
        let a = data[pos.floor() as usize];
        let b = data[(pos.ceil() as usize).min(len - 1)];
        let v = (a + (b - a) * pos.fract()).clamp(0.0, 1.0);
        let cells = ((v * h as f32) / cell as f32).ceil() as i32;
        let hh = if v > 0.004 { (cells.max(1) * cell).min(h) } else { 0 };
        if hh == 0 {
            continue;
        }
        let x0 = r.l + i * colw;
        let x1 = (x0 + colw - 1).min(r.r);
        if down {
            cv.fill_rect(rect(x0, r.t, x1, r.t + hh), body);
            cv.fill_rect(rect(x0, r.t + hh - cell, x1, r.t + hh), c);
        } else {
            cv.fill_rect(rect(x0, r.b - hh, x1, r.b), body);
            cv.fill_rect(rect(x0, r.b - hh, x1, r.b - hh + cell), c);
        }
    }
    true
}

// ------------------------------------------------------------------ controls

/// Notched buttons, fields, chips, rows and cards. Labels are the caller's.
pub fn control(cv: &mut Canvas, p: &ControlPaint) -> bool {
    let tk = p.tk;
    let n = step(p.scale);
    let hu = hue();
    let r = p.rect;
    let lighten = tk.on(tk.accent_fill) == tk.dark_ink();
    // Hover and press move the fill away from the ink, so the label keeps its contrast.
    let shift = |c: Rgba, k: f32| if lighten { c.mix(tk.fg, k) } else { c.mix(tk.bg, k) };
    match p.kind {
        ControlKind::Button { accent } => {
            if !p.enabled {
                stp_fill(cv, r, n, tk.panel);
                stp_outline(cv, r, n, 1, tk.off);
            } else if accent {
                let f = if p.pressed {
                    shift(p.fill, 0.24)
                } else if p.hover {
                    shift(p.fill, 0.14)
                } else {
                    p.fill
                };
                stp_fill(cv, r, n, f);
            } else {
                let ground = if p.pressed { tk.raised2 } else if p.hover { tk.raised } else { tk.bg };
                stp_fill(cv, r, n, ground);
                stp_outline(cv, r, n, 1, if p.hover || p.pressed { hu.hi } else { hu.h.mix(tk.bg, 0.25) });
            }
        }
        ControlKind::Field => {
            stp_fill(cv, r, n, tk.well);
            stp_outline(cv, r, n, 1, if p.focus || p.hover { hu.hi } else { hu.hm });
        }
        ControlKind::Chip => {
            let c = n.min(2);
            if p.selected {
                stp_fill(cv, r, c, hu.h);
            } else {
                stp_fill(cv, r, c, if p.hover { tk.raised2 } else { tk.raised });
                stp_outline(cv, r, c, 1, hu.hm);
            }
        }
        ControlKind::Row => {
            let f = if p.selected { hu.hd } else if p.hover { tk.raised } else { tk.panel };
            cv.fill_rect(r, f);
            cv.fill_rect(rect(r.l, r.b - 1, r.r, r.b), tk.border);
            if p.selected {
                cv.fill_rect(rect(r.l, r.t, r.l + px(p.scale, 3.0).max(2), r.b), hu.h);
            }
        }
        ControlKind::Toggle { on } => {
            // The prototype's `.tg`: a square box, a square knob; on = the bright outline and the hue knob.
            let g = px(p.scale, 3.0).max(2);
            let k = (r.h() - 2 * g).max(4);
            let wide = if p.pressed && p.enabled { k + g } else { k };
            let (line, knob) = if !p.enabled {
                (tk.off, tk.off)
            } else if on {
                (hu.hi, hu.h)
            } else {
                (if p.hover { tk.fg } else { tk.dim }, tk.dim)
            };
            cv.fill_rect(r, if p.hover && p.enabled { tk.raised } else { tk.panel });
            stp_outline(cv, r, 0, 1, line);
            let x = if on { r.r - g - wide } else { r.l + g };
            cv.fill_rect(rect(x, r.t + g, x + wide, r.t + g + k), knob);
        }
        ControlKind::Card => {
            stp_fill(cv, r, n, tk.panel);
            stp_outline(cv, r, n, 1, tk.border2);
        }
        ControlKind::Fader { pm, a, b, dragging } => {
            // The prototype's slider: a notched track with a stepped fill and a square thumb, in the page hue.
            let cy = (r.t + r.b) / 2;
            let cx = a + ((b - a) as f32 * pm as f32 / 1000.0).round() as i32;
            let th = px(p.scale, 6.0).max(4);
            let rail = rect(a - px(p.scale, 3.0), cy - th / 2, b + px(p.scale, 3.0), cy - th / 2 + th);
            stp_fill(cv, rail, n.min(2), if p.enabled { tk.well } else { tk.track });
            stp_outline(cv, rail, n.min(2), 1, if p.enabled { hu.hm } else { tk.off });
            if p.enabled && cx > rail.l {
                // Stepped fill: 6 on, 2 off.
                let (seg, gap) = (px(p.scale, 6.0).max(3), px(p.scale, 2.0).max(1));
                let mut x = rail.l + 1;
                while x < cx.min(rail.r - 1) {
                    let x1 = (x + seg).min(cx).min(rail.r - 1);
                    cv.fill_rect(rect(x, rail.t + 1, x1, rail.b - 1), hu.h);
                    x += seg + gap;
                }
            }
            let sz = px(p.scale, 18.0);
            let grow = if dragging && p.enabled { px(p.scale, 3.0) } else { 0 };
            let thumb = rect(cx - (sz + grow) / 2, cy - (sz + grow) / 2, cx - (sz + grow) / 2 + sz + grow, cy - (sz + grow) / 2 + sz + grow);
            let c = if !p.enabled { tk.off } else if p.hover || dragging { hu.hi } else { hu.h };
            stp_fill(cv, thumb, n, c);
            stp_outline(cv, thumb, n, 1, tk.bg);
            cv.fill_rect(rect(thumb.l + thumb.w() / 2 - 1, thumb.t + px(p.scale, 4.0), thumb.l + thumb.w() / 2 + 1, thumb.b - px(p.scale, 4.0)), tk.on(c));
        }
        ControlKind::Nav => {
            // The page you are on is flooded with the page's hue (the whole look is that hue), the ink on it
            // is black; a hovered row is outlined in it.
            if p.selected && !p.pressed {
                stp_fill(cv, r, n, hu.h);
            } else if p.pressed {
                stp_fill(cv, r, n, hu.hd);
            } else {
                stp_fill(cv, r, n, tk.raised);
                stp_outline(cv, r, n, 1, hu.hm);
            }
        }
    }
    if p.focus {
        let q = Rect { l: r.l - 3, t: r.t - 3, r: r.r + 3, b: r.b + 3 };
        stp_outline(cv, q, n + 1, 2, tk.fg);
    }
    true
}
