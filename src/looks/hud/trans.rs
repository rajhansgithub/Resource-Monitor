//! Signal HUD page change: a scan line sweeps across the page, the new page is revealed behind it
//! and a soft orange trail lights the page that has just arrived. 550 ms, in-out easing. The line
//! tells the direction (from the navigation side forward, mirrored going back).

use super::prim::mix_px;
use crate::look::Tokens;
use crate::pagetrans::Frame;

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

pub fn frame(f: &mut Frame, tk: &Tokens) -> bool {
    let (w, h) = (f.w, f.h);
    if w == 0 || h == 0 || f.old.len() != w * h || f.new.len() != w * h {
        return false;
    }
    let p = ease(f.t);
    let fwd = f.dir >= 0;
    let edge = ((if fwd { p } else { 1.0 - p }) * w as f32).round() as i32;
    let edge = edge.clamp(0, w as i32) as usize;
    let sig = tk.accent_fill;
    let lw = ((2.0 * f.scale).round() as usize).max(2);
    let trail = (90.0 * f.scale).round() as usize;
    let tick_every = ((44.0 * f.scale).round() as usize).max(8);
    let tick_len = (7.0 * f.scale).round() as usize;
    let live = f.t > 0.0 && f.t < 1.0;
    let (rl, rt) = (f.region.l as usize, f.region.t as usize);
    for y in 0..h {
        let o = (rt + y) * f.stride + rl;
        let row_new = &f.new[y * w..(y + 1) * w];
        let row_old = &f.old[y * w..(y + 1) * w];
        let dst = &mut f.buf[o..o + w];
        if fwd {
            dst[..edge].copy_from_slice(&row_new[..edge]);
            dst[edge..].copy_from_slice(&row_old[edge..]);
        } else {
            dst[..edge].copy_from_slice(&row_old[..edge]);
            dst[edge..].copy_from_slice(&row_new[edge..]);
        }
        if !live {
            continue;
        }
        // The trail lies on the new page's side of the line, the line itself on the edge.
        if fwd {
            let line0 = edge.saturating_sub(lw);
            for x in line0..edge.min(w) {
                dst[x] = mix_px(dst[x], sig, 255);
            }
            for k in 1..=trail.min(line0) {
                let a = (50.0 * (1.0 - k as f32 / trail as f32).powi(2)) as u32;
                let x = line0 - k;
                dst[x] = mix_px(dst[x], sig, a);
            }
            if y % tick_every < 2 {
                for x in edge..(edge + tick_len).min(w) {
                    dst[x] = mix_px(dst[x], sig, 255);
                }
            }
        } else {
            let line1 = (edge + lw).min(w);
            for x in edge..line1 {
                dst[x] = mix_px(dst[x], sig, 255);
            }
            for k in 0..trail {
                let x = line1 + k;
                if x >= w {
                    break;
                }
                let a = (50.0 * (1.0 - k as f32 / trail as f32).powi(2)) as u32;
                dst[x] = mix_px(dst[x], sig, a);
            }
            if y % tick_every < 2 {
                for x in edge.saturating_sub(tick_len)..edge {
                    dst[x] = mix_px(dst[x], sig, 255);
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::Rect;

    #[test]
    fn sweep_reveals_the_new_page() {
        let tk = crate::look::tokens_for(crate::look::Look::Hud, true);
        let (w, h) = (1600usize, 8usize);
        let old = vec![0xFF11_1111u32; w * h];
        let new = vec![0xFF22_2222u32; w * h];
        for dir in [1, -1] {
            let mut buf = vec![0u32; w * h];
            let run = |t: f32, buf: &mut Vec<u32>| {
                let mut fr = Frame { buf, stride: w, region: Rect { l: 0, t: 0, r: w as i32, b: h as i32 }, w, h, old: &old, new: &new, t, dir, scale: 1.0, panels: &[] };
                assert!(frame(&mut fr, &tk));
            };
            run(0.0, &mut buf);
            assert!(buf.iter().all(|&p| p == 0xFF11_1111), "t=0 is the old page");
            run(1.0, &mut buf);
            assert!(buf.iter().all(|&p| p == 0xFF22_2222), "t=1 is the new page");
            run(0.5, &mut buf);
            assert!(buf.contains(&0xFF22_2222) && buf.contains(&0xFF11_1111));
        }
    }
}
