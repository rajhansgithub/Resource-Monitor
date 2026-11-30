//! Warm Bento Upgraded: the incident flyout and the unlock toast. Both are the prototype's dark
//! squishy tile (`#inc`): chips on top, a headline, the culprit, the 3 minute chart in an inset
//! compartment, three pills, and a filling compartment along the bottom as the auto-dismiss timer.
//! The tile is dark in both themes (it floats over the desktop, not over the app).

use super::paint::*;
use super::*;
use crate::flyout::{times_text, Btn, Outcome};
use crate::insights::Tone;

/// Spring of the pop-in: `(scale x, scale y)` of the tile about its bottom right. It never grows past
/// the window: an overshoot shows as a squash (flatter, same width) instead.
fn pop(t: f32, reduced: bool) -> (f32, f32) {
    if reduced {
        return (1.0, 1.0);
    }
    let s = 1.0 - 0.30 * (-16.0 * t).exp() * (24.0 * t).cos();
    if s <= 1.0 {
        (s, s)
    } else {
        (1.0, 1.0 - 0.55 * (s - 1.0))
    }
}

/// A chip: filled pill with its label; returns its width.
#[allow(clippy::too_many_arguments)]
fn chip(cv: &mut Canvas, font: HFONT, text: &str, x: i32, y: i32, h: i32, fill: Rgba, ink: Rgba, k: f32, s: f32) -> i32 {
    let (tw, th) = cv.measure(font, text);
    let w = tw + h;
    let r = Rect { l: x, t: y, r: x + w, b: y + h };
    cv.fill_round(r, h as f32 / 2.0, fade(fill, k));
    inset(cv, r, h as f32 / 2.0, fade(Rgba(255, 255, 255, 150), k), 1.2 * s, 1.0 * s);
    cv.text(font, text, x + h / 2, y + (h - th) / 2, fade(ink, k));
    w
}

fn tone_of(tk: &Tokens, t: Tone) -> (Rgba, &'static str) {
    match t {
        Tone::Bad => (tk.crit, "Critical"),
        Tone::Warn => (tk.warn, "Warning"),
        Tone::Good => (tk.good, "Resolved"),
        _ => (tk.accent_fill, "Notice"),
    }
}

pub fn flyout(cv: &mut Canvas, v: &FlyView) -> bool {
    let tk = tokens(true);
    let f = v.f;
    let lay = v.lay;
    let s = |x: f32| (x * v.scale).round() as i32;
    let (sx, sy) = pop(v.t, v.reduced);
    let ox = v.w as f32 * 0.88;
    let tile = Rect { l: (ox * (1.0 - sx)).round() as i32, t: (v.h as f32 * (1.0 - sy)).round() as i32, r: (ox + (v.w as f32 - ox) * sx).round() as i32, b: v.h };
    let rad = (28.0 * v.scale).min(tile.h() as f32 / 2.0);
    let a0 = if v.reduced { 1.0 } else { (v.t / 0.06).clamp(0.0, 1.0) };
    // Texts and controls come in as the tile settles.
    let ca = if v.reduced { 1.0 } else { ((v.t - 0.09) / 0.14).clamp(0.0, 1.0) };

    cv.fill_round(tile, rad, fade(tk.bg, a0));
    cv.stroke_round(tile, rad, fade(tk.border2, a0));
    inset(cv, tile, rad, Rgba(255, 255, 255, 40), 2.0 * v.scale, 1.5 * v.scale);
    inset(cv, tile, rad, Rgba(0, 0, 0, 90), -(8.0 * v.scale), 14.0 * v.scale);
    if ca <= 0.0 {
        return true;
    }
    let a = |c: Rgba| fade(c, ca);
    let (tone, tone_name) = tone_of(&tk, v.d.tone);

    // Chips: what it is, how bad.
    let ch = s(18.0);
    let kind = v.d.kind.to_uppercase();
    let w1 = chip(cv, f.caps, &kind, lay.head.l, lay.head.t, ch, tk.accent_fill, tk.on_accent, ca, v.scale);
    let tone_ink = tk.on_over(tone, tk.bg);
    chip(cv, f.caps, tone_name, lay.head.l + w1 + s(6.0), lay.head.t, ch, tone, tone_ink, ca, v.scale);

    // Headline.
    let hy = lay.head.t + ch + s(4.0);
    let (hf, hl) = cv.fit_text(&[f.big, f.mid, f.bold], &v.d.headline, lay.head.w());
    cv.text(hf, &hl, lay.head.l, hy, a(tk.fg));

    // Close.
    let cd = lay.close.w().min(lay.close.h());
    let cc = ((lay.close.l + lay.close.r) / 2, (lay.close.t + lay.close.b) / 2);
    let hot = v.hover == Some(Btn::Close) || v.focus == Some(Btn::Close);
    let cr = Rect { l: cc.0 - cd / 2, t: cc.1 - cd / 2, r: cc.0 - cd / 2 + cd, b: cc.1 - cd / 2 + cd };
    cv.fill_round(cr, cd as f32 / 2.0, a(tk.fg.with_a(if hot { 56 } else { 26 })));
    let k = 4.5 * v.scale * if hot { 1.12 } else { 1.0 };
    let ink = a(tk.fg);
    cv.stroke_poly(&[(cc.0 as f32 - k, cc.1 as f32 - k), (cc.0 as f32 + k, cc.1 as f32 + k)], 1.7 * v.scale, |_, _| ink);
    cv.stroke_poly(&[(cc.0 as f32 - k, cc.1 as f32 + k), (cc.0 as f32 + k, cc.1 as f32 - k)], 1.7 * v.scale, |_, _| ink);
    if v.focus == Some(Btn::Close) {
        cv.stroke_round(Rect { l: cr.l - 2, t: cr.t - 2, r: cr.r + 2, b: cr.b + 2 }, cd as f32 / 2.0 + 2.0, a(tk.accent_fill));
    }

    // The chart compartment: a label on the left, the 3 minutes on the right.
    let well = lay.spark;
    let wr = (14.0 * v.scale).min(well.h() as f32 / 2.0);
    cv.fill_round(well, wr, a(tk.panel));
    inset(cv, well, wr, a(Rgba(0, 0, 0, 120)), 3.0 * v.scale, 6.0 * v.scale);
    let lab = "last 3 min";
    let (lw, lh) = cv.measure(f.caps, lab);
    if v.confirm {
        v.note(cv, f.small, Rect { l: well.l + s(12.0), r: well.r - s(12.0), ..well }, a(tk.dim));
    } else {
        cv.text(f.caps, lab, well.l + s(10.0), (well.t + well.b) / 2 - lh / 2, a(tk.dim));
    }
    let plot = Rect { l: well.l + s(10.0) + lw + s(10.0), t: well.t + s(5.0), r: well.r - s(8.0), b: well.b - s(5.0) };
    if !v.confirm && v.d.series.len() > 1 && plot.w() > s(40.0) {
        // Chart inside its own clip so a spike never leaves the compartment.
        let old = cv.clip();
        cv.set_clip(Some(plot));
        let col = a(tone);
        cv.spark(plot, &v.d.series, col);
        cv.set_clip(old);
    }

    // Culprit and times.
    if let Some(name) = &v.d.culprit {
        let col = crate::popup::avatar_col(name);
        let av = lay.avatar;
        let arad = (7.0 * v.scale).min(av.h() as f32 / 2.0);
        if v.icon.is_some() {
            // The program's own icon on a soft raised tile.
            cv.fill_round(av, arad, a(tk.raised2));
            inset(cv, av, arad, a(Rgba(255, 255, 255, 60)), 1.2 * v.scale, 1.0 * v.scale);
            v.paint_icon(cv, Rect { l: av.l + s(3.0), t: av.t + s(3.0), r: av.r - s(3.0), b: av.b - s(3.0) }, ca);
        } else {
            cv.fill_round(av, arad, a(col));
            inset(cv, av, 7.0 * v.scale, a(Rgba(255, 255, 255, 120)), 1.2 * v.scale, 1.0 * v.scale);
            let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            let ih = cv.measure(f.caps, &initial).1;
            cv.text_center(f.caps, &initial, (av.l + av.r) / 2, (av.t + av.b) / 2 - ih / 2, a(tk.on(col)));
        }
        let n = cv.ellipsize(f.bold, name, lay.culprit.w());
        let nh = cv.measure(f.bold, "Ag").1;
        cv.text(f.bold, &n, lay.culprit.l, (lay.culprit.t + lay.culprit.b) / 2 - nh / 2, a(tk.fg));
    }
    let tt = cv.ellipsize(f.small, &times_text(v.d), lay.times.w());
    let (tw, th) = cv.measure(f.small, &tt);
    cv.text(f.small, &tt, lay.times.r - tw, (lay.times.t + lay.times.b) / 2 - th / 2, a(tk.dim));

    // Buttons: Open (yellow), Snooze (soft), End task (red, squashes while it is held).
    let pill = |cv: &mut Canvas, b: Btn, label: &str, fill: Rgba, enabled: bool, hold: f32, primary: bool| {
        let mut r = lay.rect(b);
        let down = v.pressed == Some(b);
        let hot = v.hover == Some(b) && enabled;
        // A press squashes the pill: wider and flatter, from the bottom edge.
        let sq = if hold > 0.0 { hold } else if down { 0.6 } else { 0.0 };
        let grow = (sq * 3.0 * v.scale).round() as i32;
        r = Rect { l: r.l - grow, r: r.r + grow, t: r.t + (r.h() as f32 * 0.14 * sq).round() as i32, b: r.b };
        let rad = r.h() as f32 / 2.0;
        let fill = if !enabled {
            tk.raised
        } else if down && !primary {
            fill.mix(tk.bg, 0.2)
        } else if hot {
            fill.mix(Rgba(255, 255, 255, 255), 0.14)
        } else {
            fill
        };
        cv.fill_round(r, rad, a(fill));
        if hold > 0.0 {
            // The fill runs in from the left in the crit colour.
            let w = (r.w() as f32 * hold).round() as i32;
            let hr = Rect { r: r.l + w.max(r.h() / 2), ..r };
            cv.fill_round(hr, rad, a(tk.crit));
            if hold >= 0.999 {
                cv.fill_round(r, rad, a(tk.crit));
            }
        }
        inset(cv, r, rad, a(Rgba(255, 255, 255, if primary { 190 } else { 36 })), 1.5 * v.scale, 1.2 * v.scale);
        inset(cv, r, rad, a(if primary { Rgba(90, 58, 4, 50) } else { Rgba(0, 0, 0, 80) }), -(3.0 * v.scale), 6.0 * v.scale);
        let under = if hold > 0.5 { tk.crit } else { fill };
        let ink = if enabled { tk.on_over(under, tk.bg) } else { tk.dim };
        let (t, hh) = (cv.ellipsize(f.bold, label, r.w() - s(12.0)), cv.measure(f.bold, "Ag").1);
        let tw = cv.measure(f.bold, &t).0;
        cv.text(f.bold, &t, (r.l + r.r - tw) / 2, (r.t + r.b) / 2 - hh / 2, a(ink));
        if v.focus == Some(b) {
            let fr = Rect { l: r.l - 3, t: r.t - 3, r: r.r + 3, b: r.b + 3 };
            cv.stroke_round(fr, rad + 3.0, a(tk.accent_fill));
            cv.stroke_round(Rect { l: fr.l + 1, t: fr.t + 1, r: fr.r - 1, b: fr.b - 1 }, rad + 2.0, a(tk.accent_fill));
        }
    };
    pill(cv, Btn::Open, v.open_label(), tk.accent_fill, true, 0.0, true);
    pill(cv, Btn::Snooze, v.snooze_label(), tk.raised2, true, 0.0, false);
    let end_label = match v.outcome {
        Some(Outcome::Ended) => "Ended",
        Some(Outcome::Refused) => "Windows said no",
        Some(Outcome::Snoozed) => "Snoozed",
        _ if v.hold > 0.0 => "Hold\u{2026}",
        _ => "End task",
    };
    let end_fill = tk.crit.mix(tk.bg, 0.72);
    pill(cv, Btn::End, end_label, end_fill, v.can_end && v.outcome.is_none(), v.hold, false);

    timer(cv, v.w, v.h, v.scale, v.life, tone, ca, &tk);
    true
}

/// The auto-dismiss timer: a small compartment along the bottom that the colour drains out of.
#[allow(clippy::too_many_arguments)]
fn timer(cv: &mut Canvas, w: i32, h: i32, scale: f32, life: f32, col: Rgba, k: f32, tk: &Tokens) {
    let s = |x: f32| (x * scale).round() as i32;
    let tr = Rect { l: s(18.0), t: h - s(14.0), r: w - s(18.0), b: h - s(14.0) + s(6.0) };
    cv.fill_round(tr, tr.h() as f32 / 2.0, fade(tk.fg.with_a(36), k));
    let fw = (tr.w() as f32 * life.clamp(0.0, 1.0)).round() as i32;
    if fw > 0 {
        let fr = Rect { r: tr.l + fw.max(tr.h()), ..tr };
        cv.fill_round(fr, tr.h() as f32 / 2.0, fade(col, k));
        inset(cv, fr, tr.h() as f32 / 2.0, fade(Rgba(255, 255, 255, 130), k), 1.0 * scale, 0.8 * scale);
    }
}

pub fn unlock(cv: &mut Canvas, v: &UnlockView) -> bool {
    let tk = tokens(true);
    let f = v.f;
    let s = |x: f32| (x * v.scale).round() as i32;
    let rad = (28.0 * v.scale).min(v.h as f32 / 2.0);
    let r = Rect { l: 1, t: 1, r: v.w - 1, b: v.h - 1 };
    let fa = v.fade;
    let ta = fa * v.text_a;
    cv.fill_round(r, rad, fade(tk.bg, fa));
    cv.stroke_round(r, rad, fade(tk.border2, fa));
    inset(cv, r, rad, fade(Rgba(255, 255, 255, 40), fa), 2.0 * v.scale, 1.5 * v.scale);
    inset(cv, r, rad, fade(Rgba(0, 0, 0, 90), fa), -(8.0 * v.scale), 14.0 * v.scale);

    // The coin's socket: a round compartment with a yellow rim.
    let (cx, cy) = ((v.coin.l + v.coin.r) as f32 / 2.0, (v.coin.t + v.coin.b) as f32 / 2.0);
    let cr = v.coin.w().min(v.coin.h()) as f32 / 2.0;
    cv.fill_disc(cx, cy, cr + 2.0 * v.scale, fade(tk.accent_fill.with_a(140), fa));
    cv.fill_disc(cx, cy, cr, fade(tk.well, fa));

    let tx = v.coin.r + s(16.0);
    let tw = v.w - tx - s(16.0);
    let tier_ink = tk.legible(v.tier_col, tk.bg);
    let th = |cv: &Canvas, font| cv.measure(font, "Ag").1;
    let ch = s(18.0);
    if let Some((lv, title, new_rank)) = v.level {
        let (h_num, h_t, h_nr) = (th(cv, f.big), th(cv, f.mid), th(cv, f.normal));
        let total = ch + s(4.0) + h_num + h_t + if new_rank.is_empty() { 0 } else { h_nr };
        let mut y = (v.h - total) / 2 - s(4.0);
        chip(cv, f.caps, "Level up", tx, y, ch, tk.accent_fill, tk.on_accent, ta, v.scale);
        y += ch + s(4.0);
        cv.text(f.big, &lv.to_string(), tx, y, fade(tk.accent_fill, ta));
        y += h_num;
        let t = cv.ellipsize(f.mid, title, tw);
        cv.text(f.mid, &t, tx, y, fade(tk.fg, ta));
        y += h_t;
        if !new_rank.is_empty() {
            let n = cv.ellipsize(f.normal, new_rank, tw);
            cv.text(f.normal, &n, tx, y, fade(tk.dim, ta));
        }
    } else {
        let lines = crate::render::wrap_lines(f.normal, v.line, tw, 2);
        let (h_t, h_tn, h_l) = (th(cv, f.big), th(cv, f.mid), th(cv, f.normal));
        let total = ch + s(4.0) + h_t + h_tn + lines.len() as i32 * h_l;
        let mut y = ((v.h - s(14.0)) - total) / 2;
        let w1 = chip(cv, f.caps, v.eyebrow, tx, y, ch, tk.accent_fill, tk.on_accent, ta, v.scale);
        if v.xp > 0 {
            let xp = format!("+{} XP", v.xp);
            let (xw, _) = cv.measure(f.caps, &xp);
            if w1 + s(6.0) + xw + ch < tw {
                chip(cv, f.caps, &xp, tx + w1 + s(6.0), y, ch, tk.warn, tk.on_over(tk.warn, tk.bg), ta, v.scale);
            }
        }
        y += ch + s(4.0);
        let t = cv.ellipsize(f.big, v.title, tw);
        cv.text(f.big, &t, tx, y, fade(tk.fg, ta));
        y += h_t;
        let tn = cv.ellipsize(f.mid, v.tier_name, tw);
        cv.text(f.mid, &tn, tx, y, fade(tier_ink, ta));
        y += h_tn;
        for l in &lines {
            cv.text(f.normal, l, tx, y, fade(tk.dim, ta));
            y += h_l;
        }
    }
    timer(cv, v.w, v.h, v.scale, v.life, tk.accent_fill, fa, &tk);
    true
}

/// An Insights incident as the prototype's squishy dark tile (the flyout's tile at list size): the
/// card ground, a lit lip and an inner shade, a glossy bead in the tone's colour where the plain card
/// has its stripe. The caller's texts follow in the tile's own inks (cream on dark, in both modes).
pub fn item(cv: &mut Canvas, p: &ItemPaint) -> Option<(Rgba, Rgba)> {
    let tk = tokens(true);
    let (r, s) = (p.rect, p.scale);
    if r.h() < s as i32 * 24 {
        return None;
    }
    let rad = (p.radius.max(16.0 * s)).min(r.h() as f32 / 2.0);
    drop_shadow(cv, r, rad, if p.tk.dark { Rgba(0, 0, 0, 120) } else { Rgba(44, 30, 8, 54) }, 5.0 * s, 11.0 * s, 4.0 * s);
    cv.fill_round(r, rad, tk.bg);
    cv.stroke_round(r, rad, tk.border2);
    inset(cv, r, rad, Rgba(255, 255, 255, 40), 2.0 * s, 1.5 * s);
    inset(cv, r, rad, Rgba(0, 0, 0, 90), -(6.0 * s), 11.0 * s);
    // The tone's bead: a stretched pill with a lit crown, like the flyout's chips.
    let b = Rect { l: r.l + (8.0 * s).round() as i32, t: r.t + (11.0 * s).round() as i32, r: r.l + (14.0 * s).round() as i32, b: r.b - (11.0 * s).round() as i32 };
    let bh = b.w() as f32 / 2.0;
    cv.fill_round(b, bh, p.tone);
    inset(cv, b, bh, Rgba(255, 255, 255, 150), 1.2 * s, 1.0 * s);
    inset(cv, b, bh, Rgba(0, 0, 0, 70), -(2.0 * s), 3.0 * s);
    Some((tk.fg, tk.dim))
}
