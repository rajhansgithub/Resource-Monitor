//! Signal HUD controls: square plates, 1 px lines, the signal orange for state. The label stays the
//! caller's (it was chosen for `ControlPaint::fill`, which this keeps as the plate colour).

use super::prim::*;
use crate::looks::{ControlKind, ControlPaint};
use crate::render::Canvas;
use crate::util::Rect;

pub fn control(cv: &mut Canvas, p: &ControlPaint) -> bool {
    let tk = p.tk;
    let r = p.rect;
    if r.is_empty() {
        return true;
    }
    let s = p.scale;
    let sig = signal(tk);
    let th = if s >= 1.4 { 2 } else { 1 };
    let dim = |c: crate::render::Rgba| if p.enabled { c } else { fade(c, 0.5) };
    match p.kind {
        ControlKind::Button { accent } => {
            if accent {
                // The primary plate keeps the caller's accent fill (its label is chosen for it).
                let f = if p.pressed { p.fill.mix(tk.fg, 0.1) } else { p.fill };
                cv.fill_rect(r, f);
                if p.hover || p.focus {
                    // Brackets just outside, in the page ink: the orange plate would swallow them.
                    let o = px(2.0, s);
                    brackets(cv, Rect { l: r.l - o, t: r.t - o, r: r.r + o, b: r.b + o }, px(6.0, s), th, tk.fg);
                }
            } else {
                cv.fill_rect(r, p.fill);
                let edge = if p.enabled && (p.hover || p.pressed || p.focus) { sig } else { dim(line(tk)) };
                frame(cv, r, 1, edge);
                if p.enabled && (p.hover || p.focus) {
                    brackets(cv, r, px(5.0, s), th, if p.focus && !p.hover { tk.fg } else { sig });
                }
            }
        }
        ControlKind::Field => {
            cv.fill_rect(r, p.fill);
            frame(cv, r, 1, dim(if p.focus || p.hover { tk.fg.with_a(0x90) } else { line(tk) }));
            if p.focus {
                cv.fill_rect(Rect { t: r.b - 2, ..r }, sig);
            }
        }
        ControlKind::Chip => {
            cv.fill_rect(r, p.fill);
            frame(cv, r, 1, dim(if p.selected || p.hover { sig } else { line(tk) }));
        }
        ControlKind::Row => {
            cv.fill_rect(r, p.fill);
            if p.selected {
                frame(cv, r, 1, sig);
            }
            if p.selected || p.hover {
                cv.fill_rect(Rect { r: r.l + 2, t: r.t + 3, b: r.b - 3, ..r }, sig);
            }
        }
        ControlKind::Card => {
            cv.fill_rect(r, p.fill);
            frame(cv, r, 1, p.border);
        }
        ControlKind::Toggle { on } => {
            // A square switch: signal outline when on with the slab at the live end, hatched when off.
            let g = px(3.0, s).max(2);
            let k = (r.h() - 2 * g).max(4);
            let wide = if p.pressed && p.enabled { k + g } else { k };
            cv.fill_rect(r, if p.hover && p.enabled { tk.raised } else { tk.panel });
            if !on {
                hatch(cv, Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 }, fade(track_ink(tk), 0.45), px(4.0, s));
            }
            frame(cv, r, 1, dim(if on { sig } else if p.hover { tk.fg } else { line(tk) }));
            let x = if on { r.r - g - wide } else { r.l + g };
            let slab = Rect { l: x, t: r.t + g, r: x + wide, b: r.t + g + k };
            cv.fill_rect(slab, if !p.enabled { tk.off } else if on { sig } else { tk.dim });
            if p.enabled && (p.hover || p.focus) {
                brackets(cv, Rect { l: r.l - 2, t: r.t - 2, r: r.r + 2, b: r.b + 2 }, px(4.0, s), th, if p.focus && !p.hover { tk.fg } else { sig });
            }
        }
        ControlKind::Fader { pm, a, b, dragging } => {
            // A ruler: ticks every tenth, a solid signal run to a square slab with a crosshair mark.
            let cy = (r.t + r.b) / 2;
            let cx = a + ((b - a) as f32 * pm as f32 / 1000.0).round() as i32;
            let rail = Rect { l: a - px(2.0, s), t: cy - 1, r: b + px(2.0, s), b: cy + 1 };
            hatch(cv, Rect { t: cy - px(3.0, s), b: cy + px(3.0, s), ..rail }, fade(track_ink(tk), 0.8), px(4.0, s));
            cv.fill_rect(rail, dim(line(tk)));
            if p.enabled && cx > rail.l {
                cv.fill_rect(Rect { r: cx, t: cy - px(2.0, s) / 2 - 1, b: cy + px(2.0, s) / 2 + 1, ..rail }, sig);
            }
            for k in 0..=10 {
                let x = a + (b - a) * k / 10;
                let len = if k % 5 == 0 { px(6.0, s) } else { px(3.0, s) };
                cv.fill_rect(Rect { l: x, t: cy - px(8.0, s) - len, r: x + 1, b: cy - px(8.0, s) }, dim(fade(tk.dim, 0.6)));
            }
            let (tw, thh) = (px(10.0, s), px(18.0, s));
            let slab = Rect { l: cx - tw / 2, t: cy - thh / 2, r: cx - tw / 2 + tw, b: cy - thh / 2 + thh };
            cv.fill_rect(slab, if !p.enabled { tk.off } else if dragging || p.hover { sig.mix(tk.fg, 0.18) } else { sig });
            cv.fill_rect(Rect { l: slab.l + px(2.0, s), t: cy, r: slab.r - px(2.0, s), b: cy + 1 }, tk.on_accent);
            if p.enabled && (dragging || p.hover || p.focus) {
                brackets(cv, Rect { l: slab.l - px(3.0, s), t: slab.t - px(3.0, s), r: slab.r + px(3.0, s), b: slab.b + px(3.0, s) }, px(4.0, s), th, if p.focus && !dragging && !p.hover { tk.fg } else { sig });
            }
        }
        ControlKind::Nav => {
            // The page you are on: a raised plate, a solid signal bar on the left and brackets; the
            // pointer: the brackets alone.
            if p.selected && !p.pressed {
                cv.fill_rect(r, p.fill);
                cv.fill_rect(Rect { r: r.l + px(3.0, s), t: r.t + px(4.0, s), b: r.b - px(4.0, s), ..r }, sig);
                brackets(cv, r, px(5.0, s), th, sig);
            } else {
                if p.pressed {
                    cv.fill_rect(r, tk.raised2);
                }
                brackets(cv, r, px(5.0, s), th, if p.pressed { sig } else { fade(sig, 0.75) });
            }
        }
    }
    true
}
