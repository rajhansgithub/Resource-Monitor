//! Lime Terminal Upgraded: the dot-matrix drawing (LED numerals, dot bars, dot rings, dot charts).
//!
//! Everything here is a grid of small squares in the prototype's idiom (`.db` bars, `Led` numerals,
//! `ringDraw`, `DChart`): a faint grid of unlit dots, lit dots in the metric's colour, the head of
//! a bar or ring a little brighter, a short halo on lit LED dots. Plain squares, no anti-aliasing,
//! so a frame costs a few thousand tiny fills.

use super::super::RingSpec;
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use windows_sys::Win32::Graphics::Gdi::HFONT;

/// `c` with its alpha scaled by `k`.
fn al(c: Rgba, k: f32) -> Rgba {
    c.with_a((c.3 as f32 * k).clamp(0.0, 255.0).round() as u8)
}

/// The brighter head of a lit run: toward white.
fn head(c: Rgba) -> Rgba {
    c.mix(Rgba(255, 255, 255, c.3), 0.42)
}

fn sq(cv: &mut Canvas, x: i32, y: i32, d: i32, c: Rgba) {
    cv.fill_rect(Rect { l: x, t: y, r: x + d, b: y + d }, c);
}

// ------------------------------------------------------------------ LED numerals

/// 5x7 dot-matrix glyphs: five columns, bit `y` = row `y` from the top (the prototype's `GL` table).
pub fn glyph(ch: char) -> Option<[u8; 5]> {
    Some(match ch.to_ascii_uppercase() {
        '0' => [62, 81, 73, 69, 62],
        '1' => [0, 66, 127, 64, 0],
        '2' => [66, 97, 81, 73, 70],
        '3' => [33, 65, 69, 75, 49],
        '4' => [24, 20, 18, 127, 16],
        '5' => [39, 69, 69, 69, 57],
        '6' => [60, 74, 73, 73, 48],
        '7' => [1, 113, 9, 5, 3],
        '8' => [54, 73, 73, 73, 54],
        '9' => [6, 73, 73, 41, 30],
        '.' => [0, 96, 96, 0, 0],
        ',' => [0, 96, 64, 0, 0],
        ':' => [0, 54, 54, 0, 0],
        '%' => [35, 19, 8, 100, 98],
        '-' => [8, 8, 8, 8, 8],
        '/' => [32, 16, 8, 4, 2],
        ' ' => [0, 0, 0, 0, 0],
        '+' => [8, 8, 62, 8, 8],
        '\u{b0}' => [0, 7, 5, 7, 0],
        'A' => [126, 17, 17, 17, 126],
        'B' => [127, 73, 73, 73, 54],
        'C' => [62, 65, 65, 65, 34],
        'D' => [127, 65, 65, 34, 28],
        'E' => [127, 73, 73, 73, 65],
        'F' => [127, 9, 9, 9, 1],
        'G' => [62, 65, 73, 73, 122],
        'H' => [127, 8, 8, 8, 127],
        'I' => [0, 65, 127, 65, 0],
        'J' => [32, 64, 65, 63, 1],
        'K' => [127, 8, 20, 34, 65],
        'L' => [127, 64, 64, 64, 64],
        'M' => [127, 2, 12, 2, 127],
        'N' => [127, 4, 8, 16, 127],
        'O' => [62, 65, 65, 65, 62],
        'P' => [127, 9, 9, 9, 6],
        'Q' => [62, 65, 69, 66, 61],
        'R' => [127, 9, 25, 41, 70],
        'S' => [70, 73, 73, 73, 49],
        'T' => [1, 1, 127, 1, 1],
        'U' => [63, 64, 64, 64, 63],
        'V' => [31, 32, 64, 32, 31],
        'W' => [63, 64, 56, 64, 63],
        'X' => [99, 20, 8, 20, 99],
        'Y' => [7, 8, 112, 8, 7],
        'Z' => [97, 81, 73, 69, 67],
        _ => return None,
    })
}

/// True when every character of `s` has a dot-matrix glyph.
pub fn can_led(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| glyph(c).is_some())
}

/// Draw `s` as 5x7 LED cells of pitch `p` px (float), the first cell's top-left at (x, y); each
/// cell advances `adv` px (6 pitches in the prototype). `ghost` lights the unlit dots faintly,
/// `halo` adds the phosphor bloom.
#[allow(clippy::too_many_arguments)]
pub fn led(cv: &mut Canvas, s: &str, x: f32, y: f32, p: f32, adv: f32, c: Rgba, ghost: bool, halo: bool) {
    let d = ((p * 0.8).round() as i32).max(1);
    let gh = al(c, 0.11);
    let bloom = al(c, 0.10);
    for (i, ch) in s.chars().enumerate() {
        let Some(g) = glyph(ch) else { continue };
        let cx = x + i as f32 * adv;
        for (col, bits) in g.iter().enumerate() {
            let px = (cx + col as f32 * p).round() as i32;
            for row in 0..7 {
                let py = (y + row as f32 * p).round() as i32;
                if bits >> row & 1 == 1 {
                    if halo && p >= 3.0 {
                        sq(cv, px - 1, py - 1, d + 2, bloom);
                    }
                    sq(cv, px, py, d, c);
                } else if ghost && ch != ' ' {
                    sq(cv, px, py, d, gh);
                }
            }
        }
    }
}

/// `Kit::numeral`: big numbers are LED cells (>= 28 px tall), mid-size ones phosphor text with a
/// soft bloom, small ones (widget, lists) plain tabular text. Returns the advance like `text`.
pub fn numeral(cv: &mut Canvas, font: HFONT, s: &str, x: i32, y: i32, c: Rgba) -> Option<i32> {
    let (tw, th) = cv.measure(font, s);
    if tw <= 0 || th <= 0 {
        return None;
    }
    let n = s.chars().count() as i32;
    if th >= 34 && n <= 16 && can_led(s) {
        let adv = tw as f32 / n as f32;
        // The cells keep the font's advance (5.5 pitches), so callers' widths stay right; the
        // matrix sits where the digits of the line box would (a little above its middle).
        let p = (adv / 5.5).min(th as f32 * 0.78 / 7.0).max(1.5);
        let gx = x as f32 + (adv - 5.0 * p) / 2.0 - p * 0.25;
        let gy = y as f32 + (th as f32 - 7.0 * p) / 2.0 - th as f32 * 0.04;
        led(cv, s, gx, gy, p, adv, c, true, true);
        return Some(tw);
    }
    if th >= 22 && cv.halo.is_none() {
        let g = al(c, 0.10);
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            cv.text(font, s, x + dx, y + dy, g);
        }
    }
    Some(cv.text(font, s, x, y, c))
}

// ------------------------------------------------------------------ bars

/// Pitch (px) of the dot grid of a bar `h` px tall (the prototype's `.db` 3/4, `.s` 2/3, `.l` 4/5).
pub fn bar_pitch(h: i32) -> i32 {
    match h {
        ..=6 => 3,
        7..=12 => 4,
        13..=40 => 5,
        _ => 6,
    }
}

/// `Kit::meter`: rows of square dots lit up to `frac`; the dot that straddles the value is cut like
/// the prototype's mask, and the last full column glows brighter.
pub fn meter(cv: &mut Canvas, r: Rect, frac: f32, lit: Rgba, track: Rgba) -> bool {
    let (w, h) = (r.w(), r.h());
    if h < 3 || w < 8 {
        return false;
    }
    let p = bar_pitch(h);
    let d = p - 1;
    let rows = ((h + 1) / p).max(1);
    let cols = ((w + 1) / p).max(2);
    let colw = w as f32 / cols as f32;
    let y0 = r.t + (h - (rows * p - 1)) / 2;
    let litx = r.l as f32 + w as f32 * frac.clamp(0.0, 1.0);
    let last = ((litx - r.l as f32) / colw).floor() as i32 - 1;
    for i in 0..cols {
        let x0 = r.l + (i as f32 * colw).round() as i32;
        let x1 = x0 + d;
        let full = x1 as f32 <= litx + 0.01;
        let part = !full && (x0 as f32) < litx;
        for k in 0..rows {
            let y = y0 + k * p;
            if full {
                sq(cv, x0, y, d, if i == last { head(lit) } else { lit });
            } else if part {
                let cut = (litx - x0 as f32).round() as i32;
                cv.fill_rect(Rect { l: x0, t: y, r: x0 + cut.clamp(0, d), b: y + d }, lit);
                cv.fill_rect(Rect { l: x0 + cut.clamp(0, d), t: y, r: x1, b: y + d }, track);
            } else {
                sq(cv, x0, y, d, track);
            }
        }
    }
    true
}

// ------------------------------------------------------------------ rings

/// `Kit::ring`: a ring of square dots (the prototype's `ringDraw`): `frac` of them lit, the next
/// one part lit, the head brighter. A faint inner ring of 1 px ticks is added under the track.
pub fn ring(cv: &mut Canvas, s: RingSpec) -> bool {
    if s.r < 12.0 || s.thick < 2.0 {
        return false;
    }
    let tau = std::f32::consts::TAU;
    let mid = s.r - s.thick / 2.0;
    let d = ((s.thick * 0.72).round() as i32).clamp(2, 7);
    let n = ((tau * mid / (d as f32 * 2.15)).round() as i32).clamp(16, 80);
    let pos = |i: f32| {
        let a = (i + 0.5) / n as f32 * tau;
        ((s.cx + mid * a.sin() - d as f32 / 2.0).round() as i32, (s.cy - mid * a.cos() - d as f32 / 2.0).round() as i32)
    };
    let f = s.frac.clamp(0.0, 1.0);
    if f <= 0.0 {
        return true;
    }
    // A translucent colour is the caller's track: add the inner tick ring once, under it.
    if s.c.3 < 200 && s.r >= 26.0 {
        let r2 = mid - d as f32 * 2.3;
        let tick = al(s.c, 0.8);
        for i in 0..n {
            let a = (i as f32 + 0.5) / n as f32 * tau;
            let (x, y) = ((s.cx + r2 * a.sin()).round() as i32, (s.cy - r2 * a.cos()).round() as i32);
            sq(cv, x, y, 1, tick);
        }
    }
    let exact = f * n as f32;
    let whole = exact.floor() as i32;
    for i in 0..whole.min(n) {
        let (x, y) = pos(i as f32);
        sq(cv, x, y, d, if i == whole - 1 && f < 1.0 { head(s.c) } else { s.c });
    }
    let rem = exact - whole as f32;
    if whole < n && rem > 0.2 {
        let (x, y) = pos(whole as f32);
        sq(cv, x, y, d, al(s.c, 0.35 + 0.5 * rem));
    }
    true
}

// ------------------------------------------------------------------ charts

/// `Kit::spark`: dot-matrix columns (`DChart`): a faint dot grid, lit dots brighter toward the top
/// and the present, a thin peak dot over the last ten columns, a faint "now" bar on the last one.
pub fn spark(cv: &mut Canvas, r: Rect, data: &[f32], c: Rgba, down: bool) -> bool {
    let (w, h) = (r.w(), r.h());
    if data.is_empty() || h < 8 || w < 16 {
        return false;
    }
    let p = if h < 24 {
        3
    } else if h < 64 {
        4
    } else {
        5
    };
    let d = p - 1;
    let cols = ((w + 1) / p).max(2);
    let rows = ((h + 1) / p).max(1);
    let x0 = r.r - (cols * p - 1);
    let grid = al(c, 0.07);
    let n = data.len();
    let level = |i: i32| -> f32 {
        let pos = (n as f32 - 1.0) * (i as f32 / (cols - 1).max(1) as f32);
        let a = data[pos.floor() as usize];
        let b = data[(pos.ceil() as usize).min(n - 1)];
        (a + (b - a) * pos.fract()).clamp(0.0, 1.0)
    };
    let y_of = |k: i32| if down { r.t + k * p } else { r.b - (k + 1) * p + 1 };
    let vals: Vec<i32> = (0..cols).map(|i| (level(i) * rows as f32).round() as i32).collect();
    for i in 0..cols {
        let x = x0 + i * p;
        let age = i as f32 / (cols - 1).max(1) as f32;
        for k in (0..rows).step_by(2) {
            sq(cv, x, y_of(k), d, grid);
        }
        let lit = vals[i as usize];
        for k in 0..lit.min(rows) {
            let f = k as f32 / rows as f32;
            sq(cv, x, y_of(k), d, al(c, 0.28 + 0.72 * (f * 0.9 + age * 0.35).min(1.0)));
        }
        // Peak of the last ten columns, where it stands above this column.
        let pk = vals[(i - 10).max(0) as usize..=i as usize].iter().copied().max().unwrap_or(0);
        if pk > lit && lit > 0 && pk <= rows {
            sq(cv, x, y_of(pk - 1), d, al(c, 0.5));
        }
    }
    // The newest column: a faint full-height bar and a bright head dot.
    let lx = x0 + (cols - 1) * p;
    cv.fill_rect(Rect { l: lx - 1, t: r.t, r: lx + d + 1, b: r.b }, al(c, 0.06));
    let top = vals[cols as usize - 1];
    if top > 0 {
        sq(cv, lx, y_of(top.min(rows) - 1), d, head(c));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_cover_numbers_and_units() {
        for s in ["0123456789", "12.5%", "3.4 GHZ", "42\u{b0}C", "1,024 MB/S", "-12+3:45"] {
            assert!(can_led(s), "{s}");
        }
        assert!(!can_led("a\u{e9}"));
        assert!(!can_led(""));
    }

    #[test]
    fn bar_pitch_follows_the_prototype() {
        assert_eq!((bar_pitch(5), bar_pitch(11), bar_pitch(15), bar_pitch(60)), (3, 4, 5, 6));
    }
}
