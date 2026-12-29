//! Data by app: which programs download and upload the most (layout "upload left, download right").
//!
//! * Top card: the total, a ribbon of shares, the range and the order.
//! * List: one row per app, upload growing left and download growing right from its name, both on
//!   one scale. An app far above the rest gets a cut bar, so the others stay readable.
//! * Day by day: the picked app over the last 30 days, and its figures. A day can be picked too.
//!
//! A child module of `settings_ui`: it lays out into the window's controls (`Kind::DataUse`) and
//! paints with its palette and fonts. The figures come from `crate::appuse` (no admin needed).
//!
//! Cost: rows are worked out only when the data, the range or the order changes. Nothing moves
//! while idle; the bars glide for `GLIDE_S` after a change on the window's frame clock.

use super::{Fonts, Pal};
use crate::appuse::{self, Bytes, Row, Sort, Status, Store};
use crate::fmt;
use crate::render::{measure_text, wrap_lines, Canvas, Rgba};
use crate::settings::Metric;
use crate::usage::{self, Day};
use crate::util::Rect;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const GLIDE_S: f32 = 0.6;
/// Read again after this long while the page is open.
const MAX_AGE: Duration = Duration::from_secs(300);
const STRIP: usize = 30;
const ROW_H: i32 = 40;
/// Two columns (list, day by day) from this width (epx).
const SPLIT: i32 = 1080;
/// The switches sit beside the total from this width (epx).
const HEAD_ONE: i32 = 780;
/// Fewest rows before "Show all".
const ROWS_MIN: i32 = 8;
/// The biggest bar is cut when it is this many times the next one.
const CUT: f64 = 2.5;

const RANGES: [(&str, usize); 3] = [("Today", 1), ("7 days", 7), ("30 days", 30)];
const SORTS: [(&str, Sort); 3] = [("Total", Sort::Total), ("Down", Sort::Down), ("Up", Sort::Up)];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Range(usize),
    Sort(usize),
    /// A row of the list.
    App(usize),
    /// A piece of the ribbon.
    Share(usize),
    Day(Day),
    More,
    Retry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Span {
    Last(usize),
    One(Day),
}

/// A row with its bars as parts of the scale's top (0..1).
#[derive(Clone, Debug, PartialEq)]
struct Bar {
    app: usize,
    b: Bytes,
    down: f32,
    up: f32,
    cut_down: bool,
    cut_up: bool,
}

/// Bars for `rows`: the scale tops at the biggest figure, or a little over the second one when
/// the biggest is far above it (that one is then cut).
fn bars(rows: &[Row]) -> Vec<Bar> {
    let mut v: Vec<u64> = rows.iter().flat_map(|r| [r.b.down, r.b.up]).collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    let (first, second) = (v.first().copied().unwrap_or(0) as f64, v.get(1).copied().unwrap_or(0) as f64);
    let top = if second > 0.0 && first > second * CUT { second * 1.25 } else { first }.max(1.0);
    rows.iter()
        .map(|r| {
            let f = |n: u64| ((n as f64 / top).min(1.0) as f32, n as f64 > top);
            let ((down, cut_down), (up, cut_up)) = (f(r.b.down), f(r.b.up));
            Bar { app: r.app, b: r.b, down, up, cut_down, cut_up }
        })
        .collect()
}

/// Ribbon pieces across `w` px: (app, or None for the rest; width; share). Biggest first, and
/// apps too thin to see go into the rest.
fn shares(rows: &[Row], w: i32, min_w: i32) -> Vec<(Option<usize>, i32)> {
    let mut v: Vec<&Row> = rows.iter().collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.b.total()));
    let all: f64 = v.iter().map(|r| r.b.total() as f64).sum();
    if all <= 0.0 || w <= 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut left = w;
    for r in v.iter().take(12) {
        let pw = (r.b.total() as f64 / all * w as f64).round() as i32;
        if pw < min_w || pw > left {
            break;
        }
        out.push((Some(r.app), pw));
        left -= pw;
    }
    if left >= min_w || out.is_empty() {
        out.push((None, left));
    } else if let Some(l) = out.last_mut() {
        l.1 += left;
    }
    out
}

fn date(d: Day) -> String {
    let (_, m, day) = usage::ymd(d);
    format!("{} {}", day, MONTHS[(m as usize).clamp(1, 12) - 1])
}

fn arrows(b: Bytes) -> String {
    format!("\u{25BC} {}  \u{25B2} {}", fmt::bytes(b.down), fmt::bytes(b.up))
}

/// Download and upload colours: the metrics' own, or the look's accent and ink when it has one accent.
pub(super) fn colours(dark: bool) -> (Rgba, Rgba) {
    let (d, u) = (crate::app::accent(Metric::Down, dark), crate::app::accent(Metric::Up, dark));
    if d == u {
        (d, crate::look::tokens(dark).fg)
    } else {
        (d, u)
    }
}

pub(super) struct DataPage {
    dpi: u32,
    store: Arc<Store>,
    status: Status,
    seen: Option<(u32, Day)>,
    icons: u32,
    span: Span,
    sort: usize,
    /// Picked app (`AppInfo::key`); None = the biggest.
    sel: Option<String>,
    all: bool,
    rows: Vec<Row>,
    bars: Vec<Bar>,
    total: Bytes,
    /// Where the bars glide from: (down, up) per app.
    from: HashMap<usize, (f32, f32)>,
    t0: Option<Instant>,
    /// Day by day of the picked app (oldest first), and its figures.
    days: Vec<(Day, Bytes)>,
    facts: [(&'static str, String, String); 4],
    pub hits: Vec<(Rect, Hit)>,
    hero: Rect,
    seg_y: i32,
    big_y: i32,
    rib: Rect,
    pieces: Vec<(Rect, Option<usize>)>,
    list: Rect,
    row_t: i32,
    shown: usize,
    more: Rect,
    retry: Rect,
    day: Rect,
    strip: Rect,
    fact_r: [Rect; 4],
    note: (i32, Vec<String>),
}

impl DataPage {
    pub fn new() -> DataPage {
        let z = Rect::default();
        DataPage {
            dpi: 96,
            store: Arc::default(),
            status: Status::Idle,
            seen: None,
            icons: 0,
            span: Span::Last(1),
            sort: 0,
            sel: None,
            all: false,
            rows: Vec::new(),
            bars: Vec::new(),
            total: Bytes::default(),
            from: HashMap::new(),
            t0: None,
            days: Vec::new(),
            facts: Default::default(),
            hits: Vec::new(),
            hero: z,
            seg_y: 0,
            big_y: 0,
            rib: z,
            pieces: Vec::new(),
            list: z,
            row_t: 0,
            shown: 0,
            more: z,
            retry: z,
            day: z,
            strip: z,
            fact_r: [z; 4],
            note: (0, Vec::new()),
        }
    }

    fn sc(&self, v: i32) -> i32 {
        (v * self.dpi as i32 + 48) / 96
    }

    /// The page was opened: the bars grow in again.
    pub fn opened(&mut self) {
        self.from.clear();
        self.t0 = Some(Instant::now());
        self.refresh();
    }

    /// Take in what is known and ask for newer figures when due. True when anything shown changed.
    pub fn refresh(&mut self) -> bool {
        appuse::refresh(MAX_AGE);
        let icons = crate::appicons::version();
        let mut changed = std::mem::replace(&mut self.icons, icons) != icons;
        let (store, status, version) = appuse::get();
        let now = (version, usage::today());
        if self.seen != Some(now) {
            self.seen = Some(now);
            self.store = store;
            self.status = status;
            self.rebuild();
            changed = true;
        }
        changed
    }

    fn rebuild(&mut self) {
        let today = self.today();
        let sort = SORTS[self.sort].1;
        let rows = match self.span {
            Span::Last(n) => self.store.top(today, n, sort),
            Span::One(d) => self.store.top(d, 1, sort),
        };
        let bars = bars(&rows);
        if bars != self.bars {
            self.from = self.bars.iter().map(|b| (b.app, self.at(b))).collect();
            self.t0 = Some(Instant::now());
        }
        self.total = appuse::sum(&rows);
        self.rows = rows;
        self.bars = bars;
        self.pick();
        crate::appicons::want(self.rows.iter().take(80).map(|r| self.store.apps[r.app].path.as_str()));
    }

    fn today(&self) -> Day {
        self.seen.map_or_else(usage::today, |s| s.1)
    }

    /// The picked app: the user's, or the biggest one in the list.
    fn picked(&self) -> Option<usize> {
        self.sel
            .as_ref()
            .and_then(|k| self.store.apps.iter().position(|a| a.key == *k))
            .or(self.rows.first().map(|r| r.app))
    }

    /// Day by day and figures of the picked app.
    fn pick(&mut self) {
        let app = self.picked();
        self.days = self.store.series(self.today(), STRIP, app).into_iter().map(|(d, _, one)| (d, one)).collect();
        let over = |n: usize| self.days.iter().rev().take(n).fold(Bytes::default(), |a, x| Bytes { down: a.down + x.1.down, up: a.up + x.1.up });
        let one = |k, b: Bytes| (k, fmt::bytes(b.total()), arrows(b));
        let top = self.days.iter().max_by_key(|x| x.1.total()).copied().unwrap_or_default();
        self.facts = [
            one("Today", over(1)),
            one("7 days", over(7)),
            one("30 days", over(30)),
            ("Busiest day", if top.1.total() > 0 { fmt::bytes(top.1.total()) } else { "\u{2013}".into() }, if top.1.total() > 0 { date(top.0) } else { String::new() }),
        ];
    }

    /// A click or key on hit `i`. True when the layout changed.
    pub fn act(&mut self, i: usize) -> bool {
        let Some(&(_, h)) = self.hits.get(i) else { return false };
        match h {
            Hit::Range(k) => self.span = Span::Last(RANGES[k].1),
            Hit::Sort(k) => self.sort = k,
            Hit::Day(d) => self.span = if self.span == Span::One(d) { Span::Last(STRIP) } else { Span::One(d) },
            Hit::App(a) | Hit::Share(a) => {
                self.sel = self.store.apps.get(a).map(|x| x.key.clone());
                self.pick();
                return true;
            }
            Hit::More => {
                self.all = !self.all;
                return true;
            }
            Hit::Retry => {
                appuse::refresh(Duration::ZERO);
                self.refresh();
                return true;
            }
        }
        self.rebuild();
        true
    }

    pub fn animating(&self, motion: bool) -> bool {
        motion && self.t0.is_some_and(|t| t.elapsed().as_secs_f32() < GLIDE_S)
    }

    /// Where a bar is now: (down, up).
    fn at(&self, b: &Bar) -> (f32, f32) {
        let k = self.t0.map_or(1.0, |t| super::ease(t.elapsed().as_secs_f32() / GLIDE_S));
        let (d, u) = self.from.get(&b.app).copied().unwrap_or((0.0, 0.0));
        (d + (b.down - d) * k, u + (b.up - u) * k)
    }

    /// A stable id for hit `i` (so the focus survives a relayout).
    pub fn key(&self, i: usize) -> i32 {
        match self.hits.get(i).map(|h| h.1) {
            Some(Hit::Range(k)) => k as i32,
            Some(Hit::Sort(k)) => 4 + k as i32,
            Some(Hit::More) => 8,
            Some(Hit::Retry) => 9,
            Some(Hit::Day(d)) => 10 + self.days.iter().position(|x| x.0 == d).unwrap_or(0) as i32,
            Some(Hit::App(a)) => 1000 + a as i32 * 2,
            Some(Hit::Share(a)) => 1001 + a as i32 * 2,
            None => 0,
        }
    }

    /// In the Tab order: the days and the ribbon repeat what the switches and rows offer.
    pub fn tab_stop(&self, i: usize) -> bool {
        !matches!(self.hits.get(i), Some((_, Hit::Day(_) | Hit::Share(_))))
    }

    pub fn ring_rad(&self) -> f32 {
        self.sc(5) as f32
    }

    fn seg_w(&self, f: &Fonts, labels: impl Iterator<Item = &'static str>) -> Vec<i32> {
        labels.map(|t| measure_text(f.small, t).0 + self.sc(22)).collect()
    }

    // ------------------------------------------------------------------ layout

    /// Lay the page out from content y `y` between `l` and `r` in a view `view_h` px tall;
    /// returns the bottom.
    pub fn layout(&mut self, f: &Fonts, dpi: u32, l: i32, r: i32, y: i32, view_h: i32) -> i32 {
        self.dpi = dpi;
        self.hits.clear();
        self.pieces.clear();
        let z = Rect::default();
        (self.more, self.retry, self.strip, self.day, self.fact_r) = (z, z, z, z, [z; 4]);
        let (gap, pad, w) = (self.sc(8), self.sc(16), r - l);
        let (nh, bh, sh, th) = (measure_text(f.num, "0").1, measure_text(f.semi, "Ag").1, measure_text(f.small, "Ag").1, measure_text(f.tiny, "Ag").1);

        // Top card: switches, total, ribbon.
        let seg_h = self.sc(30);
        let one_line = w >= self.sc(HEAD_ONE);
        let (rw, sw) = (self.seg_w(f, RANGES.iter().map(|x| x.0)), self.seg_w(f, SORTS.iter().map(|x| x.0)));
        let segs = rw.iter().sum::<i32>() + sw.iter().sum::<i32>() + self.sc(12);
        self.seg_y = y + pad;
        let mut x = if one_line { r - pad - segs } else { l + pad };
        for (k, w) in rw.iter().enumerate() {
            self.hits.push((Rect { l: x, t: self.seg_y, r: x + w, b: self.seg_y + seg_h }, Hit::Range(k)));
            x += w;
        }
        x += self.sc(12);
        for (k, w) in sw.iter().enumerate() {
            self.hits.push((Rect { l: x, t: self.seg_y, r: x + w, b: self.seg_y + seg_h }, Hit::Sort(k)));
            x += w;
        }
        self.big_y = if one_line { y + pad - self.sc(4) } else { self.seg_y + seg_h + self.sc(10) };
        let rib_t = self.big_y + nh + sh + self.sc(15);
        self.rib = Rect { l: l + pad, t: rib_t, r: r - pad, b: rib_t + self.sc(36) };
        self.hero = Rect { l, t: y, r, b: self.rib.b + pad };
        let mut px = self.rib.l;
        let g = self.sc(2).max(1);
        for (app, pw) in shares(&self.rows, self.rib.w(), self.sc(6)) {
            let rc = Rect { l: px, t: self.rib.t, r: (px + pw - g).max(px + 1), b: self.rib.b };
            self.pieces.push((rc, app));
            if let Some(a) = app {
                self.hits.push((rc, Hit::Share(a)));
            }
            px += pw;
        }

        // The list, and the picked app beside it (wide) or under it.
        let split = w >= self.sc(SPLIT) && !self.rows.is_empty();
        let top = self.hero.b + gap;
        let list_r = if split { l + (w - gap) * 62 / 100 } else { r };
        let row_h = self.sc(ROW_H);
        let fact_h = self.sc(8) * 2 + th + bh + sh + self.sc(3);
        let day_head = pad + bh + self.sc(12);
        let day_foot = self.sc(6) + sh + self.sc(12);
        let day_h = day_head + self.sc(110) + day_foot + fact_h + pad;
        let head_h = self.sc(12) + sh + self.sc(8);
        self.row_t = top + head_h;
        let list_b;
        if self.rows.is_empty() {
            self.shown = 0;
            list_b = top + self.sc(180);
            if self.status == Status::Failed {
                let bw = measure_text(f.body, "Try again").0 + self.sc(32);
                let cx = (l + list_r) / 2;
                let t = top + self.sc(108);
                self.retry = Rect { l: cx - bw / 2, t, r: cx - bw / 2 + bw, b: t + self.sc(32) };
                self.hits.push((self.retry, Hit::Retry));
            }
        } else {
            let n = self.rows.len() as i32;
            let more_h = self.sc(40);
            let used = (self.row_t - y) + more_h + self.sc(48) + if split { 0 } else { gap + day_h };
            let fit = ((view_h - used) / row_h).max(ROWS_MIN);
            // A "Show all" for one or two rows would take the room they need.
            let over = n > fit + 1;
            let shown = if self.all || !over { n } else { fit };
            self.shown = shown as usize;
            for k in 0..shown {
                let t = self.row_t + k * row_h;
                self.hits.push((Rect { l: l + self.sc(8), t, r: list_r - self.sc(8), b: t + row_h }, Hit::App(self.rows[k as usize].app)));
            }
            let b = self.row_t + shown * row_h;
            if over {
                self.more = Rect { l: l + self.sc(8), t: b, r: list_r - self.sc(8), b: b + more_h - self.sc(6) };
                self.hits.push((self.more, Hit::More));
                list_b = b + more_h;
            } else {
                list_b = b + self.sc(10);
            }
        }
        self.list = Rect { l, t: top, r: list_r, b: list_b };
        let mut bottom = list_b;

        if !self.rows.is_empty() {
            let (dl, dt, db) = if split {
                // As tall as the list, but never taller than the window shows.
                (list_r + gap, top, list_b.min(top + (view_h - (top - y) - self.sc(48)).max(day_h + fact_h + gap)))
            } else {
                (l, list_b + gap, list_b + gap + day_h)
            };
            self.day = Rect { l: dl, t: dt, r, b: db };
            let (il, ir) = (dl + pad, r - pad);
            let cols = if split { 2 } else { 4 };
            let rows = 4 / cols;
            let fw = (ir - il - gap * (cols - 1)) / cols;
            let ft = db - pad - rows * fact_h - (rows - 1) * gap;
            for k in 0..4i32 {
                let (c, q) = (k % cols, k / cols);
                let (x, t) = (il + c * (fw + gap), ft + q * (fact_h + gap));
                self.fact_r[k as usize] = Rect { l: x, t, r: x + fw, b: t + fact_h };
            }
            self.strip = Rect { l: il, t: dt + day_head, r: ir, b: ft - day_foot };
            for i in 0..self.days.len() {
                self.hits.push((self.day_col(i), Hit::Day(self.days[i].0)));
            }
            bottom = bottom.max(db);
        }
        let note = "From Windows' own records, up to 60 days back. Traffic inside your home network can count too.";
        let lines = wrap_lines(f.small, note, w - self.sc(4), 3);
        self.note = (bottom + self.sc(12), lines);
        self.note.0 + self.note.1.len() as i32 * sh
    }

    /// Column of day `i`, the gap beside it included.
    fn day_col(&self, i: usize) -> Rect {
        let n = self.days.len().max(1) as f32;
        let x = |k: usize| self.strip.l + (self.strip.w() as f32 * k as f32 / n).round() as i32;
        Rect { l: x(i), t: self.strip.t, r: x(i + 1), b: self.strip.b }
    }

    // ------------------------------------------------------------------ paint

    fn span_words(&self) -> String {
        match self.span {
            Span::Last(1) => "Today".into(),
            Span::Last(n) => format!("Last {n} days"),
            Span::One(d) => date(d),
        }
    }

    fn sentence(&self) -> String {
        let mut s = self.span_words();
        if let Some(r) = self.rows.iter().max_by_key(|r| r.b.total()) {
            let pct = r.b.total() as f64 / self.total.total().max(1) as f64 * 100.0;
            s += &format!(". {} is {:.0}% of it.", self.store.apps[r.app].name, pct);
        } else {
            s.push('.');
        }
        match self.status {
            Status::Reading if self.store.days.len() < STRIP => s += " Older days are being read.",
            Status::Failed if !self.rows.is_empty() => s += " The last update failed.",
            _ => {}
        }
        s
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, cv: &mut Canvas, f: &Fonts, p: &Pal, dark: bool, dy: i32, vt: i32, vb: i32, hot: Option<usize>, down: Option<usize>, motion: bool) {
        let tk = crate::look::tokens(dark);
        let rad = self.sc(tk.r_card) as f32;
        // At least 1: `fill_round` with no radius at all covers only half.
        let rctl = (self.sc(tk.r_ctl.min(99)) as f32).max(1.0);
        let (dc, uc) = colours(dark);
        let (di, ui) = (tk.legible(dc, tk.panel), tk.legible(uc, tk.panel));
        let sh = |r: Rect| Rect { t: r.t + dy, b: r.b + dy, ..r };
        let vis = |r: Rect| !r.is_empty() && r.b + dy >= vt && r.t + dy <= vb;
        let hot = hot.and_then(|i| self.hits.get(i)).map(|h| h.1);
        let down = down.and_then(|i| self.hits.get(i)).map(|h| h.1);
        let pad = self.sc(16);
        let (nh, bh, smh) = (measure_text(f.num, "0").1, measure_text(f.semi, "Ag").1, measure_text(f.small, "Ag").1);
        let picked = self.picked();
        let card = |cv: &mut Canvas, r: Rect| {
            cv.fill_round(r, rad, p.card);
            cv.stroke_round(r, rad, p.card_border);
            if tk.look.is_new() {
                let ctx = crate::looks::DecorCtx { zone: crate::looks::Zone::Card, rect: r, tk: &tk, scale: self.dpi as f32 / 96.0, t: 0.0, reduced: true };
                crate::looks::decor(cv, tk.look, &ctx);
            }
        };

        if vis(self.hero) {
            card(cv, sh(self.hero));
            // Switches: one track per group, the picked one filled.
            let group = |a: fn(&Hit) -> bool| {
                let mut it = self.hits.iter().filter(|h| a(&h.1)).map(|h| h.0);
                it.next().map(|first| it.fold(first, |g, r| Rect { r: r.r, ..g }))
            };
            for g in [group(|h| matches!(h, Hit::Range(_))), group(|h| matches!(h, Hit::Sort(_)))].into_iter().flatten() {
                cv.fill_round(sh(g), rctl, p.ctl);
                cv.stroke_round(sh(g), rctl, p.ctl_border);
            }
            for (r, h) in &self.hits {
                let (label, on) = match h {
                    Hit::Range(k) => (RANGES[*k].0, self.span == Span::Last(RANGES[*k].1)),
                    Hit::Sort(k) => (SORTS[*k].0, self.sort == *k),
                    _ => continue,
                };
                let r = sh(*r);
                let (hv, pr) = (hot == Some(*h), down == Some(*h));
                let ink = if on {
                    let fill = if pr { p.accent_press } else if hv { p.accent_hover } else { p.accent };
                    cv.fill_round(r, rctl, fill);
                    p.on(fill)
                } else {
                    if hv {
                        cv.fill_round(r, rctl, p.ctl_hover);
                    }
                    p.fg
                };
                cv.text_center(f.small, label, (r.l + r.r) / 2, (r.t + r.b - smh) / 2, ink);
            }
            // Total, both ways, one sentence.
            let one_line = self.hero.w() >= self.sc(HEAD_ONE);
            let right = if one_line { self.hits.first().map_or(self.hero.r, |h| h.0.l) - self.sc(16) } else { self.hero.r - pad };
            let (x, y) = (self.hero.l + pad, self.big_y + dy);
            let mut nx = x + cv.numeral(f.num, &fmt::bytes(self.total.total()), x, y, p.fg) + self.sc(16);
            let by = y + nh - bh - self.sc(5);
            for (t, c) in [(format!("\u{25BC} {}", fmt::bytes(self.total.down)), di), (format!("\u{25B2} {}", fmt::bytes(self.total.up)), ui)] {
                if nx + cv.measure(f.semi, &t).0 <= right {
                    nx += cv.text(f.semi, &t, nx, by, c) + self.sc(14);
                }
            }
            let s = cv.ellipsize(f.small, &self.sentence(), self.hero.r - pad - x);
            cv.text(f.small, &s, x, y + nh + self.sc(5), p.dim);
            // Ribbon.
            let rr = (rctl * 0.8).min(self.sc(6) as f32).max(1.0);
            if self.pieces.is_empty() {
                cv.fill_round(sh(self.rib), rr, tk.track);
            }
            for (i, (rc, app)) in self.pieces.iter().enumerate() {
                let r = sh(*rc);
                let on = app.is_some() && *app == picked;
                let hv = app.is_some_and(|a| hot == Some(Hit::Share(a)));
                let fill = if on {
                    p.accent
                } else {
                    let k = (0.34 - 0.03 * i as f32).max(0.10) + if hv { 0.08 } else { 0.0 };
                    crate::look::over(p.card, p.bg).mix(p.fg, k)
                };
                cv.fill_round(r, rr.min(r.w() as f32 / 2.0), fill);
                let name = app.map_or("Others", |a| self.store.apps[a].name.as_str());
                let room = r.w() - self.sc(16);
                if room >= self.sc(36) {
                    let s = cv.ellipsize(f.small, name, room);
                    cv.text(f.small, &s, r.l + self.sc(8), (r.t + r.b - smh) / 2, p.on(fill));
                }
            }
        }

        if vis(self.list) {
            card(cv, sh(self.list));
            if self.rows.is_empty() {
                self.draw_empty(cv, f, p, sh(self.list), dy, hot == Some(Hit::Retry), down == Some(Hit::Retry));
            } else {
                self.draw_rows(cv, f, p, &tk, dy, vt, vb, hot, down, picked, motion, (dc, uc), (di, ui));
            }
        }

        if vis(self.day) {
            let r = sh(self.day);
            card(cv, r);
            let name = picked.map_or("", |a| self.store.apps[a].name.as_str());
            // The day under the pointer, else the picked one.
            let look_at = match (hot, self.span) {
                (Some(Hit::Day(d)), _) | (_, Span::One(d)) => Some(d),
                _ => None,
            };
            let info = look_at
                .and_then(|d| self.days.iter().find(|x| x.0 == d))
                .map_or_else(|| "Day by day".to_string(), |(d, b)| format!("{}  {}", if *d == self.today() { "Today".into() } else { date(*d) }, arrows(*b)));
            let iw = cv.measure(f.small, &info).0;
            let nm = cv.ellipsize(f.semi, name, r.w() - 2 * pad - iw - self.sc(12));
            cv.text(f.semi, &nm, r.l + pad, r.t + pad, p.fg);
            cv.text(f.small, &info, r.r - pad - iw, r.t + pad + (bh - smh), if look_at.is_some() { p.fg } else { p.dim });
            let top = self.days.iter().map(|x| x.1.total()).max().unwrap_or(0).max(1) as f32;
            let first = match self.span {
                Span::Last(n) => self.days.len().saturating_sub(n),
                Span::One(_) => 0,
            };
            let g = self.sc(3).max(1);
            let s = sh(self.strip);
            for (i, (d, b)) in self.days.iter().enumerate() {
                let c = sh(self.day_col(i));
                let c = Rect { r: (c.r - g).max(c.l + 1), ..c };
                let lit = match self.span {
                    Span::Last(_) => i >= first,
                    Span::One(x) => x == *d,
                };
                let ground = crate::look::over(p.card, p.bg);
                let shade = |c: Rgba| if lit || hot == Some(Hit::Day(*d)) { c } else { ground.mix(c, 0.38) };
                let h = |n: u64| (n as f32 / top * s.h() as f32).round() as i32;
                let total = h(b.total()).max(if b.total() > 0 { self.sc(2) } else { 0 });
                if total == 0 {
                    cv.fill_rect(Rect { t: s.b - self.sc(1).max(1), ..c }, tk.track);
                    continue;
                }
                let up = h(b.up).min(total);
                // Upload on top of download, the top corners rounded.
                let br = (self.sc(3) as f32).min(c.w() as f32 / 2.0);
                let cap = if up > 0 { shade(uc) } else { shade(dc) };
                let ch = total.min(self.sc(6));
                cv.fill_round(Rect { t: s.b - total, b: s.b - total + ch, ..c }, br, cap);
                if total > up {
                    cv.fill_rect(Rect { t: s.b - total + if up > 0 { up } else { ch / 2 }, ..c }, shade(dc));
                }
                if up > ch / 2 {
                    cv.fill_rect(Rect { t: s.b - total + ch / 2, b: s.b - total + up, ..c }, cap);
                }
            }
            if let Some((d, _)) = self.days.first() {
                let fy = s.b + self.sc(6);
                cv.text(f.small, &date(*d), s.l, fy, p.dim);
                cv.text_right(f.small, "Today", s.r, fy, p.dim);
            }
            for (rc, (k, v, sub)) in self.fact_r.iter().zip(&self.facts) {
                let rc = sh(*rc);
                cv.fill_round(rc, (rad * 0.5).max(1.0), tk.raised);
                let (ix, iw) = (rc.l + self.sc(10), rc.w() - self.sc(20));
                let mut y = rc.t + self.sc(8);
                let k = crate::look::label(k);
                cv.text(f.tiny, &k, ix, y, p.dim);
                y += measure_text(f.tiny, "Ag").1;
                let v = cv.ellipsize(f.semi, v, iw);
                cv.text(f.semi, &v, ix, y, p.fg);
                let (sf, sub) = cv.fit_text(&[f.small, f.tiny], sub, iw);
                cv.text(sf, &sub, ix, y + bh + self.sc(3), p.dim);
            }
        }
        for (k, line) in self.note.1.iter().enumerate() {
            cv.text(f.small, line, self.hero.l + self.sc(2), self.note.0 + dy + k as i32 * smh, p.dim);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_empty(&self, cv: &mut Canvas, f: &Fonts, p: &Pal, r: Rect, dy: i32, hv: bool, pr: bool) {
        let first = self.store.read_at == 0 && self.store.days.is_empty();
        let (a, b) = match self.status {
            Status::Failed => ("Windows did not answer", "It keeps these records itself, so nothing is lost."),
            _ if first => ("Reading Windows' records", "The first read can take a minute. Today comes in first."),
            Status::Reading => ("Reading Windows' records", ""),
            _ => ("Nothing here yet", "No app used the network in this time."),
        };
        let cx = (r.l + r.r) / 2;
        let y = r.t + self.sc(52);
        cv.text_center(f.semi, a, cx, y, p.fg);
        let b = cv.ellipsize(f.small, b, r.w() - self.sc(32));
        cv.text_center(f.small, &b, cx, y + measure_text(f.semi, "Ag").1 + self.sc(4), p.dim);
        if !self.retry.is_empty() {
            let b = Rect { t: self.retry.t + dy, b: self.retry.b + dy, ..self.retry };
            let fill = if pr { p.accent_press } else if hv { p.accent_hover } else { p.accent };
            cv.fill_round(b, (self.sc(crate::look::tokens(p.dark).r_ctl.min(99)) as f32).max(1.0), fill);
            let h = cv.measure(f.body, "Try again").1;
            cv.text_center(f.body, "Try again", (b.l + b.r) / 2, (b.t + b.b - h) / 2, p.on(fill));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rows(
        &self, cv: &mut Canvas, f: &Fonts, p: &Pal, tk: &crate::look::Tokens, dy: i32, vt: i32, vb: i32, hot: Option<Hit>, down: Option<Hit>, picked: Option<usize>, motion: bool,
        (dc, uc): (Rgba, Rgba), (di, ui): (Rgba, Rgba),
    ) {
        let smh = measure_text(f.small, "Ag").1;
        let row_h = self.sc(ROW_H);
        let (gl, gr) = (self.list.l + self.sc(14), self.list.r - self.sc(14));
        let w = gr - gl;
        // Upload | icon and name | download.
        let name_w = (w * 24 / 100).clamp(self.sc(150), self.sc(230));
        let side = w - name_w - self.sc(24);
        let nl = gl + side * 38 / 100 + self.sc(12);
        let nr = nl + name_w;
        let val = self.bars[..self.shown].iter().flat_map(|b| [b.b.down, b.b.up]).map(|n| cv.measure(f.small, &fmt::bytes(n)).0).max().unwrap_or(0) + self.sc(8);
        let (lmax, rmax) = ((nl - self.sc(12) - gl - val).max(1), (gr - nr - self.sc(12) - val).max(1));
        // One scale both ways, so a wing is as long as its bytes.
        let most = |g: fn(&Bar) -> f32| self.bars.iter().map(g).fold(0.0f32, f32::max).max(1e-6);
        let unit = (lmax as f32 / most(|b| b.up)).min(rmax as f32 / most(|b| b.down));
        let hy = self.list.t + self.sc(12) + dy;
        cv.text_right(f.small, "\u{25B2} Upload", nl - self.sc(12), hy, ui);
        cv.text(f.small, "\u{25BC} Download", nr + self.sc(12), hy, di);
        let (bar_h, ic) = (self.sc(14), self.sc(24));
        for (k, b) in self.bars[..self.shown].iter().enumerate() {
            let t = self.row_t + k as i32 * row_h + dy;
            if t + row_h < vt || t > vb {
                continue;
            }
            let row = Rect { l: self.list.l + self.sc(8), t: t + 1, r: self.list.r - self.sc(8), b: t + row_h - 1 };
            let rr = self.sc(tk.r_ctl.clamp(2, 6)) as f32;
            let on = picked == Some(b.app);
            if on || hot == Some(Hit::App(b.app)) {
                cv.fill_round(row, rr, if down == Some(Hit::App(b.app)) { p.ctl_press } else { tk.raised });
            }
            if on {
                cv.stroke_round(row, rr, tk.accent);
            }
            let mid = t + row_h / 2;
            let app = &self.store.apps[b.app];
            let ir = Rect { l: nl, t: mid - ic / 2, r: nl + ic, b: mid - ic / 2 + ic };
            crate::appicons::draw(cv, ir, &app.path, &app.name, f.semi, rr, tk.raised2, p.fg);
            let nx = ir.r + self.sc(9);
            let (nf, name) = cv.fit_text(&[f.body, f.small], &app.name, nr - nx);
            let h = cv.measure(nf, &name).1;
            cv.text(nf, &name, nx, mid - h / 2, p.fg);
            let (fd, fu) = if motion { self.at(b) } else { (b.down, b.up) };
            let ty = mid - smh / 2;
            for (frac, n, cut, col, left) in [(fu, b.b.up, b.cut_up, uc, true), (fd, b.b.down, b.cut_down, dc, false)] {
                let len = (frac * unit).round() as i32;
                let len = if n > 0 { len.max(self.sc(2)) } else { 0 };
                let x0 = if left { nl - self.sc(12) - len } else { nr + self.sc(12) };
                self.bar(cv, Rect { l: x0, t: mid - bar_h / 2, r: x0 + len, b: mid - bar_h / 2 + bar_h }, col, cut, left, p.dim);
                let s = fmt::bytes(n);
                let c = if n > 0 { p.fg } else { p.dim };
                if left {
                    cv.text_right(f.small, &s, x0 - self.sc(8), ty, c);
                } else {
                    cv.text(f.small, &s, x0 + len + self.sc(8), ty, c);
                }
            }
        }
        if !self.more.is_empty() {
            let r = Rect { t: self.more.t + dy, b: self.more.b + dy, ..self.more };
            if hot == Some(Hit::More) {
                cv.fill_round(r, self.sc(tk.r_ctl.clamp(2, 6)) as f32, tk.raised);
            }
            let s = if self.all { "Show fewer".to_string() } else { format!("Show all {}", self.rows.len()) };
            cv.text_center(f.small, &s, (r.l + r.r) / 2, (r.t + r.b - smh) / 2, p.accent_ink);
        }
    }

    /// A full bar in `r`; a cut one has a break near its far end.
    fn bar(&self, cv: &mut Canvas, r: Rect, c: Rgba, cut: bool, left: bool, mark: Rgba) {
        let clear = c.with_a(0);
        let soft = crate::look::tokens(true).bars.base() == crate::look::Bars::Pill;
        let piece = |cv: &mut Canvas, r: Rect| {
            if r.w() < r.h() * 2 {
                let half = r.w().min(r.h()) as f32 / 2.0;
                cv.fill_round(r, if soft { half } else { half.min(self.sc(2) as f32) }, c);
            } else {
                cv.meter(r, 1.0, c, clear);
            }
        };
        let gap = self.sc(14);
        if !cut || r.w() < gap * 4 {
            if r.w() > 0 {
                piece(cv, r);
            }
            return;
        }
        let far = r.w() / 6;
        let g = if left { Rect { l: r.l + far, r: r.l + far + gap, ..r } } else { Rect { l: r.r - far - gap, r: r.r - far, ..r } };
        piece(cv, Rect { r: g.l, ..r });
        piece(cv, Rect { l: g.r, ..r });
        let (cx, o) = ((g.l + g.r) as f32 / 2.0, self.sc(2) as f32);
        for d in [-1.5 * o, 1.5 * o] {
            cv.stroke_poly(&[(cx + d - o, r.b as f32), (cx + d + o, r.t as f32)], self.sc(2).max(1) as f32 * 0.8, |_, _| mark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(app: usize, down: u64, up: u64) -> Row {
        Row { app, b: Bytes { down, up } }
    }

    #[test]
    fn a_giant_is_cut_and_the_rest_stay_readable() {
        let v = bars(&[row(0, 1_678_000, 21_774), row(1, 222_000, 18_000), row(2, 75_000, 700)]);
        assert!(v[0].cut_down && !v[0].cut_up && v[0].down == 1.0);
        assert!(!v[1].cut_down && (v[1].down - 0.8).abs() < 0.01, "second fills most of the scale: {}", v[1].down);
        assert!(v[2].down > 0.2);
    }

    #[test]
    fn close_apps_are_not_cut() {
        let v = bars(&[row(0, 200, 10), row(1, 100, 5)]);
        assert_eq!((v[0].down, v[1].down, v[0].cut_down), (1.0, 0.5, false));
        let one = bars(&[row(0, 500, 0)]);
        assert_eq!((one[0].down, one[0].up, one[0].cut_down), (1.0, 0.0, false));
        assert!(bars(&[]).is_empty());
    }

    #[test]
    fn shares_fill_the_ribbon() {
        let rows = [row(0, 600, 0), row(1, 0, 300), row(2, 99, 0), row(3, 1, 0)];
        let v = shares(&rows, 1000, 6);
        assert_eq!(v.iter().map(|x| x.1).sum::<i32>(), 1000);
        assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [Some(0), Some(1), Some(2)]);
        assert!(shares(&[], 1000, 6).is_empty());
        // Many small ones: they join as the rest.
        let many: Vec<Row> = (0..300).map(|i| row(i, if i == 0 { 1000 } else { 1 }, 0)).collect();
        let v = shares(&many, 1000, 6);
        assert_eq!((v.len(), v[1].0, v.iter().map(|x| x.1).sum::<i32>()), (2, None, 1000));
    }

    /// Everything stays inside the page and rows never overlap, at every width and scale, in every look.
    #[test]
    fn fits_every_width() {
        assert!(crate::fonts::ready(), "bundled fonts did not load");
        for dpi in [96u32, 144, 192] {
            for look in crate::look::Look::ALL {
                let f = Fonts::for_look(dpi, look);
                let mut d = DataPage::new();
                d.dpi = dpi;
                d.store = Arc::new(appuse::demo());
                d.seen = Some((1, usage::today()));
                d.rebuild();
                assert!(d.rows.len() > 5);
                for w in [624, 780, 1079, 1080, 1600, 3400] {
                    for vh in [440, 900, 1800] {
                        let s = |v: i32| (v * dpi as i32 + 48) / 96;
                        let (l, r) = (s(24), s(24 + w));
                        let bottom = d.layout(&f, dpi, l, r, 0, s(vh));
                        let ctx = format!("{look:?} {dpi} dpi {w}x{vh}");
                        for (rc, h) in &d.hits {
                            assert!(rc.l >= l && rc.r <= r && rc.t >= 0 && rc.b <= bottom && !rc.is_empty(), "{ctx}: {h:?} {rc:?}");
                        }
                        for (i, (a, ha)) in d.hits.iter().enumerate() {
                            for (b, hb) in &d.hits[i + 1..] {
                                assert!(a.r <= b.l || b.r <= a.l || a.b <= b.t || b.b <= a.t, "{ctx}: {ha:?} over {hb:?}");
                            }
                        }
                        assert!(d.strip.h() >= s(60), "{ctx}: day chart is {} px", d.strip.h());
                        let mut keys: Vec<i32> = (0..d.hits.len()).map(|i| d.key(i)).collect();
                        keys.sort_unstable();
                        keys.dedup();
                        assert_eq!(keys.len(), d.hits.len(), "{ctx}: ids");
                    }
                }
                f.free();
            }
        }
    }
}
