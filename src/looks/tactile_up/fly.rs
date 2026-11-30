//! The incident flyout and the unlock toast of Tactile Hardware Upgraded.
//!
//! The incident is a printed receipt: a faceplate (screws, logo, a feed counter on LCD glass, a ladder
//! that counts the auto-dismiss down, keys Open / Snooze 1 h and a guarded red hold-to-end key) with a
//! paper slot, and the receipt feeding out of it in steps, ending in a torn edge. Its last three
//! seconds retract the paper into the slot. The unlock toast is the same plate with the coin in a
//! knob bay and the feed ladder along the bottom.

use super::gfx::*;
use super::parts::keycap;
use crate::flyout::{times_text, Btn, FlyView, Layout, Outcome, UnlockView, LIFE_S};
use crate::insights::Tone;
use crate::look::{hx, Tokens};
use crate::render::{Canvas, Rgba};
use crate::util::Rect;

/// Window size (epx) of the incident flyout.
pub const SIZE: (i32, i32) = (360, 436);
/// Height of the faceplate, and of the paper, in epx.
const PLATE_H: f32 = 112.0;
const PAPER_H: f32 = 320.0;
const TEETH: f32 = 8.0;
/// Seconds the paper takes to feed out, and the steps it makes.
const FEED_S: f32 = 1.1;
const FEED_STEPS: f32 = 26.0;
/// Seconds before the end the paper is pulled back in.
const RETRACT_S: f32 = 3.0;

/// Where the buttons, chart and texts are for a `w` x `h` px flyout at `scale`.
pub fn layout(w: i32, h: i32, scale: f32) -> Option<Layout> {
    let e = |v: f32| (v * scale).round() as i32;
    let pad = e(14.0);
    let card = Rect { l: 0, t: 0, r: w, b: h };
    let close = Rect { l: w - e(8.0) - e(26.0), t: e(12.0), r: w - e(8.0), b: e(12.0) + e(26.0) };
    let head = Rect { l: e(56.0), t: e(12.0), r: close.l - e(96.0), b: e(46.0) };
    let timer = Rect { l: pad, t: e(52.0), r: w - pad, b: e(58.0) };
    let (by, bh, gap) = (e(66.0), e(34.0), e(8.0));
    let free = w - 2 * pad - 2 * gap;
    let (wo, ws) = (free * 28 / 100, free * 28 / 100);
    let open = Rect { l: pad, t: by, r: pad + wo, b: by + bh };
    let snooze = Rect { l: open.r + gap, t: by, r: open.r + gap + ws, b: by + bh };
    let end = Rect { l: snooze.r + gap, t: by, r: w - pad, b: by + bh };
    // The paper's content sits at its final place (the painter moves it as it feeds).
    let py = e(PLATE_H);
    let ex = e(26.0);
    let spark = Rect { l: ex, t: py + e(148.0), r: w - ex, b: py + e(196.0) };
    let avatar = Rect { l: ex, t: py + e(108.0), r: ex + e(34.0), b: py + e(142.0) };
    let culprit = Rect { l: avatar.r + e(10.0), t: avatar.t, r: w / 2 + e(20.0), b: avatar.b };
    let times = Rect { l: ex, t: py + e(82.0), r: w - ex - e(60.0), b: py + e(97.0) };
    Some(Layout { card, head, spark, avatar, culprit, times, open, snooze, end, close, timer, pad })
}

fn tone_sev(t: Tone) -> usize {
    match t {
        Tone::Bad => 3,
        Tone::Warn => 2,
        _ => 1,
    }
}

fn lcg(seed: &mut u64) -> u32 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed >> 33) as u32
}

/// Resample the incident's series to `n` bars, 0..1.
fn bars(series: &[f32], n: usize) -> Vec<f32> {
    if series.is_empty() || n == 0 {
        return vec![0.0; n];
    }
    (0..n)
        .map(|i| {
            let pos = (series.len() - 1) as f32 * (i as f32 / (n - 1).max(1) as f32);
            let (a, b) = (series[pos.floor() as usize], series[(pos.ceil() as usize).min(series.len() - 1)]);
            (a + (b - a) * pos.fract()).clamp(0.0, 1.0)
        })
        .collect()
}

/// The receipt, its top edge at `oy`.
fn paper(cv: &mut Canvas, v: &FlyView, oy: i32) {
    let (tk, d, sc) = (v.tk, v.d, v.scale);
    let (pc, ink, ink2) = paper_cols(tk);
    let e = |x: f32| s(x, sc);
    let x0 = e(12.0);
    let x1 = v.w - e(12.0);
    let teeth = e(TEETH);
    let h = e(PAPER_H);
    let body_b = oy + h - teeth;
    cv.fill_rect(Rect { l: x0, t: oy, r: x1, b: body_b }, pc);
    // The torn edge: a zigzag of 10 epx teeth.
    let period = (10.0 * sc).max(4.0);
    let tear = Rect { l: x0, t: body_b, r: x1, b: oy + h };
    cv.shade(tear, |x, y| {
        let u = ((x - x0) as f32 / period).fract();
        let tri = 1.0 - (u * 2.0 - 1.0).abs();
        let reach = tri * teeth as f32;
        Some((pc, (reach - (y - body_b) as f32).clamp(0.0, 1.0)))
    });
    // The paper's edges, faint.
    cv.fill_rect(Rect { l: x0, t: oy, r: x0 + 1, b: body_b }, Rgba(0, 0, 0, 34));
    cv.fill_rect(Rect { l: x1 - 1, t: oy, r: x1, b: body_b }, Rgba(0, 0, 0, 34));

    let ex = e(26.0);
    let ew = v.w - 2 * ex;
    let fb = font(e(12.5), 700, crate::fonts::NARROW);
    let fm = font(e(11.5), 400, crate::fonts::MONO);
    let fn_ = font(e(12.0), 600, crate::fonts::MONO);
    let ft = font(e(17.0), 700, crate::fonts::NARROW);
    let fn2 = font(e(14.0), 700, crate::fonts::NARROW);
    let fs = font(e(11.0), 400, crate::fonts::NARROW);
    let line_h = |cv: &Canvas, f| cv.measure(f, "Ag").1;
    let ticket = format!("#{:04}", (d.start_ms / 60_000) % 10_000);
    let at = |y: f32| oy + e(y);

    // Header: name and ticket number, a dashed rule.
    cv.text(fb, &crate::look::label("Resource Monitor"), ex, at(12.0), ink);
    let tw = cv.measure(fn_, &ticket).0;
    cv.text(fn_, &ticket, ex + ew - tw, at(12.0), ink);
    dashes(cv, ex, ex + ew, at(30.0), e(4.0).max(2), e(3.0).max(2), e(1.5).max(1), ink2);

    // Title (two lines at most) and the line under it.
    let title = d.headline.to_uppercase();
    let lines = crate::render::wrap_lines(ft, &title, ew, 2);
    let th = line_h(cv, ft);
    for (i, l) in lines.iter().enumerate() {
        cv.text(ft, l, ex, at(37.0) + i as i32 * th, ink);
    }
    let ty = at(82.0);
    let tt = cv.ellipsize(fm, &times_text(d), ew - e(76.0));
    cv.text(fm, &tt, ex, ty, ink);
    // Severity: filled lamps for the tone.
    let sev = tone_sev(d.tone);
    let (sr, sx) = (e(3.4) as f32, (ex + ew) as f32);
    for k in 0..3 {
        let cx = sx - sr - k as f32 * (sr * 2.0 + e(3.0) as f32);
        let cy = ty as f32 + line_h(cv, fm) as f32 / 2.0;
        cv.fill_disc(cx, cy, sr, ink);
        if 3 - k > sev {
            cv.fill_disc(cx, cy, sr - 1.4 * sc.max(1.0), pc);
        }
    }
    let sev_w = cv.measure(fs, "SEV").0;
    cv.text(fs, "SEV", (sx - 3.0 * (sr * 2.0 + e(3.0) as f32) - sev_w as f32 + e(1.0) as f32) as i32, ty + e(1.0), ink2);
    dashes(cv, ex, ex + ew, at(102.0), e(4.0).max(2), e(3.0).max(2), e(1.5).max(1), ink2);

    // Culprit: a stamped tile with its initial, its name and what it did.
    let av = Rect { l: ex, t: at(108.0), r: ex + e(34.0), b: at(108.0) + e(34.0) };
    let (name, sub) = match &d.culprit {
        Some(n) => (n.clone(), if d.detail.is_empty() { d.kind.clone() } else { d.detail.clone() }),
        None => (d.kind.clone(), d.detail.clone()),
    };
    let ih = line_h(cv, fn2);
    if v.icon.is_some() {
        // The program's own icon, stamped on a paper-coloured tile.
        cv.fill_round(av, e(5.0) as f32, pc);
        cv.stroke_round(av, e(5.0) as f32, ink.with_a(150));
        v.paint_icon(cv, inflate(av, -e(3.0)), 1.0);
    } else {
        let col = crate::popup::avatar_col(&name);
        cv.fill_round(av, e(5.0) as f32, col);
        cv.stroke_round(av, e(5.0) as f32, ink.with_a(150));
        let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        cv.text_center(fn2, &initial, (av.l + av.r) / 2, (av.t + av.b) / 2 - ih / 2, tk.on(col));
    }
    let nx = av.r + e(10.0);
    let n1 = cv.ellipsize(fn2, &name, x1 - e(14.0) - nx);
    cv.text(fn2, &n1, nx, av.t + e(1.0), ink);
    let n2 = cv.ellipsize(fs, &sub, x1 - e(14.0) - nx);
    cv.text(fs, &n2, nx, av.t + e(1.0) + ih + e(1.0), ink2);

    // Thermal chart: bars of the last 3 minutes, a dashed line at 90 %, a baseline.
    let ch = Rect { l: ex, t: at(148.0), r: ex + ew, b: at(196.0) };
    if v.confirm {
        // A confirmation prints its warning where the chart would be, and what happens next.
        v.note(cv, fm, ch, ink);
        let hh = |ms: u64| crate::insights::time::hhmm(ms);
        dashes(cv, ex, ex + ew, at(218.0), e(4.0).max(2), e(3.0).max(2), e(1.5).max(1), ink2);
        for (i, l) in [format!("{}  end task requested", hh(d.start_ms)), "       hold the red key for a second".to_string(), "now    nothing has been ended yet".to_string()].iter().enumerate() {
            let t = cv.ellipsize(fm, l, ew);
            cv.text(fm, &t, ex, at(224.0 + i as f32 * 16.0), ink);
        }
        barcode(cv, d, ex, ew, at(278.0), at(292.0), sc, ink);
        let foot = concat!("V", env!("CARGO_PKG_VERSION"), "  PRINTED NOW");
        cv.text_center(fs, foot, v.w / 2, at(296.0), ink2);
        return;
    }
    let pitch = e(4.0).max(2);
    let n = (ch.w() / pitch).max(2) as usize;
    let vals = bars(&d.series, n);
    for (i, val) in vals.iter().enumerate() {
        let bh = ((val * (ch.h() - e(6.0)) as f32 / 2.0).round() as i32 * 2).max(2);
        let x = ch.l + i as i32 * pitch;
        cv.fill_rect(Rect { l: x, t: ch.b - bh - e(2.0), r: x + (pitch - e(1.0).max(1)).max(1), b: ch.b - e(2.0) }, ink);
    }
    let thr = ch.b - e(2.0) - (0.9 * (ch.h() - e(6.0)) as f32) as i32;
    dashes(cv, ch.l, ch.r, thr, e(2.0).max(1), e(3.0).max(1), 1, ink2);
    cv.fill_rect(Rect { l: ch.l, t: ch.b - 1, r: ch.r, b: ch.b }, ink);
    let peak = d.series.iter().cloned().fold(0.0f32, f32::max);
    cv.text(fs, "-3 MIN", ch.l, ch.b + e(2.0), ink2);
    let pk = format!("PEAK {:.0}%", peak * 100.0);
    cv.text_center(fs, &pk, (ch.l + ch.r) / 2, ch.b + e(2.0), ink2);
    let nw = cv.measure(fs, "NOW").0;
    cv.text(fs, "NOW", ch.r - nw, ch.b + e(2.0), ink2);
    dashes(cv, ex, ex + ew, at(218.0), e(4.0).max(2), e(3.0).max(2), e(1.5).max(1), ink2);

    // The log: when it began, what it was, when it ended.
    let hh = |ms: u64| crate::insights::time::hhmm(ms);
    let ended = match d.end_ms {
        Some(m) if m > d.start_ms => format!("{}  back to normal", hh(m)),
        _ => "now    still going".to_string(),
    };
    let began = format!("{}  {} alert raised", hh(d.start_ms), d.kind);
    let mid = if d.detail.is_empty() { format!("{}  watching {}", hh(d.start_ms), d.kind) } else { format!("{}  {}", hh(d.start_ms), d.detail) };
    for (i, l) in [began, mid, ended].iter().enumerate() {
        let t = cv.ellipsize(fm, l, ew);
        cv.text(fm, &t, ex, at(224.0 + i as f32 * 16.0), ink);
    }

    // Barcode and footer.
    barcode(cv, d, ex, ew, at(278.0), at(292.0), sc, ink);
    let foot = concat!("V", env!("CARGO_PKG_VERSION"), "  PRINTED NOW");
    cv.text_center(fs, foot, v.w / 2, at(296.0), ink2);
}

/// The barcode at the foot of the receipt, seeded by the incident.
#[allow(clippy::too_many_arguments)]
fn barcode(cv: &mut Canvas, d: &crate::flyout::Incident, ex: i32, ew: i32, bt: i32, bb: i32, sc: f32, ink: Rgba) {
    let mut seed = d.start_ms ^ 0x9E37_79B9;
    let mut x = ex;
    let mut bar = true;
    while x < ex + ew {
        let w = 1 + (lcg(&mut seed) % 3) as i32;
        let w = (w as f32 * sc).round().max(1.0) as i32;
        if bar {
            cv.fill_rect(Rect { l: x, t: bt, r: (x + w).min(ex + ew), b: bb }, ink);
        }
        x += w;
        bar = !bar;
    }
}

/// The feed ladder: `n` lamps, `lit` of them on.
fn ladder(cv: &mut Canvas, tk: &Tokens, r: Rect, n: usize, lit: usize, sc: f32) {
    let gap = s1(2.0, sc);
    let sw = (r.w() - gap * (n as i32 - 1)) as f32 / n as f32;
    for k in 0..n {
        let x0 = r.l + (k as f32 * (sw + gap as f32)).round() as i32;
        let x1 = r.l + (k as f32 * (sw + gap as f32) + sw).round() as i32;
        let seg = Rect { l: x0, r: x1.max(x0 + 1), ..r };
        if k < lit {
            let c = if lit <= 3 { tk.crit } else { tk.accent_fill };
            cv.fill_rect(seg, c);
            cv.fill_rect(Rect { b: seg.t + 1, ..seg }, lighten(c, 0.4));
        } else {
            cv.fill_rect(seg, darken(tk.track, if tk.dark { 0.25 } else { 0.08 }));
        }
    }
}

/// One key of the faceplate.
#[allow(clippy::too_many_arguments)]
fn fkey(cv: &mut Canvas, v: &FlyView, b: Btn, label: &str, red: bool, enabled: bool, hold: f32) {
    let (tk, sc) = (v.tk, v.scale);
    let r = v.lay.rect(b);
    let down = (v.pressed == Some(b) && enabled) || hold > 0.0;
    let hot = v.hover == Some(b) && enabled && !down;
    let (mut top, mut bot, mut foot, edge) = if red {
        (hx(0xd63c1c), hx(0xa52610), hx(0x5a1304), hx(0x5a1304).with_a(200))
    } else {
        let (t, b) = cap_colors(tk);
        (t, b, foot_color(tk), tk.border2.with_a(if tk.dark { 220 } else { 150 }))
    };
    if !enabled {
        top = top.mix(tk.panel, 0.55);
        bot = bot.mix(tk.panel, 0.55);
        foot = foot.mix(tk.panel, 0.5);
    } else if hot {
        top = lighten(top, 0.12);
        bot = lighten(bot, 0.08);
    }
    let rad = s(5.0, sc) as f32;
    if red {
        // The guard: a hazard-striped bay around the key.
        hazard_frame(cv, inflate(r, s(3.0, sc)), inflate(r, s(1.0, sc)), rad + 3.0, s(4.0, sc));
        cv.fill_round(inflate(r, s(1.0, sc)), rad + 1.0, hx(0x120c08));
    }
    let focus = v.focus == Some(b);
    let cap = keycap(cv, tk, r, rad, sc, (top, bot, foot, edge), down, false);
    if hold > 0.0 {
        let hw = (cap.w() as f32 * hold.clamp(0.0, 1.0)).round() as i32;
        veil(cv, Rect { r: cap.l + hw.max(1), ..cap }, rad, Rgba(0, 0, 0, 255), 0.34, 0.34);
    }
    let ink = if red { tk.on(bot) } else if enabled { tk.on(top) } else { tk.dim };
    let f = font(s(12.5, sc), 700, crate::fonts::NARROW);
    let t = cv.ellipsize(f, label, r.w() - s(8.0, sc));
    let (tw, th) = cv.measure(f, &t);
    cv.text(f, &t, (r.l + r.r - tw) / 2, (cap.t + cap.b) / 2 - th / 2, ink);
    if focus {
        cv.stroke_round(inflate(r, s(if red { 5.0 } else { 3.0 }, sc)), rad + 3.0, tk.accent);
    }
}

/// Paint the incident flyout.
pub fn flyout(cv: &mut Canvas, v: &FlyView) -> bool {
    let (tk, sc, d) = (v.tk, v.scale, v.d);
    let e = |x: f32| s(x, sc);
    let w = v.w;
    let plate_h = e(PLATE_H);

    // How far the paper is out: it feeds in steps, and is pulled back in at the end.
    let out = if v.reduced { 1.0 } else { ((v.t / FEED_S * FEED_STEPS).floor() / FEED_STEPS).clamp(0.0, 1.0) };
    let rem = v.life * LIFE_S;
    let back = if v.reduced || rem >= RETRACT_S { 0.0 } else { (1.0 - rem / RETRACT_S).clamp(0.0, 1.0) };
    let ph = e(PAPER_H);
    let oy = plate_h - ph + (ph as f32 * out).round() as i32 - ((ph + e(4.0)) as f32 * back).round() as i32;
    paper(cv, v, oy);
    // The faceplate's shadow on the paper.
    veil(cv, Rect { l: e(12.0), t: plate_h, r: w - e(12.0), b: plate_h + e(12.0) }, 0.0, Rgba(0, 0, 0, 255), 0.30, 0.0);

    // Faceplate.
    let pr = Rect { l: 0, t: 0, r: w, b: plate_h };
    let rad = e(8.0) as f32;
    cv.fill_round(Rect { l: 0, t: 1, r: w, b: plate_h + 2 }, rad, Rgba(0, 0, 0, 70));
    grad_round(cv, pr, rad, lighten(tk.panel, if tk.dark { 0.06 } else { 0.4 }), tk.panel.mix(tk.raised, 0.6));
    cv.stroke_round(pr, rad, tk.border2);
    cv.fill_rect(Rect { l: e(10.0), t: 1, r: w - e(10.0), b: 2 }, Rgba(255, 255, 255, if tk.dark { 34 } else { 160 }));
    screw(cv, 9.0 * sc, 9.0 * sc, 3.2 * sc, 35.0);
    screw(cv, w as f32 - 9.0 * sc, 9.0 * sc, 3.2 * sc, -20.0);

    // Header: the mark, the name, the feed counter on glass, the close key.
    crate::logo::draw(cv, e(18.0), e(14.0), e(32.0), tk.dark, None);
    let (t1, t2) = ("INCIDENT PRINTER", format!("RESOURCE MONITOR \u{00B7} {}", crate::look::label(&d.kind)));
    let (fb, fs) = (font(e(13.0), 700, crate::fonts::NARROW), font(e(11.0), 400, crate::fonts::NARROW));
    cv.text(fb, t1, v.lay.head.l, v.lay.head.t + e(3.0), tk.fg);
    let t2 = cv.ellipsize(fs, &t2, v.lay.head.w());
    cv.text(fs, &t2, v.lay.head.l, v.lay.head.t + e(3.0) + cv.measure(fb, "Ag").1, tk.dim);
    let left = (v.life * LIFE_S).ceil().clamp(0.0, LIFE_S) as usize;
    let gl = Rect { l: v.lay.close.l - e(6.0) - e(84.0), t: e(14.0), r: v.lay.close.l - e(6.0), b: e(14.0) + e(26.0) };
    cv.fill_round(inflate(gl, 1), e(5.0) as f32, foot_color(tk).with_a(220));
    cv.fill_round(gl, e(4.0) as f32, tk.lcd);
    inner_shadow(cv, gl, e(4.0) as f32, e(8.0), Rgba(0, 0, 0, 150));
    lamp(cv, gl.l as f32 + 9.0 * sc, (gl.t + gl.b) as f32 / 2.0, 3.0 * sc, tk.lcd_ink, true);
    let fnum = font(e(14.0), 600, crate::fonts::MONO);
    let num = format!("{:02}", left);
    let (nw, nh) = cv.measure(fnum, &num);
    cv.text(fnum, &num, gl.l + e(18.0), (gl.t + gl.b) / 2 - nh / 2, tk.lcd_ink);
    cv.text(fs, "S FEED", gl.l + e(18.0) + nw + e(4.0), (gl.t + gl.b) / 2 - cv.measure(fs, "S").1 / 2, tk.lcd_ink);
    // Close.
    let cl = v.lay.close;
    let hot = v.hover == Some(Btn::Close) || v.pressed == Some(Btn::Close);
    let (ct, cb) = cap_colors(tk);
    let ccap = keycap(cv, tk, cl, e(5.0) as f32, sc, (if hot { lighten(ct, 0.12) } else { ct }, cb, foot_color(tk), tk.border2.with_a(180)), v.pressed == Some(Btn::Close), v.focus == Some(Btn::Close));
    let (cx, cy, k) = ((ccap.l + ccap.r) as f32 / 2.0, (ccap.t + ccap.b) as f32 / 2.0, 4.2 * sc);
    let ink = tk.on(ct);
    cv.stroke_poly(&[(cx - k, cy - k), (cx + k, cy + k)], 1.6 * sc, |_, _| ink);
    cv.stroke_poly(&[(cx - k, cy + k), (cx + k, cy - k)], 1.6 * sc, |_, _| ink);

    // The feed ladder.
    let tr = v.lay.timer;
    cv.fill_round(inflate(tr, 2), 2.0, darken(tk.well, 0.2));
    ladder(cv, tk, tr, LIFE_S as usize, left, sc);

    // Keys.
    let snz = if v.confirm { "LOCATION" } else if v.outcome == Some(Outcome::Snoozed) { "SNOOZED 1 H" } else { "SNOOZE 1 H" };
    fkey(cv, v, Btn::Open, if v.confirm { "CANCEL" } else { "OPEN" }, false, true, 0.0);
    fkey(cv, v, Btn::Snooze, snz, false, v.outcome != Some(Outcome::Snoozed), 0.0);
    let end_label = match v.outcome {
        Some(Outcome::Ended) => "ENDED",
        Some(Outcome::Refused) => "WINDOWS SAID NO",
        _ if v.hold > 0.0 => "HOLD\u{2026}",
        _ => "HOLD TO END",
    };
    fkey(cv, v, Btn::End, end_label, true, v.can_end && v.outcome.is_none(), v.hold);

    // The paper slot.
    let slot = Rect { l: e(14.0), t: plate_h - e(8.0), r: w - e(14.0), b: plate_h };
    cv.fill_round(slot, e(3.0) as f32, hx(0x0a0a09));
    cv.fill_rect(Rect { l: slot.l + 2, t: slot.t + 1, r: slot.r - 2, b: slot.t + 2 }, Rgba(0, 0, 0, 255));
    cv.fill_rect(Rect { l: slot.l + 2, t: slot.b - 1, r: slot.r - 2, b: slot.b }, Rgba(255, 255, 255, 36));

    // Pop in: a short fade.
    if !v.reduced && v.t < 0.16 {
        cv.fade_rect(Rect { l: 0, t: 0, r: v.w, b: v.h }, (v.t / 0.16).clamp(0.0, 1.0), Rgba(0, 0, 0, 0));
    }
    true
}

// ------------------------------------------------------------------ unlock

/// The unlock toast: the coin in a knob bay on the faceplate, the texts, the feed ladder.
pub fn unlock(cv: &mut Canvas, v: &UnlockView) -> bool {
    let (tk, sc, f) = (v.tk, v.scale, v.f);
    let e = |x: f32| s(x, sc);
    let r = Rect { l: 1, t: 1, r: v.w - 1, b: v.h - 1 };
    let rad = e(8.0) as f32;
    grad_round(cv, r, rad, lighten(tk.panel, if tk.dark { 0.06 } else { 0.4 }), tk.panel.mix(tk.raised, 0.6));
    cv.stroke_round(r, rad, tk.border2);
    cv.fill_rect(Rect { l: e(10.0), t: 2, r: v.w - e(10.0), b: 3 }, Rgba(255, 255, 255, if tk.dark { 34 } else { 160 }));
    corner_screws(cv, r, 9.0 * sc, 3.0 * sc);

    // The coin's bay: a bezel ring with a scale, a dark well.
    let (cx, cy) = ((v.coin.l + v.coin.r) as f32 / 2.0, (v.coin.t + v.coin.b) as f32 / 2.0);
    let br = v.coin.w() as f32 / 2.0 + 5.0 * sc;
    cv.fill_disc(cx, cy + 1.5 * sc, br + 3.0 * sc, Rgba(0, 0, 0, 80));
    cv.fill_disc(cx, cy, br + 3.0 * sc, foot_color(tk));
    cv.fill_disc(cx, cy, br + 1.5 * sc, tk.raised2.mix(tk.panel, 0.3));
    for k in 0..36 {
        let a = k as f32 / 36.0 * std::f32::consts::TAU;
        let (sx, sy) = (a.sin(), -a.cos());
        let (r0, r1) = (br + 0.2 * sc, br + if k % 3 == 0 { 2.6 } else { 1.6 } * sc);
        let c = if k == 0 { tk.accent_fill } else { tk.dim.with_a(150) };
        cv.stroke_poly(&[(cx + sx * r0, cy + sy * r0), (cx + sx * r1, cy + sy * r1)], 1.0 * sc.max(1.0), |_, _| c);
    }
    cv.fill_disc(cx, cy, br, hx(0x0e0d0b));
    cv.fill_disc(cx, cy - 1.5 * sc, br - 3.0 * sc, hx(0x171512));

    // Texts.
    let fade = |c: Rgba, k: f32| c.with_a((c.3 as f32 * k.clamp(0.0, 1.0)).round() as u8);
    let ta = |c: Rgba| fade(c, v.fade * v.text_a);
    let tx = v.coin.r + e(22.0);
    let tw = v.w - tx - e(16.0);
    let tier_ink = tk.legible(v.tier_col, tk.panel);
    let th = |cv: &Canvas, font| cv.measure(font, "Ag").1;
    let fb = font(e(22.0), 700, crate::fonts::NARROW);
    let fmono = font(e(13.0), 600, crate::fonts::MONO);
    let glass = |cv: &mut Canvas, g: Rect| {
        cv.fill_round(inflate(g, 1), e(5.0) as f32, foot_color(tk).with_a(220));
        cv.fill_round(g, e(4.0) as f32, tk.lcd);
        inner_shadow(cv, g, e(4.0) as f32, (g.h() / 3).max(3), Rgba(0, 0, 0, 150));
    };
    if let Some((lv, title, new_rank)) = v.level {
        let (h_eb, h_t, h_nr) = (th(cv, f.caps), th(cv, f.mid), th(cv, f.normal));
        let glass_h = e(52.0);
        let total = h_eb + glass_h + h_t + if new_rank.is_empty() { 0 } else { h_nr };
        let mut y = (v.h - e(10.0) - total) / 2;
        cv.text(f.caps, &crate::look::label("Level up"), tx, y, ta(tk.dim));
        y += h_eb + e(2.0);
        // The level on glass, in the pixel face (it is 36 px).
        let lf = lcd_font(e(46.0));
        let num = lv.to_string();
        let nw = cv.measure(lf, &num).0;
        let g = Rect { l: tx, t: y, r: tx + nw + e(26.0), b: y + glass_h };
        glass(cv, g);
        cv.text(lf, &num, g.l + e(13.0), g.t + (glass_h - cv.measure(lf, &num).1) / 2, ta(tk.lcd_ink));
        let t = cv.ellipsize(f.mid, title, tw - g.w() - e(12.0));
        cv.text(f.mid, &t, g.r + e(12.0), g.t + (glass_h - h_t) / 2, ta(tk.fg));
        y += glass_h + e(4.0);
        if !new_rank.is_empty() {
            let n = cv.ellipsize(f.normal, new_rank, tw);
            cv.text(f.normal, &n, tx, y, ta(tk.dim));
        }
    } else {
        let lines = crate::render::wrap_lines(f.normal, v.line, tw, 2);
        let (h_eb, h_t, h_tn, h_l) = (th(cv, f.caps), th(cv, fb), th(cv, f.mid), th(cv, f.normal));
        let chip_h = e(24.0);
        let total = h_eb + h_t + h_tn + lines.len() as i32 * h_l + if v.xp > 0 { chip_h + e(6.0) } else { 0 };
        let mut y = ((v.h - e(10.0)) - total) / 2;
        cv.text(f.caps, &crate::look::label(v.eyebrow), tx, y, ta(tk.dim));
        y += h_eb;
        let t = cv.ellipsize(fb, v.title, tw);
        cv.text(fb, &t, tx, y, ta(tk.fg));
        y += h_t;
        let tn = cv.ellipsize(f.mid, v.tier_name, tw);
        cv.text(f.mid, &tn, tx, y, ta(tier_ink));
        y += h_tn;
        for l in &lines {
            cv.text(f.normal, l, tx, y, ta(tk.dim));
            y += h_l;
        }
        if v.xp > 0 {
            y += e(6.0);
            let label = format!("+{} XP", v.xp);
            let lw = cv.measure(fmono, &label).0;
            let g = Rect { l: tx, t: y, r: tx + lw + e(20.0), b: y + chip_h };
            glass(cv, g);
            let lh = cv.measure(fmono, &label).1;
            cv.text(fmono, &label, g.l + e(10.0), (g.t + g.b) / 2 - lh / 2, ta(tk.lcd_ink));
        }
    }
    // The feed ladder along the bottom: how long the toast stays.
    let lad = Rect { l: e(16.0), t: v.h - e(13.0), r: v.w - e(16.0), b: v.h - e(8.0) };
    ladder(cv, tk, lad, 24, (v.life * 24.0).ceil().clamp(0.0, 24.0) as usize, sc);
    true
}
