//! Lime Terminal Upgraded: the incident flyout and the unlock toast as terminal alert panes, and
//! the Insights incident item's surface (the prototype's `#inflyout` and `.inc` objects).
//!
//! A pane is always the dark terminal, in light mode too (like the prototype's flyout on a light
//! Windows desktop): a tone-coloured title bar (`[!] CRIT  rm-watch // incident`), log lines that
//! type in from the left, a block-character history (`▁▂▃▄▅▆▇█`), bracketed commands, the
//! hold-to-confirm `[hold] kill -9 name`, and the auto-dismiss countdown as a `$` prompt line with
//! a blinking cursor. Everything is drawn inside the rectangles `fly_layout` hands out.

use super::super::{tokens, ItemPaint};
use super::decor::{mark, ticks};
use crate::flyout::{times_text, Btn, FlyView, Layout, Outcome, UnlockView};
use crate::insights::Tone;
use crate::render::{Canvas, Rgba};
use crate::util::Rect;

/// Flyout size in epx.
pub const FLY_SIZE: (i32, i32) = (404, 244);

fn al(c: Rgba, k: f32) -> Rgba {
    c.with_a((c.3 as f32 * k.clamp(0.0, 1.0)).round() as u8)
}

fn lh(cv: &Canvas, f: windows_sys::Win32::Graphics::Gdi::HFONT) -> i32 {
    cv.measure(f, "Ag").1
}

/// The terminal's ink, whatever the app's mode.
struct Ink {
    ground: Rgba,
    well: Rgba,
    fg: Rgba,
    dim: Rgba,
    lime: Rgba,
    amber: Rgba,
    red: Rgba,
    line: Rgba,
}

fn ink() -> Ink {
    let d = tokens(crate::look::Look::LimeUp, true);
    Ink { ground: d.lcd, well: Rgba(0x0E, 0x0F, 0x10, 255), fg: d.fg, dim: d.dim, lime: d.accent_fill, amber: d.warn, red: d.crit, line: d.border }
}

fn tone_of(k: &Ink, t: Tone) -> (Rgba, &'static str) {
    match t {
        Tone::Bad => (k.red, "CRIT"),
        Tone::Warn => (k.amber, "WARN"),
        Tone::Good => (k.lime, "OK"),
        _ => (k.lime, "INFO"),
    }
}

// ------------------------------------------------------------------ layout

/// The flyout's rectangles: title bar with the close box, `$` line, headline, history, culprit
/// row, three bracketed commands, countdown line, and the thin timer along the bottom.
pub fn fly_layout(w: i32, h: i32, sc: f32) -> Option<Layout> {
    let mut l = crate::flyout::layout(w, h, sc);
    let s = |v: f32| (v * sc).round() as i32;
    let pad = s(12.0);
    l.pad = pad;
    l.close = Rect { l: w - s(34.0), t: s(2.0), r: w - s(4.0), b: s(28.0) };
    l.head = Rect { l: pad, t: s(56.0), r: w - pad, b: s(96.0) };
    l.spark = Rect { l: pad + s(34.0), t: s(100.0), r: w - pad - s(44.0), b: s(134.0) };
    let row = Rect { l: pad, t: s(152.0), r: w - pad, b: s(170.0) };
    l.avatar = Rect { l: row.l, t: row.t, r: row.l + s(18.0), b: row.b };
    let half = row.l + row.w() * 11 / 20;
    l.culprit = Rect { l: l.avatar.r + s(8.0), t: row.t, r: half - s(6.0), b: row.b };
    l.times = Rect { l: half, t: row.t, r: row.r, b: row.b };
    let (by, bh, gap) = (s(178.0), s(30.0), s(6.0));
    l.open = Rect { l: pad, t: by, r: pad + s(88.0), b: by + bh };
    l.snooze = Rect { l: l.open.r + gap, t: by, r: l.open.r + gap + s(116.0), b: by + bh };
    l.end = Rect { l: l.snooze.r + gap, t: by, r: w - pad, b: by + bh };
    l.timer = Rect { l: 0, t: h - s(3.0), r: w, b: h };
    Some(l)
}

// ------------------------------------------------------------------ pieces

/// Reveal of the `i`-th log line: a left-to-right wipe in 24 steps, 160 ms apart (`ift` keyframes).
fn typed(v: &FlyView, i: usize) -> f32 {
    if v.reduced {
        return 1.0;
    }
    (((v.t - 0.16 * i as f32) / 0.44).clamp(0.0, 1.0) * 24.0).floor() / 24.0
}

/// Run `draw` with the clip cut to the first `p` of `r`'s width (the wipe).
fn wipe(cv: &mut Canvas, r: Rect, p: f32, draw: impl FnOnce(&mut Canvas)) {
    if p <= 0.0 {
        return;
    }
    let prev = cv.clip();
    let mut c = Rect { r: r.l + (r.w() as f32 * p).ceil() as i32, ..r };
    if let Some(q) = prev {
        c = Rect { l: c.l.max(q.l), t: c.t.max(q.t), r: c.r.min(q.r), b: c.b.min(q.b) };
    }
    cv.set_clip(Some(c));
    draw(cv);
    cv.set_clip(prev);
}

/// "3M 12S" for the title bar.
fn span_text(start: u64, end: u64) -> String {
    let s = end.saturating_sub(start) / 1000;
    if s < 60 {
        format!("{}S", s.max(1))
    } else {
        format!("{}M {:02}S", s / 60, s % 60)
    }
}

/// Block-character history: one column per slice of the series, eight heights, hot values warm.
fn blocks(cv: &mut Canvas, r: Rect, series: &[f32], hot: bool, k: &Ink, sc: f32, a: &dyn Fn(Rgba) -> Rgba) {
    cv.fill_rect(r, a(k.well));
    if series.is_empty() {
        return;
    }
    let col = ((7.0 * sc).round() as i32).max(4);
    let n = ((r.w() - 4) / col).max(1) as usize;
    let inner = Rect { l: r.l + 2, t: r.t + 2, r: r.r - 2, b: r.b - 2 };
    for i in 0..n {
        let (s0, s1) = (i * series.len() / n, ((i + 1) * series.len() / n).max(i * series.len() / n + 1).min(series.len()));
        let v = series[s0..s1].iter().copied().fold(0.0f32, f32::max).clamp(0.0, 1.0);
        let lv = ((v * 8.0).floor() as i32).clamp(0, 7) + 1;
        let hh = inner.h() * lv / 8;
        let c = if hot && v >= 0.82 {
            k.red
        } else if hot && v >= 0.55 {
            k.amber
        } else {
            k.lime
        };
        let x = inner.l + i as i32 * col;
        cv.fill_rect(Rect { l: x, t: inner.b - hh, r: (x + col - 1).min(inner.r), b: inner.b }, a(c));
    }
}

/// A bracketed command's surface and label.
#[allow(clippy::too_many_arguments)]
fn command(cv: &mut Canvas, v: &FlyView, r: Rect, label: &str, ink_c: Rgba, b: Btn, enabled: bool, hold: f32, a: &dyn Fn(Rgba) -> Rgba) {
    let k = ink();
    let hot = enabled && v.hover == Some(b);
    let down = enabled && v.pressed == Some(b);
    let end = b == Btn::End;
    if hot && !end {
        cv.fill_rect(r, a(ink_c));
    } else if down {
        cv.fill_rect(r, a(al(ink_c, 0.18)));
    }
    if end {
        cv.stroke_round(r, 0.0, a(if enabled { al(k.red, 0.55) } else { k.line }));
        if hold > 0.0 {
            let w = (r.w() as f32 * hold.clamp(0.0, 1.0)).round() as i32;
            cv.fill_rect(Rect { r: r.l + w, ..r }, a(al(k.red, 0.28)));
            cv.fill_rect(Rect { l: (r.l + w - 2).max(r.l), r: r.l + w, ..r }, a(k.red));
        }
    }
    let (f, text) = cv.fit_text(&[v.f.bold, v.f.small], label, r.w() - 10);
    let (tw, th) = cv.measure(f, &text);
    let c = if !enabled { k.dim } else if hot && !end { k.ground } else { ink_c };
    cv.text(f, &text, (r.l + r.r - tw) / 2, (r.t + r.b) / 2 - th / 2, a(c));
    if v.focus == Some(b) {
        cv.stroke_round(Rect { l: r.l - 2, t: r.t - 2, r: r.r + 2, b: r.b + 2 }, 0.0, a(k.lime));
    }
}

// ------------------------------------------------------------------ flyout

pub fn flyout(cv: &mut Canvas, v: &FlyView) -> bool {
    let k = ink();
    let (f, lay, d) = (v.f, v.lay, v.d);
    let sc = v.scale;
    let s = |x: f32| (x * sc).round() as i32;
    let pop = if v.reduced { 1.0 } else { (v.t / 0.12).clamp(0.0, 1.0) };
    let a = |c: Rgba| al(c, pop);
    let (tone, sev) = tone_of(&k, d.tone);
    let card = lay.card;
    cv.fill_rect(card, a(k.ground));
    cv.stroke_round(card, 0.0, a(tone.mix(k.line, 0.4)));
    ticks(cv, Rect { l: card.l, t: card.t, r: card.l + s(8.0), b: card.t + s(8.0) }, s(8.0), s(2.0), a(k.lime));

    // Title bar.
    let bar = Rect { l: card.l + 1, t: card.t + 1, r: card.r - 1, b: card.t + s(30.0) };
    cv.fill_rect(bar, a(tone));
    let ch = lh(cv, f.caps);
    let ty = (bar.t + bar.b) / 2 - ch / 2;
    let right = format!("{} // {}", d.kind.to_uppercase(), span_text(d.start_ms, d.end_ms.unwrap_or_else(crate::insights::unix_ms)));
    let rw = cv.measure(f.caps, &right).0;
    cv.text(f.caps, &right, lay.close.l - s(6.0) - rw, ty, a(k.ground));
    let title = cv.ellipsize(f.caps, &format!("[!] {sev}  rm-watch // incident"), lay.close.l - s(6.0) - rw - s(18.0) - (bar.l + s(10.0)));
    cv.text(f.caps, &title, bar.l + s(10.0), ty, a(k.ground));
    // Close box (x).
    let hot = v.hover == Some(Btn::Close) || v.focus == Some(Btn::Close);
    let cr = Rect { l: lay.close.l, t: bar.t + 1, r: lay.close.r, b: bar.b - 1 };
    if hot {
        cv.fill_rect(cr, a(k.ground));
    }
    let (cx, cy, q) = ((cr.l + cr.r) as f32 / 2.0, (cr.t + cr.b) as f32 / 2.0, 4.5 * sc);
    let xc = a(if hot { tone } else { k.ground });
    cv.stroke_poly(&[(cx - q, cy - q), (cx + q, cy + q)], (1.8 * sc).max(1.5), |_, _| xc);
    cv.stroke_poly(&[(cx - q, cy + q), (cx + q, cy - q)], (1.8 * sc).max(1.5), |_, _| xc);
    if v.focus == Some(Btn::Close) {
        cv.stroke_round(cr, 0.0, a(k.ground));
    }

    // Log line 0: the command that produced it.
    let l0 = Rect { l: lay.head.l, t: s(36.0), r: lay.head.r, b: s(36.0) + lh(cv, f.small) };
    wipe(cv, l0, typed(v, 0), |cv| {
        let w = cv.text(f.bold, "$", l0.l, l0.t, a(k.lime));
        cv.text(f.small, &format!(" rm-watch --incident {}", d.kind.to_lowercase().replace(' ', "-")), l0.l + w, l0.t, a(k.dim));
    });

    // Log line 1: the headline, hanging under its [SEV] tag.
    wipe(cv, lay.head, typed(v, 1), |cv| {
        let tag = format!("[{sev}] ");
        let tw = cv.text(f.bold, &tag, lay.head.l, lay.head.t, a(tone));
        let lines = crate::render::wrap_lines(f.normal, &d.headline, lay.head.w() - tw, 2);
        let nh = lh(cv, f.normal);
        for (i, l) in lines.iter().enumerate() {
            cv.text(f.normal, l, lay.head.l + tw, lay.head.t + i as i32 * nh, a(k.fg));
        }
    });

    // Log line 2: the history, block characters in the metric's colour, its peak on the right.
    let hist = Rect { l: lay.head.l, t: lay.spark.t, r: lay.head.r, b: lay.spark.b + s(14.0) };
    wipe(cv, hist, typed(v, 2), |cv| {
        if v.confirm {
            // The warning takes the history's place, as a log line.
            let w = cv.text(f.bold, "[warn]", lay.head.l, lay.spark.t, a(tone));
            let r = Rect { l: lay.head.l + w + s(6.0), r: lay.head.r, t: lay.spark.t, b: lay.spark.b + s(10.0) };
            let lines = crate::render::wrap_lines(f.small, &d.detail, r.w(), 3);
            let nh = lh(cv, f.small);
            for (i, l) in lines.iter().enumerate() {
                cv.text(f.small, l, r.l, r.t + i as i32 * nh, a(k.dim));
            }
            return;
        }
        let th = cv.measure(f.caps, "Ag").1;
        cv.text(f.caps, &d.kind.to_lowercase(), lay.head.l, (lay.spark.t + lay.spark.b) / 2 - th / 2, a(k.dim));
        blocks(cv, lay.spark, &d.series, matches!(d.tone, Tone::Bad | Tone::Warn), &k, sc, &a);
        let peak = d.series.iter().copied().fold(0.0f32, f32::max);
        let pv = format!("{:.0}%", peak * 100.0);
        let ph = lh(cv, f.bold);
        cv.text_right(f.bold, &pv, lay.head.r, (lay.spark.t + lay.spark.b) / 2 - ph / 2, a(tone));
        // Axis: start, span, end.
        let ay = lay.spark.b + s(3.0);
        let end = d.end_ms.unwrap_or_else(crate::insights::unix_ms);
        cv.text(f.caps, &crate::insights::time::hhmm(d.start_ms), lay.spark.l, ay, a(k.dim));
        let mid = format!("-- {} --", span_text(d.start_ms, end).to_lowercase());
        cv.text_center(f.caps, &mid, (lay.spark.l + lay.spark.r) / 2, ay, a(k.dim));
        cv.text_right(f.caps, &crate::insights::time::hhmm(end), lay.spark.r, ay, a(k.dim));
    });

    // Log line 3: the culprit and when.
    let row = Rect { l: lay.avatar.l, t: lay.avatar.t, r: lay.times.r, b: lay.avatar.b };
    wipe(cv, row, typed(v, 3), |cv| {
        if let Some(name) = &d.culprit {
            if v.icon.is_some() {
                cv.fill_rect(lay.avatar, a(k.well));
                cv.stroke_round(lay.avatar, 0.0, a(k.line));
                v.paint_icon(cv, Rect { l: lay.avatar.l + 1, t: lay.avatar.t + 1, r: lay.avatar.r - 1, b: lay.avatar.b - 1 }, pop);
            } else {
                let col = crate::popup::avatar_col(name);
                cv.fill_rect(lay.avatar, a(col));
                let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let ih = lh(cv, f.caps);
                cv.text_center(f.caps, &initial, (lay.avatar.l + lay.avatar.r) / 2, (lay.avatar.t + lay.avatar.b) / 2 - ih / 2, a(k.ground));
            }
            let who = cv.ellipsize(f.bold, &format!("culprit {name}"), lay.culprit.w());
            let nh = lh(cv, f.bold);
            cv.text(f.bold, &who, lay.culprit.l, (lay.culprit.t + lay.culprit.b) / 2 - nh / 2, a(k.fg));
        } else if !d.detail.is_empty() {
            let t = cv.ellipsize(f.small, &d.detail, lay.culprit.r - lay.avatar.l);
            let nh = lh(cv, f.small);
            cv.text(f.small, &t, lay.avatar.l, (lay.culprit.t + lay.culprit.b) / 2 - nh / 2, a(k.dim));
        }
        let tt = cv.ellipsize(f.small, &times_text(d), lay.times.w());
        let (tw, th) = cv.measure(f.small, &tt);
        cv.text(f.small, &tt, lay.times.r - tw, (lay.times.t + lay.times.b) / 2 - th / 2, a(k.dim));
    });

    // The three commands arrive last, in four steps.
    let cmd_a = if v.reduced { 1.0 } else { (((v.t - 0.9) / 0.25).clamp(0.0, 1.0) * 4.0).ceil() / 4.0 };
    if cmd_a > 0.0 {
        let ac = |c: Rgba| a(al(c, cmd_a));
        let snoozed = v.outcome == Some(Outcome::Snoozed);
        command(cv, v, lay.open, if v.confirm { "[ cancel ]" } else { "[ open ]" }, k.lime, Btn::Open, true, 0.0, &ac);
        let snz = if v.confirm { "[ location ]" } else if snoozed { "[ snoozed 1h ]" } else { "[ snooze 1h ]" };
        command(cv, v, lay.snooze, snz, k.fg, Btn::Snooze, !snoozed, 0.0, &ac);
        let name = d.culprit.as_deref().unwrap_or("task");
        let label = match v.outcome {
            Some(Outcome::Ended) => format!("[done] {name} ended"),
            Some(Outcome::Refused) => "[err] windows said no".to_string(),
            _ => format!("[hold] kill -9 {name}"),
        };
        let can = v.can_end && v.outcome.is_none();
        command(cv, v, lay.end, &label, Rgba(0xFF, 0x8F, 0x82, 255), Btn::End, can, v.hold, &ac);
    }

    // Countdown (or the result of the last command) as a prompt line with a cursor.
    let cy = lay.end.b + s(9.0);
    let ln = Rect { l: lay.head.l, t: cy, r: lay.head.r, b: cy + lh(cv, f.small) };
    let cur_on = v.reduced || ((v.t / 0.525) as i32) % 2 == 0;
    let mut x = ln.l;
    match v.outcome {
        Some(o) => {
            let (tag, c, msg) = match o {
                Outcome::Ended => ("[ok]", k.lime, format!(" SIGKILL sent to {}, task ended", d.culprit.as_deref().unwrap_or("task"))),
                Outcome::Snoozed => ("[ok]", k.lime, " snoozed 1h, alerts muted".to_string()),
                Outcome::Refused => ("[err]", k.red, " access denied, run as admin".to_string()),
            };
            x += cv.text(f.small, tag, x, ln.t, a(c));
            let m = cv.ellipsize(f.small, &msg, ln.r - x);
            cv.text(f.small, &m, x, ln.t, a(k.dim));
        }
        None => {
            x += cv.text(f.bold, "$", x, ln.t, a(k.lime));
            let secs = (v.life * crate::flyout::LIFE_S).ceil() as i32;
            x += cv.text(f.small, " auto-dismiss in ", x, ln.t, a(k.dim));
            x += cv.text(f.small, &format!("{secs:02}s "), x, ln.t, a(k.fg));
            x += cv.text(f.small, "[", x, ln.t, a(k.dim));
            let (sq, pitch) = (s(6.0), s(8.0));
            let lit = (v.life * 12.0).round() as i32;
            let by = ln.t + (ln.b - ln.t - sq) / 2;
            for i in 0..12 {
                let bx = x + i * pitch + s(1.0);
                cv.fill_rect(Rect { l: bx, t: by, r: bx + sq, b: by + sq }, a(if i < lit { k.lime } else { al(k.dim, 0.35) }));
            }
            x += 12 * pitch + s(2.0);
            x += cv.text(f.small, "]", x, ln.t, a(k.dim));
            x += s(6.0);
        }
    }
    if cur_on && x + s(10.0) < ln.r {
        cv.fill_rect(Rect { l: x, t: ln.t + 1, r: x + s(7.0), b: ln.b - 1 }, a(k.lime));
    }

    // Timer: the thin line along the bottom edge.
    let w = (lay.timer.w() as f32 * v.life.clamp(0.0, 1.0)).round() as i32;
    cv.fill_rect(lay.timer, a(k.line));
    cv.fill_rect(Rect { r: lay.timer.l + w, ..lay.timer }, a(tone));
    true
}

// ------------------------------------------------------------------ unlock

pub fn unlock(cv: &mut Canvas, v: &UnlockView) -> bool {
    let k = ink();
    let d = tokens(crate::look::Look::LimeUp, true);
    let f = v.f;
    let sc = v.scale;
    let s = |x: f32| (x * sc).round() as i32;
    let a = |c: Rgba| al(c, v.fade);
    let ta = |c: Rgba| al(c, v.fade * v.text_a);
    let card = Rect { l: 0, t: 0, r: v.w, b: v.h };
    cv.fill_rect(card, a(k.ground));
    cv.stroke_round(card, 0.0, a(k.lime.mix(k.line, 0.4)));
    ticks(cv, Rect { l: 0, t: 0, r: s(8.0), b: s(8.0) }, s(8.0), s(2.0), a(k.lime));
    // Title bar.
    let bar = Rect { l: 1, t: 1, r: v.w - 1, b: s(28.0) };
    cv.fill_rect(bar, a(k.lime));
    let ch = lh(cv, f.caps);
    let ty = (bar.t + bar.b) / 2 - ch / 2;
    let (left, right) = match v.level {
        Some((lv, ..)) => ("[^] LEVEL UP  rm-xp // rank".to_string(), format!("LV {lv}")),
        None => ("[+] UNLOCK  rm-xp // achievement".to_string(), if v.xp > 0 { format!("+{} XP", v.xp) } else { String::new() }),
    };
    let rw = cv.measure(f.caps, &right).0;
    cv.text(f.caps, &right, bar.r - s(10.0) - rw, ty, ta(k.ground));
    let left = cv.ellipsize(f.caps, &left, bar.r - s(10.0) - rw - s(14.0) - (bar.l + s(10.0)));
    cv.text(f.caps, &left, bar.l + s(10.0), ty, ta(k.ground));
    // Brackets around the coin (the real 3D coin is composited over this by the caller).
    ticks(cv, Rect { l: v.coin.l - s(4.0), t: v.coin.t - s(4.0), r: v.coin.r + s(4.0), b: v.coin.b + s(4.0) }, s(7.0), s(1.0), a(al(k.lime, 0.85)));
    // Log lines to the right of the coin.
    let x = v.coin.r + s(18.0);
    let tw = v.w - x - s(14.0);
    let tier_ink = d.legible(v.tier_col, k.ground);
    let step = |i: usize| -> f32 { if v.reduced { 1.0 } else { ((v.t - 0.35 - 0.12 * i as f32) / 0.4).clamp(0.0, 1.0) } };
    let mut y = s(38.0);
    let line = |cv: &mut Canvas, i: usize, y: i32, h: i32, draw: &dyn Fn(&mut Canvas)| {
        wipe(cv, Rect { l: x, t: y, r: x + tw, b: y + h }, (step(i) * 20.0).floor() / 20.0, |cv| draw(cv));
    };
    let h_s = lh(cv, f.small);
    let h_b = lh(cv, f.normal);
    if let Some((lv, title, new_rank)) = v.level {
        line(cv, 0, y, h_s, &|cv| {
            let w = cv.text(f.bold, "$", x, y, ta(k.lime));
            cv.text(f.small, " rm-xp --level", x + w, y, ta(k.dim));
        });
        y += h_s + s(3.0);
        line(cv, 1, y, h_b, &|cv| {
            cv.text(f.bold, "[LEVEL UP]", x, y, ta(k.lime));
        });
        y += h_b + s(4.0);
        let p = 3.5 * sc;
        let num = lv.to_string();
        line(cv, 2, y, (7.0 * p).ceil() as i32 + 2, &|cv| {
            super::dots::led(cv, &num, x as f32, y as f32, p, 6.0 * p, ta(k.lime), true, true);
        });
        y += (7.0 * p).ceil() as i32 + s(6.0);
        line(cv, 3, y, h_b, &|cv| {
            let t = cv.ellipsize(f.bold, title, tw);
            cv.text(f.bold, &t, x, y, ta(k.fg));
        });
        y += h_b + s(2.0);
        if !new_rank.is_empty() {
            line(cv, 4, y, h_s, &|cv| {
                let t = cv.ellipsize(f.small, new_rank, tw);
                cv.text(f.small, &t, x, y, ta(k.dim));
            });
        }
    } else {
        line(cv, 0, y, h_s, &|cv| {
            let w = cv.text(f.bold, "$", x, y, ta(k.lime));
            cv.text(f.small, &format!(" rm-xp --unlock {}", v.eyebrow.to_lowercase().replace(' ', "-")), x + w, y, ta(k.dim));
        });
        y += h_s + s(3.0);
        line(cv, 1, y, h_b, &|cv| {
            let w = cv.text(f.bold, "[UNLOCK] ", x, y, ta(k.lime));
            let t = cv.ellipsize(f.bold, v.title, tw - w);
            cv.text(f.bold, &t, x + w, y, ta(k.fg));
        });
        y += h_b + s(1.0);
        line(cv, 2, y, h_s, &|cv| {
            let t = cv.ellipsize(f.bold, &format!("// {}", v.tier_name.to_uppercase()), tw);
            cv.text(f.bold, &t, x, y, ta(tier_ink));
        });
        y += lh(cv, f.bold) + s(3.0);
        let lines = crate::render::wrap_lines(f.small, v.line, tw, 2);
        for (i, l) in lines.iter().enumerate() {
            let yy = y + i as i32 * h_s;
            line(cv, 3 + i, yy, h_s, &|cv| {
                cv.text(f.small, l, x, yy, ta(k.dim));
            });
        }
        y += lines.len() as i32 * h_s + s(4.0);
        if v.xp > 0 {
            line(cv, 5, y, h_b, &|cv| {
                let t = format!("[ +{} XP ]", v.xp);
                cv.text(f.bold, &t, x, y, ta(tier_ink));
            });
        }
    }
    // Life: the thin line along the bottom edge.
    if !v.reduced {
        let tr = Rect { l: 0, t: v.h - s(3.0), r: v.w, b: v.h };
        let w = (tr.w() as f32 * v.life.clamp(0.0, 1.0)).round() as i32;
        cv.fill_rect(tr, a(k.line));
        cv.fill_rect(Rect { r: tr.l + w, ..tr }, a(v.tier_col));
    }
    true
}

// ------------------------------------------------------------------ Insights item

/// The surface of an Insights incident item: a terminal alert pane in the item's tone (dark in
/// both modes, like the flyout), a tone rule on top, a block marker down the left, corner ticks
/// and a resting cursor in the bottom-right corner. The caller draws its texts on top: the
/// colours they use (`Colors::fg` / `dim`) are the app's, so the ground follows the mode's panel
/// and only the marks are terminal.
pub fn item(cv: &mut Canvas, p: &ItemPaint) -> Option<(Rgba, Rgba)> {
    let (r, tk) = (p.rect, p.tk);
    let sc = p.scale;
    let s = |x: f32| ((x * sc).round() as i32).max(1);
    cv.fill_rect(r, tk.panel);
    cv.stroke_round(r, 0.0, p.tone.mix(tk.border, if tk.dark { 0.55 } else { 0.35 }));
    cv.fill_rect(Rect { l: r.l, t: r.t, r: r.r, b: r.t + s(2.0) }, al(p.tone, 0.85));
    // Block marker (the prompt's cursor) on the left.
    cv.fill_rect(Rect { l: r.l + s(8.0), t: r.t + s(11.0), r: r.l + s(12.0), b: r.b - s(11.0) }, p.tone);
    ticks(cv, Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 }, s(6.0), s(1.0), al(mark(tk), 0.55));
    cv.fill_rect(Rect { l: r.r - s(14.0), t: r.b - s(15.0), r: r.r - s(8.0), b: r.b - s(7.0) }, al(mark(tk), 0.9));
    Some((p.fg, p.dim))
}
