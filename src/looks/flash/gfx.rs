//! Stepped-pixel primitives of Flash Protocol: notched rectangles (the prototype's `--stp` clip), skyline
//! dither masks for the gutters, a small cache of the look's own fonts.

use super::*;
use crate::render::create_font;
use std::cell::RefCell;

/// `v` design pixels at `scale`.
pub fn px(scale: f32, v: f32) -> i32 {
    (v * scale).round() as i32
}

/// The step of a notched corner at `scale` (the prototype's 4 px, at least 2).
pub fn step(scale: f32) -> i32 {
    px(scale, 3.0).max(2)
}

pub fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect { l, t, r, b }
}

/// A rectangle with its four corners notched by `n` px (CSS `polygon(0 n, n n, n 0, ...)`).
pub fn stp_fill(cv: &mut Canvas, r: Rect, n: i32, c: Rgba) {
    if r.is_empty() {
        return;
    }
    let n = n.min(r.w() / 2).min(r.h() / 2).max(0);
    if n == 0 {
        cv.fill_rect(r, c);
        return;
    }
    cv.fill_rect(rect(r.l + n, r.t, r.r - n, r.b), c);
    cv.fill_rect(rect(r.l, r.t + n, r.l + n, r.b - n), c);
    cv.fill_rect(rect(r.r - n, r.t + n, r.r, r.b - n), c);
}

/// The outline of that notched rectangle, `t` px thick, drawn inside it.
pub fn stp_outline(cv: &mut Canvas, r: Rect, n: i32, t: i32, c: Rgba) {
    if r.is_empty() {
        return;
    }
    let n = n.min(r.w() / 2).min(r.h() / 2).max(0);
    let t = t.max(1);
    // Four straight sides between the notches...
    cv.fill_rect(rect(r.l + n, r.t, r.r - n, r.t + t), c);
    cv.fill_rect(rect(r.l + n, r.b - t, r.r - n, r.b), c);
    cv.fill_rect(rect(r.l, r.t + n, r.l + t, r.b - n), c);
    cv.fill_rect(rect(r.r - t, r.t + n, r.r, r.b - n), c);
    if n == 0 {
        return;
    }
    // ...and the one stair step at each corner.
    for (x, sx) in [(r.l, 1), (r.r, -1)] {
        for (y, sy) in [(r.t, 1), (r.b, -1)] {
            let (x0, x1) = if sx > 0 { (x, x + n) } else { (x - n, x) };
            let (y0, y1) = if sy > 0 { (y, y + n) } else { (y - n, y) };
            // Horizontal run on the notch's floor, vertical run on its wall.
            let fy = if sy > 0 { y1 } else { y0 - t };
            cv.fill_rect(rect(x0, fy, x1, fy + t), c);
            let wx = if sx > 0 { x1 } else { x0 - t };
            cv.fill_rect(rect(wx, y0, wx + t, y1), c);
        }
    }
}

/// A 4 x 4 Bayer matrix, thresholds 0..1.
const BAYER4: [[f32; 4]; 4] = [
    [0.5 / 16.0, 8.5 / 16.0, 2.5 / 16.0, 10.5 / 16.0],
    [12.5 / 16.0, 4.5 / 16.0, 14.5 / 16.0, 6.5 / 16.0],
    [3.5 / 16.0, 11.5 / 16.0, 1.5 / 16.0, 9.5 / 16.0],
    [15.5 / 16.0, 7.5 / 16.0, 13.5 / 16.0, 5.5 / 16.0],
];

/// Threshold of cell (i, j) in an ordered dither.
pub fn bayer(i: i32, j: i32) -> f32 {
    BAYER4[(j & 3) as usize][(i & 3) as usize]
}

/// A small deterministic hash (cell index, seed) -> 0..1, so a mask never flickers between frames.
pub fn hash01(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA6B).wrapping_add(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

/// A skyline of pixel blocks growing from one vertical edge of `r` (the prototype's `bk` canvases):
/// every row of cells has a run of solid cells (a walk, so neighbours are alike) that ends in one
/// dithered cell. `from_left` picks the edge. Only ever drawn in a gutter, never under text.
#[allow(clippy::too_many_arguments)]
pub fn skyline(cv: &mut Canvas, r: Rect, cell: i32, from_left: bool, seed: i32, solid: Rgba, edge: Rgba) {
    if r.is_empty() || cell < 1 {
        return;
    }
    let cols = (r.w() / cell).max(1);
    let rows = (r.h() + cell - 1) / cell;
    let mut len = (cols / 2).max(1);
    for j in 0..rows {
        let d = hash01(j, seed);
        if d < 0.30 && len > 1 {
            len -= 1;
        } else if d > 0.62 && len < cols {
            len += 1;
        }
        let y0 = r.t + j * cell;
        let y1 = (y0 + cell).min(r.b);
        for i in 0..len.min(cols) {
            let (x0, x1) = if from_left { (r.l + i * cell, r.l + (i + 1) * cell) } else { (r.r - (i + 1) * cell, r.r - i * cell) };
            // The last two cells of a run are the dithered edge of the block.
            let k = len - i;
            let on = match k {
                1 => bayer(i, j) < 0.45,
                2 => bayer(i, j) < 0.80,
                _ => true,
            };
            if on {
                cv.fill_rect(rect(x0, y0, x1, y1), if k <= 2 { edge } else { solid });
            }
        }
    }
}

// ------------------------------------------------------------------ fonts

thread_local! {
    static FONTS: RefCell<Vec<(&'static str, i32, i32, usize)>> = const { RefCell::new(Vec::new()) };
}

/// The look's own font at `px` (cached; sizes are few and the handles live as long as the window).
pub fn font(face: &'static str, weight: i32, px: i32) -> HFONT {
    FONTS.with(|f| {
        let mut f = f.borrow_mut();
        if let Some(e) = f.iter().find(|e| e.0 == face && e.1 == weight && e.2 == px) {
            return e.3 as HFONT;
        }
        let h = create_font(px, weight, face, true);
        if f.len() > 96 {
            f.clear(); // a runaway of sizes (a window dragged for a minute): start over
        }
        f.push((face, weight, px, h as usize));
        h
    })
}

/// Unbounded ExtraBold: the giant words and the hero numbers.
pub fn wide(px: i32) -> HFONT {
    font(crate::fonts::UNB, 800, px)
}

/// Archivo Condensed Black: titles and vertical labels (the prototype's `wdth 62`).
pub fn cond(px: i32) -> HFONT {
    font(crate::fonts::ARCH_COND, 900, px)
}

/// IBM Plex Mono, bold: the subtitles and tags.
pub fn mono(px: i32, bold: bool) -> HFONT {
    font(crate::fonts::PLEX, if bold { 700 } else { 500 }, px)
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    a.mix(b, t)
}

pub fn alpha(c: Rgba, k: f32) -> Rgba {
    c.with_a((c.3 as f32 * k.clamp(0.0, 1.0)).round() as u8)
}

/// `skyline` growing from a horizontal edge: runs of cells that hang from the top (or rise from the bottom).
#[allow(clippy::too_many_arguments)]
pub fn skyline_h(cv: &mut Canvas, r: Rect, cell: i32, from_top: bool, seed: i32, solid: Rgba, edge: Rgba) {
    if r.is_empty() || cell < 1 {
        return;
    }
    let rows = (r.h() / cell).max(1);
    let cols = (r.w() + cell - 1) / cell;
    let mut len = (rows / 2).max(1);
    for i in 0..cols {
        let d = hash01(i, seed);
        if d < 0.35 && len > 1 {
            len -= 1;
        } else if d > 0.60 && len < rows {
            len += 1;
        }
        let x0 = r.l + i * cell;
        let x1 = (x0 + cell).min(r.r);
        for j in 0..len.min(rows) {
            let (y0, y1) = if from_top { (r.t + j * cell, r.t + (j + 1) * cell) } else { (r.b - (j + 1) * cell, r.b - j * cell) };
            let k = len - j;
            let on = match k {
                1 => bayer(i, j) < 0.45,
                _ => true,
            };
            if on {
                cv.fill_rect(rect(x0, y0, x1, y1), if k <= 1 { edge } else { solid });
            }
        }
    }
}

/// `a` clipped to `b` (either may be unlimited).
pub fn clip_to(a: Option<Rect>, b: Rect) -> Rect {
    match a {
        Some(a) => Rect { l: a.l.max(b.l), t: a.t.max(b.t), r: a.r.min(b.r), b: a.b.min(b.b) },
        None => b,
    }
}
