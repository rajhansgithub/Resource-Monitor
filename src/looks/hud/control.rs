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
        ControlKind::Toggle { .. } | ControlKind::Fader { .. } => return false,
    }
    true
}
