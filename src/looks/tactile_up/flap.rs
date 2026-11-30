//! The page change of Tactile Hardware Upgraded: a split-flap wall that is recalled. Smaller cells
//! than the original look's, each with a hinge pin at both ends and a lit lower edge as the flap
//! lands, set off by a little per-cell jitter so the wall clatters instead of sweeping.

use crate::look::Tokens;
use crate::pagetrans::{premul, Frame};
use crate::render::Rgba;

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn span(t: f32, a: f32, b: f32) -> f32 {
    clamp01((t - a) / (b - a).max(1e-4))
}

fn ease_in(x: f32) -> f32 {
    clamp01(x).powi(2)
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - clamp01(x)).powi(3)
}

fn k256(k: f32) -> u32 {
    (clamp01(k) * 256.0) as u32
}

/// `a` toward `b` by k/256 (premultiplied BGRA).
fn lerp(a: u32, b: u32, k: u32) -> u32 {
    if k == 0 {
        return a;
    }
    if k >= 256 {
        return b;
    }
    let ik = 256 - k;
    let rb = ((a & 0x00FF_00FF) * ik + (b & 0x00FF_00FF) * k) >> 8;
    let ag = (((a >> 8) & 0x00FF_00FF) * ik + ((b >> 8) & 0x00FF_00FF) * k) >> 8;
    (rb & 0x00FF_00FF) | ((ag & 0x00FF_00FF) << 8)
}

/// Darken a premultiplied pixel by k/256, keeping its alpha.
fn darken(p: u32, k: u32) -> u32 {
    if k == 0 {
        return p;
    }
    let ik = 256 - k.min(256);
    let rb = ((p & 0x00FF_00FF) * ik) >> 8;
    let g = (((p >> 8) & 0xFF) * ik) >> 8;
    (p & 0xFF00_0000) | (rb & 0x00FF_00FF) | (g << 8)
}

fn hash(a: usize, b: usize) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

const FLIP: f32 = 0.34;

pub fn frame(f: &mut Frame, tk: &Tokens) -> bool {
    let (w, h) = (f.w, f.h);
    if w == 0 || h == 0 || f.old.len() != w * h || f.new.len() != w * h {
        return false;
    }
    let sc = f.scale;
    let ch = ((44.0 * sc).round() as usize).max(10);
    let cw = ((132.0 * sc).round() as usize).max(24);
    let rows = h.div_ceil(ch).max(1);
    let cols = w.div_ceil(cw).max(1);
    let spread = 1.0 - FLIP;
    let t = f.t;
    let gap = premul(Rgba(tk.border2.0, tk.border2.1, tk.border2.2, 255));
    let hinge = premul(Rgba(0, 0, 0, 255));
    let pin = premul(Rgba(10, 10, 10, 255));
    let white = 0xFFFF_FFFFu32;
    let gap_k = k256(0.7 * span(t, 0.0, 0.07) * (1.0 - span(t, 0.92, 1.0)));
    let (rx, ry) = (f.region.l as usize, f.region.t as usize);
    for row in 0..rows {
        let y0 = row * ch;
        let y1 = (y0 + ch).min(h);
        let mid = (y0 + y1) / 2;
        let half_top = (mid - y0).max(1) as f32;
        let half_bot = (y1 - mid).max(1) as f32;
        for col in 0..cols {
            let cx = if f.dir >= 0 { col } else { cols - 1 - col };
            let x0 = cx * cw;
            let x1 = (x0 + cw).min(w);
            let rf = if rows > 1 { row as f32 / (rows - 1) as f32 } else { 0.0 };
            let cf = if cols > 1 { col as f32 / (cols - 1) as f32 } else { 0.0 };
            let delay = (rf * 0.66 + cf * 0.2 + hash(row, col) * 0.14) * spread;
            let p = span(t, delay, delay + FLIP);
            for y in y0..y1 {
                let o = (ry + y) * f.stride + rx;
                // Which buffer and row show at this row of the cell, and how dark the flap is.
                let (use_new, sy, dark, lit): (bool, usize, u32, u32) = if p <= 0.0 {
                    (false, y, 0, 0)
                } else if p >= 1.0 {
                    (true, y, 0, 0)
                } else if p < 0.5 {
                    // The old top flap folds down onto the hinge.
                    let g = ease_in(p / 0.5);
                    let fold = (g * std::f32::consts::FRAC_PI_2).cos();
                    if y < mid {
                        let top = mid as f32 - half_top * fold;
                        if (y as f32) < top {
                            (true, y, 0, 0)
                        } else {
                            let u = ((y as f32 - top) / (half_top * fold).max(0.5)).min(1.0);
                            let sy = y0 + (u * half_top) as usize;
                            // The falling edge catches the light.
                            let edge = if (y as f32) < top + 1.5 { k256(0.35) } else { 0 };
                            (false, sy.min(mid.saturating_sub(1)), k256(g * 0.6), edge)
                        }
                    } else {
                        (false, y, 0, 0)
                    }
                } else {
                    // The new bottom flap drops from the hinge and lands with a flash on its lower lip.
                    let g = ease_out((p - 0.5) / 0.5);
                    let open = (g * std::f32::consts::FRAC_PI_2).sin();
                    if y < mid {
                        (true, y, 0, 0)
                    } else {
                        let bot = mid as f32 + half_bot * open;
                        if (y as f32) < bot {
                            let u = ((y - mid) as f32 / (half_bot * open).max(0.5)).min(1.0);
                            let sy = mid + (u * half_bot) as usize;
                            let edge = if (y as f32) + 1.5 >= bot { k256(0.3) } else { 0 };
                            (true, sy.min(y1 - 1), k256((1.0 - g) * 0.45), edge)
                        } else {
                            (false, y, 0, 0)
                        }
                    }
                };
                let src = if use_new { &f.new } else { &f.old };
                let row_src = &src[sy * w..sy * w + w];
                for x in x0..x1 {
                    let mut px = darken(row_src[x], dark);
                    if lit > 0 {
                        px = lerp(px, white, lit);
                    }
                    f.buf[o + x] = px;
                }
                if p > 0.0 && p < 1.0 {
                    // The hinge line and a pin at each end of it.
                    if y == mid {
                        for x in x0..x1 {
                            f.buf[o + x] = lerp(f.buf[o + x], hinge, 150);
                        }
                    }
                    if y + 1 >= mid && y <= mid + 1 {
                        let pw = ((3.0 * sc) as usize).max(2);
                        for x in (x0..(x0 + pw).min(x1)).chain((x1.saturating_sub(pw).max(x0))..x1) {
                            f.buf[o + x] = lerp(f.buf[o + x], pin, 200);
                        }
                    }
                }
                if gap_k > 0 {
                    if y == y0 {
                        for x in x0..x1 {
                            f.buf[o + x] = lerp(f.buf[o + x], gap, gap_k);
                        }
                    }
                    f.buf[o + x0] = lerp(f.buf[o + x0], gap, gap_k);
                }
            }
        }
    }
    true
}
