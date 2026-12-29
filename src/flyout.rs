//! The incident flyout: a small window above the tray that says what just went wrong, in the
//! current look's own style, and the data / view types the looks' painters and the unlock toast share.
//!
//! * Shown by `App::insight_notices` for Insights incident notices when the look is one of the five
//!   2.32 looks and "Use Windows notifications" (Settings > Alerts) is off; the original three looks
//!   keep the tray balloon. Sits where the details popup sits (`popup::place_gap`) but 12 px off the
//!   taskbar strip instead of 5.
//! * Content (READABILITY B): the headline, the culprit with its avatar, a 3 minute sparkline, when
//!   it started and ended, and three actions: Open (Insights, at that card), Snooze 1 h and End task
//!   (hold to confirm: a press that is held for a second, with Space / Enter or the mouse).
//! * It dismisses itself after 12 s; the timer pauses while the mouse is over it, a button is held or
//!   the keyboard is in use, so it never closes under the pointer.
//! * Mouse and keyboard: Tab / arrows move between Open, Snooze, End task and Close, Enter / Space
//!   press, Esc closes. A click on the card focuses it (it never takes the focus by itself).
//! * Per-look painting: `looks::paint_flyout` (falls back to `paint_default`, plain and correct).
//!   The layout (`Layout`) is the same in every look, so hit testing never depends on the painter.
//! * DPI aware: sized and placed for the monitor of the taskbar widget.

use crate::app::App;
use crate::insights::Tone;
use crate::look::{Look, Tokens};
use crate::popup::Fonts;
use crate::render::{Canvas, Rgba};
use crate::util::{wide, Rect};
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ResourceMonitor.Flyout";

/// Space between the flyout and the taskbar strip (px at every DPI).
pub const GAP: i32 = 12;
/// Seconds before it closes by itself.
pub const LIFE_S: f32 = 12.0;
/// Seconds the End task button must be held.
pub const HOLD_S: f32 = 1.0;
/// Snooze length.
const SNOOZE_MS: u64 = 60 * 60 * 1000;
const T_TICK: usize = 1;

// ------------------------------------------------------------------ data

/// What an incident flyout says. Built from an Incident Card by `insights::incidents` and the ring
/// by `insights` (`Notice::fly`).
#[derive(Clone, Debug, PartialEq)]
pub struct Incident {
    /// Insights panel key: "Open" shows that page.
    pub key: &'static str,
    /// Short kind label: "CPU", "Disk", "RAM", "GPU", "Crash"...
    pub kind: String,
    pub tone: Tone,
    /// "CPU held at 97% for 3 min".
    pub headline: String,
    /// "MsMpEng 38%, disk 100%." (may be empty).
    pub detail: String,
    /// The process behind it (image name without ".exe"), when one is known.
    pub culprit: Option<String>,
    /// Start, unix ms.
    pub start_ms: u64,
    /// End, unix ms; `None` while it goes on.
    pub end_ms: Option<u64>,
    /// The last 3 minutes, one value per second, 0..1, oldest first.
    pub series: Vec<f32>,
    /// An End task confirmation (the tray popup's "End task" in a 2.32 look): the culprit is named,
    /// Open reads "Cancel", Snooze reads "Location", End task is the hold-to-confirm.
    pub confirm: bool,
}

/// The four things a pointer or key can hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Open,
    Snooze,
    End,
    Close,
}

const BTNS: [Btn; 4] = [Btn::Open, Btn::Snooze, Btn::End, Btn::Close];

/// How an action ended, shown on the flyout for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The process ended.
    Ended,
    /// Windows refused (protected, or needs administrator rights).
    Refused,
    /// Snoozed for an hour.
    Snoozed,
}

/// Where everything goes, in client pixels. The same in every look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub card: Rect,
    /// Eyebrow (kind) and headline: left of the close button.
    pub head: Rect,
    /// The 3 minute chart.
    pub spark: Rect,
    /// The culprit's avatar and its name beside it.
    pub avatar: Rect,
    pub culprit: Rect,
    /// "14:02 to 14:05, 3 min".
    pub times: Rect,
    pub open: Rect,
    pub snooze: Rect,
    pub end: Rect,
    pub close: Rect,
    /// The auto-dismiss timer, along the bottom edge.
    pub timer: Rect,
    /// Inner padding.
    pub pad: i32,
}

impl Layout {
    pub fn rect(&self, b: Btn) -> Rect {
        match b {
            Btn::Open => self.open,
            Btn::Snooze => self.snooze,
            Btn::End => self.end,
            Btn::Close => self.close,
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Btn> {
        BTNS.into_iter().find(|&b| self.rect(b).contains(x, y))
    }
}

/// Lay a `w` x `h` flyout out for device scale `scale` (dpi / 96).
pub fn layout(w: i32, h: i32, scale: f32) -> Layout {
    let s = |v: f32| (v * scale).round() as i32;
    let pad = s(16.0);
    let card = Rect { l: 0, t: 0, r: w, b: h };
    let close = Rect { l: w - pad - s(24.0) + s(6.0), t: s(8.0), r: w - s(8.0), b: s(8.0) + s(28.0) };
    let head = Rect { l: pad, t: s(14.0), r: close.l - s(6.0), b: s(14.0) + s(50.0) };
    let spark = Rect { l: pad, t: head.b + s(6.0), r: w - pad, b: head.b + s(6.0) + s(40.0) };
    let row = Rect { l: pad, t: spark.b + s(8.0), r: w - pad, b: spark.b + s(8.0) + s(20.0) };
    let avatar = Rect { l: row.l, t: row.t, r: row.l + s(20.0), b: row.b };
    let half = (row.l + row.r) / 2;
    let culprit = Rect { l: avatar.r + s(8.0), t: row.t, r: half, b: row.b };
    let times = Rect { l: half, t: row.t, r: row.r, b: row.b };
    let gap = s(8.0);
    let by = row.b + s(10.0);
    let bh = s(32.0);
    let bw = (w - 2 * pad - 2 * gap) / 3;
    let open = Rect { l: pad, t: by, r: pad + bw, b: by + bh };
    let snooze = Rect { l: open.r + gap, t: by, r: open.r + gap + bw, b: by + bh };
    let end = Rect { l: snooze.r + gap, t: by, r: w - pad, b: by + bh };
    let timer = Rect { l: 0, t: h - s(4.0), r: w, b: h };
    Layout { card, head, spark, avatar, culprit, times, open, snooze, end, close, timer, pad }
}

/// The layout for `look`: its own (`looks::flyout_layout`) or the plain one.
pub fn layout_for(look: Look, w: i32, h: i32, scale: f32) -> Layout {
    crate::looks::flyout_layout(look, w, h, scale).unwrap_or_else(|| layout(w, h, scale))
}

/// A program's icon for the culprit tile: 32 x 32, straight (not premultiplied) RGBA.
pub struct ProcIcon {
    n: i32,
    px: Vec<[u8; 4]>,
}

impl ProcIcon {
    /// Paint it into `r` (bilinear), faded by `k` (0..1).
    pub fn paint(&self, cv: &mut Canvas, r: Rect, k: f32) {
        if r.is_empty() || self.n < 2 {
            return;
        }
        let n = self.n;
        let (w, h) = (r.w().max(1) as f32, r.h().max(1) as f32);
        let at = |x: i32, y: i32| -> [f32; 4] {
            let p = self.px[(y.clamp(0, n - 1) * n + x.clamp(0, n - 1)) as usize];
            let a = p[3] as f32 / 255.0;
            // Premultiplied while filtering, so a transparent edge does not bleed its black.
            [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, a]
        };
        cv.shade(r, |x, y| {
            let u = ((x - r.l) as f32 + 0.5) / w * n as f32 - 0.5;
            let v = ((y - r.t) as f32 + 0.5) / h * n as f32 - 0.5;
            let (x0, y0) = (u.floor() as i32, v.floor() as i32);
            let (fx, fy) = (u - x0 as f32, v - y0 as f32);
            let mut acc = [0.0f32; 4];
            for (dx, dy, wt) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                let q = at(x0 + dx, y0 + dy);
                for i in 0..4 {
                    acc[i] += q[i] * wt;
                }
            }
            if acc[3] <= 0.004 {
                return None;
            }
            let un = |c: f32| (c / acc[3]).clamp(0.0, 255.0).round() as u8;
            Some((Rgba(un(acc[0]), un(acc[1]), un(acc[2]), 255), (acc[3] * k).clamp(0.0, 1.0)))
        });
    }
}

/// The icon of the program at `path` (its large shell icon), or None.
pub(crate) fn load_icon(path: &str) -> Option<ProcIcon> {
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    unsafe {
        let mut sfi: SHFILEINFOW = std::mem::zeroed();
        let w = wide(path);
        if SHGetFileInfoW(w.as_ptr(), 0, &mut sfi, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON) == 0 || sfi.hIcon.is_null() {
            return None;
        }
        let mut ii: ICONINFO = std::mem::zeroed();
        let ok = GetIconInfo(sfi.hIcon, &mut ii) != 0;
        let mut out = None;
        if ok {
            let read = |bmp: HBITMAP, n: i32| -> Option<Vec<u8>> {
                let dc = GetDC(std::ptr::null_mut());
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = n;
                bi.bmiHeader.biHeight = -n;
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                let mut buf = vec![0u8; (n * n * 4) as usize];
                let rows = GetDIBits(dc, bmp, 0, n as u32, buf.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);
                ReleaseDC(std::ptr::null_mut(), dc);
                (rows != 0).then_some(buf)
            };
            let mut bm: BITMAP = std::mem::zeroed();
            if !ii.hbmColor.is_null() && GetObjectW(ii.hbmColor, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut BITMAP as _) != 0 && bm.bmWidth > 0 {
                let n = bm.bmWidth.min(bm.bmHeight.max(1)).clamp(16, 256);
                if let Some(c) = read(ii.hbmColor, n) {
                    let mut px: Vec<[u8; 4]> = c.chunks_exact(4).map(|q| [q[2], q[1], q[0], q[3]]).collect();
                    if px.iter().all(|p| p[3] == 0) {
                        // An icon without an alpha channel: the AND mask says what is see-through.
                        let mask = if ii.hbmMask.is_null() { None } else { read(ii.hbmMask, n) };
                        match mask {
                            Some(m) => {
                                for (p, q) in px.iter_mut().zip(m.chunks_exact(4)) {
                                    p[3] = if q[0] == 0 { 255 } else { 0 };
                                }
                            }
                            None => px.iter_mut().for_each(|p| p[3] = 255),
                        }
                    }
                    out = Some(ProcIcon { n, px });
                }
            }
            if !ii.hbmColor.is_null() {
                DeleteObject(ii.hbmColor);
            }
            if !ii.hbmMask.is_null() {
                DeleteObject(ii.hbmMask);
            }
        }
        DestroyIcon(sfi.hIcon);
        out
    }
}

/// Everything a flyout painter reads. It draws into the whole canvas, which starts clear (alpha 0):
/// the card shape, text, chart, buttons and timer, all inside `lay`'s rectangles.
#[allow(dead_code)] // read by the look painters
pub struct FlyView<'a> {
    pub tk: &'a Tokens,
    pub f: &'a Fonts,
    /// dpi / 96.
    pub scale: f32,
    pub w: i32,
    pub h: i32,
    pub lay: &'a Layout,
    pub d: &'a Incident,
    /// Seconds since it opened (entry animation).
    pub t: f32,
    /// Share of the auto-dismiss timer that is left, 1 -> 0.
    pub life: f32,
    pub hover: Option<Btn>,
    pub pressed: Option<Btn>,
    /// Keyboard focus (None until a key was used).
    pub focus: Option<Btn>,
    /// Progress of the End task hold, 0..1.
    pub hold: f32,
    pub outcome: Option<Outcome>,
    /// The culprit can be ended (its PID is known); false = the button is drawn disabled.
    pub can_end: bool,
    pub reduced: bool,
    /// The culprit program's own icon, when it could be read (`FlyView::paint_icon`).
    pub icon: Option<&'a ProcIcon>,
    /// An End task confirmation (`Incident::confirm`): see `open_label`, `snooze_label`, `note`.
    pub confirm: bool,
}

impl FlyView<'_> {
    /// Draw the culprit's own program icon into `r`, faded by `k`; false = none is known (the painter
    /// draws its plate with the initial instead).
    pub fn paint_icon(&self, cv: &mut Canvas, r: Rect, k: f32) -> bool {
        match self.icon {
            Some(i) => {
                i.paint(cv, r, k);
                true
            }
            None => false,
        }
    }

    /// The first button's label ("Open", or "Cancel" when the flyout asks to end a task).
    pub fn open_label(&self) -> &'static str {
        if self.confirm {
            "Cancel"
        } else {
            "Open"
        }
    }

    /// The second button's label ("Snooze 1 h", or "Location").
    pub fn snooze_label(&self) -> &'static str {
        if self.confirm {
            "Location"
        } else {
            "Snooze 1 h"
        }
    }

    /// Write what a confirmation warns about (the incident's `detail`) into `r`, two lines at most,
    /// in the font `font` and ink `c`. Painters call it where the chart goes when `confirm` is set.
    pub fn note(&self, cv: &mut Canvas, font: HFONT, r: Rect, c: Rgba) {
        let lines = crate::render::wrap_lines(font, &self.d.detail, r.w(), 2);
        let lh = cv.measure(font, "Ag").1;
        let top = (r.t + r.b) / 2 - lh * lines.len() as i32 / 2;
        for (i, l) in lines.iter().enumerate() {
            cv.text(font, l, r.l, top + i as i32 * lh, c);
        }
    }
}

/// What an unlock toast painter reads (`achievements::ui::Pop`). It draws the card and every text
/// around `coin`; the real 3D coin is composited by the caller on top, inside `coin`.
#[allow(dead_code)] // read by the look painters
pub struct UnlockView<'a> {
    pub tk: &'a Tokens,
    pub f: &'a Fonts,
    pub scale: f32,
    pub w: i32,
    pub h: i32,
    /// Where the coin goes.
    pub coin: Rect,
    pub eyebrow: &'a str,
    pub title: &'a str,
    pub tier_name: &'a str,
    pub line: &'a str,
    pub xp: u32,
    /// Level-up: (level, title, "New rank: X" or "").
    pub level: Option<(u32, &'a str, &'a str)>,
    /// The tier's colour (as a fill or graphic; use `Tokens::legible` for text).
    pub tier_col: Rgba,
    /// Seconds since it opened.
    pub t: f32,
    /// Share of the time left, 1 -> 0.
    pub life: f32,
    /// Fade of the whole toast (in and out), 0..1.
    pub fade: f32,
    /// Fade-in of the texts, 0..1.
    pub text_a: f32,
    pub reduced: bool,
}

fn fade(c: Rgba, k: f32) -> Rgba {
    c.with_a((c.3 as f32 * k.clamp(0.0, 1.0)).round() as u8)
}

fn tone_col(tk: &Tokens, t: Tone) -> Rgba {
    match t {
        Tone::Bad => tk.crit,
        Tone::Warn => tk.warn,
        Tone::Good => tk.good,
        _ => tk.accent,
    }
}

/// "14:02 to 14:05, 3 min" (or "14:02, going on").
pub fn times_text(d: &Incident) -> String {
    let start = crate::insights::time::hhmm(d.start_ms);
    match d.end_ms {
        Some(e) if e > d.start_ms => {
            let s = (e - d.start_ms) / 1000;
            let dur = if s < 90 { format!("{} s", s.max(1)) } else { format!("{} min", (s + 30) / 60) };
            format!("{} to {}, {}", start, crate::insights::time::hhmm(e), dur)
        }
        Some(_) => start,
        None => format!("{}, going on", start),
    }
}

/// The plain painter every look starts from: the look's own tokens, nothing fancy, always readable.
pub fn paint_default(cv: &mut Canvas, v: &FlyView) {
    let (tk, f, lay) = (v.tk, v.f, v.lay);
    let s = |x: f32| (x * v.scale).round() as i32;
    let rad = (tk.r_card.min(18) as f32 * v.scale).max(0.0);
    let tone = tone_col(tk, v.d.tone);
    // Pop-in: the card grows from 96 % and fades in over 160 ms (not with reduced motion).
    let pop = if v.reduced { 1.0 } else { (v.t / 0.16).clamp(0.0, 1.0) };
    let a = |c: Rgba| fade(c, pop);
    cv.fill_round(lay.card, rad, a(tk.panel));
    cv.stroke_round(lay.card, rad, a(tk.border2));
    if tk.look.is_new() {
        let ctx = crate::looks::DecorCtx { zone: crate::looks::Zone::Flyout, rect: lay.card, tk, scale: v.scale, t: v.t, reduced: v.reduced };
        crate::looks::decor(cv, tk.look, &ctx);
    }
    // A tone stripe down the left edge.
    cv.fill_round(Rect { l: lay.card.l, t: lay.card.t + s(12.0), r: lay.card.l + s(4.0), b: lay.card.b - s(12.0) }, 0.0, a(tone));

    // Eyebrow and headline.
    let eyebrow = crate::look::label(&v.d.kind);
    let tone_ink = tk.legible(tone, tk.panel);
    cv.text(f.caps, &eyebrow, lay.head.l, lay.head.t, a(tone_ink));
    let eh = cv.measure(f.caps, "Ag").1;
    let lines = crate::render::wrap_lines(f.bold, &v.d.headline, lay.head.w(), 2);
    let lh = cv.measure(f.bold, "Ag").1;
    for (i, l) in lines.iter().enumerate() {
        cv.text(f.bold, l, lay.head.l, lay.head.t + eh + s(3.0) + i as i32 * lh, a(tk.fg));
    }

    // Close.
    let hot = v.hover == Some(Btn::Close) || v.focus == Some(Btn::Close);
    if hot {
        cv.fill_round(lay.close, (tk.r_ctl.min(8) as f32 * v.scale).max(0.0), a(tk.raised2));
    }
    let (cx, cy, k) = ((lay.close.l + lay.close.r) as f32 / 2.0, (lay.close.t + lay.close.b) as f32 / 2.0, 5.0 * v.scale);
    let ink = a(tk.dim);
    cv.stroke_poly(&[(cx - k, cy - k), (cx + k, cy + k)], 1.6 * v.scale, |_, _| ink);
    cv.stroke_poly(&[(cx - k, cy + k), (cx + k, cy - k)], 1.6 * v.scale, |_, _| ink);

    // Chart: 3 minutes, newest at the right.
    cv.fill_round(lay.spark, (tk.r_ctl.min(6) as f32 * v.scale).max(0.0), a(tk.well));
    if v.confirm {
        v.note(cv, f.small, Rect { l: lay.spark.l + s(8.0), r: lay.spark.r - s(8.0), ..lay.spark }, a(tk.dim));
    } else {
        if v.d.series.len() > 1 {
            cv.spark(lay.spark, &v.d.series, a(tone));
        }
        let ago = "-3 min";
        cv.text(f.small, ago, lay.spark.l + s(6.0), lay.spark.t + s(3.0), a(tk.dim));
        let now = "now";
        cv.text_right(f.small, now, lay.spark.r - s(6.0), lay.spark.t + s(3.0), a(tk.dim));
    }

    // Culprit and times.
    if let Some(name) = &v.d.culprit {
        let col = crate::popup::avatar_col(name);
        let inner = Rect { l: lay.avatar.l + 1, t: lay.avatar.t + 1, r: lay.avatar.r - 1, b: lay.avatar.b - 1 };
        if v.icon.is_some() {
            cv.fill_round(lay.avatar, (4.0 * v.scale).max(0.0), a(tk.raised));
            v.paint_icon(cv, inner, pop);
        } else {
            cv.fill_round(lay.avatar, (4.0 * v.scale).max(0.0), a(col));
            let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            let ih = cv.measure(f.caps, &initial).1;
            cv.text_center(f.caps, &initial, (lay.avatar.l + lay.avatar.r) / 2, (lay.avatar.t + lay.avatar.b) / 2 - ih / 2, a(tk.on(col)));
        }
        let n = cv.ellipsize(f.bold, name, lay.culprit.w());
        let nh = cv.measure(f.bold, "Ag").1;
        cv.text(f.bold, &n, lay.culprit.l, (lay.culprit.t + lay.culprit.b) / 2 - nh / 2, a(tk.fg));
    }
    let tt = cv.ellipsize(f.small, &times_text(v.d), lay.times.w());
    let (tw, th) = cv.measure(f.small, &tt);
    cv.text(f.small, &tt, lay.times.r - tw, (lay.times.t + lay.times.b) / 2 - th / 2, a(tk.dim));

    // Buttons.
    let brad = (tk.r_ctl.min(16) as f32 * v.scale).max(0.0);
    let button = |cv: &mut Canvas, b: Btn, label: &str, primary: bool, enabled: bool, hold: f32| {
        let r = lay.rect(b);
        let down = v.pressed == Some(b);
        let hot = v.hover == Some(b) && enabled;
        let (fill, border) = if primary {
            let f0 = if down { tk.accent_fill.mix(tk.fg, 0.2) } else if hot { tk.accent_fill.mix(tk.fg, 0.12) } else { tk.accent_fill };
            (f0, f0)
        } else {
            (if down { tk.raised2 } else if hot { tk.raised } else { tk.panel }, tk.border2)
        };
        cv.fill_round(r, brad, a(fill));
        cv.stroke_round(r, brad, a(border));
        if hold > 0.0 {
            // The hold fills the button from the left in the crit colour.
            let w = (r.w() as f32 * hold.clamp(0.0, 1.0)).round() as i32;
            cv.fill_round(Rect { r: r.l + w.max(1), ..r }, brad, a(tk.crit.with_a(200)));
        }
        let under = if hold > 0.5 { over_col(tk.crit, fill) } else { fill };
        let ink = if enabled { tk.on_over(under, tk.panel) } else { tk.dim };
        let (t, hh) = (cv.ellipsize(f.bold, label, r.w() - s(12.0)), cv.measure(f.bold, "Ag").1);
        let tw = cv.measure(f.bold, &t).0;
        cv.text(f.bold, &t, (r.l + r.r - tw) / 2, (r.t + r.b) / 2 - hh / 2, a(ink));
        if v.focus == Some(b) {
            cv.stroke_round(Rect { l: r.l - 2, t: r.t - 2, r: r.r + 2, b: r.b + 2 }, brad + 2.0, a(tk.fg));
        }
    };
    button(cv, Btn::Open, v.open_label(), true, true, 0.0);
    button(cv, Btn::Snooze, v.snooze_label(), false, true, 0.0);
    let end_label = match v.outcome {
        Some(Outcome::Ended) => "Ended",
        Some(Outcome::Refused) => "Windows said no",
        _ if v.hold > 0.0 => "Hold\u{2026}",
        _ => "End task",
    };
    button(cv, Btn::End, end_label, false, v.can_end && v.outcome.is_none(), v.hold);
    if v.focus == Some(Btn::Close) {
        cv.stroke_round(lay.close, (4.0 * v.scale).max(0.0), a(tk.fg));
    }

    // Auto-dismiss timer.
    let w = (lay.timer.w() as f32 * v.life.clamp(0.0, 1.0)).round() as i32;
    cv.fill_rect(Rect { r: lay.timer.l + w, ..lay.timer }, a(tk.track));
    cv.fill_rect(Rect { r: lay.timer.l + w, l: lay.timer.l, t: lay.timer.t, b: lay.timer.b }, a(tone));
}

fn over_col(c: Rgba, under: Rgba) -> Rgba {
    crate::look::over(c, under)
}

/// The plain unlock toast card + text (the 2.32 looks' starting point; `Pop` places the coin).
pub fn paint_unlock_default(cv: &mut Canvas, v: &UnlockView) {
    let (tk, f) = (v.tk, v.f);
    let s = |x: f32| (x * v.scale).round() as i32;
    let rad = (tk.r_card.min(18) as f32 * v.scale).max(0.0);
    let a = |c: Rgba| fade(c, v.fade);
    let ta = |c: Rgba| fade(c, v.fade * v.text_a);
    let r = Rect { l: 1, t: 1, r: v.w - 1, b: v.h - 1 };
    cv.fill_round(r, rad, a(tk.panel));
    cv.stroke_round(r, rad, a(tk.border2));
    let tx = v.coin.r + s(16.0);
    let tw = v.w - tx - s(16.0);
    let tier_ink = tk.legible(v.tier_col, tk.panel);
    let th = |cv: &Canvas, font| cv.measure(font, "Ag").1;
    if let Some((lv, title, new_rank)) = v.level {
        let (h_eb, h_num, h_t, h_nr) = (th(cv, f.caps), th(cv, f.big), th(cv, f.mid), th(cv, f.normal));
        let total = h_eb + h_num + h_t + if new_rank.is_empty() { 0 } else { h_nr };
        let mut y = (v.h - total) / 2;
        cv.text(f.caps, &crate::look::label("Level up"), tx, y, ta(tk.dim));
        y += h_eb;
        cv.text(f.big, &lv.to_string(), tx, y, ta(tier_ink));
        y += h_num;
        let t = cv.ellipsize(f.mid, title, tw);
        cv.text(f.mid, &t, tx, y, ta(tk.fg));
        y += h_t;
        if !new_rank.is_empty() {
            let n = cv.ellipsize(f.normal, new_rank, tw);
            cv.text(f.normal, &n, tx, y, ta(tk.dim));
        }
    } else {
        let lines = crate::render::wrap_lines(f.normal, v.line, tw, 2);
        let (h_eb, h_t, h_tn, h_l) = (th(cv, f.caps), th(cv, f.big), th(cv, f.mid), th(cv, f.normal));
        let pill_h = s(22.0);
        let total = h_eb + h_t + h_tn + lines.len() as i32 * h_l + if v.xp > 0 { pill_h + s(6.0) } else { 0 };
        let mut y = ((v.h - s(10.0)) - total) / 2;
        cv.text(f.caps, &crate::look::label(v.eyebrow), tx, y, ta(tk.dim));
        y += h_eb;
        let t = cv.ellipsize(f.big, v.title, tw);
        cv.text(f.big, &t, tx, y, ta(tk.fg));
        y += h_t;
        let tn = cv.ellipsize(f.mid, v.tier_name, tw);
        cv.text(f.mid, &tn, tx, y, ta(tier_ink));
        y += h_tn;
        for l in &lines {
            cv.text(f.normal, l, tx, y, ta(tk.dim));
            y += h_l;
        }
        if v.xp > 0 {
            y += s(6.0);
            let label = format!("+{} XP", group3(v.xp as u64));
            let pw = cv.measure(f.bold, &label).0 + s(24.0);
            let pr = Rect { l: tx, t: y, r: tx + pw, b: y + pill_h };
            cv.fill_round(pr, pill_h as f32 / 2.0, ta(v.tier_col));
            let ink = tk.on(v.tier_col);
            let lh = cv.measure(f.bold, "Ag").1;
            cv.text_center(f.bold, &label, (pr.l + pr.r) / 2, (pr.t + pr.b) / 2 - lh / 2, ta(ink));
        }
    }
    if !v.reduced {
        let bar = Rect { l: s(14.0), t: v.h - s(10.0), r: v.w - s(14.0), b: v.h - s(6.0) };
        cv.fill_round(bar, s(2.0) as f32, a(tk.track));
        let fw = (bar.w() as f32 * v.life.clamp(0.0, 1.0)) as i32;
        if fw > 0 {
            cv.fill_round(Rect { r: bar.l + fw, ..bar }, s(2.0) as f32, a(v.tier_col));
        }
    }
}

// ------------------------------------------------------------------ state

struct Fly {
    hwnd: HWND,
    dpi: u32,
    scale: f32,
    w: i32,
    h: i32,
    pos: (i32, i32),
    cv: Canvas,
    fonts: Option<(Look, u32, Fonts)>,
    d: Incident,
    lay: Layout,
    opened: Instant,
    /// Seconds of the auto-dismiss timer used up (it stops while the pointer is over the flyout).
    used: f32,
    last_tick: Instant,
    hover: Option<Btn>,
    pressed: Option<Btn>,
    focus: Option<Btn>,
    hold_since: Option<Instant>,
    outcome: Option<(Outcome, Instant)>,
    tracking: bool,
    pid: Option<u32>,
    /// The culprit program's icon (read once per incident).
    icon: Option<ProcIcon>,
    reduced: bool,
    /// Light or dark as of the last `show` (read here, not through the app pointer: `show` holds `&mut App`).
    dark: bool,
}

static mut FLY: *mut Fly = std::ptr::null_mut();
/// Flyouts are not shown before this unix ms (Snooze 1 h).
static SNOOZE_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[allow(static_mut_refs)]
fn fly() -> Option<&'static mut Fly> {
    unsafe { FLY.as_mut() }
}

fn free() {
    unsafe {
        let p = std::ptr::replace(std::ptr::addr_of_mut!(FLY), std::ptr::null_mut());
        if !p.is_null() {
            drop(Box::from_raw(p));
        }
    }
}

pub fn register(hinst: HINSTANCE) {
    unsafe {
        let cls = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: hinst,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
    }
}

/// True when the flyout (not the tray balloon) carries incidents: one of the five 2.32 looks, and
/// "Use Windows notifications" is off.
pub fn wanted(a: &App) -> bool {
    a.m.s.look.unwrap_or(Look::DEFAULT).is_new() && !a.m.s.native_toasts
}

/// "Use Windows notifications" (Settings > Alerts): the newer looks keep the old toast and balloon.
static NATIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_native(on: bool) {
    NATIVE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// True when the unlock toast is painted by the current look (one of the 2.32 looks, native off).
pub fn unlock_custom() -> bool {
    crate::look::current().is_new() && !NATIVE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Where the unlock toast goes: the same spot as the incident flyout (above the tray).
pub fn unlock_pos(a: &App) -> Option<(i32, i32)> {
    if !wanted(a) {
        return None;
    }
    let (w, h) = crate::achievements::ui::pop_size(crate::achievements::ui::pop_dpi());
    crate::popup::place_gap(a, w, h, GAP)
}

#[allow(dead_code)] // read by the look painters
pub fn is_open() -> bool {
    fly().is_some_and(|f| unsafe { IsWindowVisible(f.hwnd) != 0 })
}

/// Show an incident. Returns false when it was not shown (snoozed): the caller does nothing else.
pub fn show(a: &mut App, d: Incident) -> bool {
    show_with(a, d, None)
}

/// Ask whether to end `name` (the tray popup's End task) the 2.32 looks' way: the flyout with
/// Cancel / Location / hold-to-end. False when the look is one of the original three (the caller
/// asks with a message box) or the window could not be made.
pub fn confirm_end(a: &mut App, pid: u32, name: &str) -> bool {
    if !crate::look::current().is_new() {
        return false;
    }
    let now = crate::insights::unix_ms();
    let d = Incident {
        key: "",
        kind: "End task".into(),
        tone: Tone::Bad,
        headline: format!("End \"{}\"?", name),
        detail: format!("PID {}. Any unsaved data in this program will be lost.", pid),
        culprit: Some(name.to_string()),
        start_ms: now,
        end_ms: Some(now),
        series: Vec::new(),
        confirm: true,
    };
    show_with(a, d, Some(pid))
}

/// CI screenshots: press End task as a finger would (the hold then shows frozen, `shots::frozen_hold`).
pub fn press_end() {
    if let Some(f) = fly() {
        f.press(Btn::End);
    }
}

/// `show` with the culprit's PID given (a confirmation knows it; an incident looks it up).
fn show_with(a: &mut App, d: Incident, known_pid: Option<u32>) -> bool {
    let now = crate::insights::unix_ms();
    if !d.confirm && now < SNOOZE_UNTIL.load(std::sync::atomic::Ordering::Relaxed) {
        return true; // snoozed: swallowed on purpose, not the balloon's job either
    }
    let look = crate::look::current();
    let (we, he) = crate::looks::flyout_size(look);
    let anchor = a.anchor();
    let tb_dpi = anchor.as_ref().map_or(96, |(_, tb, _)| tb.dpi);
    let dpi = tb_dpi.max(96);
    let scale = dpi as f32 / 96.0;
    let (w, h) = ((we as f32 * scale).round() as i32, (he as f32 * scale).round() as i32);
    let mut pos = crate::popup::place_gap(a, w, h, GAP).unwrap_or_else(|| {
        let mut work: RECT = unsafe { std::mem::zeroed() };
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as _, 0) };
        (work.right - w - GAP, work.bottom - h - GAP)
    });
    if d.confirm {
        pos = clear_of_popup(a, pos, w, h);
    }
    // The culprit's PID, from the process lists of the latest sample.
    let pid = known_pid.or_else(|| {
        d.culprit.as_deref().and_then(|name| {
            let s = &a.m.snap;
            s.top_cpu.iter().chain(&s.top_io).chain(&s.top_mem).find(|p| p.name.eq_ignore_ascii_case(name)).map(|p| p.pid)
        })
    });
    // The program's own icon for the culprit tile (once per incident).
    let icon = pid.and_then(crate::popup::image_path).and_then(|p| load_icon(&p));
    unsafe {
        if let Some(f) = fly() {
            f.d = d;
            f.pid = pid;
            f.icon = icon;
            f.dpi = dpi;
            f.scale = scale;
            f.w = w;
            f.h = h;
            f.pos = pos;
            f.lay = layout_for(look, w, h, scale);
            f.opened = Instant::now();
            f.used = 0.0;
            f.last_tick = Instant::now();
            f.hover = None;
            f.pressed = None;
            f.focus = None;
            f.hold_since = None;
            f.outcome = None;
            f.reduced = reduced_motion();
            f.dark = a.dark;
        } else {
            let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
            let cls = wide(CLASS);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
                cls.as_ptr(),
                wide("Resource Monitor incident").as_ptr(),
                WS_POPUP,
                pos.0,
                pos.1,
                w,
                h,
                a.hwnd,
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return false;
            }
            let f = Box::new(Fly {
                hwnd,
                dpi,
                scale,
                w,
                h,
                pos,
                cv: Canvas::new(),
                fonts: None,
                lay: layout_for(look, w, h, scale),
                d,
                opened: Instant::now(),
                used: 0.0,
                last_tick: Instant::now(),
                hover: None,
                pressed: None,
                focus: None,
                hold_since: None,
                outcome: None,
                tracking: false,
                pid,
                icon,
                reduced: reduced_motion(),
                dark: a.dark,
            });
            FLY = Box::into_raw(f);
        }
        if let Some(f) = fly() {
            f.paint();
            SetWindowPos(f.hwnd, HWND_TOPMOST, f.pos.0, f.pos.1, f.w, f.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            ShowWindow(f.hwnd, SW_SHOWNOACTIVATE);
            SetTimer(f.hwnd, T_TICK, 33, None);
        }
    }
    crate::sounds::play(crate::looks::SoundEvent::Incident);
    true
}

/// Where a confirmation goes so it does not cover the tray popup it was asked from: just above the
/// popup (12 px gap), else beside it.
fn clear_of_popup(a: &App, pos: (i32, i32), w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let mut p: RECT = std::mem::zeroed();
        if a.popup.is_null() || IsWindowVisible(a.popup) == 0 || GetWindowRect(a.popup, &mut p) == 0 {
            return pos;
        }
        let hit = pos.0 < p.right && pos.0 + w > p.left && pos.1 < p.bottom && pos.1 + h > p.top;
        if !hit {
            return pos;
        }
        let mut work: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as _, 0);
        let x = (p.right - w).clamp(work.left, (work.right - w).max(work.left));
        let above = p.top - GAP - h;
        if above >= work.top {
            (x, above)
        } else {
            ((p.left - GAP - w).max(work.left), (p.bottom - h).clamp(work.top, (work.bottom - h).max(work.top)))
        }
    }
}

/// Close it now (look changed, settings turned it off).
pub fn close() {
    if let Some(f) = fly() {
        f.dismiss();
    }
}

fn reduced_motion() -> bool {
    let mut on: BOOL = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut BOOL as _, 0) };
    on == 0
}

impl Fly {
    fn dismiss(&mut self) {
        unsafe {
            KillTimer(self.hwnd, T_TICK);
            ShowWindow(self.hwnd, SW_HIDE);
        }
        self.hold_since = None;
        self.pressed = None;
    }

    fn hold(&self) -> f32 {
        self.hold_since.map_or(0.0, |t| crate::shots::frozen_hold().unwrap_or_else(|| (t.elapsed().as_secs_f32() / HOLD_S).clamp(0.0, 1.0)))
    }

    fn can_end(&self) -> bool {
        self.pid.is_some()
    }

    fn paint(&mut self) {
        let look = crate::look::current();
        let tk = crate::look::tokens_for(look, self.dark);
        if !self.fonts.as_ref().is_some_and(|(l, d, _)| *l == look && *d == self.dpi) {
            self.fonts = Some((look, self.dpi, Fonts::gray(self.scale)));
        }
        let Some((_, _, f)) = self.fonts.as_ref() else { return };
        self.cv.resize(self.w, self.h);
        self.cv.clear(Rgba(0, 0, 0, 0));
        let life = (1.0 - self.used / LIFE_S).clamp(0.0, 1.0);
        let v = FlyView {
            tk: &tk,
            f,
            scale: self.scale,
            w: self.w,
            h: self.h,
            lay: &self.lay,
            d: &self.d,
            t: self.opened.elapsed().as_secs_f32(),
            life,
            hover: self.hover,
            pressed: self.pressed,
            focus: self.focus,
            hold: self.hold(),
            outcome: self.outcome.map(|(o, _)| o),
            can_end: self.can_end(),
            reduced: self.reduced,
            icon: self.icon.as_ref(),
            confirm: self.d.confirm,
        };
        if !crate::looks::paint_flyout(&mut self.cv, look, &v) {
            paint_default(&mut self.cv, &v);
        }
        self.cv.present(self.hwnd, self.pos.0, self.pos.1);
    }

    fn set_hover(&mut self, h: Option<Btn>) {
        if self.hover != h {
            self.hover = h;
            self.paint();
        }
    }

    /// The pointer or a key pressed `b`: Open / Snooze / Close act on release; End starts the hold.
    fn press(&mut self, b: Btn) {
        self.pressed = Some(b);
        if b == Btn::End && self.can_end() && self.outcome.is_none() {
            self.hold_since = Some(Instant::now());
        }
        self.paint();
    }

    fn release(&mut self, b: Option<Btn>) {
        let was = self.pressed.take();
        let held = self.hold();
        self.hold_since = None;
        if was.is_some() && was == b {
            match b {
                Some(Btn::Open) => self.open(),
                Some(Btn::Snooze) => self.snooze(),
                Some(Btn::Close) => {
                    self.dismiss();
                    return;
                }
                // A hold shorter than the full second is cancelled (the tick finishes a full one).
                Some(Btn::End) | None => {
                    let _ = held;
                }
            }
        }
        self.paint();
    }

    fn open(&mut self) {
        if self.d.confirm {
            // Cancel.
            self.dismiss();
            return;
        }
        let key = self.d.key;
        self.dismiss();
        if let Some(a) = crate::app::app() {
            let page = crate::nav::Page::of_panel_key(key).unwrap_or(crate::nav::Page::Overview);
            crate::settings_ui::open(a, page);
        }
    }

    fn snooze(&mut self) {
        if self.d.confirm {
            // Location: show the program in Explorer, the flyout stays for the decision.
            if let Some(p) = self.pid.and_then(crate::popup::image_path) {
                crate::util::shell_open("explorer.exe", Some(&format!("/select,\"{}\"", p)));
            }
            self.pressed = None;
            return;
        }
        SNOOZE_UNTIL.store(crate::insights::unix_ms() + SNOOZE_MS, std::sync::atomic::Ordering::Relaxed);
        crate::sounds::play(crate::looks::SoundEvent::Snooze);
        self.outcome = Some((Outcome::Snoozed, Instant::now()));
        self.dismiss();
    }

    fn end_task(&mut self) {
        let (Some(pid), Some(name)) = (self.pid, self.d.culprit.clone()) else { return };
        let ok = crate::popup::end_task_confirmed(pid, &name);
        crate::sounds::play(if ok { crate::looks::SoundEvent::Confirm } else { crate::looks::SoundEvent::Error });
        self.outcome = Some((if ok { Outcome::Ended } else { Outcome::Refused }, Instant::now()));
        self.pressed = None;
        self.hold_since = None;
        self.paint();
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.2);
        self.last_tick = now;
        // The timer waits while the pointer is over the card, a button is held or keys are in use.
        let over = self.hover.is_some() || self.pressed.is_some() || self.focus.is_some() || cursor_over(self.hwnd);
        if !over {
            self.used += dt;
        }
        if self.hold_since.is_some() && self.hold() >= 1.0 && self.outcome.is_none() {
            self.end_task();
        }
        if let Some((o, t)) = self.outcome {
            if t.elapsed().as_secs_f32() > 1.4 && o != Outcome::Snoozed {
                self.dismiss();
                return;
            }
        }
        if self.used >= LIFE_S {
            self.dismiss();
            return;
        }
        self.paint();
    }

    fn key(&mut self, vk: u16, down: bool) {
        let order = [Btn::Open, Btn::Snooze, Btn::End, Btn::Close];
        let idx = self.focus.and_then(|f| order.iter().position(|b| *b == f));
        match (vk, down) {
            (VK_ESCAPE, true) => self.dismiss(),
            (VK_TAB | VK_RIGHT | VK_DOWN, true) => {
                let back = unsafe { GetKeyState(VK_SHIFT as i32) } < 0 && vk == VK_TAB;
                let n = order.len();
                let next = match idx {
                    None => 0,
                    Some(i) if back => (i + n - 1) % n,
                    Some(i) => (i + 1) % n,
                };
                self.focus = Some(order[next]);
                self.paint();
            }
            (VK_LEFT | VK_UP, true) => {
                let n = order.len();
                self.focus = Some(order[idx.map_or(0, |i| (i + n - 1) % n)]);
                self.paint();
            }
            (VK_RETURN | VK_SPACE, true) => {
                let b = self.focus.unwrap_or(Btn::Open);
                self.focus = Some(b);
                // Holding the key repeats the message: only the first one starts a press.
                if self.pressed != Some(b) {
                    self.press(b);
                }
            }
            (VK_RETURN | VK_SPACE, false) => {
                if let Some(b) = self.focus {
                    self.release(Some(b));
                }
            }
            _ => {}
        }
    }
}

fn cursor_over(hwnd: HWND) -> bool {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        let mut r: RECT = std::mem::zeroed();
        GetCursorPos(&mut p) != 0 && GetWindowRect(hwnd, &mut r) != 0 && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }
}

fn xy(l: LPARAM) -> (i32, i32) {
    ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            0
        }
        // A click on the card focuses it so the keys work; it never takes the focus on its own.
        WM_MOUSEACTIVATE => MA_ACTIVATE as LRESULT,
        WM_MOUSEMOVE => {
            if let Some(f) = fly() {
                let (x, y) = xy(l);
                if !f.tracking {
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    f.tracking = TrackMouseEvent(&mut t) != 0;
                }
                let h = f.lay.hit(x, y);
                f.set_hover(h);
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Some(f) = fly() {
                f.tracking = false;
                f.set_hover(None);
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(f) = fly() {
                SetFocus(hwnd);
                let (x, y) = xy(l);
                SetCapture(hwnd);
                if let Some(b) = f.lay.hit(x, y) {
                    f.focus = None;
                    f.press(b);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(f) = fly() {
                ReleaseCapture();
                let (x, y) = xy(l);
                let b = f.lay.hit(x, y);
                f.release(b);
            }
            0
        }
        WM_KEYDOWN | WM_KEYUP => {
            if let Some(f) = fly() {
                f.key(w as u16, msg == WM_KEYDOWN);
            }
            0
        }
        WM_GETDLGCODE => (DLGC_WANTALLKEYS) as LRESULT,
        WM_TIMER => {
            if w == T_TICK {
                if let Some(f) = fly() {
                    f.tick();
                }
            }
            0
        }
        WM_NCDESTROY => {
            free();
            DefWindowProcW(hwnd, msg, w, l)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

/// 1234567 -> "1,234,567".
fn group3(n: u64) -> String {
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fits_every_size_and_keeps_buttons_apart() {
        for look in Look::ALL {
            let (we, he) = crate::looks::flyout_size(look);
            for dpi in [96u32, 120, 144, 192, 288] {
                let scale = dpi as f32 / 96.0;
                let (w, h) = ((we as f32 * scale).round() as i32, (he as f32 * scale).round() as i32);
                let l = layout(w, h, scale);
                let inside = |r: Rect| r.l >= 0 && r.t >= 0 && r.r <= w && r.b <= h && !r.is_empty();
                for b in BTNS {
                    assert!(inside(l.rect(b)), "{look:?} {dpi}: {b:?} {:?} outside {w}x{h}", l.rect(b));
                    // Targets of at least 24 epx either way (Fitts), 32 for the three actions.
                    assert!(l.rect(b).h() as f32 >= 24.0 * scale - 1.0, "{look:?} {dpi}: {b:?} too short");
                }
                for (a, b) in [(Btn::Open, Btn::Snooze), (Btn::Snooze, Btn::End)] {
                    assert!(l.rect(a).r < l.rect(b).l, "{look:?} {dpi}: {a:?} and {b:?} touch");
                }
                assert!(l.rect(Btn::Open).h() as f32 >= 32.0 * scale - 1.0);
                for r in [l.head, l.spark, l.avatar, l.culprit, l.times, l.timer] {
                    assert!(inside(r), "{look:?} {dpi}: {r:?} outside");
                }
                // Nothing overlaps vertically: head, chart, culprit row, buttons, timer.
                let rows = [l.head, l.spark, l.culprit, l.open, l.timer];
                for p in rows.windows(2) {
                    assert!(p[0].b <= p[1].t, "{look:?} {dpi}: {:?} overlaps {:?}", p[0], p[1]);
                }
                assert!(l.head.r <= l.close.l && l.close.r <= w);
            }
        }
    }

    #[test]
    fn hit_testing_finds_each_button() {
        let l = layout(400, 188, 1.0);
        for b in BTNS {
            let r = l.rect(b);
            assert_eq!(l.hit((r.l + r.r) / 2, (r.t + r.b) / 2), Some(b));
        }
        assert_eq!(l.hit(2, 120), None);
    }

    fn sample() -> Incident {
        Incident {
            key: "incidents",
            kind: "CPU".into(),
            tone: Tone::Warn,
            headline: "CPU held at 97% for 3 min".into(),
            detail: "MsMpEng 38%.".into(),
            culprit: Some("MsMpEng".into()),
            start_ms: 1_700_000_000_000,
            end_ms: Some(1_700_000_180_000),
            series: (0..180).map(|i| (i as f32 / 180.0).min(0.97)).collect(),
            confirm: false,
        }
    }

    #[test]
    fn times_read_plainly() {
        let mut d = sample();
        assert!(times_text(&d).ends_with("3 min"), "{}", times_text(&d));
        d.end_ms = None;
        assert!(times_text(&d).ends_with("going on"));
        d.end_ms = Some(d.start_ms + 40_000);
        assert!(times_text(&d).ends_with("40 s"));
    }

    /// The plain painter is readable in every look and both modes: every text it draws sits on a
    /// token surface (checked as contrast of the inks it uses on the surfaces they are drawn on).
    #[test]
    fn default_painter_inks_are_readable() {
        use crate::look::{contrast, over, MIN_TEXT};
        for look in Look::ALL {
            for dark in [true, false] {
                let tk = crate::look::tokens_for(look, dark);
                let panel = over(tk.panel, tk.bg);
                for tone in [Tone::Warn, Tone::Bad, Tone::Info, Tone::Good] {
                    let t = tone_col(&tk, tone);
                    let ink = tk.legible(t, tk.panel);
                    assert!(contrast(ink, panel) >= MIN_TEXT, "{look:?} {dark}: {tone:?} eyebrow");
                }
                for (n, c) in [("fg", tk.fg), ("dim", tk.dim)] {
                    for (sn, s) in [("panel", panel), ("well", over(tk.well, tk.bg)), ("raised", over(tk.raised, tk.bg)), ("raised2", over(tk.raised2, tk.bg))] {
                        assert!(contrast(c, s) >= MIN_TEXT, "{look:?} {dark}: {n} on {sn}");
                    }
                }
                // Button labels: `on_over` of the fill they sit on, in rest / hover / hold states.
                for fill in [tk.accent_fill, tk.accent_fill.mix(tk.fg, 0.2), tk.panel, tk.raised, tk.raised2, over(tk.crit, tk.panel)] {
                    let ink = tk.on_over(fill, tk.panel);
                    assert!(contrast(ink, over(fill, panel)) >= MIN_TEXT, "{look:?} {dark}: button ink");
                }
            }
        }
    }
}
