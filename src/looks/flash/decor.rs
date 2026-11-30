//! The signature of Flash in the zones where no text is read: stepped pixel masks in the gutters, a giant
//! cropped echo word in the empty space, a vertical label, notched cards with corner ticks, the widget and
//! popup slabs. Nothing here sits under text; the echo is dark enough that dim text keeps 4.5:1 over it.

use super::gfx::*;
use super::*;
use std::sync::atomic::AtomicU8;

/// The device page open on Monitor (0 = none), set with the hue, for the words of the label.
static DEV: AtomicU8 = AtomicU8::new(0);

pub fn set_dev(d: Option<Dev>) {
    DEV.store(
        match d {
            None => 0,
            Some(Dev::Cpu) => 1,
            Some(Dev::Mem) => 2,
            Some(Dev::Gpu) => 3,
            Some(Dev::Disk(_)) => 4,
            Some(Dev::Display(_)) => 5,
            Some(Dev::Net) => 6,
            Some(Dev::Battery) => 7,
            Some(Dev::Bluetooth) => 8,
            Some(Dev::Addons) => 9,
        },
        Relaxed,
    );
}

fn dev() -> Option<Dev> {
    Some(match DEV.load(Relaxed) {
        1 => Dev::Cpu,
        2 => Dev::Mem,
        3 => Dev::Gpu,
        4 => Dev::Disk(0),
        5 => Dev::Display(0),
        6 => Dev::Net,
        7 => Dev::Battery,
        8 => Dev::Bluetooth,
        9 => Dev::Addons,
        _ => return None,
    })
}

/// The ink of the giant echo word: a hint of the hue on the black ground.
pub fn echo_col(tk: &Tokens) -> Rgba {
    tk.bg.mix(hue().h, 0.10)
}

pub fn decor(cv: &mut Canvas, ctx: &DecorCtx) {
    match ctx.zone {
        Zone::Page(p) => page(cv, ctx, p),
        Zone::Card => card(cv, ctx),
        Zone::Widget => widget(cv, ctx),
        Zone::Popup => popup(cv, ctx),
        // The incident window and unlock toast paint themselves; the pane has nothing but its pages' hue.
        Zone::Flyout | Zone::Nav => {}
    }
}

// ------------------------------------------------------------------ window

/// The window decor of a page, drawn once into a transparent layer and kept as runs of pixels: the giant
/// echo word is a DirectWrite text of several hundred pixels, and Flash redraws the page on every
/// scroll step (its gutters belong to the window, not to the content). The layer is made again only when
/// the page, its hue, the window size or the scale change.
struct Layer {
    key: (i32, i32, i32, u8, i32, u8, u32),
    /// (row, first column, premultiplied pixels) of every run that is not clear.
    runs: Vec<(i32, i32, Vec<u32>)>,
}

thread_local! {
    static LAYER: std::cell::RefCell<Option<Layer>> = const { std::cell::RefCell::new(None) };
}

fn page(cv: &mut Canvas, ctx: &DecorCtx, pg: Page) {
    let (tk, s, r) = (ctx.tk, ctx.scale, ctx.rect);
    if r.w() < 160 || r.h() < 120 {
        return;
    }
    let key = (r.w(), r.h(), (s * 100.0).round() as i32, HUE.load(Relaxed), pg as i32, DEV.load(Relaxed), (tk.bg.0 as u32) << 16 | (tk.bg.1 as u32) << 8 | tk.bg.2 as u32);
    LAYER.with(|l| {
        let mut l = l.borrow_mut();
        if l.as_ref().is_none_or(|c| c.key != key) {
            let mut tmp = Canvas::new();
            tmp.resize(r.w(), r.h());
            tmp.clear(Rgba(0, 0, 0, 0));
            paint_page(&mut tmp, &DecorCtx { zone: ctx.zone, rect: rect(0, 0, r.w(), r.h()), tk, scale: s, t: 0.0, reduced: true }, pg);
            let (w, h) = (tmp.w as usize, tmp.h as usize);
            let px = tmp.pixels();
            let mut runs: Vec<(i32, i32, Vec<u32>)> = Vec::new();
            for y in 0..h {
                let row = &px[y * w..(y + 1) * w];
                let mut x = 0;
                while x < w {
                    if row[x] >> 24 == 0 {
                        x += 1;
                        continue;
                    }
                    // A run goes on across short clear gaps (a few columns) to keep the list small.
                    let x0 = x;
                    let mut last = x;
                    while x < w && x <= last + 8 {
                        if row[x] >> 24 != 0 {
                            last = x;
                        }
                        x += 1;
                    }
                    runs.push((y as i32, x0 as i32, row[x0..=last].to_vec()));
                    x = last + 1;
                }
            }
            *l = Some(Layer { key, runs });
        }
        if let Some(c) = l.as_ref() {
            for (y, x, px) in &c.runs {
                cv.over_run(r.l + x, r.t + y, px);
            }
        }
    });
}

fn paint_page(cv: &mut Canvas, ctx: &DecorCtx, page: Page) {
    let (tk, s, r) = (ctx.tk, ctx.scale, ctx.rect);
    let hu = hue();
    let prev = cv.clip();
    cv.set_clip(Some(clip_to(prev, r)));
    let (label, echo) = view_words(page, dev());

    // The giant echo word, cropped by the bottom-right corner of the page: only where nothing else is.
    let want = (r.h() as f32 * 0.66).clamp(120.0 * s, 560.0 * s);
    let size = ((want / 24.0).round() as i32 * 24).max(96);
    let f = wide(size);
    let (tw, th) = cv.measure(f, echo);
    cv.text(f, echo, r.r - (tw as f32 * 0.80) as i32, r.b - (th as f32 * 0.70) as i32, echo_col(tk));

    // Left gutter: the hue's edge line and the vertical label (stacked capitals, nothing behind them).
    let gw = px(s, 24.0);
    cv.fill_rect(rect(r.l, r.t, r.l + px(s, 3.0).max(2), r.b), hu.h);
    let lf = cond(px(s, 13.0));
    let step_y = (cv.measure(lf, "A").1 as f32 * 0.80) as i32;
    let cx = r.l + gw / 2 + px(s, 1.0);
    let mut y = r.t + px(s, 14.0);
    for ch in label.chars() {
        if y + step_y > r.b - px(s, 12.0) {
            break;
        }
        if ch == ' ' {
            y += step_y / 2;
            continue;
        }
        cv.text_center(lf, &ch.to_string(), cx, y, hu.hi);
        y += step_y;
    }

    // Right gutter: a skyline of pixel blocks with a dithered edge, hanging in from the window edge.
    let cell = px(s, 4.0).max(3);
    let seed = (page as i32) * 13 + view_hue(page, dev()) as i32 * 7 + 3;
    let strip = rect(r.r - px(s, 16.0), r.t, r.r, r.b);
    skyline(cv, strip, cell, false, seed, tk.bg.mix(hu.h, 0.40), hu.hm.mix(hu.h, 0.5));
    cv.set_clip(prev);
}

// ------------------------------------------------------------------ cards

/// A card: notched corners with their stair outline, a hue tab on the top edge and a stair tick in the
/// bottom-right corner. All of it inside the card's padding, so no text is under it.
fn card(cv: &mut Canvas, ctx: &DecorCtx) {
    let (tk, s, r) = (ctx.tk, ctx.scale, ctx.rect);
    if r.w() < 40 || r.h() < 28 {
        return;
    }
    let hu = hue();
    let n = step(s);
    // Notches in the page ground.
    for (x, sx) in [(r.l, 1), (r.r, -1)] {
        for (y, sy) in [(r.t, 1), (r.b, -1)] {
            let (x0, x1) = if sx > 0 { (x, x + n) } else { (x - n, x) };
            let (y0, y1) = if sy > 0 { (y, y + n) } else { (y - n, y) };
            cv.fill_rect(rect(x0, y0, x1, y1), tk.bg);
        }
    }
    // Their stair outline, in the hue's outline tone.
    let line = tk.border2;
    for (x, sx) in [(r.l, 1), (r.r, -1)] {
        for (y, sy) in [(r.t, 1), (r.b, -1)] {
            let (x0, x1) = if sx > 0 { (x, x + n) } else { (x - n, x) };
            let (y0, y1) = if sy > 0 { (y, y + n) } else { (y - n, y) };
            let fy = if sy > 0 { y1 - 1 } else { y0 };
            cv.fill_rect(rect(x0, fy, x1, fy + 1), line);
            let wx = if sx > 0 { x1 - 1 } else { x0 };
            cv.fill_rect(rect(wx, y0, wx + 1, y1), line);
        }
    }
    // The hue tab hanging from the top edge.
    let tab = px(s, 28.0).min(r.w() / 3);
    cv.fill_rect(rect(r.l + n + px(s, 6.0), r.t, r.l + n + px(s, 6.0) + tab, r.t + px(s, 2.0).max(2)), hu.h);
    // The stair tick of the bottom-right corner.
    let q = px(s, 3.0).max(2);
    let (bx, by) = (r.r - n - px(s, 3.0), r.b - n - px(s, 3.0));
    cv.fill_rect(rect(bx - q, by - q, bx, by), hu.hm);
    cv.fill_rect(rect(bx - 2 * q, by - q, bx - q, by), hu.hd.mix(hu.h, 0.3));
    cv.fill_rect(rect(bx - q, by - 2 * q, bx, by - q), hu.hd.mix(hu.h, 0.3));
}

// ------------------------------------------------------------------ taskbar widget and tray popup

/// The widget's ground: notched corners (cut out, so the taskbar shows), a hue bar on the left edge and a
/// 1 px outline. The values keep the plain black.
fn widget(cv: &mut Canvas, ctx: &DecorCtx) {
    let (s, r) = (ctx.scale, ctx.rect);
    if r.w() < 40 || r.h() < 16 {
        return;
    }
    let hu = hue();
    let n = step(s);
    let w = cv.w;
    let h = cv.h;
    // Outline first, then the bar, then cut the corners.
    let line = hu.hm;
    stp_outline(cv, r, n, 1, line);
    cv.fill_rect(rect(r.l, r.t + n, r.l + px(s, 2.0).max(2), r.b - n), hu.h);
    let px_buf = cv.pixels_mut();
    for (x, sx) in [(r.l, 1), (r.r, -1)] {
        for (y, sy) in [(r.t, 1), (r.b, -1)] {
            for j in 0..n {
                for i in 0..n {
                    let (xx, yy) = (if sx > 0 { x + i } else { x - 1 - i }, if sy > 0 { y + j } else { y - 1 - j });
                    if xx >= 0 && yy >= 0 && xx < w && yy < h {
                        // Alpha 1 keeps the strip hoverable while it shows the taskbar.
                        px_buf[(yy * w + xx) as usize] = 0x0100_0000;
                    }
                }
            }
        }
    }
}

/// The tray popup: a dithered skyline hanging from the top edge over its left third, a hue bar down the
/// left edge and a hairline frame. The header text sits below the skyline.
fn popup(cv: &mut Canvas, ctx: &DecorCtx) {
    let (tk, s, r) = (ctx.tk, ctx.scale, ctx.rect);
    if r.w() < 120 || r.h() < 120 {
        return;
    }
    let hu = hue();
    let frame = hu.hm;
    cv.fill_rect(rect(r.l, r.t, r.r, r.t + 1), frame);
    cv.fill_rect(rect(r.l, r.b - 1, r.r, r.b), frame);
    cv.fill_rect(rect(r.l, r.t, r.l + 1, r.b), frame);
    cv.fill_rect(rect(r.r - 1, r.t, r.r, r.b), frame);
    cv.fill_rect(rect(r.l, r.t, r.l + px(s, 3.0).max(2), r.b), hu.h);
    let cell = px(s, 2.6).max(2);
    let strip = rect(r.l + px(s, 3.0).max(2), r.t, r.l + r.w() * 36 / 100, r.t + cell * 3);
    skyline_h(cv, strip, cell, true, 11, tk.bg.mix(hu.h, 0.40), hu.h);
}
