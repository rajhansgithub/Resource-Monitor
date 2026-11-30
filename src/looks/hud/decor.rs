//! Signal HUD decor: the instrument's marks in the zones that carry no text. Corner brackets on
//! cards and the popup, a ruler along the top of every page with registration crosses in its
//! corners, ticks on the widget. Nothing here is drawn under a text a reader needs.

use super::prim::*;
use crate::looks::{DecorCtx, Zone};
use crate::render::Canvas;
use crate::util::Rect;

pub fn decor(cv: &mut Canvas, c: &DecorCtx) {
    match c.zone {
        Zone::Page(_) => page(cv, c),
        Zone::Card => card(cv, c),
        Zone::Widget => widget(cv, c),
        Zone::Popup => popup(cv, c),
        Zone::Nav | Zone::Flyout => {}
    }
}

fn thick(scale: f32) -> i32 {
    if scale >= 1.4 {
        2
    } else {
        1
    }
}

/// Behind a page: a ruler of ticks along its top edge and a "+" in each corner, quiet and neutral.
fn page(cv: &mut Canvas, c: &DecorCtx) {
    let r = c.rect;
    let s = c.scale;
    if r.w() < px(120.0, s) || r.h() < px(120.0, s) {
        return;
    }
    let faint = c.tk.fg.with_a(0x30);
    let mark = c.tk.dim.with_a(120);
    let m = px(9.0, s);
    let arm = px(4.0, s);
    for (x, y) in [(r.l + m, r.t + m), (r.r - m - 1, r.t + m), (r.l + m, r.b - m - 1), (r.r - m - 1, r.b - m - 1)] {
        plus(cv, x, y, arm, 1, mark);
    }
    // Ruler: a tick every 8 px, a long one every 5th, between the corner marks.
    let step = px(8.0, s).max(4);
    let (x0, x1) = (r.l + m + arm + px(10.0, s), r.r - m - arm - px(10.0, s));
    let y = r.t + px(3.0, s);
    let mut i = 0;
    let mut x = x0;
    while x < x1 {
        let len = if i % 5 == 0 { px(5.0, s) } else { px(2.5, s) };
        cv.fill_rect(Rect { l: x, t: y, r: x + 1, b: y + len }, faint);
        x += step;
        i += 1;
    }
}

/// On a card: reticle brackets in the corners and the "+" registration mark of a panel at its top
/// left. A low card (a settings row) only gets the ticks of two corners, so a long list stays calm.
fn card(cv: &mut Canvas, c: &DecorCtx) {
    let r = c.rect;
    let s = c.scale;
    if r.w() < px(48.0, s) || r.h() < px(24.0, s) {
        return;
    }
    let th = thick(s);
    let sig = signal(c.tk);
    if r.h() >= px(72.0, s) {
        brackets(cv, r, px(7.0, s), th, c.tk.fg.with_a(0xA0));
        plus(cv, r.l, r.t, px(3.0, s), 1, sig);
    } else {
        let arm = px(5.0, s);
        let ink = c.tk.fg.with_a(0x90);
        // Top left and bottom right only.
        cv.fill_rect(Rect { l: r.l, t: r.t, r: r.l + arm, b: r.t + th }, ink);
        cv.fill_rect(Rect { l: r.l, t: r.t, r: r.l + th, b: r.t + arm }, ink);
        cv.fill_rect(Rect { l: r.r - arm, t: r.b - th, r: r.r, b: r.b }, ink);
        cv.fill_rect(Rect { l: r.r - th, t: r.b - arm, r: r.r, b: r.b }, ink);
    }
}

/// The taskbar widget: four small signal ticks in its corners.
fn widget(cv: &mut Canvas, c: &DecorCtx) {
    let r = c.rect;
    let s = c.scale;
    if r.w() < px(30.0, s) || r.h() < px(16.0, s) {
        return;
    }
    brackets(cv, r, px(4.0, s), 1, fade(signal(c.tk), 0.9));
}

/// The tray popup: a hairline plate edge and bold signal brackets in its corners.
fn popup(cv: &mut Canvas, c: &DecorCtx) {
    let r = c.rect;
    let s = c.scale;
    frame(cv, r, 1, line(c.tk));
    brackets(cv, r, px(11.0, s), thick(s), signal(c.tk));
}
