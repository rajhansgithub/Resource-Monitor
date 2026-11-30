//! Signal HUD incident flyout and unlock toast: the target dossier. An ink strip with the CRIT tag
//! and the incident id, the culprit's headline in condensed capitals, a three minute trace with a
//! crosshair locked on the spike, three bracketed actions (End task is hold-to-confirm and fills
//! with signal) and a row of ticks that drains like a bracket counting down. Every text sits on a
//! solid plate; the hatch lives only inside the chart and the empty ticks.

use super::gauges::{plot, reticle};
use super::prim::*;
use crate::flyout::{Btn, FlyView, Outcome, UnlockView, LIFE_S};
use crate::looks::ItemPaint;
use crate::insights::Tone;
use crate::liticon::{Anim, Glyph, Live};
use crate::render::{Canvas, Rgba};
use crate::util::Rect;

/// Size of the flyout in epx. The layout of `flyout::layout` fills the top 180; the ticks go below.
pub const SIZE: (i32, i32) = (420, 212);
/// Ticks of the auto-close countdown.
const TICKS: i32 = 28;

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

fn tag_of(t: Tone) -> &'static str {
    match t {
        Tone::Bad => "CRIT",
        Tone::Warn => "WARN",
        Tone::Good => "OK",
        _ => "INFO",
    }
}

fn glyph_of(kind: &str) -> Option<Glyph> {
    match kind.to_ascii_uppercase().as_str() {
        "CPU" => Some(Glyph::Cpu),
        "RAM" | "MEMORY" => Some(Glyph::Dimm),
        "GPU" => Some(Glyph::GpuCard),
        "DISK" | "DRIVE" | "STORAGE" => Some(Glyph::Ssd),
        _ => None,
    }
}

/// The text `s` at (x, y) in `font`; returns its width.
fn put(cv: &mut Canvas, font: windows_sys::Win32::Graphics::Gdi::HFONT, s: &str, x: i32, y: i32, c: Rgba) -> i32 {
    cv.text(font, s, x, y, c)
}

/// Centre a one line text vertically in `r` from `x`.
fn put_mid(cv: &mut Canvas, font: windows_sys::Win32::Graphics::Gdi::HFONT, s: &str, x: i32, r: Rect, c: Rgba) -> i32 {
    let h = cv.measure(font, "Ag").1;
    cv.text(font, s, x, (r.t + r.b) / 2 - h / 2, c)
}

/// Draw the "N %" word in the accent, the rest in the ink: the prototype's `CPU PINNED AT 98%`.
fn headline(cv: &mut Canvas, font: windows_sys::Win32::Graphics::Gdi::HFONT, text: &str, x: i32, y: i32, fgc: Rgba, acc: Rgba) {
    let sp = cv.measure(font, " ").0.max(3);
    let mut cx = x;
    for (i, w) in text.split(' ').enumerate() {
        if i > 0 {
            cx += sp;
        }
        let hot = w.contains('%') && w.chars().any(|c| c.is_ascii_digit());
        cx += cv.text(font, w, cx, y, if hot { acc } else { fgc });
    }
}

pub fn flyout(cv: &mut Canvas, v: &FlyView) -> bool {
    let (tk, f, lay) = (v.tk, v.f, v.lay);
    let s = v.scale;
    let sp = |x: f32| px(x, s);
    let pop = if v.reduced { 1.0 } else { (v.t / 0.14).clamp(0.0, 1.0) };
    let a = |c: Rgba| fade(c, pop);
    let sig = signal(tk);
    let th = if s >= 1.4 { 2 } else { 1 };

    // Unfold from the top left corner (the dossier opens like a panel), 320 ms.
    let old_clip = if !v.reduced && v.t < 0.32 {
        let k = ease_out(v.t / 0.32);
        let r = Rect { l: 0, t: 0, r: (v.w as f32 * (0.35 + 0.65 * k)).round() as i32, b: (v.h as f32 * (0.35 + 0.65 * k)).round() as i32 };
        Some(clip_to(cv, r))
    } else {
        None
    };

    let card = lay.card;
    cv.fill_rect(card, a(tk.panel));
    frame(cv, card, 1, a(sig));

    // ---- the strip: tag, id, state, time, close.
    let strip = Rect { b: card.t + sp(30.0), ..card };
    cv.fill_rect(strip, a(tk.alt));
    let snoozed = matches!(v.outcome, Some(Outcome::Snoozed));
    let chip_c = if snoozed { tk.dim } else { sig };
    let chip_ink = if snoozed { tk.bg } else { tk.on_accent };
    let tag = tag_of(v.d.tone);
    let (tw, thh) = cv.measure(f.caps, tag);
    let chip = Rect { l: lay.pad, t: strip.t + (strip.h() - (thh + sp(6.0))) / 2, r: lay.pad + tw + sp(12.0), b: strip.t + (strip.h() - (thh + sp(6.0))) / 2 + thh + sp(6.0) };
    cv.fill_rect(chip, a(chip_c));
    put(cv, f.caps, tag, chip.l + sp(6.0), chip.t + sp(3.0), a(chip_ink));
    let id = format!("INC-{:04}", (v.d.start_ms / 1000) % 10_000);
    let mut x = chip.r + sp(10.0);
    let right_lim = lay.close.l - sp(6.0);
    x += put_mid(cv, f.caps, &id, x, strip, a(tk.alt_fg)) + sp(10.0);
    let state = match v.outcome {
        Some(Outcome::Ended) => "PROCESS ENDED",
        Some(Outcome::Refused) => "ACCESS DENIED",
        Some(Outcome::Snoozed) => "SNOOZED 1 H",
        None if v.d.end_ms.is_none() => "TARGET LOCKED",
        None => "LOGGED",
    };
    let when = if v.d.end_ms.is_none() { format!("{} \u{00B7} NOW", crate::insights::time::hhmm(v.d.start_ms)) } else { crate::insights::time::hhmm(v.d.end_ms.unwrap_or(v.d.start_ms)) };
    let ww = cv.measure(f.caps, &when).0;
    if x + cv.measure(f.caps, state).0 + sp(12.0) + ww <= right_lim {
        put_mid(cv, f.caps, state, x, strip, a(tk.alt_dim));
    }
    if right_lim - ww > x {
        put_mid(cv, f.caps, &when, right_lim - ww, strip, a(tk.alt_fg));
    }
    // Close: an X on the strip (the hit area is the layout's).
    let (cx, cy) = ((lay.close.l + lay.close.r) / 2, (strip.t + strip.b) / 2);
    let k = sp(4.5) as f32;
    let xc = a(tk.alt_fg);
    cv.stroke_poly(&[(cx as f32 - k, cy as f32 - k), (cx as f32 + k, cy as f32 + k)], 1.5 * s.max(1.0), |_, _| xc);
    cv.stroke_poly(&[(cx as f32 - k, cy as f32 + k), (cx as f32 + k, cy as f32 - k)], 1.5 * s.max(1.0), |_, _| xc);
    let close_box = Rect { l: cx - sp(11.0), t: cy - sp(11.0), r: cx + sp(11.0), b: cy + sp(11.0) };
    if v.hover == Some(Btn::Close) {
        brackets(cv, close_box, sp(5.0), 1, a(sig));
    }
    if v.focus == Some(Btn::Close) {
        brackets(cv, close_box, sp(6.0), th, a(tk.alt_fg));
    }

    // ---- the headline row: the incident's part in a bracketed box, then the sentence.
    let y0 = strip.b + sp(6.0);
    let size = (lay.head.b - y0).max(sp(24.0));
    let icon = Rect { l: lay.pad, t: y0, r: lay.pad + size, b: y0 + size };
    cv.fill_rect(icon, a(tk.well));
    brackets(cv, Rect { l: icon.l - 2, t: icon.t - 2, r: icon.r + 2, b: icon.b + 2 }, sp(5.0), 1, a(sig));
    let last = v.d.series.iter().rev().find(|x| x.is_finite()).copied().unwrap_or(0.0).clamp(0.0, 1.0);
    match glyph_of(&v.d.kind) {
        Some(g) => {
            let live = Live { v: last * 100.0, ..Live::default() };
            let inset = sp(2.0) as f32;
            crate::liticon::draw(cv, g, icon.l as f32 + inset, icon.t as f32 + inset, size as f32 - 2.0 * inset, &live, &Anim::default(), tk);
        }
        None => {
            let g = display(sp(20.0), 600);
            let w = cv.measure(g, "!").0;
            cv.text(g, "!", (icon.l + icon.r) / 2 - w / 2, icon.t + (size - cv.measure(g, "Ag").1) / 2, a(tk.accent));
        }
    }
    let hx = icon.r + sp(12.0);
    let hw = card.r - lay.pad - hx;
    let text = v.d.headline.to_uppercase();
    let tries = [display(sp(26.0), 600), display(sp(22.0), 600), display(sp(18.0), 600)];
    let (hf, t) = cv.fit_text(&tries, &text, hw);
    let hth = cv.measure(hf, "Ag").1;
    let hy = icon.t + (size - hth) / 2;
    if matches!(t, std::borrow::Cow::Borrowed(_)) {
        headline(cv, hf, &t, hx, hy, a(tk.fg), a(tk.accent));
    } else {
        put(cv, hf, &t, hx, hy, a(tk.fg));
    }

    // ---- the trace with the crosshair on the spike.
    let sr = lay.spark;
    cv.fill_rect(sr, a(tk.well));
    frame(cv, sr, 1, a(line(tk)));
    let inner = Rect { l: sr.l + 1, t: sr.t + 1, r: sr.r - 1, b: sr.b - 1 };
    if v.confirm {
        // A confirmation warns where the trace would be.
        let w = put_mid(cv, f.caps, "[WARN]", inner.l + sp(8.0), inner, a(sig));
        v.note(cv, f.small, Rect { l: inner.l + sp(8.0) + w + sp(8.0), r: inner.r - sp(8.0), ..inner }, a(tk.fg));
    }
    let series = &v.d.series;
    let n = series.len();
    // The critical band: where the trace is at or over 90 %.
    if n > 1 {
        let (mut i0, mut i1) = (usize::MAX, 0usize);
        for (i, &x) in series.iter().enumerate() {
            if x >= 0.9 {
                i0 = i0.min(i);
                i1 = i;
            }
        }
        if i0 != usize::MAX {
            let xx = |i: usize| inner.l + ((i as f32 / (n - 1) as f32) * (inner.w() - 1) as f32).round() as i32;
            cv.fill_rect(Rect { l: xx(i0), r: xx(i1) + 1, ..inner }, a(sig.with_a(34)));
        }
        let hh = inner.h() as f32;
        let edge = (hh * 0.04).max(1.0);
        let ty = (inner.b as f32 - edge - (hh - 2.0 * edge) * 0.9).round() as i32;
        dash_h(cv, inner.l, inner.r, ty, sp(5.0), sp(4.0), a(sig));
    }
    let pk = plot(cv, inner, series, a(sig), false);
    if let Some(pk) = pk {
        let rad = (sp(6.0) as f32 * if v.reduced { 1.0 } else { 1.0 + 0.2 * (v.t * 24.0).sin() }).round() as i32;
        // The lock sits on the spike, kept inside the plot when the spike touches its edge.
        let (lx, ly) = (pk.x.clamp(inner.l + rad + 2, inner.r - rad - 2), pk.y.clamp(inner.t + rad + 2, inner.b - rad - 2));
        reticle(cv, lx, ly, rad, a(sig), a(tk.fg.with_a(130)), inner);
        let tag = format!("[{}%]", (pk.v * 100.0).round() as i32);
        let (tw, thh) = cv.measure(f.caps, &tag);
        let (bw, bh) = (tw + sp(10.0), thh + sp(4.0));
        let bx = if lx + rad + sp(8.0) + bw <= inner.r - 2 { lx + rad + sp(8.0) } else { (lx - rad - sp(8.0) - bw).max(inner.l + 2) };
        let by = (ly - bh / 2).clamp(inner.t + 2, inner.b - bh - 2);
        cv.fill_rect(Rect { l: bx, t: by, r: bx + bw, b: by + bh }, a(tk.alt));
        put(cv, f.caps, &tag, bx + sp(5.0), by + sp(2.0), a(tk.alt_fg));
    }
    // Axis labels on solid plates.
    for (label, left) in [("-3 MIN", true), ("NOW", false)].into_iter().filter(|_| !v.confirm) {
        let (tw, thh) = cv.measure(f.caps, label);
        let (bw, bh) = (tw + sp(8.0), thh + sp(2.0));
        let bx = if left { inner.l } else { inner.r - bw };
        cv.fill_rect(Rect { l: bx, t: inner.b - bh, r: bx + bw, b: inner.b }, a(tk.well));
        put(cv, f.caps, label, bx + sp(4.0), inner.b - bh + sp(1.0), a(tk.dim));
    }

    // ---- the culprit and the times.
    if let Some(name) = &v.d.culprit {
        let av = lay.avatar;
        cv.fill_rect(av, a(tk.raised));
        frame(cv, av, 1, a(line(tk)));
        if v.icon.is_some() {
            v.paint_icon(cv, Rect { l: av.l + 2, t: av.t + 2, r: av.r - 2, b: av.b - 2 }, pop);
            brackets(cv, av, sp(4.0), 1, a(sig));
        } else {
            let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            let g = display(sp(15.0), 600);
            let (iw, ih) = cv.measure(g, &initial);
            cv.text(g, &initial, (av.l + av.r) / 2 - iw / 2, (av.t + av.b) / 2 - ih / 2, a(tk.accent));
        }
        let nm = cv.ellipsize(f.bold, name, lay.culprit.w());
        put_mid(cv, f.bold, &nm, lay.culprit.l, lay.culprit, a(tk.fg));
    }
    let tt = cv.ellipsize(f.small, &crate::flyout::times_text(v.d).to_uppercase(), lay.times.w());
    let ttw = cv.measure(f.small, &tt).0;
    put_mid(cv, f.small, &tt, lay.times.r - ttw, lay.times, a(tk.dim));

    // ---- actions.
    let end_label = match v.outcome {
        Some(Outcome::Ended) => "[ENDED]".to_string(),
        Some(Outcome::Refused) => "[ACCESS DENIED]".to_string(),
        _ if v.hold > 0.0 => format!("[ENDING {:03}%]", (v.hold * 100.0).round() as i32),
        _ if !v.can_end => "[END TASK]".to_string(),
        _ => "[HOLD \u{00B7} END TASK]".to_string(),
    };
    for (b, label) in [(Btn::Open, format!("[{}]", v.open_label().to_uppercase())), (Btn::Snooze, format!("[{}]", v.snooze_label().to_uppercase())), (Btn::End, end_label)] {
        let r = lay.rect(b);
        let end = b == Btn::End;
        let enabled = if end { v.can_end && v.outcome.is_none() } else { true };
        let hot = v.hover == Some(b) && enabled;
        let down = v.pressed == Some(b) && enabled;
        let outcome_done = end && v.outcome.is_some();
        let edge = if end && enabled || hot { sig } else { line(tk) };
        cv.fill_rect(r, a(if down { tk.raised } else { tk.panel }));
        frame(cv, r, 1, a(edge));
        let ink = if !enabled { tk.dim } else if end || hot { tk.accent } else { tk.fg };
        let (font, text) = cv.fit_first(&[(f.caps, label.as_str()), (f.caps, "[END]")], r.w() - sp(10.0));
        let (tw, thh) = cv.measure(font, &text);
        let (tx, ty) = ((r.l + r.r) / 2 - tw / 2, (r.t + r.b) / 2 - thh / 2);
        if end && v.hold > 0.0 && !outcome_done {
            // The hold fills the plate with signal; the label turns to the ink on signal inside the fill.
            let fw = (r.w() as f32 * v.hold.clamp(0.0, 1.0)).round() as i32;
            cv.fill_rect(Rect { r: r.l + fw, ..r }, a(sig));
            let old = clip_to(cv, Rect { l: r.l + fw, ..r });
            cv.text(font, &text, tx, ty, a(ink));
            restore(cv, old);
            let old = clip_to(cv, Rect { r: r.l + fw, ..r });
            cv.text(font, &text, tx, ty, a(tk.on_accent));
            restore(cv, old);
        } else {
            cv.text(font, &text, tx, ty, a(ink));
        }
        if hot || (v.pressed == Some(b) && enabled) {
            brackets(cv, r, sp(5.0), th, a(sig));
        }
        if v.focus == Some(b) {
            brackets(cv, Rect { l: r.l - 2, t: r.t - 2, r: r.r + 2, b: r.b + 2 }, sp(6.0), th, a(tk.fg));
        }
    }

    // ---- the countdown: ticks drain from the right like a bracket closing.
    let paused = v.hover.is_some() || v.pressed.is_some() || v.focus.is_some();
    let secs = (v.life * LIFE_S).ceil().max(0.0) as i32;
    let label = if v.outcome.is_some() { "CLOSING".to_string() } else if paused { format!("PAUSED \u{00B7} {secs:02} S") } else { format!("AUTO-CLOSE {secs:02} S") };
    let lw = cv.measure(f.caps, "AUTO-CLOSE 00 S").0;
    let row = Rect { l: lay.pad, t: lay.open.b + sp(11.0), r: card.r - lay.pad, b: lay.open.b + sp(11.0) + sp(10.0) };
    let area = Rect { r: row.r - lw - sp(12.0), ..row };
    let on = (v.life.clamp(0.0, 1.0) * TICKS as f32).ceil() as i32;
    let gap = sp(3.0).max(2);
    let tw = ((area.w() - gap * (TICKS - 1)) / TICKS).max(1);
    for i in 0..TICKS {
        let x = area.l + i * (tw + gap);
        if i < on {
            cv.fill_rect(Rect { l: x, t: row.t, r: x + tw, b: row.b }, a(sig));
        } else {
            cv.fill_rect(Rect { l: x, t: row.b - sp(4.0), r: x + tw, b: row.b }, a(tk.dim.with_a(110)));
        }
    }
    let lwd = cv.measure(f.caps, &label).0;
    put_mid(cv, f.caps, &label, row.r - lwd, row, a(tk.dim));

    // Corner brackets over everything: the dossier's frame.
    brackets(cv, card, sp(11.0), 2, a(sig));
    if let Some(o) = old_clip {
        restore(cv, o);
    }
    true
}

// ------------------------------------------------------------------ unlock toast

pub fn unlock(cv: &mut Canvas, v: &UnlockView) -> bool {
    let (tk, f) = (v.tk, v.f);
    let s = v.scale;
    let sp = |x: f32| px(x, s);
    let a = |c: Rgba| fade(c, v.fade);
    let ta = |c: Rgba| fade(c, v.fade * v.text_a);
    let sig = signal(tk);
    let card = Rect { l: 0, t: 0, r: v.w, b: v.h };
    cv.fill_rect(card, a(tk.panel));
    frame(cv, card, 1, a(sig));

    // Strip: tag, tier, XP.
    let strip = Rect { b: sp(28.0), ..card };
    cv.fill_rect(strip, a(tk.alt));
    let tag = if v.level.is_some() { "LEVEL UP" } else { "UNLOCK" };
    let (tw, thh) = cv.measure(f.caps, tag);
    let ch = thh + sp(6.0);
    let chip = Rect { l: sp(12.0), t: (strip.h() - ch) / 2, r: sp(12.0) + tw + sp(12.0), b: (strip.h() - ch) / 2 + ch };
    cv.fill_rect(chip, a(sig));
    put(cv, f.caps, tag, chip.l + sp(6.0), chip.t + sp(3.0), a(tk.on_accent));
    let mut right = card.r - sp(12.0);
    if v.xp > 0 {
        let xp = format!("+{} XP", v.xp);
        let w = cv.measure(f.caps, &xp).0;
        put_mid(cv, f.caps, &xp, right - w, strip, ta(tk.alt_fg));
        right -= w + sp(12.0);
    }
    let tier = v.tier_name.to_uppercase();
    let tier = cv.ellipsize(f.caps, &tier, (right - chip.r - sp(10.0)).max(0));
    put_mid(cv, f.caps, &tier, chip.r + sp(10.0), strip, ta(tk.alt_dim));

    // The coin's plate: solid, with the brackets of a target round it.
    let cb = Rect { l: v.coin.l - sp(2.0), t: v.coin.t - sp(2.0), r: v.coin.r + sp(2.0), b: v.coin.b + sp(2.0) };
    cv.fill_rect(cb, a(tk.well));
    frame(cv, cb, 1, a(line(tk)));
    brackets(cv, Rect { l: cb.l - sp(3.0), t: cb.t - sp(3.0), r: cb.r + sp(3.0), b: cb.b + sp(3.0) }, sp(9.0), 2, a(sig));

    // Text column.
    let tx = v.coin.r + sp(18.0);
    let tw = card.r - tx - sp(16.0);
    let ink = tk.legible(v.tier_col, tk.panel);
    let body_t = strip.b + sp(8.0);
    let body_b = v.h - sp(30.0);
    if let Some((lv, title, new_rank)) = v.level {
        let big = display(sp(54.0), 500);
        let bh = cv.measure(big, "Ag").1;
        let mid = display(sp(22.0), 600);
        let mh = cv.measure(mid, "Ag").1;
        let nh = cv.measure(f.small, "Ag").1;
        let total = bh + mh + if new_rank.is_empty() { 0 } else { nh };
        let mut y = body_t + ((body_b - body_t) - total).max(0) / 2;
        cv.text(big, &lv.to_string(), tx, y, ta(tk.accent));
        y += bh;
        let t = cv.ellipsize(mid, &title.to_uppercase(), tw);
        cv.text(mid, &t, tx, y, ta(tk.fg));
        y += mh;
        if !new_rank.is_empty() {
            let n = cv.ellipsize(f.small, &new_rank.to_uppercase(), tw);
            cv.text(f.small, &n, tx, y, ta(tk.dim));
        }
    } else {
        let tries = [display(sp(28.0), 600), display(sp(23.0), 600), display(sp(19.0), 600)];
        let title_up = v.title.to_uppercase();
        let (tf, t) = cv.fit_text(&tries, &title_up, tw);
        let th = cv.measure(tf, "Ag").1;
        let lines = crate::render::wrap_lines(f.small, v.line, tw, 2);
        let lh = cv.measure(f.small, "Ag").1;
        let eh = cv.measure(f.caps, "Ag").1;
        let total = th + eh + sp(4.0) + lines.len() as i32 * lh;
        let mut y = body_t + ((body_b - body_t) - total).max(0) / 2;
        cv.text(tf, &t, tx, y, ta(tk.fg));
        y += th;
        cv.text(f.caps, &v.tier_name.to_uppercase(), tx, y, ta(ink));
        y += eh + sp(4.0);
        for l in &lines {
            cv.text(f.small, l, tx, y, ta(tk.dim));
            y += lh;
        }
    }

    // The countdown: ticks drain like the flyout's.
    let row = Rect { l: tx, t: v.h - sp(20.0), r: card.r - sp(16.0), b: v.h - sp(10.0) };
    let on = (v.life.clamp(0.0, 1.0) * TICKS as f32).ceil() as i32;
    let gap = sp(3.0).max(2);
    let w1 = ((row.w() - gap * (TICKS - 1)) / TICKS).max(1);
    for i in 0..TICKS {
        let x = row.l + i * (w1 + gap);
        if i < on {
            cv.fill_rect(Rect { l: x, t: row.t, r: x + w1, b: row.b }, a(sig));
        } else {
            cv.fill_rect(Rect { l: x, t: row.b - sp(4.0), r: x + w1, b: row.b }, a(tk.dim.with_a(110)));
        }
    }
    brackets(cv, card, sp(11.0), 2, a(sig));
    true
}

/// An Insights incident as a dossier card: panel ground, the 1 px frame, a solid tone bar down the left,
/// reticle brackets in the tone's colour, a hatched foot (the dossier's "locked" band) and a ruler of
/// ticks along the right edge. Nothing is drawn under the caller's texts.
pub fn item(cv: &mut Canvas, p: &ItemPaint) -> Option<(Rgba, Rgba)> {
    let (tk, r, s) = (p.tk, p.rect, p.scale);
    let sp = |x: f32| px(x, s);
    let tone = p.tone;
    cv.fill_rect(r, tk.panel);
    frame(cv, r, 1, line(tk));
    // Solid bar: the severity, as the strip's tag is on the flyout.
    cv.fill_rect(Rect { l: r.l + sp(8.0), t: r.t + sp(10.0), r: r.l + sp(11.0), b: r.b - sp(10.0) }, tone);
    // Hatched foot, under the last text line (the card keeps 8 px below its text).
    let foot = Rect { l: r.l + sp(1.0), t: r.b - sp(5.0), r: r.r - sp(1.0), b: r.b - sp(1.0) };
    hatch(cv, foot, fade(tone, 0.55), sp(4.0));
    // Ruler along the right edge: a tick every 6 px, a long one every 5th.
    let rx = r.r - sp(1.0);
    let mut y = r.t + sp(8.0);
    let mut k = 0;
    while y < r.b - sp(8.0) {
        let len = if k % 5 == 0 { sp(6.0) } else { sp(3.0) };
        cv.fill_rect(Rect { l: rx - len, t: y, r: rx, b: y + 1 }, fade(tk.dim, 0.5));
        y += sp(6.0);
        k += 1;
    }
    brackets(cv, r, sp(8.0), if s >= 1.4 { 2 } else { 1 }, tone);
    Some((tk.fg, tk.dim))
}
