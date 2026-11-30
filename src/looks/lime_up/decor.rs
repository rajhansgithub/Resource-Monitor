//! Lime Terminal Upgraded: signature details in non-text zones (pane corner ticks, the dot-grid
//! glow behind pages, the gutter ruler of the navigation pane) and the control surfaces.

use super::super::{ControlKind, ControlPaint, DecorCtx, Zone};
use crate::look::Tokens;
use crate::render::{Canvas, Rgba};
use crate::util::Rect;

/// The lime of marks in this mode: the bright lime on dark panes, the deep lime on light ones.
pub fn mark(tk: &Tokens) -> Rgba {
    if tk.dark {
        tk.accent_fill
    } else {
        tk.accent
    }
}

fn al(c: Rgba, k: f32) -> Rgba {
    c.with_a((c.3 as f32 * k).clamp(0.0, 255.0).round() as u8)
}

/// L-shaped ticks in the four corners of `r` (a terminal pane's corner brackets).
pub fn ticks(cv: &mut Canvas, r: Rect, len: i32, th: i32, c: Rgba) {
    for (x, y, dx, dy) in [(r.l, r.t, 1, 1), (r.r, r.t, -1, 1), (r.l, r.b, 1, -1), (r.r, r.b, -1, -1)] {
        let hl = if dx > 0 { x } else { x - len };
        let ht = if dy > 0 { y } else { y - th };
        cv.fill_rect(Rect { l: hl, t: ht, r: hl + len, b: ht + th }, c);
        let vl = if dx > 0 { x } else { x - th };
        let vt = if dy > 0 { y } else { y - len };
        cv.fill_rect(Rect { l: vl, t: vt, r: vl + th, b: vt + len }, c);
    }
}

pub fn decor(cv: &mut Canvas, ctx: &DecorCtx) {
    let (r, tk, sc) = (ctx.rect, ctx.tk, ctx.scale);
    let s = |v: f32| ((v * sc).round() as i32).max(1);
    let lime = mark(tk);
    match ctx.zone {
        Zone::Card => {
            if r.w() < s(60.0) || r.h() < s(36.0) {
                return;
            }
            ticks(cv, r, s(7.0), s(1.0), al(lime, if tk.dark { 0.60 } else { 0.75 }));
            // The pane's title tab: a short bright rule on the top edge.
            cv.fill_rect(Rect { l: r.l + s(14.0), t: r.t, r: r.l + s(14.0) + s(22.0), b: r.t + s(2.0) }, al(lime, 0.9));
        }
        Zone::Widget => {
            ticks(cv, r, s(4.0), s(1.0), al(lime, 0.75));
        }
        Zone::Popup => {
            ticks(cv, r, s(8.0), s(1.0), al(lime, 0.7));
            cv.fill_rect(Rect { l: r.l + s(16.0), t: r.t, r: r.l + s(16.0) + s(28.0), b: r.t + s(2.0) }, al(lime, 0.9));
        }
        Zone::Flyout => {
            ticks(cv, r, s(8.0), s(2.0), al(lime, 0.9));
        }
        Zone::Nav => {
            // A gutter ruler on the pane's right edge: a tick every 8 px, longer every fourth.
            let step = s(8.0);
            let x = r.r - 1;
            let mut y = r.t + step;
            let mut i = 1;
            while y < r.b {
                let (len, a) = if i % 4 == 0 { (s(6.0), 0.28) } else { (s(3.0), 0.14) };
                cv.fill_rect(Rect { l: x - len, t: y, r: x + 1, b: y + 1 }, al(lime, a));
                y += step;
                i += 1;
            }
            cv.fill_rect(Rect { l: x, t: r.t, r: x + 1, b: r.b }, al(lime, 0.22));
        }
        Zone::Page(_) => {
            // Phosphor bloom as a dot grid: faint lime dots that thin out from the top-left and
            // bottom-right corners of the page (behind the cards, so it shows in the gutters only).
            let pitch = s(10.0);
            let d = if sc >= 1.5 { 2 } else { 1 };
            let peak = if tk.dark { 0.30 } else { 0.40 };
            for (ox, oy, rad, k) in [(r.l, r.t, 560.0 * sc, 1.0f32), (r.r, r.b, 420.0 * sc, 0.6)] {
                let n = (rad / pitch as f32) as i32 + 1;
                let sx = if ox == r.l { 1 } else { -1 };
                let sy = if oy == r.t { 1 } else { -1 };
                for gy in 0..n {
                    for gx in 0..n {
                        let (dx, dy) = ((gx * pitch) as f32, (gy * pitch) as f32);
                        let f = 1.0 - (dx * dx + dy * dy).sqrt() / rad;
                        if f <= 0.0 {
                            continue;
                        }
                        let (x, y) = (ox + sx * gx * pitch, oy + sy * gy * pitch);
                        if x < r.l || x >= r.r || y < r.t || y >= r.b {
                            continue;
                        }
                        cv.fill_rect(Rect { l: x, t: y, r: x + d, b: y + d }, al(lime, peak * k * f * f));
                    }
                }
            }
        }
    }
}

/// Control surfaces (the label stays the caller's, in the ink it picked for `p.fill`).
pub fn control(cv: &mut Canvas, p: &ControlPaint) -> bool {
    let tk = p.tk;
    let s = |v: f32| ((v * p.scale).round() as i32).max(1);
    let lime = mark(tk);
    let r = p.rect;
    match p.kind {
        ControlKind::Button { accent } => {
            if accent {
                // The primary command: solid lime (the caller's fill), pressed darker, hover lighter.
                let f = if p.pressed {
                    p.fill.mix(Rgba(0, 0, 0, 255), 0.18)
                } else if p.hover {
                    p.fill.mix(Rgba(255, 255, 255, 255), 0.14)
                } else {
                    p.fill
                };
                cv.fill_rect(r, f);
                let ink = tk.on(p.fill).with_a(150);
                ticks(cv, Rect { l: r.l + s(2.0), t: r.t + s(2.0), r: r.r - s(2.0), b: r.b - s(2.0) }, s(3.0), s(1.0), ink);
            } else {
                // A bracketed command: the caller's fill, lime hairline, brackets lit on hover.
                cv.fill_rect(r, p.fill);
                if p.hover || p.pressed {
                    cv.fill_rect(r, al(lime, if p.pressed { 0.16 } else { 0.09 }));
                }
                let line = if !p.enabled {
                    p.border
                } else if p.hover || p.pressed || p.focus {
                    al(lime, 0.95)
                } else {
                    al(lime, if tk.dark { 0.38 } else { 0.55 })
                };
                cv.stroke_round(r, 0.0, line);
                if p.enabled && (p.hover || p.pressed || p.focus) {
                    ticks(cv, r, s(5.0), s(2.0), lime);
                }
            }
            if p.focus {
                cv.stroke_round(Rect { l: r.l - 2, t: r.t - 2, r: r.r + 2, b: r.b + 2 }, 0.0, tk.fg.with_a(200));
            }
            true
        }
        ControlKind::Field => {
            cv.fill_rect(r, if p.enabled { tk.well } else { p.fill });
            let line = if p.focus { lime } else if p.hover { al(lime, 0.6) } else { p.border };
            cv.stroke_round(r, 0.0, line);
            if p.focus {
                cv.fill_rect(Rect { l: r.l, t: r.b - s(2.0), r: r.r, b: r.b }, lime);
            }
            true
        }
        ControlKind::Row => {
            cv.fill_rect(r, p.fill);
            if p.selected || p.hover {
                cv.fill_rect(r, al(lime, if p.selected { 0.18 } else { 0.10 }));
                cv.fill_rect(Rect { l: r.l, t: r.t, r: r.l + s(2.0), b: r.b }, lime);
            }
            true
        }
        ControlKind::Chip => {
            // A bracket chip: the plain one is a lime hairline on the well, the active one a solid lime block.
            if p.selected {
                cv.fill_rect(r, if p.hover { p.fill.mix(Rgba(255, 255, 255, 255), 0.14) } else { p.fill });
                ticks(cv, Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 }, s(3.0), s(1.0), tk.on(p.fill).with_a(150));
            } else {
                cv.fill_rect(r, tk.well);
                cv.stroke_round(r, 0.0, if p.hover { al(lime, 0.7) } else { al(lime, if tk.dark { 0.30 } else { 0.45 }) });
            }
            true
        }
        ControlKind::Card => {
            cv.fill_rect(r, p.fill);
            cv.stroke_round(r, 0.0, p.border);
            true
        }
        ControlKind::Toggle { on } => {
            // A switch as a terminal flag: a square track, a solid lime block that sits at the live end.
            let en = p.enabled;
            cv.fill_rect(r, if on && en { al(lime, 0.20) } else { tk.well });
            let line = if !en { p.border } else if on || p.hover { al(lime, 0.95) } else { al(lime, if tk.dark { 0.40 } else { 0.55 }) };
            cv.stroke_round(r, 0.0, line);
            let g = s(3.0);
            let k = (r.h() - 2 * g).max(4);
            let kw = if p.pressed && en { k + g } else { k };
            let x = if on { r.r - g - kw } else { r.l + g };
            cv.fill_rect(Rect { l: x, t: r.t + g, r: x + kw, b: r.t + g + k }, if !en { tk.off } else if on { lime } else { tk.dim });
            if on && en {
                // The "lit" prompt tick on the empty side.
                ticks(cv, Rect { l: r.l + g + 1, t: r.t + g + 1, r: r.r - kw - g * 2 - 1, b: r.b - g - 1 }, s(3.0), s(1.0), al(lime, 0.55));
            }
            true
        }
        ControlKind::Fader { pm, a, b, dragging } => {
            // A dotted rail (the dot-matrix rows of the bars), lit up to a block thumb with a tick crown.
            let en = p.enabled;
            let cy = (r.t + r.b) / 2;
            let cx = a + ((b - a) as f32 * pm as f32 / 1000.0).round() as i32;
            let (d, pitch) = (s(2.0), s(5.0));
            let mut x = a - s(2.0);
            while x < b + s(2.0) {
                let lit = x < cx && en;
                cv.fill_rect(Rect { l: x, t: cy - d / 2, r: x + d, b: cy - d / 2 + d }, if lit { lime } else { al(tk.dim, 0.45) });
                x += pitch;
            }
            // Scale: a tick above the rail every tenth.
            for k in 0..=10 {
                let tx = a + (b - a) * k / 10;
                let len = if k % 5 == 0 { s(5.0) } else { s(3.0) };
                cv.fill_rect(Rect { l: tx, t: cy - s(7.0) - len, r: tx + 1, b: cy - s(7.0) }, al(tk.dim, 0.5));
            }
            let (tw, th) = (s(10.0), s(18.0));
            let thumb = Rect { l: cx - tw / 2, t: cy - th / 2, r: cx - tw / 2 + tw, b: cy - th / 2 + th };
            let fill = if !en { tk.off } else if dragging || p.hover { lime.mix(Rgba(255, 255, 255, 255), 0.14) } else { lime };
            cv.fill_rect(thumb, fill);
            ticks(cv, inflate_r(thumb, s(2.0)), s(3.0), s(1.0), if en { al(lime, 0.9) } else { al(tk.off, 0.9) });
            if p.focus {
                cv.stroke_round(inflate_r(thumb, s(5.0)), 0.0, tk.fg.with_a(200));
            }
            true
        }
        ControlKind::Nav => {
            // The page you are on: a lit strip with the cursor block on the left; the pointer: a faint wash.
            if p.selected && !p.pressed {
                cv.fill_rect(r, p.fill);
                cv.fill_rect(r, al(lime, 0.10));
                cv.fill_rect(Rect { l: r.l, t: r.t + s(3.0), r: r.l + s(3.0), b: r.b - s(3.0) }, lime);
                ticks(cv, Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 }, s(4.0), s(1.0), al(lime, 0.55));
            } else {
                cv.fill_rect(r, al(lime, if p.pressed { 0.18 } else { 0.08 }));
                if p.hover || p.pressed {
                    cv.fill_rect(Rect { l: r.l, t: r.t + s(6.0), r: r.l + s(2.0), b: r.b - s(6.0) }, al(lime, 0.6));
                }
            }
            true
        }
    }
}

fn inflate_r(r: Rect, d: i32) -> Rect {
    Rect { l: r.l - d, t: r.t - d, r: r.r + d, b: r.b + d }
}
