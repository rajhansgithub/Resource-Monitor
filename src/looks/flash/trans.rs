//! The page transition: the old page is flooded by the new view's hue in stepped pixel bands (a dithered
//! leading edge, bands that start at different moments), holds one beat of solid hue, and the new page
//! comes out from under it the same way. A slice glitch (bands shifted sideways) only rides the last
//! ~85 ms of the cover and the first ~100 ms of the reveal, so text is never glitched for more than 120 ms.

use super::gfx::*;
use super::*;
use crate::pagetrans::premul;

/// Seconds.
pub const DUR: f32 = 0.42;
/// End of the cover, end of the solid beat (shares of the whole).
const COVER: f32 = 0.34;
const BEAT: f32 = 0.42;

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

pub fn frame(f: &mut Frame, _tk: &Tokens) -> bool {
    let (w, h) = (f.w, f.h);
    if w == 0 || h == 0 || f.old.len() != w * h || f.new.len() != w * h {
        return false;
    }
    let hu = last_hue();
    let (fill, lead) = (premul(hu.h), premul(hu.hi));
    let bh = px(f.scale, 14.0).max(6) as usize;
    let cell = px(f.scale, 8.0).max(4);
    let amp = 20.0 * f.scale;
    let out = f.t < BEAT;
    // Progress of the cover or the reveal.
    let q = if f.t < COVER { f.t / COVER } else if out { 1.0 } else { (f.t - BEAT) / (1.0 - BEAT) };
    // A new slice pattern every ~25 ms.
    let tick = (f.t * DUR * 40.0) as i32;
    // Glitch strength: the cover's last stretch, the reveal's first.
    let glitch = if f.t < COVER {
        clamp01((q - 0.55) / 0.45)
    } else if out {
        0.0
    } else {
        clamp01(1.0 - q * 3.0)
    };
    let fw = w as f32;
    for y in 0..h {
        let b = (y / bh) as i32;
        let stagger = hash01(b, 17) * 0.35;
        let cover = if f.t < COVER {
            clamp01((q - stagger) / 0.65)
        } else if out {
            1.0
        } else {
            clamp01((q - stagger) / 0.65)
        };
        // Bands that slide sideways while glitching.
        let sl = hash01(b, 91 + tick);
        let off = if glitch > 0.0 && sl > 0.5 { ((hash01(b, 5 + tick) - 0.5) * 2.0 * amp * glitch) as i32 } else { 0 };
        let e = cover * (fw + 3.0 * cell as f32);
        let row = (f.region.t as usize + y) * f.stride + f.region.l as usize;
        let cj = y as i32 / cell;
        for fx in 0..w {
            let x = if f.dir >= 0 { fx } else { w - 1 - fx };
            // Distance behind the leading edge: > 0 is the covered side.
            let dist = e - cell as f32 - fx as f32;
            let covered = if dist >= 2.0 * cell as f32 {
                true
            } else if dist <= 0.0 {
                false
            } else {
                bayer(fx as i32 / cell, cj) < dist / (2.0 * cell as f32)
            };
            let bright = dist > 0.0 && dist < cell as f32;
            let sx = (x as i32 + off).clamp(0, w as i32 - 1) as usize;
            let src = y * w + sx;
            f.buf[row + x] = if out {
                if covered {
                    if bright { lead } else { fill }
                } else {
                    f.old[src]
                }
            } else if covered {
                f.new[src]
            } else if bright || dist > -(cell as f32) && dist <= 0.0 {
                lead
            } else {
                fill
            };
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: f32, w: usize, h: usize) -> Vec<u32> {
        let old = vec![0xFF11_1111u32; w * h];
        let new = vec![0xFF22_2222u32; w * h];
        let mut buf = vec![0u32; w * h];
        let mut f = Frame {
            buf: &mut buf,
            stride: w,
            region: Rect { l: 0, t: 0, r: w as i32, b: h as i32 },
            w,
            h,
            old: &old,
            new: &new,
            t,
            dir: 1,
            scale: 1.0,
            panels: &[],
        };
        assert!(frame(&mut f, &crate::looks::tokens(Look::Flash, true)));
        buf
    }

    #[test]
    fn starts_on_the_old_page_floods_and_ends_on_the_new() {
        let (w, h) = (320, 200);
        assert!(run(0.0, w, h).iter().all(|&p| p == 0xFF11_1111), "t = 0 is the old page");
        let beat = run(0.38, w, h);
        let hue = premul(last_hue().h);
        assert!(beat.iter().all(|&p| p == hue), "the beat is solid hue");
        assert!(run(1.0, w, h).iter().all(|&p| p == 0xFF22_2222), "t = 1 is the new page");
    }

    #[test]
    fn the_glitch_window_is_short() {
        // Glitch strength is non-zero for under 120 ms of the whole run in each direction.
        let ms = |a: f32, b: f32| (b - a) * DUR * 1000.0;
        assert!(ms(COVER * 0.55, COVER) <= 120.0);
        assert!(ms(BEAT, BEAT + (1.0 - BEAT) / 3.0) <= 120.0);
    }
}
