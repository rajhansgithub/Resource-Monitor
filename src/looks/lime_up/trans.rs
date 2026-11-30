//! Lime Terminal Upgraded: the page change is the prototype's dither dissolve (`dissolve()` in
//! lime-terminal.html): a wave sweeps the page from the navigation side, slightly downward; behind
//! it the new page shows (with a lamp-test brightening that fades, like the panes' `pin`), ahead of
//! it the old one stays, and the wave itself is a Bayer-dithered band of 6 px cells, near-black
//! where it is thick and lime where it thins out.

use crate::look::Tokens;
use crate::pagetrans::{lerp, premul, Frame};

const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Half width of the wave in `d` units (the prototype: |wave - d| * 5.2 reaches 1).
const REACH: f32 = 1.0 / 5.2;

pub fn frame(f: &mut Frame, tk: &Tokens) -> bool {
    let (w, h) = (f.w, f.h);
    if w == 0 || h == 0 {
        return true;
    }
    let (wf, hf) = (w as f32, h as f32);
    let wv = f.t * 1.7 - 0.15;
    let mirror = f.dir < 0;
    // Forward coordinate of a pixel column: 0 at the navigation side.
    let fwd = |x: usize| if mirror { w - 1 - x } else { x };
    let lime = premul(tk.accent_fill.with_a(255));
    let dark = premul(if tk.dark { tk.well } else { tk.raised2 }.with_a(255));
    // 1. Behind the wave: new page, brightened toward lime for a moment; ahead: the old one.
    let lamp_w = 0.25 / 0.7 * wf;
    for y in 0..h {
        let o = (f.region.t as usize + y) * f.stride + f.region.l as usize;
        let yd = y as f32 / hf * 0.3;
        let raw = (((wv - yd) / 0.7) * wf).floor();
        let bx = raw.clamp(0.0, wf) as usize; // forward columns that show the new page
        for fx in 0..w {
            let x = if mirror { w - 1 - fx } else { fx };
            let i = y * w + x;
            f.buf[o + x] = if fx < bx {
                let back = raw - fx as f32;
                if back < lamp_w {
                    // Six steps, like the prototype's steps(6).
                    let k = (((1.0 - back / lamp_w) * 6.0).floor() / 6.0 * 0.16 * 256.0) as u32;
                    lerp(f.new[i], lime, k)
                } else {
                    f.new[i]
                }
            } else {
                f.old[i]
            };
        }
    }
    // 2. The dithered wave front.
    let cell = ((6.0 * f.scale).round() as usize).max(3);
    let (cw, ch) = (w.div_ceil(cell), h.div_ceil(cell));
    for cy in 0..ch {
        let yd = (cy * cell) as f32 / hf * 0.3;
        let lo = ((wv - REACH - yd) / 0.7 * wf / cell as f32).floor().max(0.0) as usize;
        let hi = (((wv + REACH - yd) / 0.7 * wf / cell as f32).ceil().max(0.0) as usize).min(cw);
        for cx in lo..hi {
            let d = (cx * cell) as f32 / wf * 0.7 + yd;
            let c = (1.0 - (wv - d).abs() * 5.2).clamp(0.0, 1.0);
            if c <= 0.0 || (BAYER[cy & 7][cx & 7] as f32 / 64.0) >= c {
                continue;
            }
            let (col, k) = if c > 0.6 { (dark, 235u32) } else { (lime, 210u32) };
            let k = k * 256 / 255;
            let (x0, y0) = (cx * cell, cy * cell);
            for y in y0..(y0 + cell).min(h) {
                let o = (f.region.t as usize + y) * f.stride + f.region.l as usize;
                for fx in x0..(x0 + cell).min(w) {
                    let x = fwd(fx);
                    f.buf[o + x] = lerp(f.buf[o + x], col, k);
                }
            }
        }
    }
    true
}
