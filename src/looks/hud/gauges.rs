//! Signal HUD instruments: the hatched level bar, the tick ring, the contour chart and the plain
//! condensed numeral. All of them are called per frame by `Canvas::{meter, ring, spark_dir, numeral}`.

use super::prim::*;
use crate::looks::RingSpec;
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use windows_sys::Win32::Graphics::Gdi::HFONT;

/// A big number, plain: no unlit ghost digits behind it, the condensed face does the work.
pub fn numeral(cv: &mut Canvas, font: HFONT, s: &str, x: i32, y: i32, c: Rgba) -> Option<i32> {
    Some(cv.text(font, s, x, y, c))
}

/// Level bar: a 1 px outline round a hatched track, the value as a solid signal bar.
pub fn meter(cv: &mut Canvas, r: Rect, frac: f32, lit: Rgba, track: Rgba) -> bool {
    let tk = tk();
    let h = r.h();
    let inner = if h >= 6 { Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 } } else { r };
    if h >= 6 {
        frame(cv, r, 1, line(&tk));
    }
    if h >= 4 {
        hatch(cv, inner, track_ink(&tk), (4 + h / 6).clamp(5, 10));
    } else {
        cv.fill_rect(inner, track);
    }
    let frac = frac.clamp(0.0, 1.0);
    let w = (inner.w() as f32 * frac).round() as i32;
    let w = if frac > 0.0 { w.max(1) } else { 0 };
    if w > 0 {
        cv.fill_rect(Rect { r: inner.l + w, ..inner }, lit);
        // The leading edge: a hairline in the plate ink, like the needle of a gauge (tall bars only).
        if h >= 9 && w < inner.w() && w > 2 {
            cv.fill_rect(Rect { l: inner.l + w - 1, r: inner.l + w, ..inner }, tk.panel.with_a(110));
        }
    }
    true
}

/// A tick ring: radial ticks (long and bright when lit, short and faint when not), starting at
/// 12 o'clock. A call with the whole ring in a faint colour is the track and draws only the faint
/// ticks, so track + value draw the same ticks twice and the lit ones win.
pub fn ring(cv: &mut Canvas, s: RingSpec) -> bool {
    let tk = tk();
    // Too small for ticks: the plain thin ring.
    if s.r < 10.0 {
        cv.ring_in(s.cx, s.cy, s.r, s.thick.min(s.r * 0.35), s.frac, s.c, crate::look::Look::Bento);
        return true;
    }
    let tau = std::f32::consts::TAU;
    let mid = s.r - s.thick / 2.0;
    let n = ((tau * mid / 5.2).round() as i32).clamp(20, 72);
    let track = s.frac >= 0.999 && s.c.3 < 160;
    let (len_on, len_off) = (s.thick.max(3.0), (s.thick * 0.55).max(2.0));
    let (w_on, w_off) = ((s.thick * 0.2).clamp(1.5, 3.0), 1.0f32);
    let lit = if track { 0 } else { ((s.frac.clamp(0.0, 1.0) * n as f32).round() as i32).max(if s.frac > 0.004 { 1 } else { 0 }) };
    let off_c = tk.dim.with_a(110);
    for i in 0..n {
        let a = i as f32 / n as f32 * tau - std::f32::consts::FRAC_PI_2;
        let (ca, sa) = (a.cos(), a.sin());
        let on = i < lit;
        if !on && !track {
            // Unlit ticks come from the track call; a value call over a missing track still shows them.
            continue;
        }
        let head = on && i == lit - 1 && lit < n;
        let len = if on { len_on * if head { 1.0 } else { 0.92 } } else { len_off };
        let (r0, r1) = (s.r - len, s.r);
        let col = if on { s.c } else { off_c };
        let w = if on { w_on } else { w_off };
        cv.stroke_poly(&[(s.cx + ca * r0, s.cy + sa * r0), (s.cx + ca * r1, s.cy + sa * r1)], w, |_, _| col);
    }
    true
}

/// The highest point of a drawn chart: pixel position and the value (0..1).
#[derive(Clone, Copy, Debug)]
pub struct Peak {
    pub x: i32,
    pub y: i32,
    pub v: f32,
}

/// The contour chart (`Canvas::spark_dir`): dashed quarter lines, a hatched area under the trace and
/// the trace itself in 1.6 px. A spike of 92 % or more that is the highest point of a chart of a
/// useful size gets the reticle (crosshair lock) of the incident dossier.
pub fn spark(cv: &mut Canvas, r: Rect, data: &[f32], c: Rgba, down: bool) -> bool {
    if data.is_empty() || r.w() < 4 || r.h() < 4 {
        return false;
    }
    let tk = tk();
    if let Some(pk) = plot(cv, r, data, c, down) {
        let (w, h) = (r.w(), r.h());
        if h >= 48 && w >= 120 && !down && pk.v >= 0.92 && pk.x > r.l + 2 && pk.x < r.r - 2 {
            reticle(cv, pk.x, pk.y, (h as f32 * 0.11).clamp(5.0, 9.0) as i32, c, tk.fg.with_a(120), r);
        }
    }
    true
}

/// Draw the chart and report where its highest point is (the dossier puts its lock there).
pub fn plot(cv: &mut Canvas, r: Rect, data: &[f32], c: Rgba, down: bool) -> Option<Peak> {
    let n = data.len();
    if n == 0 || r.w() < 4 || r.h() < 4 {
        return None;
    }
    let tk = tk();
    let (w, h) = (r.w(), r.h());
    // Quarter lines (dashed, faint).
    if h >= 28 {
        let q = tk.fg.with_a(40);
        for f in [1, 2, 3] {
            let y = if down { r.t + h * f / 4 } else { r.b - h * f / 4 };
            dash_h(cv, r.l, r.r, y, 2, 3, q);
        }
    }
    // The curve, one value per column (linear between samples, right aligned like the old chart).
    let hh = h as f32;
    let value_at = |i: i32| -> f32 {
        let pos = (n as f32 - 1.0) * (i as f32 / (w - 1).max(1) as f32);
        let a = data[pos.floor() as usize];
        let b = data[(pos.ceil() as usize).min(n - 1)];
        (a + (b - a) * pos.fract()).clamp(0.0, 1.0)
    };
    let mut tops = Vec::with_capacity(w as usize);
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(w as usize);
    let inset = (hh * 0.04).max(1.0);
    let mut peak = Peak { x: r.l, y: r.b, v: -1.0 };
    for i in 0..w {
        let v = value_at(i);
        let y = if down { r.t as f32 + inset + (hh - 2.0 * inset) * v } else { r.b as f32 - inset - (hh - 2.0 * inset) * v };
        pts.push((r.l as f32 + i as f32 + 0.5, y));
        tops.push(y.round() as i32);
        if v > peak.v {
            peak = Peak { x: r.l + i, y: y.round() as i32, v };
        }
    }
    let ink = c.with_a((c.3 as u32 * 175 / 255) as u8);
    // Area (hatched): below the trace, or above it when hanging from the top.
    if down {
        cv.shade(r, |x, y| {
            let i = (x - r.l) as usize;
            (tops.get(i).is_some_and(|&t| y <= t) && (x + y).rem_euclid((4 + h / 30).clamp(5, 10)) == 0).then_some((ink, 1.0))
        });
    } else {
        hatch_cols(cv, r, &tops, ink, (4 + h / 30).clamp(5, 10));
    }
    cv.stroke_poly(&pts, if h >= 60 { 1.8 } else { 1.5 }, |_, _| c);
    Some(peak)
}

/// Brackets round (cx, cy) with dotted crosshair lines to the edges of `bounds`, a centre square.
pub fn reticle(cv: &mut Canvas, cx: i32, cy: i32, rad: i32, mark: Rgba, line: Rgba, bounds: Rect) {
    let gap = rad + 3;
    dash_v(cv, cx, bounds.t, (cy - gap).max(bounds.t), 2, 3, line);
    dash_v(cv, cx, (cy + gap).min(bounds.b), bounds.b, 2, 3, line);
    dash_h(cv, bounds.l, (cx - gap).max(bounds.l), cy, 2, 3, line);
    dash_h(cv, (cx + gap).min(bounds.r), bounds.r, cy, 2, 3, line);
    brackets(cv, Rect { l: cx - rad, t: cy - rad, r: cx + rad, b: cy + rad }, (rad * 2 / 3).max(3), 2, mark);
    cv.fill_rect(Rect { l: cx - 2, t: cy - 2, r: cx + 2, b: cy + 2 }, mark);
}
