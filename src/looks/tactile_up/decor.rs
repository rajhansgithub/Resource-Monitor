//! Signature details in the non-text zones of Tactile Hardware Upgraded: rack ears with their slots
//! beside every page, the navigation pane's seam and screws, faceplate bevels and corner screws on
//! cards, rivets on the taskbar widget, a screwed plate behind the tray popup.
//!
//! Called before the controls and text of a zone. Nothing here sits under text: the page ears live in
//! the 24 epx page margins, card screws in the 16 epx card padding, and the bevels are a few px of
//! very light veil.

use super::gfx::*;
use crate::look::Tokens;
use crate::looks::{DecorCtx, ItemPaint, Zone};
use crate::render::{Canvas, Rgba};
use crate::util::Rect;

pub fn decor(cv: &mut Canvas, c: &DecorCtx) {
    match c.zone {
        Zone::Page(_) => ears(cv, c.tk, c.rect, c.scale),
        Zone::Nav => nav(cv, c.tk, c.rect, c.scale),
        Zone::Card => card(cv, c.tk, c.rect, c.scale),
        Zone::Widget => widget(cv, c.tk, c.rect, c.scale),
        Zone::Popup => plate(cv, c.tk, c.rect, c.scale, 5.5, 2.7),
        Zone::Flyout => plate(cv, c.tk, c.rect, c.scale, 7.0, 3.0),
    }
}

/// Rack ears beside every page: a brushed-steel ear with two slots on the left, a slimmer rail with
/// slots on the right (clear of the scroll bar, which floats in the last 16 epx).
fn ears(cv: &mut Canvas, tk: &Tokens, r: Rect, sc: f32) {
    if r.h() < s(120.0, sc) || r.w() < s(400.0, sc) {
        return;
    }
    let vsl = if tk.dark { Rgba(0, 0, 0, 255) } else { Rgba(12, 12, 12, 255) };
    for left in [true, false] {
        let w = if left { s(11.0, sc) } else { s(7.0, sc) };
        let e = if left { Rect { l: r.l, r: r.l + w, ..r } } else { Rect { l: r.r - s(23.0, sc), r: r.r - s(23.0, sc) + w, ..r } };
        brushed(cv, e, s(3.0, sc) as f32);
        // The inner edge casts a short shadow on the plate.
        let sh = if left { Rect { l: e.r, r: e.r + s(3.0, sc), ..e } } else { Rect { l: e.l - s(3.0, sc), r: e.l, ..e } };
        cv.shade(sh, |x, _| {
            let d = if left { (x - sh.l) as f32 } else { (sh.r - 1 - x) as f32 };
            let k = 1.0 - d / sh.w().max(1) as f32;
            Some((Rgba(0, 0, 0, 255), 0.22 * k))
        });
        let (slot_w, slot_h) = (s(if left { 5.0 } else { 3.0 }, sc), s(if left { 18.0 } else { 14.0 }, sc));
        for top in [true, false] {
            let cy = if top { e.t + s(26.0, sc) } else { e.b - s(26.0, sc) };
            let sl = Rect { l: (e.l + e.r - slot_w) / 2, t: cy - slot_h / 2, r: (e.l + e.r - slot_w) / 2 + slot_w, b: cy - slot_h / 2 + slot_h };
            cv.fill_round(sl, slot_w as f32 / 2.0, vsl);
            cv.fill_rect(Rect { l: sl.l + 1, t: sl.t + slot_h / 3, r: sl.r - 1, b: sl.t + slot_h / 3 + 1 }, Rgba(255, 255, 255, 40));
        }
    }
}

/// The pane's right-hand seam (a groove and a lit lip) and a pair of screws.
fn nav(cv: &mut Canvas, tk: &Tokens, r: Rect, sc: f32) {
    let x = r.r - 1;
    cv.fill_rect(Rect { l: x - 1, t: r.t, r: x, b: r.b }, Rgba(0, 0, 0, if tk.dark { 110 } else { 55 }));
    cv.fill_rect(Rect { l: x, t: r.t, r: x + 1, b: r.b }, Rgba(255, 255, 255, if tk.dark { 22 } else { 140 }));
    if r.w() >= s(120.0, sc) && r.h() >= s(320.0, sc) {
        let sx = r.r as f32 - 8.0 * sc;
        screw(cv, sx, r.t as f32 + 10.0 * sc, 2.6 * sc, 35.0);
        screw(cv, sx, r.b as f32 - 10.0 * sc, 2.6 * sc, -20.0);
    }
}

/// A card's faceplate finish: a shadow cast by the bezel into its top, a lit lower lip, and corner
/// screws on the bigger ones.
pub fn card(cv: &mut Canvas, tk: &Tokens, r: Rect, sc: f32) {
    if r.w() < s(40.0, sc) || r.h() < s(30.0, sc) {
        return;
    }
    let rad = (tk.r_card as f32 * sc).min(r.h() as f32 / 2.0);
    let inner = Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
    inner_shadow(cv, inner, rad, s(7.0, sc).max(3), Rgba(0, 0, 0, if tk.dark { 90 } else { 40 }));
    let lip = Rect { l: r.l + rad.round() as i32, t: r.b - 2, r: r.r - rad.round() as i32, b: r.b - 1 };
    cv.fill_rect(lip, Rgba(255, 255, 255, if tk.dark { 18 } else { 110 }));
    if r.w() >= s(150.0, sc) && r.h() >= s(80.0, sc) {
        corner_screws(cv, r, 7.0 * sc, 2.2 * sc);
    }
}

/// The widget's ground: a one-pixel bevel and a rivet in each corner.
fn widget(cv: &mut Canvas, tk: &Tokens, r: Rect, sc: f32) {
    let rad = (tk.r_widget as f32 * sc).min(r.h() as f32 / 2.0);
    cv.stroke_round(r, rad, tk.border2.with_a(230));
    let l = Rect { l: r.l + rad.round() as i32 + 1, t: r.t + 1, r: r.r - rad.round() as i32 - 1, b: r.t + 2 };
    cv.fill_rect(l, Rgba(255, 255, 255, if tk.dark { 34 } else { 120 }));
    if r.h() >= s(30.0, sc) && r.w() >= s(70.0, sc) {
        corner_screws(cv, r, 4.0 * sc, 1.5 * sc);
    }
}

/// A screwed plate behind the tray popup (and the plain flyout): bevel lines and four screws.
fn plate(cv: &mut Canvas, tk: &Tokens, r: Rect, sc: f32, inset: f32, rad: f32) {
    let top = Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.t + 2 };
    cv.fill_rect(top, Rgba(255, 255, 255, if tk.dark { 30 } else { 150 }));
    let bot = Rect { l: r.l + 1, t: r.b - 2, r: r.r - 1, b: r.b - 1 };
    cv.fill_rect(bot, Rgba(0, 0, 0, if tk.dark { 80 } else { 40 }));
    cv.stroke_round(r, 0.0, tk.border2.with_a(255));
    corner_screws(cv, r, inset * sc, rad * sc);
}

/// An Insights item card as a slip of thermal paper: a torn lower edge, perforation notches down the
/// right edge, the tone stripe the caller draws on top. Returns the ink and the second ink of the text.
pub fn item(cv: &mut Canvas, p: &ItemPaint) -> Option<(Rgba, Rgba)> {
    let (tk, sc, r) = (p.tk, p.scale, p.rect);
    let (paper, ink, dim) = paper_cols(tk);
    let rad = (p.radius).min(6.0 * sc);
    cv.fill_round(Rect { l: r.l + 1, t: r.t + 2, r: r.r - 1, b: r.b + 1 }, rad, Rgba(0, 0, 0, if tk.dark { 70 } else { 34 }));
    cv.fill_round(r, rad, paper);
    cv.fill_rect(Rect { l: r.l + rad as i32, t: r.t + 1, r: r.r - rad as i32, b: r.t + 2 }, Rgba(255, 255, 255, 160));
    cv.stroke_round(r, rad, ink.with_a(60));
    if tk.dark {
        // The caller's tone stripe is a light colour in dark mode: print it on a dark tick.
        let tick = Rect { l: r.l + s(7.0, sc), t: r.t + s(9.0, sc), r: r.l + s(12.0, sc), b: r.b - s(9.0, sc) };
        cv.fill_round(tick, tick.w() as f32 / 2.0, ink);
    }
    // The tone stripe (the caller no longer draws it for a look that paints its own item).
    let stripe = Rect { l: r.l + s(8.0, sc), t: r.t + s(10.0, sc), r: r.l + s(11.0, sc), b: r.b - s(10.0, sc) };
    cv.fill_round(stripe, stripe.w() as f32 / 2.0, p.tone);
    if r.h() >= s(44.0, sc) && r.w() >= s(120.0, sc) {
        // The torn edge: paper reaches down in 10 epx teeth; the page shows between them.
        let teeth = s(5.0, sc).max(3);
        let period = (10.0 * sc).max(4.0);
        let strip = Rect { l: r.l, t: r.b - teeth, r: r.r, b: r.b };
        let bg = tk.bg;
        cv.shade(strip, |x, y| {
            let u = ((x - r.l) as f32 / period).fract();
            let reach = (1.0 - (u * 2.0 - 1.0).abs()) * teeth as f32;
            let paper_cov = (reach - (y - strip.t) as f32).clamp(0.0, 1.0);
            Some((bg, 1.0 - paper_cov))
        });
        // Perforation: half-moons cut out of the right edge.
        let mut y = r.t as f32 + 14.0 * sc;
        while y < (r.b - teeth) as f32 - 8.0 * sc {
            cv.fill_disc(r.r as f32, y, 3.2 * sc, bg);
            y += 28.0 * sc;
        }
    }
    Some((ink, dim))
}
