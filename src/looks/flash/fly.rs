//! The incident window and the unlock toast, as the prototype's INCOMING message window: a notched slab
//! flooded with the incident's hue, a black title tab ("INCOMING // CPU"), a condensed headline with a
//! mono subtitle, the last three minutes as black bars, a black culprit plate, three notched buttons and a
//! stepped auto-dismiss bar. Text is always black on the hue or on the black plates, never on texture.

use super::gfx::*;
use super::*;
use crate::flyout::{times_text, Btn, Outcome};
use crate::insights::Tone;
use crate::looks::ItemPaint;

/// The hue of an incident: coral for bad, yellow for warnings, green for good news, cyan for the rest.
fn tone_hue(t: Tone) -> Hue {
    HUES[match t {
        Tone::Bad => CO,
        Tone::Warn => YE,
        Tone::Good => LI,
        _ => MT,
    } as usize]
}

/// A title tab: a black plate with the hue's bright text, hanging from the top-left corner.
fn tab(cv: &mut Canvas, s: f32, text: &str, hu: Hue, tk: &Tokens, a: &dyn Fn(Rgba) -> Rgba) -> i32 {
    let f = cond(px(s, 13.0));
    let (tw, th) = cv.measure(f, text);
    let (padl, padr, h) = (px(s, 12.0), px(s, 16.0), px(s, 21.0));
    let w = tw + padl + padr;
    let n = px(s, 4.0);
    cv.fill_rect(rect(n, 0, w, h), a(tk.bg));
    cv.fill_rect(rect(0, n, n, h), a(tk.bg));
    // The tab's lower-right corner steps in.
    cv.fill_rect(rect(w - px(s, 6.0), h - px(s, 3.0), w, h), a(hu.h));
    cv.text(f, text, padl, (h - th) / 2 + px(s, 1.0), a(hu.hi));
    w
}

/// The stepped auto-dismiss bar: 6 on, 2 off, plate-coloured, along the bottom edge.
fn timer(cv: &mut Canvas, s: f32, w: i32, h: i32, life: f32, on: Rgba, off: Rgba) {
    let (seg, gap) = (px(s, 6.0), px(s, 2.0));
    let y1 = h - px(s, 2.0);
    let y0 = y1 - px(s, 4.0);
    let lit = (w as f32 * life.clamp(0.0, 1.0)) as i32;
    let mut x = px(s, 4.0);
    while x < w - px(s, 4.0) {
        let x1 = (x + seg).min(w - px(s, 4.0));
        cv.fill_rect(rect(x, y0, x1, y1), if x1 <= lit { on } else { off });
        x += seg + gap;
    }
}

/// 12,345.
fn group3(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Centre `text` in `r` with `font`, in `c`.
fn centred(cv: &mut Canvas, font: HFONT, text: &str, r: Rect, c: Rgba) {
    let (tw, th) = cv.measure(font, text);
    cv.text(font, text, (r.l + r.r - tw) / 2, (r.t + r.b - th) / 2, c);
}

pub fn flyout(cv: &mut Canvas, v: &FlyView) -> bool {
    let (tk, lay, s) = (v.tk, v.lay, v.scale);
    let d = v.d;
    let hu = tone_hue(d.tone);
    let pop = if v.reduced { 1.0 } else { (v.t / 0.16).clamp(0.0, 1.0) };
    let a = |c: Rgba| alpha(c, pop);
    let n = px(s, 4.0);
    let ink = tk.on(hu.h);
    let (plate, plate_ink) = (tk.bg, tk.fg);
    let card = lay.card;
    let pad = lay.pad;

    stp_fill(cv, card, n, a(hu.h));
    // The title tab.
    let kind = crate::look::label(&d.kind);
    let tab_w = tab(cv, s, &format!("INCOMING // {kind}"), hu, tk, &a);
    let _ = tab_w;

    // Close: a small plate with a cross; it fills with the ink when pointed at.
    let cl = lay.close;
    let hot = v.hover == Some(Btn::Close) || v.focus == Some(Btn::Close);
    let cs = px(s, 22.0);
    let cr = rect(cl.r - cs - px(s, 2.0), cl.t + (cl.h() - cs) / 2, cl.r - px(s, 2.0), cl.t + (cl.h() - cs) / 2 + cs);
    stp_fill(cv, cr, px(s, 3.0), a(if hot { plate_ink } else { plate }));
    let (ccx, ccy, k) = ((cr.l + cr.r) as f32 / 2.0, (cr.t + cr.b) as f32 / 2.0, 4.5 * s);
    let xc = a(if hot { plate } else { hu.hi });
    cv.stroke_poly(&[(ccx - k, ccy - k), (ccx + k, ccy + k)], 2.0 * s, |_, _| xc);
    cv.stroke_poly(&[(ccx - k, ccy + k), (ccx + k, ccy - k)], 2.0 * s, |_, _| xc);

    // Headline (condensed capitals) and the mono subtitle.
    let hw = cr.l - pad - px(s, 6.0);
    let head = d.headline.to_uppercase();
    let (hf, ht) = cv.fit_text(&[cond(px(s, 26.0)), cond(px(s, 22.0)), cond(px(s, 18.0))], &head, hw);
    cv.text(hf, &ht, pad, px(s, 25.0), a(ink));
    let hh = cv.measure(hf, "Ag").1;
    let sub = if v.confirm {
        "Hold End task for a second to confirm".to_string()
    } else if d.detail.is_empty() {
        times_text(d)
    } else {
        d.detail.clone()
    };
    let sf = mono(px(s, 11.5), false);
    let sub = cv.ellipsize(sf, &sub, card.w() - 2 * pad);
    cv.text(sf, &sub, pad, px(s, 25.0) + hh + px(s, 1.0), a(ink));

    // The last three minutes: black bars on the hue, the busy ones solid.
    let sp = rect(pad, px(s, 73.0), card.r - pad, px(s, 104.0));
    let (bw, gp) = (px(s, 3.0).max(2), px(s, 1.0).max(1));
    let cols = ((sp.w() + gp) / (bw + gp)).max(1);
    let len = d.series.len();
    if v.confirm {
        v.note(cv, mono(px(s, 11.5), false), sp, a(plate));
    } else if len > 1 {
        let peak = d.series.iter().cloned().fold(0.0f32, f32::max).max(0.05);
        for i in 0..cols {
            let (a0, a1) = (i as usize * len / cols as usize, ((i as usize + 1) * len / cols as usize).max(i as usize * len / cols as usize + 1).min(len));
            let m = d.series[a0..a1].iter().cloned().fold(0.0f32, f32::max).clamp(0.0, 1.0);
            let bh = ((m * sp.h() as f32).round() as i32).max(px(s, 2.0));
            let x0 = sp.l + i * (bw + gp);
            let strong = m >= 0.6 * peak.min(1.0).max(0.3);
            cv.fill_rect(rect(x0, sp.b - bh, (x0 + bw).min(sp.r), sp.b), a(alpha(plate, if strong { 1.0 } else { 0.32 })));
        }
    }
    cv.fill_rect(rect(sp.l, sp.b, sp.r, sp.b + 1), a(plate));
    if !v.confirm {
        let lf = mono(px(s, 10.0), true);
        cv.text(lf, "-3 MIN", pad, sp.b + px(s, 4.0), a(ink));
        let now = "NOW";
        cv.text_right(lf, now, card.r - pad, sp.b + px(s, 4.0), a(ink));
    }

    // The culprit plate: avatar, name, times.
    let cp = rect(pad, px(s, 123.0), card.r - pad, px(s, 145.0));
    let pn = px(s, 3.0);
    stp_fill(cv, cp, pn, a(plate));
    let mid = (cp.t + cp.b) / 2;
    let tf = mono(px(s, 10.5), false);
    let tt = times_text(d);
    let ttw = cv.measure(tf, &tt).0;
    let mut tx = cp.l + px(s, 8.0);
    if let Some(name) = &d.culprit {
        let av = px(s, 14.0);
        let col = crate::popup::avatar_col(name);
        let ar = rect(tx, mid - av / 2, tx + av, mid + av / 2);
        if v.icon.is_some() {
            cv.fill_rect(ar, a(tk.fg));
            v.paint_icon(cv, rect(ar.l + 1, ar.t + 1, ar.r - 1, ar.b - 1), pop);
        } else {
            cv.fill_rect(ar, a(col));
            let ini: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            centred(cv, mono(px(s, 10.0), true), &ini, ar, a(tk.on(col)));
        }
        tx = ar.r + px(s, 8.0);
        let nf = mono(px(s, 11.5), true);
        let nm = cv.ellipsize(nf, name, (cp.r - px(s, 8.0) - ttw - px(s, 10.0)) - tx);
        let nh = cv.measure(nf, "Ag").1;
        cv.text(nf, &nm, tx, mid - nh / 2, a(plate_ink));
    }
    let th = cv.measure(tf, &tt).1;
    cv.text(tf, &tt, cp.r - px(s, 8.0) - ttw, mid - th / 2, a(tk.dim));

    // Buttons: Open (plate), Snooze (outline), End task (plate with the hold filling it).
    let bf = mono(px(s, 11.0), true);
    let lab = |t: &str| crate::look::label(t);
    let button = |cv: &mut Canvas, b: Btn, text: &str, kind: u8, enabled: bool, hold: f32| {
        let r = lay.rect(b);
        let hot = v.hover == Some(b) && enabled;
        let down = v.pressed == Some(b);
        let bn = px(s, 3.0);
        let text = cv.ellipsize(bf, text, r.w() - px(s, 10.0));
        match kind {
            0 | 2 => {
                let ground = if !enabled {
                    alpha(plate, 0.28)
                } else if hot || down {
                    plate_ink
                } else {
                    plate
                };
                stp_fill(cv, r, bn, a(ground));
                if kind == 2 && hold > 0.0 {
                    // The hold fills the plate from the left in the light ink; the label flips where it passes.
                    let w = (r.w() as f32 * hold.clamp(0.0, 1.0)).round() as i32;
                    let fr = rect(r.l, r.t, r.l + w.max(1), r.b);
                    stp_fill(cv, r, bn, a(plate));
                    let prev = cv.clip();
                    cv.set_clip(Some(clip_to(prev, fr)));
                    stp_fill(cv, r, bn, a(plate_ink));
                    centred(cv, bf, &text, r, a(plate));
                    cv.set_clip(Some(clip_to(prev, rect(fr.r, r.t, r.r, r.b))));
                    centred(cv, bf, &text, r, a(plate_ink));
                    cv.set_clip(prev);
                } else {
                    let c = if !enabled { alpha(ink, 0.7) } else if hot || down { plate } else if kind == 0 { hu.hi } else { plate_ink };
                    centred(cv, bf, &text, r, a(c));
                }
            }
            _ => {
                let ground = if hot || down { plate } else { alpha(plate, 0.0) };
                stp_fill(cv, r, bn, a(ground));
                stp_outline(cv, r, bn, px(s, 2.0).max(2), a(plate));
                centred(cv, bf, &text, r, a(if hot || down { hu.hi } else { ink }));
            }
        }
        if v.focus == Some(b) {
            let q = rect(r.l - 3, r.t - 3, r.r + 3, r.b + 3);
            stp_outline(cv, q, bn + 1, 2, a(plate));
        }
    };
    button(cv, Btn::Open, &lab(v.open_label()), 0, true, 0.0);
    button(cv, Btn::Snooze, &lab(v.snooze_label()), 1, true, 0.0);
    let end_label = match v.outcome {
        Some(Outcome::Ended) => "Ended",
        Some(Outcome::Refused) => "Windows said no",
        _ if v.hold > 0.0 => "Hold\u{2026}",
        _ => "End task",
    };
    button(cv, Btn::End, &lab(end_label), 2, v.can_end && v.outcome.is_none(), v.hold);
    if v.focus == Some(Btn::Close) {
        stp_outline(cv, rect(cr.l - 3, cr.t - 3, cr.r + 3, cr.b + 3), n, 2, a(plate));
    }

    timer(cv, s, card.w(), card.h(), v.life, a(plate), a(alpha(plate, 0.22)));
    true
}

pub fn unlock(cv: &mut Canvas, v: &UnlockView) -> bool {
    let (tk, s) = (v.tk, v.scale);
    let hu = HUES[YE as usize];
    let a = |c: Rgba| alpha(c, v.fade);
    let ta = |c: Rgba| alpha(c, v.fade * v.text_a);
    let n = px(s, 4.0);
    let ink = tk.on(hu.h);
    let plate = tk.bg;
    let all = rect(0, 0, v.w, v.h);
    stp_fill(cv, all, n, a(hu.h));
    let head = if v.level.is_some() { "LEVEL UP".to_string() } else { crate::look::label(v.eyebrow) };
    tab(cv, s, &format!("{head} // UNLOCK"), hu, tk, &a);

    // The coin sits on a black plate (the caller composites the real coin inside `coin`).
    let c = v.coin;
    let g = px(s, 7.0);
    stp_fill(cv, rect(c.l - g, c.t - g, c.r + g, c.b + g), px(s, 4.0), a(plate));
    stp_outline(cv, rect(c.l - g, c.t - g, c.r + g, c.b + g), px(s, 4.0), 1, a(hu.hm));

    let tx = c.r + g + px(s, 14.0);
    let tw = v.w - tx - px(s, 16.0);
    let tf = mono(px(s, 11.5), false);
    let mut y = px(s, 30.0);
    if let Some((lv, title, new_rank)) = v.level {
        let bigf = wide(px(s, 46.0));
        let num = lv.to_string();
        cv.text(bigf, &num, tx, y, ta(ink));
        y += cv.measure(bigf, &num).1 + px(s, 2.0);
        let caps = title.to_uppercase();
        let (f, t) = cv.fit_text(&[cond(px(s, 26.0)), cond(px(s, 20.0))], &caps, tw);
        cv.text(f, &t, tx, y, ta(ink));
        y += cv.measure(f, "Ag").1 + px(s, 3.0);
        if !new_rank.is_empty() {
            let r = cv.ellipsize(tf, new_rank, tw);
            cv.text(tf, &r, tx, y, ta(ink));
        }
    } else {
        let caps = v.title.to_uppercase();
        let (f, t) = cv.fit_text(&[cond(px(s, 28.0)), cond(px(s, 22.0)), cond(px(s, 18.0))], &caps, tw);
        cv.text(f, &t, tx, y, ta(ink));
        y += cv.measure(f, "Ag").1 + px(s, 3.0);
        // The tier as a black tag in its own bright colour.
        let tag_f = mono(px(s, 10.5), true);
        let tier = v.tier_name.to_uppercase();
        let tag_w = cv.measure(tag_f, &tier).0 + px(s, 16.0);
        let tag = rect(tx, y, (tx + tag_w).min(tx + tw), y + px(s, 19.0));
        stp_fill(cv, tag, px(s, 3.0), ta(plate));
        centred(cv, tag_f, &tier, tag, ta(tk.legible(v.tier_col, tk.bg)));
        y = tag.b + px(s, 6.0);
        let lines = crate::render::wrap_lines(tf, v.line, tw, 2);
        let lh = cv.measure(tf, "Ag").1;
        for l in &lines {
            cv.text(tf, l, tx, y, ta(ink));
            y += lh;
        }
        if v.xp > 0 {
            y += px(s, 5.0);
            let label = format!("+{} XP", group3(v.xp as u64));
            let xf = mono(px(s, 11.0), true);
            let xw = cv.measure(xf, &label).0 + px(s, 18.0);
            let xr = rect(tx, y, tx + xw, y + px(s, 20.0));
            stp_fill(cv, xr, px(s, 3.0), ta(plate));
            centred(cv, xf, &label, xr, ta(hu.hi));
        }
    }
    if !v.reduced {
        timer(cv, s, v.w, v.h, v.life, a(plate), a(alpha(plate, 0.22)));
    }
    true
}

/// An Insights incident as the INCOMING slab: a notched block flooded with the incident's hue, the
/// black tab on its top edge hanging from the left corner (as in the window) and, down the right
/// edge, a few stepped black bars like the window's chart. Text is black on the hue (`tk.on`).
pub fn item(cv: &mut Canvas, p: &ItemPaint) -> Option<(Rgba, Rgba)> {
    let (tk, r, s) = (p.tk, p.rect, p.scale);
    let hu = tone_hue(p.kind);
    let n = step(s);
    stp_fill(cv, r, n, hu.h);
    let ink = tk.on(hu.h);
    // A black tag square at the left, where the plain card has its stripe, with the tone's bright pip.
    let tag = rect(r.l + px(s, 8.0), r.t + px(s, 10.0), r.l + px(s, 14.0), r.b - px(s, 10.0));
    cv.fill_rect(tag, tk.bg);
    cv.fill_rect(rect(tag.l, tag.t, tag.r, tag.t + (tag.w() * 2).min(tag.h())), hu.hi);
    // Stepped bars along the right edge, the incident's skyline (steady per card).
    let cell = px(s, 3.0).max(2);
    let cols = 3;
    let seed = (r.l ^ (r.t >> 2) ^ r.w()) as u32;
    for i in 0..cols {
        let x1 = r.r - px(s, 3.0) - i * (cell + 1);
        let hh = ((hash01(seed as i32, i) * 0.6 + 0.3) * (r.h() - 2 * px(s, 8.0)) as f32 / cell as f32).floor() as i32 * cell;
        let hh = hh.max(cell);
        cv.fill_rect(rect(x1 - cell, r.b - px(s, 6.0) - hh, x1, r.b - px(s, 6.0)), alpha(tk.bg, if i == 0 { 1.0 } else { 0.5 }));
    }
    Some((ink, mix(ink, hu.h, 0.18)))
}
