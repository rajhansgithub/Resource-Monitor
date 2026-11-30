//! The finish pass of the real 3D coin ("coin fx"): what each of the 2.32 looks does to the coin picture.
//!
//! A CPU port of the `POST` shader of `coin-kit.js` (crt, lime, hud, bento, tactile), run on the premultiplied
//! BGRA frame the D3D11 coin pass read back (`gpu::render_batch`). It is deliberately simple: one frame in, one
//! frame out, no history buffer (the Lime phosphor trail) and nearest-pixel taps instead of bilinear ones. Coins
//! drawn at more than `MAX_PX` (the live full view) are left alone: the CPU would not keep the frame rate there.
//!
//! `FxKind::None` returns before touching a pixel, so the original three looks get the exact old picture.
//! Everything here is pure (the same frame and parameters always give the same pixels), so it is tested without
//! a GPU.

use crate::looks::{CoinFx, FxKind};

/// Largest coin side (px) the pass is run on.
pub const MAX_PX: u32 = 320;

const TAU: f32 = std::f32::consts::TAU;

/// A premultiplied RGBA pixel in 0..1.
type P = [f32; 4];

struct Src<'a> {
    px: &'a [u32],
    n: i32,
}

impl Src<'_> {
    /// The pixel at (x, y), clamped to the picture.
    fn at(&self, x: i32, y: i32) -> P {
        let (x, y) = (x.clamp(0, self.n - 1), y.clamp(0, self.n - 1));
        let v = self.px[(y * self.n + x) as usize];
        [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, (v >> 24) as f32 / 255.0]
    }
    /// The pixel under the point (fx, fy) in pixel units (a pixel's centre is +0.5).
    fn tap(&self, fx: f32, fy: f32) -> P {
        self.at(fx.floor() as i32, fy.floor() as i32)
    }
    /// Four taps round (fx, fy), `d` px out on the diagonals: a soft cell sample.
    fn c4(&self, fx: f32, fy: f32, d: f32) -> P {
        let t = [self.tap(fx + d, fy + d), self.tap(fx - d, fy - d), self.tap(fx + d, fy - d), self.tap(fx - d, fy + d)];
        let mut o = [0.0; 4];
        for p in t {
            for k in 0..4 {
                o[k] += p[k] * 0.25;
            }
        }
        o
    }
}

fn lum(c: [f32; 3]) -> f32 {
    c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114
}

fn unp(p: P) -> [f32; 3] {
    if p[3] > 0.003 {
        [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
    } else {
        [0.0; 3]
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// The shader's cheap hash noise.
fn h21(x: f32, y: f32) -> f32 {
    fract((x * 127.1 + y * 311.7).sin() * 43758.5453)
}

fn mb(x: f32, y: f32) -> f32 {
    2.0 * x + 3.0 * y - 4.0 * x * y
}

/// 8x8 ordered dither threshold at a cell.
fn bayer(x: f32, y: f32) -> f32 {
    let m = |v: f32, d: f32| ((v / d).floor()).rem_euclid(2.0);
    (16.0 * mb(x.rem_euclid(2.0), y.rem_euclid(2.0)) + 4.0 * mb(m(x, 2.0), m(y, 2.0)) + mb(m(x, 4.0), m(y, 4.0)) + 0.5) / 64.0
}

fn pack(p: P) -> u32 {
    let a = p[3].clamp(0.0, 1.0);
    // Premultiplied: a colour channel never exceeds the alpha.
    let to = |v: f32| ((v.clamp(0.0, a)) * 255.0 + 0.5) as u32;
    ((a * 255.0 + 0.5) as u32) << 24 | to(p[0]) << 16 | to(p[1]) << 8 | to(p[2])
}

/// Run the fx on `px` (n x n premultiplied BGRA). `time_s` and `seed` vary the CRT flicker only.
pub fn apply(px: &mut [u32], n: u32, fx: &CoinFx, time_s: f32, seed: f32) {
    if fx.is_none() || n < 8 || n > MAX_PX || px.len() != (n * n) as usize {
        return;
    }
    let src: Vec<u32> = px.to_vec();
    let s = Src { px: &src, n: n as i32 };
    let nf = n as f32;
    // "uPx": device pixels per design pixel; the 104 px toast coin is the design size.
    let upx = (nf / 104.0).max(0.75);
    let cell = (fx.cell * upx).max(1.0);
    let col = fx.hue;
    let amt = fx.amount.clamp(0.0, 1.0);
    for y in 0..n as i32 {
        for x in 0..n as i32 {
            let base = s.at(x, y);
            let fc = (x as f32 + 0.5, y as f32 + 0.5);
            let o = match fx.kind {
                FxKind::None => base,
                FxKind::Crt => crt(&s, fc, base, cell, upx, col, amt, time_s, seed),
                FxKind::Lime => lime(&s, fc, cell, col),
                FxKind::Hud => hud(&s, fc, base, upx, col),
                FxKind::Bento => bento(&s, fc, base, upx, col),
                FxKind::Tactile => tactile(&s, fc, base, cell, upx, col),
            };
            let mut m = [0.0; 4];
            for k in 0..4 {
                m[k] = mix(base[k], o[k], amt);
            }
            px[(y * n as i32 + x) as usize] = pack(m);
        }
    }
}

/// Dithered three-level phosphor with scan lines and a little chromatic split.
#[allow(clippy::too_many_arguments)]
fn crt(s: &Src, fc: (f32, f32), _base: P, cell: f32, upx: f32, col: [f32; 3], amt: f32, t: f32, seed: f32) -> P {
    let nf = s.n as f32;
    let ramp = |l: f32, k: usize| {
        let c = col[k];
        let (lo, hi) = (c * 0.025, mix(c, 1.0, 0.4));
        if l < 0.667 {
            mix(lo, c, l * 1.5)
        } else {
            mix(c, hi, (l - 0.667) * 3.0)
        }
    };
    let _ = seed;
    let (gx, gy) = ((fc.0 / cell).floor(), (fc.1 / cell).floor());
    let (cx, cy) = ((gx + 0.5) * cell, (gy + 0.5) * cell);
    let d = 0.25 * cell;
    let sp = (0.004 * amt * nf).max(0.0);
    let (r, g, b) = (s.c4(cx + sp, cy, d), s.c4(cx, cy, d), s.c4(cx - sp, cy, d));
    let l = |p: P| (lum(unp(p)) * 1.12).max(0.0).powf(0.9).clamp(0.0, 1.0);
    let th = bayer(gx, gy);
    let q = |v: f32| (v * 3.0 + th).floor() / 3.0;
    let mut c = [ramp(q(l(r)), 0), ramp(q(l(g)), 1), ramp(q(l(b)), 2)];
    let a = r[3].max(g[3]).max(b[3]);
    let ln = 0.5 + 0.5 * (fc.1 / upx * TAU / 3.0).cos();
    let uvy = fc.1 / nf;
    let k = mix(1.0, 0.5 + 0.5 * ln, 0.9) * (1.0 + 0.03 * (t * 55.0).sin()) * (1.0 + 0.05 * ((uvy * 2.0 - t * 0.35) * TAU).sin());
    for v in &mut c {
        *v *= k * a;
    }
    [c[0], c[1], c[2], a]
}

/// LED dot matrix: a round dot per cell, brighter and bigger with the light.
fn lime(s: &Src, fc: (f32, f32), cell: f32, col: [f32; 3]) -> P {
    let (gx, gy) = (fc.0 / cell, fc.1 / cell);
    let (fx, fy) = (fract(gx) - 0.5, fract(gy) - 0.5);
    let (cx, cy) = ((gx.floor() + 0.5) * cell, (gy.floor() + 0.5) * cell);
    let sm = s.c4(cx, cy, 0.22 * cell);
    let sg = s.tap(cx - 1.6 * cell, cy);
    let l = (lum(unp(sm)).max(0.0).powf(0.8) * 1.1).clamp(0.0, 1.0);
    let le = l.max(0.3 * lum(unp(sg)));
    let dd = (fx * fx + fy * fy).sqrt();
    let aa = 1.2 / cell;
    let dm = smooth(0.12 + 0.4 * le + aa, 0.12 + 0.4 * le - aa, dd);
    let hi = [mix(col[0], 1.0, 0.6), mix(col[1], 1.0, 0.6), mix(col[2], 1.0, 0.6)];
    let e = 1.6 * cell;
    let lt = |dx: f32, dy: f32| {
        let p = s.tap(cx + dx, cy + dy);
        lum([p[0], p[1], p[2]])
    };
    let bl = (lt(e, 0.0) + lt(-e, 0.0) + lt(0.0, e) + lt(0.0, -e)) * 0.25;
    let a_s = sm[3].max(0.3 * sg[3]);
    let glow = (-dd * dd * 7.0).exp() * le * 0.22 + bl * 0.07;
    let mut c = [0.0; 3];
    let dark = [0.004, 0.018, 0.003];
    for k in 0..3 {
        let ph0 = mix(col[k] * 0.12, col[k], smooth(0.0, 0.7, le));
        let ph = mix(ph0, hi[k], smooth(0.72, 1.0, le));
        c[k] = dark[k] * a_s + ph * dm * (0.25 + 0.95 * le) + col[k] * glow;
    }
    let a = (a_s * 0.94).max(c[0].max(c[1]).max(c[2])).clamp(0.0, 1.0);
    [c[0], c[1], c[2], a]
}

/// Technical drawing: grey body, contour lines of the shading, hatching in the shadow, a degree scale round the rim.
fn hud(s: &Src, fc: (f32, f32), base: P, upx: f32, col: [f32; 3]) -> P {
    let nf = s.n as f32;
    let lf = |dx: f32, dy: f32| {
        let c = s.tap(fc.0 + dx * upx, fc.1 + dy * upx);
        lum([c[0], c[1], c[2]]) + 0.45 * c[3]
    };
    let (l00, l10, l20) = (lf(-1.0, -1.0), lf(0.0, -1.0), lf(1.0, -1.0));
    let (l01, l11, l21) = (lf(-1.0, 0.0), lf(0.0, 0.0), lf(1.0, 0.0));
    let (l02, l12, l22) = (lf(-1.0, 1.0), lf(0.0, 1.0), lf(1.0, 1.0));
    let gx = (l20 + 2.0 * l21 + l22 - l00 - 2.0 * l01 - l02) / 8.0;
    let gy = (l02 + 2.0 * l12 + l22 - l00 - 2.0 * l10 - l20) / 8.0;
    let g = (gx * gx + gy * gy).sqrt();
    let a = base[3];
    let c = unp(base);
    let l = lum(c);
    let edge = smooth(0.07, 0.22, g);
    let big_n = 7.65;
    let dist = (fract(l11 * big_n + 0.5) - 0.5).abs();
    let iso = (1.0 - smooth(0.35, 1.0, dist / (big_n * g + 0.003))) * smooth(0.3, 0.9, a);
    let cover = smooth(0.34, 0.08, l) * smooth(0.3, 0.9, a);
    let hp = 4.2 * upx;
    let h1 = (fract((fc.0 + fc.1) / (1.4142 * hp)) - 0.5).abs();
    let w1 = 0.06 + 0.2 * cover;
    let h2 = (fract((fc.0 - fc.1) / (1.4142 * hp)) - 0.5).abs();
    let hatch = ((1.0 - smooth(w1 * 0.6, w1, h1)) * cover).max((1.0 - smooth(0.05, 0.1, h2)) * smooth(0.22, 0.05, l) * smooth(0.3, 0.9, a));
    let k = (edge * 0.9).max(iso * 0.38).max(hatch * 0.42).clamp(0.0, 1.0);
    let grey = [l * 0.94 * 0.78, l * 0.97 * 0.78, l * 0.78];
    let mut o = [0.0; 3];
    for i in 0..3 {
        o[i] = mix(mix(c[i], grey[i], 0.92), col[i], k);
    }
    // The degree scale: 72 ticks, every 6th longer, every 18th longest.
    let (px, py) = ((fc.0 / nf - 0.5) * 2.0, (fc.1 / nf - 0.5) * 2.0);
    let r = (px * px + py * py).sqrt();
    let seg = TAU / 72.0;
    let u = py.atan2(px) / seg;
    let du = (fract(u + 0.5) - 0.5).abs() * seg * r;
    let tw = 0.8 * upx / (nf * 0.5);
    let maj = if (u + 0.5).floor().rem_euclid(6.0) < 0.5 { 1.0 } else { 0.0 };
    let car = if (u + 0.5).floor().rem_euclid(18.0) < 0.5 { 1.0 } else { 0.0 };
    let r1 = 0.905 + 0.035 * maj + 0.06 * car;
    let ta = smooth(tw, tw * 0.4, du) * smooth(0.878, 0.88, r) * (1.0 - smooth(r1, r1 + 0.002, r)) * 0.85;
    [o[0] * a * (1.0 - ta) + col[0] * ta, o[1] * a * (1.0 - ta) + col[1] * ta, o[2] * a * (1.0 - ta) + col[2] * ta, a * (1.0 - ta) + ta]
}

/// Soft toy: banded colour, a warm rim light from the top left, a darker edge and a drop shadow.
fn bento(s: &Src, fc: (f32, f32), base: P, upx: f32, col: [f32; 3]) -> P {
    let nf = s.n as f32;
    let mut c = unp(base);
    let a = base[3];
    for v in &mut c {
        let x = *v * 6.0;
        let band = (x.floor() + smooth(0.2, 0.8, fract(x))) / 6.0;
        *v = mix(*v, band, 0.65);
    }
    let l = lum(c);
    let tint = [1.04, 1.0, 0.94];
    for k in 0..3 {
        c[k] = mix(l, c[k], 1.12) * tint[k];
    }
    // Light from the top left: image rows grow downwards.
    let (lx, ly) = (-0.7, -0.7);
    let rim = a * (1.0 - s.tap(fc.0 + lx * 3.0 * upx, fc.1 + ly * 3.0 * upx)[3]) * 0.8 + a * (1.0 - s.tap(fc.0 + lx * 7.0 * upx, fc.1 + ly * 7.0 * upx)[3]) * 0.4;
    for k in 0..3 {
        c[k] += col[k] * rim * 0.55;
    }
    let nb = s.tap(fc.0 + upx, fc.1)[3].min(s.tap(fc.0 - upx, fc.1)[3]).min(s.tap(fc.0, fc.1 + upx)[3]).min(s.tap(fc.0, fc.1 - upx)[3]);
    for v in &mut c {
        *v = mix(*v, *v * 0.45, a * (1.0 - nb) * 0.5);
    }
    // A soft shadow under the coin (in GL uv the ellipse sits at y = -0.9, the bottom).
    let (px, py) = ((fc.0 / nf - 0.5) * 2.0, (0.5 - fc.1 / nf) * 2.0);
    let sh = (-(((px / 0.62).powi(2)) + ((py + 0.9) / 0.06).powi(2)) * 1.2).exp() * 0.34;
    let oa = a;
    let o = [c[0] * a, c[1] * a, c[2] * a];
    [o[0] + 0.18 * sh * (1.0 - oa), o[1] + 0.09 * sh * (1.0 - oa), o[2] + 0.04 * sh * (1.0 - oa), oa + sh * (1.0 - oa)]
}

/// Printed halftone: a rotated dot screen, warm ink tint, a vignette, shallow depth of field and a drop shadow.
fn tactile(s: &Src, fc: (f32, f32), base: P, cell: f32, upx: f32, col: [f32; 3]) -> P {
    let nf = s.n as f32;
    let (px, py) = ((fc.0 / nf - 0.5) * 2.0, (0.5 - fc.1 / nf) * 2.0);
    let coc = smooth(0.2, 0.85, (py * 0.9 + 0.05).abs() + 0.25 * px.abs()) * 2.4;
    let mut p = base;
    if coc > 0.25 {
        let o = coc * upx;
        let taps = [(o, 0.0), (-o, 0.0), (0.0, o), (0.0, -o), (0.7 * o, 0.7 * o), (-0.7 * o, -0.7 * o)];
        for (dx, dy) in taps {
            let t = s.tap(fc.0 + dx, fc.1 + dy);
            for k in 0..4 {
                p[k] += t[k];
            }
        }
        for v in &mut p {
            *v /= 7.0;
        }
    }
    let mut c = unp(p);
    let l = lum(c);
    // Dot screen turned by 0.38 rad.
    let (sn, cs) = (0.38f32.sin(), 0.38f32.cos());
    let (qx, qy) = ((cs * fc.0 + sn * fc.1) / cell, (-sn * fc.0 + cs * fc.1) / cell);
    let (fx, fy) = (fract(qx) - 0.5, fract(qy) - 0.5);
    let rr = 0.62 * (1.0 - l.clamp(0.0, 1.0) * 0.95).sqrt();
    let ink = smooth(rr + 0.12, rr - 0.12, (fx * fx + fy * fy).sqrt());
    let vig = 1.0 - 0.4 * smooth(0.35, 1.0, (px * px + (py * 1.05).powi(2)).sqrt());
    let grain = 0.97 + 0.06 * h21(fc.0, fc.1);
    for k in 0..3 {
        let mut v = c[k] * (1.0 - 0.3 * ink * (1.0 - 0.5 * l)) + 0.025 * (1.0 - ink);
        v *= mix(1.0, col[k] * 1.1, 0.55);
        v += [0.025, 0.012, 0.004][k] * (1.0 - l);
        v = mix(v, v * v * (3.0 - 2.0 * v), 0.35);
        c[k] = v * vig * grain;
    }
    let a = p[3];
    // Shadow: the coin's alpha shifted down and a little left.
    let sh = (s.tap(fc.0 + 0.012 * nf * 0.5, fc.1 - 0.03 * nf * 0.5)[3] * 0.5 + s.tap(fc.0 + 0.02 * nf * 0.5, fc.1 - 0.05 * nf * 0.5)[3] * 0.5) * 0.3;
    let o = [c[0] * a, c[1] * a, c[2] * a];
    [o[0] + 0.1 * sh * (1.0 - a), o[1] + 0.05 * sh * (1.0 - a), o[2] + 0.02 * sh * (1.0 - a), a + sh * (1.0 - a)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shaded disc, premultiplied BGRA, the stand-in for a coin.
    fn disc(n: u32) -> Vec<u32> {
        let mut v = vec![0u32; (n * n) as usize];
        let c = n as f32 / 2.0;
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = ((x as f32 + 0.5 - c) / c, (y as f32 + 0.5 - c) / c);
                let r = (dx * dx + dy * dy).sqrt();
                if r < 0.9 {
                    let l = (0.85 - 0.5 * r + 0.2 * (-dy)).clamp(0.05, 1.0);
                    let b = (l * 255.0) as u32;
                    v[(y * n + x) as usize] = 0xff00_0000 | b << 16 | (b * 9 / 10) << 8 | (b * 6 / 10);
                }
            }
        }
        v
    }

    fn fxs() -> [CoinFx; 5] {
        [
            CoinFx::new(FxKind::Crt, 0.85, 0xffae3d, 2.4),
            CoinFx::new(FxKind::Lime, 0.92, 0xb6ff3a, 3.4),
            CoinFx::new(FxKind::Hud, 0.9, 0xff5a1f, 1.0),
            CoinFx::new(FxKind::Bento, 0.8, 0xffb36b, 1.0),
            CoinFx::new(FxKind::Tactile, 0.75, 0xffb36b, 3.0),
        ]
    }

    #[test]
    fn none_is_exact() {
        let a = disc(104);
        let mut b = a.clone();
        apply(&mut b, 104, &CoinFx::NONE, 0.3, 1.0);
        assert_eq!(a, b);
        let mut c = a.clone();
        apply(&mut c, 104, &CoinFx::new(FxKind::Hud, 0.0, 0xffffff, 1.0), 0.3, 1.0);
        assert_eq!(a, c, "amount 0 changes nothing");
    }

    #[test]
    fn every_kind_changes_the_coin_and_stays_premultiplied() {
        let a = disc(104);
        for fx in fxs() {
            let mut b = a.clone();
            apply(&mut b, 104, &fx, 0.0, 1.0);
            assert_ne!(a, b, "{:?} did nothing", fx.kind);
            let mut lit = 0;
            for &p in &b {
                let al = p >> 24;
                for sh in [16, 8, 0] {
                    assert!((p >> sh) & 255 <= al, "{:?}: colour above alpha", fx.kind);
                }
                lit += (al > 0) as u32;
            }
            // The coin is still there: the middle of the frame is opaque enough.
            assert!(lit > 104 * 104 / 4, "{:?}: coin gone ({lit})", fx.kind);
            assert!(b[(52 * 104 + 52) as usize] >> 24 > 100, "{:?}: centre transparent", fx.kind);
        }
    }

    #[test]
    fn repeatable_and_size_capped() {
        let a = disc(96);
        for fx in fxs() {
            let (mut x, mut y) = (a.clone(), a.clone());
            apply(&mut x, 96, &fx, 0.7, 2.0);
            apply(&mut y, 96, &fx, 0.7, 2.0);
            assert_eq!(x, y);
        }
        let big = disc(512);
        let mut b = big.clone();
        apply(&mut b, 512, &fxs()[0], 0.0, 0.0);
        assert_eq!(big, b, "the live full view is not processed");
    }
}
