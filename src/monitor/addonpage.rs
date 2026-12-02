//! Add-ons page (Monitor > Add-ons): a shelf of tiles, one per add-on, each with its own
//! on / off switch, one big number and a small live picture. Click a tile and it opens
//! across the page into a card per device (the Drives / Displays card style). Off add-ons
//! stay on the shelf as dim slots so they can be switched on right there.
//!
//! The readers live in `sensors::deep::addons`; this file only lays out and draws.

use super::*;
use crate::insights::Tone;
use crate::sensors::deep::addons::{self, Addon, Addons, Use, ALL};
use crate::sensors::deep::speed::{UsbDev, UsbKind};

/// Narrowest shelf tile and its height, unscaled.
const TILE_MIN_W: i32 = 290;
pub(super) const TILE_H: i32 = 132;
/// Narrowest device card inside an open tile and its height, unscaled.
const CARD_MIN_W: i32 = 330;
pub(super) const CARD_H: i32 = 164;
/// Rows of the "Recent apps" list (mic and camera).
const RECENT_ROWS: usize = 6;
/// History kept of the hottest zone (seconds; one sample per Monitor tick).
pub(super) const ZONE_KEY: &str = "zone_hot";

/// Laid-out pieces of the Add-ons page.
#[derive(Clone, Default)]
pub(super) struct AddonLayout {
    /// Every tile: the add-on and its rect (an open tile spans the page and holds its cards).
    pub tiles: Vec<(Addon, Rect)>,
    /// Device cards of the open tile: (index into `units`, rect).
    pub cards: Vec<(usize, Rect)>,
    /// Mic and camera: the recent apps list inside the open tile.
    pub recent: Option<Rect>,
}

/// One device card's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Unit {
    pub name: String,
    pub big: String,
    pub unit: String,
    pub sub: String,
    pub warn: bool,
    /// Gauge 0..1.
    pub frac: f32,
    pub facts: Vec<(&'static str, String)>,
}

/// A tile's headline: one big number and a line under it; `line` / `fix` feed the verdict.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Head {
    pub big: String,
    pub unit: String,
    pub sub: String,
    pub warn: bool,
    pub line: String,
    pub fix: String,
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// "4 min", "2 h", "3 d".
fn span(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} s")
    } else if secs < 3600 {
        format!("{} min", secs / 60)
    } else if secs < 48 * 3600 {
        format!("{} h", secs / 3600)
    } else {
        format!("{} d", secs / 86400)
    }
}

/// "12:04" (minutes:seconds) under an hour, "1 h 05" after.
fn clock(secs: u64) -> String {
    if secs < 3600 {
        format!("{}:{:02}", secs / 60, secs % 60)
    } else {
        format!("{} h {:02}", secs / 3600, (secs % 3600) / 60)
    }
}

fn usb_link(d: &UsbDev) -> &'static str {
    if d.runs_ssp {
        "USB 3.2 Gen 2"
    } else if d.runs_ss {
        "USB 3 (5 Gb/s)"
    } else {
        match d.speed {
            0 => "USB low speed",
            1 => "USB full speed",
            _ => "USB 2",
        }
    }
}

fn usb_kind(d: &UsbDev) -> &'static str {
    match d.kind {
        UsbKind::Storage => "Storage",
        UsbKind::Camera => "Camera",
        UsbKind::Net => "Network",
        UsbKind::Other => "Device",
    }
}

fn usb_name(d: &UsbDev) -> String {
    if d.name.trim().is_empty() {
        format!("USB {}", usb_kind(d).to_ascii_lowercase())
    } else {
        d.name.clone()
    }
}

/// Gauge for a link speed: log scale from 1.5 Mb/s to 10 Gb/s.
fn speed_frac(mbps: f32) -> f32 {
    ((mbps.max(1.0)).log10() / 10_000f32.log10()).clamp(0.0, 1.0)
}

/// The apps in `v` using it now, as "Zoom and Teams".
fn now_names(v: &[&Use]) -> String {
    let mut names: Vec<&str> = v.iter().map(|u| u.app.as_str()).collect();
    names.dedup();
    match names.len() {
        0 => String::new(),
        1 => names[0].to_string(),
        2 => format!("{} and {}", names[0], names[1]),
        n => format!("{} and {} more", names[0], n - 1),
    }
}

/// Tile headline of an add-on from the last read.
pub(super) fn head(a: Addon, x: &Addons) -> Head {
    if !x.on.has(a) {
        return Head { big: "\u{2026}".into(), sub: "Reading\u{2026}".into(), ..Default::default() };
    }
    let now = now_unix();
    match a {
        Addon::Usb => {
            let slow: Vec<&UsbDev> = x.slow_usb().collect();
            match slow.first() {
                Some(d) => {
                    let (n, nu) = addons::speed_text(addons::usb_now_mbps(d));
                    let (c, cu) = addons::speed_text(addons::usb_can_mbps(d));
                    let name = usb_name(d);
                    Head {
                        big: slow.len().to_string(),
                        unit: if slow.len() == 1 { "slow port".into() } else { "slow ports".into() },
                        sub: format!("{name} at {n} {nu}, can do {c} {cu}"),
                        warn: true,
                        line: format!("{name} is in a slow USB port."),
                        fix: format!("It runs at {n} {nu} and can do {c} {cu}. Move it to a blue or USB-C port."),
                    }
                }
                None if x.usb.is_empty() => Head { big: "0".into(), unit: "devices".into(), sub: "Nothing on a USB port".into(), ..Default::default() },
                None => Head {
                    big: x.usb.len().to_string(),
                    unit: if x.usb.len() == 1 { "device".into() } else { "devices".into() },
                    sub: "All at full speed".into(),
                    ..Default::default()
                },
            }
        }
        Addon::Privacy => {
            let mic: Vec<&Use> = x.mic_now().collect();
            let cam: Vec<&Use> = x.cam_now().collect();
            let n = usize::from(!mic.is_empty()) + usize::from(!cam.is_empty());
            if n > 0 {
                let all: Vec<&Use> = cam.iter().chain(mic.iter()).copied().collect();
                let since = all.iter().map(|u| u.start).min().unwrap_or(now);
                let who = now_names(&all);
                let what = match (!mic.is_empty(), !cam.is_empty()) {
                    (true, true) => "microphone and camera",
                    (true, false) => "microphone",
                    _ => "camera",
                };
                Head {
                    big: n.to_string(),
                    unit: "in use".into(),
                    sub: format!("{who} \u{00B7} {}", span(now.saturating_sub(since))),
                    warn: true,
                    line: format!("{who} is using your {what}."),
                    fix: format!("For {} so far.", span(now.saturating_sub(since))),
                }
            } else {
                let last = x.mic.iter().chain(x.cam.iter()).filter_map(|u| u.stop.map(|s| (s, u))).max_by_key(|p| p.0);
                let sub = match last {
                    Some((s, u)) => {
                        let what = if x.mic.iter().any(|m| std::ptr::eq(m, u)) { "mic" } else { "camera" };
                        format!("Last: {} used the {what} {} ago", u.app, span(now.saturating_sub(s)))
                    }
                    None => "No app has used them".into(),
                };
                Head { big: "0".into(), unit: "in use".into(), sub, ..Default::default() }
            }
        }
        Addon::Thermal => match x.hottest() {
            None => Head { big: "--".into(), sub: "This PC reports no thermal zones".into(), ..Default::default() },
            Some(z) => {
                let slowed = x.zones.iter().filter(|z| z.slowed()).min_by(|a, b| a.limit_pct.unwrap_or(100.0).total_cmp(&b.limit_pct.unwrap_or(100.0)));
                match slowed {
                    Some(s) => {
                        let pct = s.limit_pct.unwrap_or(100.0).round();
                        Head {
                            big: format!("{:.0}", z.celsius),
                            unit: "\u{00B0}C".into(),
                            sub: format!("Windows holds the CPU at {pct:.0}% for heat"),
                            warn: true,
                            line: format!("Windows is slowing the CPU to {pct:.0}% for heat."),
                            fix: format!("Thermal zone {} is at {:.0} \u{00B0}C. Check the fans and the air around the PC.", s.name, s.celsius),
                        }
                    }
                    None => Head {
                        big: format!("{:.0}", z.celsius),
                        unit: "\u{00B0}C".into(),
                        sub: format!("Hottest of {} zone{} \u{00B7} not slowed", x.zones.len(), if x.zones.len() == 1 { "" } else { "s" }),
                        ..Default::default()
                    },
                }
            }
        },
        Addon::Reboot => match &x.reboot {
            Some(r) if r.needed() => {
                let age = r.since().map_or(0, |s| now.saturating_sub(s));
                let (big, unit) = if age >= 86400 { ((age / 86400).to_string(), if age < 2 * 86400 { "day" } else { "days" }) } else { ((age / 3600).max(1).to_string(), "h") };
                let who = r.reasons.first().map_or("Windows", |w| w.0.text());
                Head {
                    big,
                    unit: unit.into(),
                    sub: format!("{who} waits for a restart"),
                    warn: true,
                    line: "Windows needs a restart to finish installing updates.".into(),
                    fix: format!("Waiting {}. Restart when it suits you.", span(age)),
                }
            }
            Some(r) => Head { big: (r.uptime / 86400).to_string(), unit: "days up".into(), sub: "No restart needed".into(), ..Default::default() },
            None => Head { big: "\u{2026}".into(), sub: "Reading\u{2026}".into(), ..Default::default() },
        },
    }
}

/// The device cards an open tile shows.
pub(super) fn units(a: Addon, x: &Addons) -> Vec<Unit> {
    let now = now_unix();
    match a {
        Addon::Usb => x
            .usb
            .iter()
            .map(|d| {
                let (n, nu) = addons::speed_text(addons::usb_now_mbps(d));
                let (c, cu) = addons::speed_text(addons::usb_can_mbps(d));
                let slow = addons::usb_slow(d);
                Unit {
                    name: usb_name(d),
                    big: n,
                    unit: nu.into(),
                    sub: if slow { format!("Slow port \u{00B7} can do {c} {cu}") } else { "Full speed".into() },
                    warn: slow,
                    frac: speed_frac(addons::usb_now_mbps(d)),
                    facts: vec![
                        ("CAN DO", format!("{c} {cu}")),
                        ("TYPE", usb_kind(d).into()),
                        ("LINK", if d.kind == UsbKind::Storage && d.uas { format!("{} \u{00B7} UASP", usb_link(d)) } else { usb_link(d).into() }),
                    ],
                }
            })
            .collect(),
        Addon::Privacy => {
            let one = |name: &str, v: &[Use]| {
                let on: Vec<&Use> = v.iter().filter(|u| u.now()).collect();
                let last = v.iter().find(|u| !u.now());
                let since = on.iter().map(|u| u.start).min();
                Unit {
                    name: name.into(),
                    big: since.map_or("Idle".into(), |s| clock(now.saturating_sub(s))),
                    unit: String::new(),
                    sub: if on.is_empty() { "No app is using it".into() } else { format!("In use by {}", now_names(&on)) },
                    warn: !on.is_empty(),
                    frac: if on.is_empty() { 0.0 } else { 1.0 },
                    facts: vec![
                        ("NOW", if on.is_empty() { "None".into() } else { now_names(&on) }),
                        ("BEFORE", last.map_or("--".into(), |u| format!("{} \u{00B7} {}", u.app, span(now.saturating_sub(u.stop.unwrap_or(now)))))),
                        ("APPS", v.len().to_string()),
                    ],
                }
            };
            vec![one("Microphone", &x.mic), one("Camera", &x.cam)]
        }
        Addon::Thermal => x
            .zones
            .iter()
            .map(|z| Unit {
                name: format!("Zone {}", z.name),
                big: format!("{:.0}", z.celsius),
                unit: "\u{00B0}C".into(),
                sub: if z.slowed() { format!("CPU held at {:.0}%", z.limit_pct.unwrap_or(100.0)) } else { "Not slowing the CPU".into() },
                warn: z.slowed(),
                frac: (z.celsius / 100.0).clamp(0.0, 1.0),
                facts: vec![
                    ("CPU ALLOWED", z.limit_pct.map_or("--".into(), |p| format!("{p:.0}%"))),
                    ("REASONS", match z.reasons {
                        None => "--".into(),
                        Some(0) => "None".into(),
                        Some(r) => format!("Heat (0x{r:x})"),
                    }),
                    ("SENSOR", "ACPI zone".into()),
                ],
            })
            .collect(),
        Addon::Reboot => match &x.reboot {
            None => Vec::new(),
            Some(r) => {
                let age = r.since().map(|s| now.saturating_sub(s));
                let reasons: Vec<&str> = r.reasons.iter().map(|w| w.0.text()).collect();
                vec![Unit {
                    name: "Windows".into(),
                    big: if r.needed() { age.map_or("Now".into(), span) } else { "No".into() },
                    unit: String::new(),
                    sub: if r.needed() { format!("{} waits for a restart", reasons.join(" and ")) } else if r.file_ops { "An installer swaps files at the next start".into() } else { "Nothing waits for a restart".into() },
                    warn: r.needed(),
                    frac: age.map_or(if r.needed() { 0.1 } else { 0.0 }, |a| (a as f32 / (7.0 * 86400.0)).clamp(0.05, 1.0)),
                    facts: vec![
                        ("WAITING", if r.needed() { age.map_or("--".into(), span) } else { "Nothing".into() }),
                        ("REASON", if reasons.is_empty() { "--".into() } else { reasons.join(", ") }),
                        ("UP TIME", span(r.uptime)),
                    ],
                }]
            }
        },
    }
}

/// Rows of the recent apps list: (app, what, when).
pub(super) fn recent_rows(x: &Addons) -> Vec<(String, &'static str, String)> {
    let now = now_unix();
    let mut v: Vec<(u64, bool, String, &'static str)> = Vec::new();
    for (list, what) in [(&x.mic, "Microphone"), (&x.cam, "Camera")] {
        for u in list.iter() {
            v.push((u.stop.unwrap_or(u64::MAX), u.now(), u.app.clone(), what));
        }
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter()
        .take(RECENT_ROWS)
        .map(|(stop, on, app, what)| (app, what, if on { "In use now".into() } else { format!("{} ago", span(now.saturating_sub(stop))) }))
        .collect()
}

impl Monitor {
    pub(super) fn addons(&self) -> &Addons {
        &self.det.deep.addons
    }

    /// Some add-on is on (the Add-ons tab shows).
    pub(super) fn has_addons(&self) -> bool {
        self.addons_on.any()
    }

    /// The add-ons whose news is a warning, in shelf order.
    pub(super) fn addon_warnings(&self) -> Vec<(Addon, Head)> {
        let x = self.addons();
        ALL.iter().filter(|a| self.addons_on.has(**a)).map(|a| (*a, head(*a, x))).filter(|h| h.1.warn).collect()
    }

    pub(super) fn addons_verdict(&self) -> (Tone, String, String) {
        let on = ALL.iter().filter(|a| self.addons_on.has(**a)).count();
        if on == 0 {
            return (Tone::Info, "Every add-on is off.".into(), "Switch one on below. Each reads only while it is on.".into());
        }
        let w = self.addon_warnings();
        match w.first() {
            Some((_, h)) => {
                let more = if w.len() > 1 { format!(" \u{00B7} {} more below", w.len() - 1) } else { String::new() };
                (Tone::Warn, h.line.clone(), format!("{}{more}", h.fix))
            }
            None => (Tone::Good, "Nothing needs you.".into(), format!("{on} add-on{} watching. Click a tile for its devices.", if on == 1 { " is" } else { "s are" })),
        }
    }

    /// Shelf order: on first, then off, each in `ALL` order.
    fn shelf(&self) -> Vec<Addon> {
        let mut v: Vec<Addon> = ALL.iter().copied().filter(|a| self.addons_on.has(*a)).collect();
        v.extend(ALL.iter().copied().filter(|a| !self.addons_on.has(*a)));
        v
    }

    /// Lay the Add-ons page body out from `y`; returns the bottom.
    pub(super) fn layout_addons(&mut self, l: i32, r: i32, y: i32) -> i32 {
        let gap = self.sc(12);
        let w = r - l;
        let shelf = self.shelf();
        let open = self.addon_open.filter(|a| self.addons_on.has(*a));
        let mut lay = AddonLayout::default();
        let fit = ((w + gap) / (self.sc(TILE_MIN_W) + gap)).clamp(1, 5) as usize;
        let th = self.sc(TILE_H);
        let mut t = y;
        let mut row: Vec<Addon> = Vec::new();
        let switch = |m: &Monitor, tr: Rect| Rect { l: tr.r - m.sc(16) - m.sc(40), t: tr.t + m.sc(12), r: tr.r - m.sc(16), b: tr.t + m.sc(12) + m.sc(22) };
        let flush = |m: &mut Monitor, row: &mut Vec<Addon>, t: &mut i32, lay: &mut AddonLayout| {
            if row.is_empty() {
                return;
            }
            // A short row: its tiles share the whole width.
            let k = row.len() as i32;
            let tw = (w - gap * (k - 1)) as f32 / k as f32;
            for (c, a) in row.drain(..).enumerate() {
                let x0 = l + (c as f32 * (tw + gap as f32)).round() as i32;
                let x1 = if c as i32 == k - 1 { r } else { l + ((c + 1) as f32 * (tw + gap as f32) - gap as f32).round() as i32 };
                let rc = Rect { l: x0, t: *t, r: x1, b: *t + th };
                m.hits.push((switch(m, rc), Hit::AddonSwitch(a.idx() as u8)));
                if m.addons_on.has(a) {
                    // "Show in hover", left of the switch.
                    m.pin(hover::Item::Addon(a), rc.r - m.sc(16 + 40 + 8), rc.t + m.sc(11));
                    m.hits.push((rc, Hit::AddonOpen(a.idx() as u8)));
                }
                lay.tiles.push((a, rc));
            }
            *t += th + gap;
        };
        for a in shelf {
            if Some(a) != open {
                row.push(a);
                if row.len() == fit {
                    flush(self, &mut row, &mut t, &mut lay);
                }
                continue;
            }
            flush(self, &mut row, &mut t, &mut lay);
            // The open tile: its header, then a card per device, then (mic and camera) the
            // recent apps list.
            let pad = self.sc(16);
            let head = Rect { l, t, r, b: t + th };
            self.hits.push((switch(self, head), Hit::AddonSwitch(a.idx() as u8)));
            self.pin(hover::Item::Addon(a), head.r - self.sc(16 + 40 + 8), head.t + self.sc(11));
            self.hits.push((head, Hit::AddonOpen(a.idx() as u8)));
            let mut b = head.b;
            let n = units(a, self.addons()).len();
            if n > 0 {
                let iw = w - 2 * pad;
                let cols = ((iw + gap) / (self.sc(CARD_MIN_W) + gap)).clamp(1, 4).min(n as i32);
                let rows = (n as i32 + cols - 1) / cols;
                let cols = (n as i32 + rows - 1) / rows;
                let ch = self.sc(CARD_H);
                for i in 0..n as i32 {
                    let (row_i, c) = (i / cols, i % cols);
                    let in_row = if row_i == rows - 1 { n as i32 - row_i * cols } else { cols };
                    let cw = (iw - gap * (in_row - 1)) as f32 / in_row as f32;
                    let x0 = l + pad + (c as f32 * (cw + gap as f32)).round() as i32;
                    let x1 = if c == in_row - 1 { r - pad } else { l + pad + ((c + 1) as f32 * (cw + gap as f32) - gap as f32).round() as i32 };
                    let ct = b + row_i * (ch + gap);
                    let rc = Rect { l: x0, t: ct, r: x1, b: ct + ch };
                    self.pin(hover::Item::Unit(a, i as usize), rc.r - self.sc(8), rc.t + self.sc(8));
                    lay.cards.push((i as usize, rc));
                }
                b += rows * (ch + gap);
            }
            if a == Addon::Privacy {
                let rows = recent_rows(self.addons()).len().max(1) as i32;
                let rc = Rect { l: l + pad, t: b, r: r - pad, b: b + self.sc(46) + rows * self.sc(30) };
                self.pin_card(hover::Item::Recent, rc);
                lay.recent = Some(rc);
                b = rc.b + gap;
            }
            let tile = Rect { l, t, r, b: b - gap + pad };
            lay.tiles.push((a, tile));
            t = tile.b + gap;
        }
        flush(self, &mut row, &mut t, &mut lay);
        self.dp.addons = lay;
        t - gap
    }

    /// A tile was clicked: open it across the page, or close it when it is open.
    pub fn addon_click(&mut self, i: u8) {
        let Some(a) = Addon::from_idx(i as usize) else { return };
        self.addon_open = if self.addon_open == Some(a) { None } else { Some(a) };
    }

    /// Something on the page moves (an app has the mic or camera).
    pub(super) fn addons_moving(&self) -> bool {
        self.view == Some(Dev::Addons) && self.addons_on.has(Addon::Privacy) && head(Addon::Privacy, self.addons()).warn
    }

    /// The tiles band of the Add-ons page (content coordinates).
    pub(super) fn addons_band(&self) -> Option<Rect> {
        let tiles = &self.dp.addons.tiles;
        let t = tiles.iter().map(|x| x.1.t).min()?;
        let b = tiles.iter().map(|x| x.1.b).max()?;
        Some(Rect { l: self.l, t, r: self.r, b })
    }
}

impl Draw<'_> {
    pub(super) fn draw_addons(&self, cv: &mut Canvas, vis: &dyn Fn(Rect) -> bool) {
        let m = self.m;
        let sh = |r: Rect| Rect { t: r.t + self.dy, b: r.b + self.dy, ..r };
        let x = m.addons();
        for (a, r) in &m.dp.addons.tiles {
            if !vis(*r) {
                continue;
            }
            self.addon_tile(cv, *a, x, sh(*r));
        }
        if let Some(open) = m.addon_open {
            let us = units(open, x);
            for (i, r) in &m.dp.addons.cards {
                if let (Some(u), true) = (us.get(*i), vis(*r)) {
                    self.unit_card(cv, open, u, sh(*r));
                }
            }
            if let Some(r) = m.dp.addons.recent.filter(|r| vis(*r)) {
                self.recent_card(cv, x, sh(r));
            }
        }
        for (_, r) in &m.dp.addons.tiles {
            if vis(*r) {
                self.pins(cv, sh(*r));
            }
        }
    }

    pub(super) fn addon_tile(&self, cv: &mut Canvas, a: Addon, x: &Addons, r: Rect) {
        let m = self.m;
        let on = m.addons_on.has(a);
        let open = on && m.addon_open == Some(a);
        if on {
            self.card(cv, r);
        } else {
            // An empty slot: no fill, a dim outline and hatching.
            let rad = self.sf(crate::look::current_card_radius() as f32);
            cv.stroke_round(r, rad, self.col.card_border);
            let step = self.s(9);
            let hatch = self.col.fg.with_a(if self.dark() { 10 } else { 12 });
            let prev = cv.clip();
            cv.set_clip(Some(clip_and(prev, Rect { l: r.l + 2, t: r.t + 2, r: r.r - 2, b: r.b - 2 })));
            let mut k = r.l - r.h();
            while k < r.r {
                cv.stroke_poly(&[(k as f32, r.b as f32), ((k + r.h()) as f32, r.t as f32)], 1.0, |_, _| hatch);
                k += step;
            }
            cv.set_clip(prev);
        }
        let p = self.s(16);
        // Title, then the switch on the right.
        let sw = Rect { l: r.r - p - self.s(40), t: r.t + self.s(12), r: r.r - p, b: r.t + self.s(34) };
        let title = cv.ellipsize(self.f.semi, a.name(), sw.l - self.s(10) - self.pin_w() - (r.l + p));
        cv.text(self.f.semi, &title, r.l + p, r.t + self.s(14), if on { self.col.fg } else { self.col.dim });
        if !m.in_hover {
            self.switch(cv, sw, on, self.is_hot(Hit::AddonSwitch(a.idx() as u8)));
        }
        // Body: the live picture on the left, the number and its line on the right.
        let by = r.t + self.s(46);
        let bh = self.s(TILE_H - 46 - 16);
        let vw = if open { self.s(170) } else { self.s(104) };
        let viz = Rect { l: r.l + p, t: by + self.s(6), r: r.l + p + vw, b: by + bh - self.s(6) };
        if !on {
            self.addon_viz(cv, a, x, viz, true);
            let t = cv.ellipsize(self.f.small, a.reads(), r.r - p - (viz.r + self.s(16)));
            text_mid(cv, self.f.small, &t, viz.r + self.s(16), by + bh / 2 - self.s(9), self.col.dim);
            text_mid(cv, self.f.tiny, "BUILT IN \u{00B7} USES NOTHING WHILE OFF", viz.r + self.s(16), by + bh / 2 + self.s(11), self.col.dim);
            return;
        }
        self.addon_viz(cv, a, x, viz, false);
        let h = head(a, x);
        let tx = viz.r + self.s(18);
        let font = m.num_font;
        let (nw, nh) = cv.measure(font, &h.big);
        let ny = by + bh / 2 - nh / 2 - self.s(10);
        cv.numeral(font, &h.big, tx, ny, if h.warn { self.col.warn } else { self.col.fg });
        if !h.unit.is_empty() {
            let (_, uh) = cv.measure(self.f.small, &h.unit);
            cv.text(self.f.small, &h.unit, tx + nw + self.s(6), ny + nh - uh - self.s(4), self.col.dim);
        }
        let sub = cv.ellipsize(self.f.small, &h.sub, r.r - p - tx);
        cv.text(self.f.small, &sub, tx, ny + nh + self.s(4), self.col.dim);
        if !open && !m.in_hover {
            let hint = match a {
                Addon::Usb => format!("CLICK FOR {} DEVICE{}", x.usb.len(), if x.usb.len() == 1 { "" } else { "S" }),
                Addon::Thermal => format!("CLICK FOR {} ZONE{}", x.zones.len(), if x.zones.len() == 1 { "" } else { "S" }),
                Addon::Privacy => "CLICK FOR APPS".into(),
                Addon::Reboot => "CLICK FOR DETAILS".into(),
            };
            self.cap(cv, &hint, r.l + p, r.b - self.s(22));
        }
    }

    /// An on / off switch: the accent track when on.
    fn switch(&self, cv: &mut Canvas, r: Rect, on: bool, hot: bool) {
        let rad = r.h() as f32 / 2.0;
        let track = if on { self.col.accent_fill } else { self.col.fg.with_a(if self.dark() { 30 } else { 24 }) };
        cv.fill_round(r, rad, if hot { track.mix(self.col.fg, 0.12) } else { track });
        let d = r.h() - self.s(6);
        let kx = if on { r.r - self.s(3) - d } else { r.l + self.s(3) };
        let knob = Rect { l: kx, t: r.t + self.s(3), r: kx + d, b: r.t + self.s(3) + d };
        let kc = if on { self.col.on(self.col.accent_fill) } else { self.col.dim };
        cv.fill_round(knob, d as f32 / 2.0, kc);
    }

    /// The tile's small live picture.
    pub(super) fn addon_viz(&self, cv: &mut Canvas, a: Addon, x: &Addons, r: Rect, off: bool) {
        let m = self.m;
        let dimc = self.col.off;
        match a {
            Addon::Usb => {
                // A column per device: lit to the speed it runs at, faint up to what it can do.
                let devs: Vec<&UsbDev> = if off { Vec::new() } else { x.usb.iter().take(8).collect() };
                let n = devs.len().max(5) as i32;
                let g = self.s(5);
                let cw = ((r.w() - g * (n - 1)) / n).max(2);
                for i in 0..n {
                    let col = Rect { l: r.l + i * (cw + g), t: r.t, r: r.l + i * (cw + g) + cw, b: r.b };
                    let (now, can, warn) = devs.get(i as usize).map_or((0.0, 0.0, false), |d| {
                        (speed_frac(addons::usb_now_mbps(d)), speed_frac(addons::usb_can_mbps(d)), addons::usb_slow(d))
                    });
                    self.vcol(cv, col, now, can, if warn { self.col.warn } else if off { dimc } else { self.col.accent });
                }
            }
            Addon::Privacy => {
                let mic_on = !off && x.mic_now().next().is_some();
                let cam_on = !off && x.cam_now().next().is_some();
                let rad = (r.h() as f32 * 0.3).min(r.w() as f32 * 0.2);
                let cy = (r.t + r.b) as f32 / 2.0;
                for (k, on) in [(0, mic_on), (1, cam_on)] {
                    let cx = r.l as f32 + r.w() as f32 * if k == 0 { 0.26 } else { 0.74 };
                    if on && m.motion {
                        for i in 0..3 {
                            let ph = ((m.ianim.t * 0.7 + i as f32 / 3.0) % 1.0).abs();
                            let c = self.col.warn.with_a(((1.0 - ph) * 160.0) as u8);
                            cv.stroke_arc(cx, cy, rad + ph * rad * 1.1, self.sf(1.5), 0.0, std::f32::consts::TAU, c);
                        }
                    }
                    let c = if on { self.col.warn } else if off { dimc } else { self.col.dim };
                    if k == 0 {
                        mic_glyph(cv, cx, cy, rad, c, on, self.sf(1.7));
                    } else {
                        cam_glyph(cv, cx, cy, rad, c, on, self.sf(1.7));
                    }
                }
            }
            Addon::Thermal => {
                let h = m.dp.get(ZONE_KEY);
                let lo = 30.0;
                let hi = 100.0;
                let v: Vec<f32> = h.iter().rev().take(120).rev().map(|t| ((t - lo) / (hi - lo)).clamp(0.0, 1.0)).collect();
                // The "Windows slows down" region: a dashed line near the top.
                self.guides(cv, r, &[0.1]);
                if !off && v.len() >= 2 {
                    cv.spark(r, &v, self.col.accent);
                } else {
                    cv.fill_rect(Rect { t: r.b - 1, ..r }, if off { dimc } else { self.track });
                }
            }
            Addon::Reboot => {
                let cx = (r.l + r.r) as f32 / 2.0;
                let cy = (r.t + r.b) as f32 / 2.0;
                let rad = r.h() as f32 * 0.4;
                let frac = if off {
                    0.0
                } else {
                    x.reboot.as_ref().filter(|r| r.needed()).map_or(0.0, |rb| rb.since().map_or(0.1, |s| (now_unix().saturating_sub(s) as f32 / (7.0 * 86400.0)).clamp(0.05, 1.0)))
                };
                let c = if frac > 0.0 { self.col.warn } else { self.col.accent };
                cv.ring(cx, cy, rad, self.sf(5.0), 1.0, self.track);
                if frac > 0.0 {
                    cv.ring(cx, cy, rad, self.sf(5.0), frac, c);
                }
                // A circular arrow in the middle.
                let ar = rad * 0.45;
                let ic = if off { dimc } else { self.col.fg };
                cv.stroke_arc(cx, cy, ar, self.sf(1.7), -1.2, 4.2, ic);
                let (ax, ay) = (cx + ar * (-1.2f32).cos(), cy + ar * (-1.2f32).sin());
                cv.stroke_poly(&[(ax - ar * 0.45, ay - ar * 0.1), (ax, ay), (ax - ar * 0.05, ay + ar * 0.45)], self.sf(1.7), |_, _| ic);
            }
        }
    }

    /// A vertical level column drawn the look's way: Lime dot cells, Tactile LED rungs,
    /// Bento one rounded bar. `now` lit, up to `can` faint.
    fn vcol(&self, cv: &mut Canvas, r: Rect, now: f32, can: f32, c: Rgba) {
        use crate::look::Look;
        let faint = c.with_a(if self.dark() { 70 } else { 80 });
        match crate::look::current().family() {
            Look::Bento => {
                let rad = (r.w() as f32 / 2.0).min(self.sf(4.0));
                cv.fill_round(r, rad, self.track);
                let ch = |f: f32| ((r.h() as f32 * f).round() as i32).max(if f > 0.0 { r.w().min(self.s(4)) } else { 0 });
                if can > now {
                    let h = ch(can);
                    cv.fill_round(Rect { t: r.b - h, ..r }, rad, faint);
                }
                let h = ch(now);
                if h > 0 {
                    cv.fill_round(Rect { t: r.b - h, ..r }, rad, c);
                }
            }
            look => {
                let g = self.s(2).max(1);
                let cell = if look == Look::Lime { r.w().min(self.s(5)) } else { self.s(4) };
                let n = ((r.h() + g) / (cell + g)).max(2);
                for i in 0..n {
                    let lv = (i as f32 + 0.5) / n as f32;
                    let b = r.b - i * (cell + g);
                    let rc = Rect { l: r.l, t: b - cell, r: r.r, b };
                    let fill = if lv <= now { c } else if lv <= can { faint } else { self.track };
                    if look == Look::Lime {
                        cv.fill_round(rc, self.sf(1.0), fill);
                    } else {
                        cv.fill_rect(rc, fill);
                    }
                }
            }
        }
    }

    /// A device card inside an open tile: gauge, name, the big number, a line, three facts.
    pub(super) fn unit_card(&self, cv: &mut Canvas, a: Addon, u: &Unit, r: Rect) {
        let m = self.m;
        cv.fill_round(r, self.sf(crate::look::current_card_radius() as f32), self.sub);
        let p = self.s(16);
        let gs = self.s(76);
        let (gx, gy) = ((r.l + p + gs / 2) as f32, (r.t + p + gs / 2) as f32);
        let rad = gs as f32 / 2.0 - self.sf(4.0);
        let c = if u.warn { self.col.warn } else { self.col.accent };
        cv.ring(gx, gy, rad, self.sf(6.0), 1.0, self.track);
        if u.frac > 0.0 {
            cv.ring(gx, gy, rad, self.sf(6.0), u.frac, c);
        }
        // In use: the ring pulses.
        if a == Addon::Privacy && u.warn && m.motion {
            let ph = (m.ianim.t * 0.8) % 1.0;
            cv.stroke_arc(gx, gy, rad + self.sf(4.0) + ph * self.sf(8.0), self.sf(1.5), 0.0, std::f32::consts::TAU, self.col.warn.with_a(((1.0 - ph) * 150.0) as u8));
        }
        let tx = r.l + p + gs + self.s(16);
        let tw = r.r - p - tx;
        let nm = cv.ellipsize(self.f.semi, &u.name, tw - self.pin_w());
        cv.text(self.f.semi, &nm, tx, r.t + p - self.s(2), self.col.fg);
        let font = m.num_font;
        let (nw, nh) = cv.measure(font, &u.big);
        let ny = r.t + p + self.s(20);
        cv.numeral(font, &u.big, tx, ny, if u.warn { self.col.warn } else { self.col.fg });
        if !u.unit.is_empty() {
            let (_, uh) = cv.measure(self.f.small, &u.unit);
            cv.text(self.f.small, &u.unit, tx + nw + self.s(6), ny + nh - uh - self.s(4), self.col.dim);
        }
        let sub = cv.ellipsize(self.f.small, &u.sub, tw);
        cv.text(self.f.small, &sub, tx, ny + nh + self.s(2), if u.warn { self.col.warn } else { self.col.dim });
        let fy = r.b - p - self.s(48);
        let items: Vec<(&str, String)> = u.facts.iter().map(|(k, v)| (*k, v.clone())).collect();
        let cols = (items.len() as i32).clamp(1, 3);
        // Facts on the card fill (a shade lighter than the sub-tile it sits on).
        let d = Draw { sub: self.col.card, ..*self };
        d.kv_grid(cv, r.l + p, fy, r.w() - 2 * p, cols, &items);
    }

    /// Mic and camera: the apps that used them last.
    pub(super) fn recent_card(&self, cv: &mut Canvas, x: &Addons, r: Rect) {
        cv.fill_round(r, self.sf(crate::look::current_card_radius() as f32), self.sub);
        let rows = recent_rows(x);
        let y = self.header(cv, r, "Recent apps", "as Windows recorded them", 0);
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        if rows.is_empty() {
            self.note_line(cv, "No app has used the microphone or camera yet.", l, y + self.s(12), rr);
            return;
        }
        for (k, (app, what, when)) in rows.iter().enumerate() {
            let cy = y + k as i32 * self.s(30) + self.s(12);
            if k > 0 {
                cv.fill_rect(Rect { l, t: cy - self.s(15), r: rr, b: cy - self.s(15) + 1 }, self.col.line);
            }
            let live = when == "In use now";
            let c = if live { self.col.warn } else { self.col.fg };
            let (ww, _) = cv.measure(self.f.small, when);
            text_mid(cv, self.f.small, when, rr - ww, cy, if live { self.col.warn } else { self.col.dim });
            let col2 = l + (rr - l) * 45 / 100;
            let nm = cv.ellipsize(self.f.small, app, col2 - l - self.s(10));
            text_mid(cv, self.f.small, &nm, l, cy, c);
            text_mid(cv, self.f.small, what, col2, cy, self.col.dim);
        }
    }

    // ---- Overview card

    pub(super) fn addons_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let x = m.addons();
        let warn = m.addon_warnings().len();
        let pw = if warn > 0 { self.pill(cv, r, &format!("{warn} need{} you", if warn == 1 { "s" } else { "" }), self.col.warn, true) } else { 0 };
        let on: Vec<Addon> = ALL.iter().copied().filter(|a| m.addons_on.has(*a)).collect();
        let y = self.header(cv, r, "Add-ons", &format!("{} on", on.len()), pw + self.s(8));
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        for (k, a) in on.iter().enumerate() {
            let h = head(*a, x);
            let cy = y + k as i32 * self.s(34) + self.s(14);
            let v = if h.unit.is_empty() { h.big.clone() } else { format!("{} {}", h.big, h.unit) };
            let (vw, _) = cv.measure(self.f.cap, &v);
            text_mid(cv, self.f.cap, &v, rr - vw, cy, if h.warn { self.col.warn } else { self.col.fg });
            let nm = cv.ellipsize(self.f.small, a.name(), rr - vw - self.s(12) - l);
            text_mid(cv, self.f.small, &nm, l, cy, self.col.fg);
        }
    }
}

/// Microphone outline (capsule, cradle, stem); filled when in use.
pub(crate) fn mic_glyph(cv: &mut Canvas, cx: f32, cy: f32, r: f32, c: Rgba, on: bool, th: f32) {
    let cap = crate::util::Rect { l: (cx - r * 0.3) as i32, t: (cy - r * 0.8) as i32, r: (cx + r * 0.3) as i32, b: (cy + r * 0.3) as i32 };
    if on {
        cv.fill_round(cap, r * 0.3, c);
    } else {
        cv.stroke_round(cap, r * 0.3, c);
    }
    cv.stroke_arc(cx, cy - r * 0.15, r * 0.6, th, 0.15 * std::f32::consts::PI, 0.85 * std::f32::consts::PI, c);
    cv.stroke_poly(&[(cx, cy + r * 0.45), (cx, cy + r * 0.85)], th, |_, _| c);
    cv.stroke_poly(&[(cx - r * 0.3, cy + r * 0.85), (cx + r * 0.3, cy + r * 0.85)], th, |_, _| c);
}

/// Video camera outline (body and lens cone); filled when in use.
fn cam_glyph(cv: &mut Canvas, cx: f32, cy: f32, r: f32, c: Rgba, on: bool, th: f32) {
    let body = crate::util::Rect { l: (cx - r * 0.85) as i32, t: (cy - r * 0.5) as i32, r: (cx + r * 0.3) as i32, b: (cy + r * 0.5) as i32 };
    if on {
        cv.fill_round(body, r * 0.15, c);
    } else {
        cv.stroke_round(body, r * 0.15, c);
    }
    cv.stroke_poly(&[(cx + r * 0.3, cy - r * 0.1), (cx + r * 0.85, cy - r * 0.45), (cx + r * 0.85, cy + r * 0.45), (cx + r * 0.3, cy + r * 0.1)], th, |_, _| c);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::deep::addons::{Reboot, Why, Zone};

    fn usb(name: &str, can_ss: bool, runs_ss: bool, speed: u8) -> UsbDev {
        UsbDev { name: name.into(), kind: UsbKind::Storage, can_ss, runs_ss, can_ssp: can_ss, speed, ..Default::default() }
    }

    fn all_on() -> addons::On {
        addons::On([true; ALL.len()])
    }

    #[test]
    fn slow_usb_is_the_headline() {
        let x = Addons { on: all_on(), usb: vec![usb("Samsung T7", true, false, 2), usb("Stick", false, false, 2)], ..Default::default() };
        let h = head(Addon::Usb, &x);
        assert!(h.warn);
        assert_eq!(h.big, "1");
        assert!(h.sub.contains("480 Mb/s") && h.sub.contains("10 Gb/s"), "{}", h.sub);
        assert!(h.line.contains("Samsung T7"));
        let ok = Addons { on: all_on(), usb: vec![usb("Stick", false, false, 2)], ..Default::default() };
        assert!(!head(Addon::Usb, &ok).warn);
    }

    #[test]
    fn mic_in_use_names_the_app() {
        let now = now_unix();
        let x = Addons {
            on: all_on(),
            mic: vec![Use { app: "Zoom".into(), start: now - 300, stop: None }, Use { app: "Chrome".into(), start: now - 9000, stop: Some(now - 8000) }],
            cam: vec![Use { app: "Zoom".into(), start: now - 200, stop: None }],
            ..Default::default()
        };
        let h = head(Addon::Privacy, &x);
        assert!(h.warn);
        assert_eq!(h.big, "2");
        assert_eq!(h.line, "Zoom is using your microphone and camera.");
        let idle = Addons { on: all_on(), mic: vec![Use { app: "Chrome".into(), start: now - 9000, stop: Some(now - 7200) }], ..Default::default() };
        let h = head(Addon::Privacy, &idle);
        assert!(!h.warn);
        assert_eq!(h.sub, "Last: Chrome used the mic 2 h ago");
    }

    #[test]
    fn thermal_and_restart_headlines() {
        let z = |c: f32, lim: f32| Zone { name: "TZ00".into(), celsius: c, limit_pct: Some(lim), reasons: Some(0) };
        let x = Addons { on: all_on(), zones: vec![z(61.0, 100.0)], ..Default::default() };
        assert!(!head(Addon::Thermal, &x).warn);
        let hot = Addons { on: all_on(), zones: vec![z(96.0, 72.0)], ..Default::default() };
        let h = head(Addon::Thermal, &hot);
        assert!(h.warn && h.line.contains("72%"), "{}", h.line);
        let none = Addons { on: all_on(), ..Default::default() };
        assert_eq!(head(Addon::Thermal, &none).big, "--");
        let rb = Addons { on: all_on(), reboot: Some(Reboot { reasons: vec![(Why::Update, Some(now_unix() - 3 * 86400))], file_ops: false, uptime: 9 * 86400 }), ..Default::default() };
        let h = head(Addon::Reboot, &rb);
        assert!(h.warn);
        assert_eq!((h.big.as_str(), h.unit.as_str()), ("3", "days"));
        let fine = Addons { on: all_on(), reboot: Some(Reboot { uptime: 2 * 86400, ..Default::default() }), ..Default::default() };
        assert!(!head(Addon::Reboot, &fine).warn);
    }

    #[test]
    fn not_read_yet_says_so() {
        let x = Addons::default();
        assert_eq!(head(Addon::Usb, &x).sub, "Reading\u{2026}");
    }
}
