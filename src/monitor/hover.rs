//! Anything on the Monitor pages in the tray hover window: every tile, card, chart, device and
//! fact has an id that stays the same across restarts ("bt|{container}", "drive|drive:C",
//! "card|cpu|cores", "fact|cpu|power|DPC"), kept in `Settings::hover_more` in the order picked.
//!
//! The hover window draws the picked items with the Monitor page's own drawing code, from a copy
//! of the numbers the sensor thread already took (`Board`). Nothing is read here.

use super::addonpage;
use super::btpage;
use super::devpage::Card;
use super::*;
use crate::sensors::deep::addons::{Addon, ALL as ADDONS};
use crate::sensors::deep::Needs;
use std::sync::Mutex;

/// Something on a Monitor page that can go in the hover window.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    /// Up time, processes, threads, handles.
    Counts,
    /// The VRAM tile.
    Vram,
    /// A card of the overview.
    Sec(Sec),
    /// A device page's chart.
    Chart(Dev),
    /// A device page's part card (icon, number, name, key facts).
    Part(Dev),
    Card(Dev, Card),
    /// One fact of a card, by its label.
    Fact(Dev, Card, String),
    Drive(u32),
    Screen(u32),
    /// Index into `Detail::adapters`.
    Net(usize),
    /// Index into the Bluetooth list.
    Bt(usize),
    Addon(Addon),
    /// One device of an add-on (index into `addonpage::units`).
    Unit(Addon, usize),
    /// Apps that used the mic or camera last.
    Recent,
}

const CARDS: [(Card, &str); 32] = [
    (Card::CoreMap, "cores"),
    (Card::Chip, "chip"),
    (Card::Power, "power"),
    (Card::Apps(0), "apps-cpu"),
    (Card::Apps(1), "apps-memory"),
    (Card::Apps(2), "apps-disk"),
    (Card::Apps(3), "apps-gpu"),
    (Card::Clock, "clock"),
    (Card::MemMap, "map"),
    (Card::Commit, "commit"),
    (Card::Sticks, "sticks"),
    (Card::VramApps, "vram"),
    (Card::Engines, "engines"),
    (Card::GpuHealth, "health"),
    (Card::Adapters, "adapters"),
    (Card::Health, "drive-health"),
    (Card::DriveFacts, "drive-facts"),
    (Card::VolApps, "drive-apps"),
    (Card::Signal, "signal"),
    (Card::Link, "link"),
    (Card::Hdr, "hdr"),
    (Card::Panel, "panel"),
    (Card::Path, "path"),
    (Card::Outages, "drops"),
    (Card::AdapterFacts, "connection"),
    (Card::Wifi, "wifi"),
    (Card::Conns, "connections"),
    (Card::AppTraffic, "app-traffic"),
    (Card::Traffic, "traffic"),
    (Card::Capacity, "capacity"),
    (Card::BatLive, "now"),
    (Card::NetList, "adapters-list"),
];

fn card_key(c: Card) -> Option<&'static str> {
    CARDS.iter().find(|x| x.0 == c).map(|x| x.1)
}

fn card_of(k: &str) -> Option<Card> {
    CARDS.iter().find(|x| x.1 == k).map(|x| x.0)
}

const SECS: [(Sec, &str); 8] =
    [(Sec::Cpu, "cpu"), (Sec::Mem, "memory"), (Sec::Gpu, "gpu"), (Sec::Disk, "disks"), (Sec::Net, "network"), (Sec::Bt, "bluetooth"), (Sec::Addons, "addons"), (Sec::Sys, "pc")];

/// A name inside an id: `|` separates its parts.
fn clean(s: &str) -> String {
    s.trim().replace('|', "/")
}

/// Names as keys: the second "LG ULTRAGEAR" is "LG ULTRAGEAR~2".
fn numbered(names: &[String]) -> Vec<String> {
    names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let k = names[..i].iter().filter(|x| *x == n).count();
            if k == 0 {
                n.clone()
            } else {
                format!("{n}~{}", k + 1)
            }
        })
        .collect()
}

// ---- ids as numbers: a page's clickable regions are `Copy`.

static IDS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The number that stands for `id` while the app runs.
pub fn intern(id: &str) -> u32 {
    let mut v = IDS.lock().unwrap_or_else(|e| e.into_inner());
    match v.iter().position(|x| x == id) {
        Some(i) => i as u32,
        None => {
            v.push(id.to_string());
            v.len() as u32 - 1
        }
    }
}

pub fn name(n: u32) -> String {
    IDS.lock().unwrap_or_else(|e| e.into_inner()).get(n as usize).cloned().unwrap_or_default()
}

/// What the sensor thread must read while the hover window shows these items.
/// `screen` is the picked screen to measure (`Board::screen`).
pub fn needs(ids: &[String], screen: Option<u32>) -> Needs {
    let mut n = Needs { detail: !ids.is_empty(), ..Needs::default() };
    for id in ids {
        let p: Vec<&str> = id.split('|').collect();
        match p.as_slice() {
            ["bt", ..] | ["sec", "bluetooth"] => n.bt = true,
            ["addon" | "unit" | "recent", ..] | ["sec", "addons"] => n.addons = true,
            ["drive", ..] => n.st = true,
            ["screen", ..] => {
                n.st = true;
                n.screen = screen;
            }
            [kind @ ("chart" | "part" | "card" | "fact"), dev, rest @ ..] => {
                n.st = true;
                let card = rest.first().copied().unwrap_or("");
                match *dev {
                    "cpu" => n.cpu = true,
                    "gpu" => n.gpu = true,
                    "battery" => n.bat = true,
                    "net" => {
                        n.ping |= *kind == "chart" || matches!(card, "path" | "drops");
                        n.net |= matches!(card, "wifi" | "connections");
                        n.app_net |= card == "app-traffic";
                    }
                    d if d.starts_with("drive:") => n.app_disk |= card == "drive-apps",
                    d if d.starts_with("screen:") => n.screen = screen,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    n
}

impl Monitor {
    /// Keys of the drives, one per `drive_nums`: the first letter ("drive:C"), else the model.
    fn drive_keys(&self) -> Vec<(u32, String)> {
        let nums = self.drive_nums();
        let names: Vec<String> = nums.iter().map(|&n| self.disk_letters(n).first().map_or_else(|| format!("#{}", clean(&self.drive_name(n))), |c| (*c as char).to_string())).collect();
        nums.into_iter().zip(numbered(&names)).map(|(n, k)| (n, format!("drive:{k}"))).collect()
    }

    fn screen_keys(&self) -> Vec<String> {
        let names: Vec<String> = (0..self.screen_count())
            .map(|i| {
                let hw = self.det.hw.displays.get(i).map(|d| clean(&d.name)).filter(|n| !n.is_empty());
                hw.or_else(|| self.det.deep.st.screens.get(i).map(|s| clean(&s.name))).unwrap_or_default()
            })
            .collect();
        numbered(&names).into_iter().map(|k| format!("screen:{k}")).collect()
    }

    fn dev_key(&self, d: Dev) -> Option<String> {
        Some(match d {
            Dev::Cpu => "cpu".into(),
            Dev::Mem => "memory".into(),
            Dev::Gpu => "gpu".into(),
            Dev::Net => "net".into(),
            Dev::Battery => "battery".into(),
            Dev::Bluetooth => "bluetooth".into(),
            Dev::Addons => "addons".into(),
            Dev::Disk(n) => self.drive_keys().into_iter().find(|x| x.0 == n)?.1,
            Dev::Display(i) => self.screen_keys().into_iter().nth(i as usize)?,
        })
    }

    fn dev_of(&self, k: &str) -> Option<Dev> {
        Some(match k {
            "cpu" => Dev::Cpu,
            "memory" => Dev::Mem,
            "gpu" if self.has_gpu() => Dev::Gpu,
            "net" => Dev::Net,
            "battery" if self.snap.battery.is_some() => Dev::Battery,
            _ if k.starts_with("drive:") => Dev::Disk(self.drive_keys().into_iter().find(|x| x.1 == k)?.0),
            _ if k.starts_with("screen:") => Dev::Display(self.screen_keys().iter().position(|x| x == k)? as u32),
            _ => return None,
        })
    }

    fn unit_keys(&self, a: Addon) -> Vec<String> {
        numbered(&addonpage::units(a, self.addons()).iter().map(|u| clean(&u.name)).collect::<Vec<_>>())
    }

    /// The id of an item (None: it has no name that lasts).
    pub(super) fn item_id(&self, it: &Item) -> Option<String> {
        Some(match it {
            Item::Counts => "counts".into(),
            Item::Vram => "vram".into(),
            Item::Sec(s) => format!("sec|{}", SECS.iter().find(|x| x.0 == *s)?.1),
            Item::Chart(d) => format!("chart|{}", self.dev_key(*d)?),
            Item::Part(d) => format!("part|{}", self.dev_key(*d)?),
            Item::Card(d, c) => format!("card|{}|{}", self.dev_key(*d)?, card_key(*c)?),
            Item::Fact(d, c, k) => format!("fact|{}|{}|{}", self.dev_key(*d)?, card_key(*c)?, clean(k)),
            Item::Drive(n) => format!("drive|{}", self.dev_key(Dev::Disk(*n))?),
            Item::Screen(i) => format!("screen|{}", self.dev_key(Dev::Display(*i))?),
            Item::Net(i) => {
                let a = self.det.adapters.get(*i)?;
                format!("net|{}", if a.guid.is_empty() { clean(&a.alias) } else { a.guid.clone() })
            }
            Item::Bt(i) => {
                let d = self.bt().get(*i)?;
                format!("bt|{}", if d.id.is_empty() { clean(&d.name) } else { clean(&d.id) })
            }
            Item::Addon(a) => format!("addon|{}", a.key()),
            Item::Unit(a, i) => format!("unit|{}|{}", a.key(), self.unit_keys(*a).get(*i)?),
            Item::Recent => "recent".into(),
        })
    }

    /// The item an id stands for; None when its device is not there now.
    pub(super) fn item_of(&self, id: &str) -> Option<Item> {
        let p: Vec<&str> = id.split('|').collect();
        let addon = |k: &str| ADDONS.iter().copied().find(|a| a.key() == k).filter(|a| self.addons_on.has(*a));
        Some(match p.as_slice() {
            ["counts"] => Item::Counts,
            ["vram"] if self.det.vram_total > 0 && self.snap.vram_used.is_some() => Item::Vram,
            ["sec", k] => {
                let s = SECS.iter().find(|x| x.1 == *k)?.0;
                let there = match s {
                    Sec::Gpu => self.has_gpu(),
                    Sec::Bt => self.has_bt(),
                    Sec::Addons => self.has_addons(),
                    _ => true,
                };
                if !there {
                    return None;
                }
                Item::Sec(s)
            }
            ["chart", d] => Item::Chart(self.dev_of(d)?),
            ["part", d] => Item::Part(self.dev_of(d)?),
            ["card", d, c] => Item::Card(self.dev_of(d)?, card_of(c)?),
            ["fact", d, c, k] => Item::Fact(self.dev_of(d)?, card_of(c)?, (*k).to_string()),
            ["drive", d] => match self.dev_of(d)? {
                Dev::Disk(n) => Item::Drive(n),
                _ => return None,
            },
            ["screen", d] => match self.dev_of(d)? {
                Dev::Display(i) => Item::Screen(i),
                _ => return None,
            },
            ["net", k] => Item::Net(self.det.adapters.iter().position(|a| a.guid == *k || a.guid.is_empty() && clean(&a.alias) == *k)?),
            ["bt", k] if self.bt_on => Item::Bt(self.bt().iter().position(|d| clean(&d.id) == *k || d.id.is_empty() && clean(&d.name) == *k)?),
            ["addon", k] => Item::Addon(addon(k)?),
            ["unit", a, k] => {
                let a = addon(a)?;
                Item::Unit(a, self.unit_keys(a).iter().position(|x| x == k)?)
            }
            ["recent"] => {
                addon("privacy")?;
                Item::Recent
            }
            _ => return None,
        })
    }

    /// The picked items from the settings.
    pub fn set_hover_more(&mut self, ids: &[String]) {
        self.hover_more = ids.iter().map(|x| intern(x)).collect();
    }

    /// The "show in hover" button of `it`: 24 px, ending at `right`, its top at `t`.
    pub(super) fn pin(&mut self, it: Item, right: i32, t: i32) {
        if let Some(id) = self.item_id(&it) {
            let b = self.sc(24);
            self.hits.push((Rect { l: right - b, t, r: right, b: t + b }, Hit::HoverItem(intern(&id))));
        }
    }

    /// The same at a card's top right corner, on its title line.
    pub(super) fn pin_card(&mut self, it: Item, r: Rect) {
        self.pin(it, r.r - self.sc(12), r.t + self.sc(12));
    }

    /// The buttons on a card's facts (seen when the pointer is on the fact, or when it is picked).
    pub(super) fn pin_facts(&mut self, d: Dev, c: Card, r: Rect) {
        for (tile, k) in self.fact_rects(c, r) {
            let Some(id) = self.item_id(&Item::Fact(d, c, k.to_string())) else { continue };
            let n = intern(&id);
            let b = self.sc(24);
            self.fact_tiles.push((tile, n));
            self.hits.push((Rect { l: tile.r - b - self.sc(2), t: tile.t + self.sc(1), r: tile.r - self.sc(2), b: tile.t + self.sc(1) + b }, Hit::HoverFact(n)));
        }
    }
}

/// One drawn piece of the hover window: an item, two small ones side by side, or a run of facts.
struct Block {
    items: Vec<Item>,
    r: Rect,
}

/// Space between blocks and card padding of a run of facts (DIP).
const GAP: i32 = 8;
const FACT_PAD: i32 = 10;
/// Chart and part card heights (DIP).
const CHART_H: i32 = 180;
const PART_H: i32 = 170;

/// The picked items as the hover window draws them.
pub struct Board {
    m: Monitor,
    fonts: Option<(u32, crate::look::Look, crate::settings_ui::Fonts)>,
    blocks: Vec<Block>,
    /// Extra history of each device shown (the page keeps only the open one's).
    hist: HashMap<Dev, HashMap<String, VecDeque<f32>>>,
    /// Content height, px (0 = nothing to show).
    pub h: i32,
    /// The screen whose refresh is measured while the window is open.
    pub screen: Option<u32>,
}

impl Default for Board {
    fn default() -> Self {
        let mut m = Monitor::new();
        m.in_hover = true;
        m.view = None;
        m.motion = false;
        Board { m, fonts: None, blocks: Vec::new(), hist: HashMap::new(), h: 0, screen: None }
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        if let Some((_, _, f)) = self.fonts.take() {
            f.free();
        }
    }
}

fn half(m: &Monitor, it: &Item) -> bool {
    match it {
        Item::Vram => true,
        Item::Bt(i) => m.bt().get(*i).is_some_and(|d| !btpage::per_bud(d)),
        _ => false,
    }
}

/// Where a click on the item goes (None = the overview).
fn dev_for(it: &Item) -> Option<Dev> {
    match it {
        Item::Counts => None,
        Item::Vram => Some(Dev::Gpu),
        Item::Sec(s) => match s {
            Sec::Cpu => Some(Dev::Cpu),
            Sec::Mem => Some(Dev::Mem),
            Sec::Gpu => Some(Dev::Gpu),
            Sec::Net => Some(Dev::Net),
            Sec::Bt => Some(Dev::Bluetooth),
            Sec::Addons => Some(Dev::Addons),
            _ => None,
        },
        Item::Chart(d) | Item::Part(d) | Item::Card(d, _) | Item::Fact(d, ..) => Some(*d),
        Item::Drive(n) => Some(Dev::Disk(*n)),
        Item::Screen(i) => Some(Dev::Display(*i)),
        Item::Net(_) => Some(Dev::Net),
        Item::Bt(_) => Some(Dev::Bluetooth),
        Item::Addon(_) | Item::Unit(..) | Item::Recent => Some(Dev::Addons),
    }
}

impl Board {
    /// Take the sample the app just made (once per sample).
    pub fn feed(&mut self, a: &App) {
        let m = &mut self.m;
        m.ms = a.m.s.interval_ms.max(100) as usize;
        m.bt_on = a.m.s.mod_bluetooth;
        m.addons_on = a.m.s.addons_on();
        m.icon_picks = [a.m.s.icon_mem, a.m.s.icon_gpu, a.m.s.icon_disk, a.m.s.icon_eth, a.m.s.icon_wifi, a.m.s.icon_net];
        m.warn = a.m.s.warn_pct;
        m.crit = a.m.s.crit_pct;
        m.range = a.popup_range;
        m.snap = a.m.snap.clone();
        m.det = a.detail().clone();
        let copy = |x: Metric| a.m.hist[x.idx()].iter().copied().collect::<Vec<f32>>();
        m.h_cpu = copy(Metric::Cpu);
        m.h_ram = copy(Metric::Ram);
        m.h_gpu = copy(Metric::Gpu);
        m.h_vram = copy(Metric::Vram);
        m.h_dact = copy(Metric::DiskActive);
        m.h_down = copy(Metric::Down);
        m.h_up = copy(Metric::Up);
        (m.days, m.month) = usage_days(a);
        if m.fed != a.m.samples {
            m.fed = a.m.samples;
            push_detail(&mut m.cores, &mut m.kern, &mut m.engines, &mut m.disks, &mut m.nets, &m.det);
            self.push_hist();
        }
    }

    /// One more sample of each shown device's own history.
    fn push_hist(&mut self) {
        let mut devs: Vec<Dev> = self.blocks.iter().flat_map(|b| &b.items).filter_map(dev_for).collect();
        devs.sort_by_key(|d| format!("{d:?}"));
        devs.dedup();
        self.hist.retain(|d, _| devs.contains(d));
        for d in devs {
            let mut h = self.hist.remove(&d).unwrap_or_default();
            std::mem::swap(&mut self.m.dp.hist, &mut h);
            if !matches!(d, Dev::Display(i) if self.m.det.deep.measured != Some(i)) {
                self.m.push_dev(d);
            }
            std::mem::swap(&mut self.m.dp.hist, &mut h);
            self.hist.insert(d, h);
        }
    }

    /// Lay the items out in a column `w` px wide; sets `h`.
    pub fn layout(&mut self, ids: &[String], dpi: u32, w: i32) {
        let look = crate::look::current();
        if self.fonts.as_ref().is_none_or(|f| f.0 != dpi || f.1 != look) {
            if let Some((_, _, f)) = self.fonts.take() {
                f.free();
            }
            let f = crate::settings_ui::Fonts::for_look(dpi, look);
            self.m.tab_font = f.view().small;
            self.m.semi_font = f.view().semi;
            (self.m.num_font, self.m.num_sm_font) = f.nums();
            self.fonts = Some((dpi, look, f));
        }
        self.m.dpi = dpi;
        self.blocks.clear();
        let mut items: Vec<Item> = ids.iter().filter_map(|id| self.m.item_of(id)).collect();
        items.retain(|it| self.shows(it));
        self.screen = items.iter().find_map(|it| match it {
            Item::Screen(i) | Item::Chart(Dev::Display(i)) | Item::Card(Dev::Display(i), _) | Item::Fact(Dev::Display(i), ..) => Some(*i),
            _ => None,
        });
        let gap = self.m.sc(GAP);
        let mut y = 0;
        let mut i = 0;
        while i < items.len() {
            if matches!(items[i], Item::Fact(..)) {
                let n = items[i..].iter().take_while(|x| matches!(x, Item::Fact(..))).count();
                let h = self.facts_h(n);
                self.blocks.push(Block { items: items[i..i + n].to_vec(), r: Rect { l: 0, t: y, r: w, b: y + h } });
                y += h + gap;
                i += n;
                continue;
            }
            // Two small cards in a row share the width; a lone one takes it all.
            if half(&self.m, &items[i]) && items.get(i + 1).is_some_and(|n| half(&self.m, n)) {
                let cw = (w - gap) / 2;
                let h = self.height(&items[i], cw).max(self.height(&items[i + 1], cw));
                self.blocks.push(Block { items: vec![items[i].clone()], r: Rect { l: 0, t: y, r: cw, b: y + h } });
                self.blocks.push(Block { items: vec![items[i + 1].clone()], r: Rect { l: cw + gap, t: y, r: w, b: y + h } });
                y += h + gap;
                i += 2;
                continue;
            }
            let h = self.height(&items[i], w);
            self.blocks.push(Block { items: vec![items[i].clone()], r: Rect { l: 0, t: y, r: w, b: y + h } });
            y += h + gap;
            i += 1;
        }
        self.h = (y - gap).max(0);
    }

    /// The item has something to draw (a fact still reported, a part with a card).
    fn shows(&mut self, it: &Item) -> bool {
        match it {
            Item::Part(d) => {
                self.m.view = Some(*d);
                let ok = self.m.part_info().is_some();
                self.m.view = None;
                ok
            }
            Item::Fact(d, c, k) => self.fact(*d, *c, k).is_some(),
            _ => true,
        }
    }

    /// A fact's value now.
    fn fact(&mut self, d: Dev, c: Card, k: &str) -> Option<String> {
        self.m.view = Some(d);
        let v = self.m.card_facts(c).into_iter().find(|x| clean(x.0) == k).map(|x| x.1);
        self.m.view = None;
        v
    }

    fn facts_h(&self, n: usize) -> i32 {
        let rows = n.div_ceil(2) as i32;
        self.m.sc(2 * FACT_PAD) + rows * self.m.sc(48) + (rows - 1) * self.m.sc(8)
    }

    fn height(&mut self, it: &Item, w: i32) -> i32 {
        let m = &mut self.m;
        match it {
            Item::Counts => self.facts_h(4),
            Item::Vram => m.sc(150),
            Item::Sec(s) => m.need_h(*s, w),
            Item::Chart(_) => m.sc(CHART_H),
            Item::Part(_) => m.sc(PART_H),
            Item::Card(d, c) => {
                m.view = Some(*d);
                let h = m.card_h(*c, w);
                m.view = None;
                h
            }
            Item::Fact(..) => self.facts_h(1),
            Item::Drive(_) => m.drive_card_h() - m.sc(22),
            Item::Screen(_) => m.screen_card_h() - m.sc(22),
            Item::Net(_) => m.sc(16 + 72 + 8),
            Item::Bt(_) => m.sc(btpage::TILE_H),
            Item::Addon(_) => m.sc(addonpage::TILE_H),
            Item::Unit(..) => m.sc(addonpage::CARD_H),
            Item::Recent => m.sc(46) + addonpage::recent_rows(m.addons()).len().max(1) as i32 * m.sc(30) + m.sc(8),
        }
    }

    /// Draw the blocks that meet `lim` with the column's top left at (x, y). Returns what each
    /// shown block opens when clicked.
    pub fn draw(&mut self, cv: &mut Canvas, x: i32, y: i32, lim: Rect, dark: bool, hover: Option<(i32, i32)>) -> Vec<(Rect, Option<Dev>)> {
        let col = crate::settings_ui::view_colors(dark);
        let Some(f) = self.fonts.as_ref().map(|f| f.2.view()) else { return Vec::new() };
        let mut out = Vec::new();
        let blocks = std::mem::take(&mut self.blocks);
        for b in &blocks {
            let r = Rect { l: b.r.l + x, t: b.r.t + y, r: b.r.r + x, b: b.r.b + y };
            if r.b <= lim.t || r.t >= lim.b {
                continue;
            }
            let Some(first) = b.items.first() else { continue };
            let dev = dev_for(first);
            out.push((r, dev));
            self.draw_block(cv, &b.items, r, &f, &col);
            if hover.is_some_and(|(hx, hy)| r.contains(hx, hy)) {
                let rad = self.m.scf(crate::look::current_card_radius() as f32);
                cv.stroke_round(r, rad, col.card_border.mix(col.dim, 0.55));
            }
        }
        self.blocks = blocks;
        out
    }

    fn draw_block(&mut self, cv: &mut Canvas, items: &[Item], r: Rect, f: &Fonts, col: &Colors) {
        let Some(it) = items.first() else { return };
        // What the page's drawing code reads: the device on "its page" and that device's history.
        let dev = match it {
            Item::Chart(d) | Item::Part(d) | Item::Card(d, _) => Some(*d),
            Item::Screen(i) if self.m.det.deep.measured == Some(*i) => Some(Dev::Display(*i)),
            Item::Addon(_) => Some(Dev::Addons),
            _ => None,
        };
        if matches!(it, Item::Fact(..) | Item::Counts) {
            let list: Vec<(String, String)> = if *it == Item::Counts {
                let (s, d) = (&self.m.snap, &self.m.det);
                vec![
                    ("UP TIME".into(), fmt::duration(s.uptime_secs)),
                    ("PROCESSES".into(), if d.processes > 0 { d.processes.to_string() } else { s.proc_count.to_string() }),
                    ("THREADS".into(), group(d.threads as u64)),
                    ("HANDLES".into(), group(d.handles as u64)),
                ]
            } else {
                items
                    .iter()
                    .filter_map(|x| match x {
                        Item::Fact(d, c, k) => Some((format!("{} \u{00B7} {k}", self.m.fact_owner(*d)), self.fact(*d, *c, k).unwrap_or_else(|| "--".into()))),
                        _ => None,
                    })
                    .collect()
            };
            let d = draw_for(&self.m, f, col);
            d.card(cv, r);
            let p = d.s(FACT_PAD);
            let list: Vec<(&str, String)> = list.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            d.kv_grid(cv, r.l + p, r.t + p, r.w() - 2 * p, if list.len() == 1 { 1 } else { 2 }, &list);
            return;
        }
        if let Some(d) = dev {
            self.m.view = Some(d);
            std::mem::swap(&mut self.m.dp.hist, self.hist.entry(d).or_default());
        }
        if matches!(it, Item::Chart(_)) {
            self.m.dp.chart = r;
        }
        let d = draw_for(&self.m, f, col);
        match it {
            Item::Vram => d.vital(cv, Vit::Vram, r),
            Item::Sec(s) => {
                d.card(cv, r);
                match s {
                    Sec::Cpu => d.cpu(cv, r),
                    Sec::Mem => d.mem(cv, r),
                    Sec::Gpu => d.gpu(cv, r),
                    Sec::Disk => d.disks(cv, r),
                    Sec::Net => d.nets(cv, r),
                    Sec::Sys => d.system(cv, r),
                    Sec::Bt => d.bt_card(cv, r),
                    Sec::Addons => d.addons_card(cv, r),
                    Sec::Procs => {}
                }
            }
            Item::Chart(_) => d.hero_chart(cv, r),
            Item::Part(_) => d.part_card(cv, r),
            Item::Card(_, c) => {
                d.card(cv, r);
                d.dev_card(cv, *c, r);
            }
            Item::Drive(n) => d.drive_card(cv, *n, r, r),
            Item::Screen(i) => d.screen_card(cv, *i, r, r),
            Item::Net(i) => {
                d.card(cv, r);
                d.adapter_row(cv, *i, r.l + d.s(16), r.r - d.s(16), r.t + d.s(14));
            }
            Item::Bt(i) => {
                if let Some(x) = self.m.bt().get(*i) {
                    d.bt_icon_tile(cv, x, r);
                }
            }
            Item::Addon(a) => d.addon_tile(cv, *a, self.m.addons(), r),
            Item::Unit(a, i) => {
                if let Some(u) = addonpage::units(*a, self.m.addons()).get(*i) {
                    d.card(cv, r);
                    d.unit_card(cv, *a, u, r);
                }
            }
            Item::Recent => {
                d.card(cv, r);
                d.recent_card(cv, self.m.addons(), r);
            }
            Item::Counts | Item::Fact(..) => {}
        }
        if let Some(d) = dev {
            std::mem::swap(&mut self.m.dp.hist, self.hist.entry(d).or_default());
            self.m.view = None;
        }
    }
}

fn draw_for<'a>(m: &'a Monitor, f: &'a Fonts, col: &Colors) -> Draw<'a> {
    Draw { m, f, col: *col, dx: 0, dy: 0, hot: None, track: col.line, sub: col.fg.with_a(if col.dark { 10 } else { 14 }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Look;
    use crate::sensors::deep::addons::{Addons, On, Zone};
    use crate::sensors::deep::bluetooth::{BtDevice, Kind};
    use crate::settings::Settings;
    use std::sync::Arc;

    /// A PC with a bit of everything: 16 cores, GPU, 2 drives, 2 screens of the same model, 2
    /// adapters, earbuds with per-bud levels, a mouse, every add-on on.
    pub(super) fn machine() -> Monitor {
        let mut m = Monitor::new();
        m.view = None;
        m.det.core_pct = (0..16).map(|i| i as f32 * 6.0).collect();
        m.det.logical = 16;
        m.det.cores = 8;
        m.det.base_mhz = 4200.0;
        m.det.cpu_name = "AMD Ryzen 7 9700X 8-Core Processor".into();
        m.det.engines = vec![("3D".into(), 41.0), ("Copy".into(), 2.0), ("VideoDecode".into(), 0.0)];
        m.det.vram_total = 16 << 30;
        m.det.gpu_name = "NVIDIA GeForce RTX 5080".into();
        m.det.commit = 30 << 30;
        m.det.commit_limit = 80 << 30;
        m.det.procs = (0..300).map(|i| ProcRow { pid: 100 + i, name: format!("process{i}.exe"), cpu: i as f32 / 100.0, mem: u64::from(i) << 20, io: f64::from(i) * 1e3, gpu: 0.0, threads: 8 }).collect();
        m.snap.cpu = 23.0;
        m.snap.ram_pct = 44.0;
        m.snap.ram_total = 64 << 30;
        m.snap.ram_used = 28 << 30;
        m.snap.gpu = Some(41.0);
        m.snap.vram_used = Some(5 << 30);
        m.snap.gpu_temp = Some(61.0);
        m.snap.battery = Some(crate::sensors::Battery { percent: 80, charging: false, on_ac: true, secs_left: None });
        m.det.disks = (0..2).map(|i| crate::sensors::detail::DiskStat { name: format!("Disk {i}"), num: Some(i), active: 12.0, read: 4e6, write: 1e6, ..Default::default() }).collect();
        m.det.disks[0].letters = "C: D:".into();
        m.det.adapters = vec![
            crate::sensors::detail::NetStat { guid: "{aa}".into(), alias: "Ethernet".into(), connected: true, down: 2e6, up: 3e5, link_bps: 2_500_000_000, ..Default::default() },
            crate::sensors::detail::NetStat { guid: "{bb}".into(), alias: "Wi-Fi".into(), wifi: true, ..Default::default() },
        ];
        let hw = Arc::make_mut(&mut m.det.hw);
        hw.os = "Windows 11 Pro".into();
        hw.host = "MINIPC".into();
        hw.drives = (0..2).map(|i| crate::sensors::hw::Drive { num: i, model: format!("Samsung 990 PRO {i}"), bus: "NVMe".into(), ssd: Some(true), size: 2 << 40, ..Default::default() }).collect();
        hw.vols = ["C:", "D:"].iter().map(|l| crate::sensors::hw::Vol { letter: (*l).into(), label: "Data".into(), total: 900 << 30, free: 300 << 30, disk: Some(0), ..Default::default() }).collect();
        hw.displays = (0..2).map(|i| crate::sensors::hw::Display { name: "LG ULTRAGEAR".into(), w: 2560, h: 1440, hz: 165.0, link: "DisplayPort".into(), primary: i == 0 }).collect();
        let bt = |id: &str, name: &str, kind: Kind| BtDevice { id: id.into(), name: name.into(), kind, connected: true, ..Default::default() };
        m.det.deep.bt = Arc::new(vec![
            BtDevice { left: Some(80), right: Some(75), case: Some(40), ..bt("{buds}", "WF-C510", Kind::Earbuds) },
            BtDevice { battery: Some(75), ..bt("{mx}", "MX Master 4", Kind::Mouse) },
            BtDevice { battery: Some(60), ..bt("{kb}", "MX Keys", Kind::Keyboard) },
        ]);
        m.addons_on = On([true; 4]);
        m.det.deep.addons = Arc::new(Addons {
            on: m.addons_on,
            zones: vec![Zone { name: "TZ00".into(), celsius: 48.0, limit_pct: Some(100.0), reasons: Some(0) }],
            usb: (0..2)
                .map(|_| crate::sensors::deep::speed::UsbDev { name: "USB drive".into(), kind: crate::sensors::deep::speed::UsbKind::Storage, can_ss: true, runs_ss: true, can_ssp: false, runs_ssp: false, uas: true, speed: 3 })
                .collect(),
            ..Default::default()
        });
        m.h_cpu = (0..600).map(|i| 30.0 + 20.0 * (i as f32 / 20.0).sin()).collect();
        m.h_ram = m.h_cpu.clone();
        m.h_gpu = m.h_cpu.clone();
        m.h_vram = m.h_cpu.iter().map(|v| v * 1e8).collect();
        m.h_down = m.h_cpu.iter().map(|v| v * 1e5).collect();
        m.h_up = m.h_cpu.iter().map(|v| v * 2e4).collect();
        m.days = vec![(3 << 30, 1 << 30); 14];
        m
    }

    fn ready(m: &mut Monitor, dpi: u32) -> crate::settings_ui::Fonts {
        let fs = crate::settings_ui::Fonts::for_look(dpi, Look::Lime);
        m.tab_font = fs.view().small;
        m.semi_font = fs.view().semi;
        (m.num_font, m.num_sm_font) = fs.nums();
        m.dpi = dpi;
        fs
    }

    /// Ids of every button on every Monitor page.
    fn all_ids(m: &mut Monitor, w: i32) -> Vec<(Option<Dev>, String)> {
        let mut out: Vec<(Option<Dev>, String)> = Vec::new();
        let mut pages: Vec<Option<Dev>> = vec![None];
        pages.extend([Dev::Cpu, Dev::Mem, Dev::Gpu, Dev::Disk(0), Dev::Disk(1), Dev::Display(0), Dev::Display(1), Dev::Net, Dev::Battery, Dev::Bluetooth].map(Some));
        pages.extend(std::iter::repeat_n(Some(Dev::Addons), 5));
        let mut open = ADDONS.iter().copied().map(Some).collect::<Vec<_>>();
        for p in pages {
            m.close_dev();
            if let Some(d) = p {
                m.open_dev(d);
            }
            if p == Some(Dev::Addons) {
                m.addon_open = open.pop().flatten();
            }
            m.layout(m.dpi, 0, w, 0);
            for (_, h) in &m.hits {
                if let Hit::HoverItem(n) | Hit::HoverFact(n) = h {
                    out.push((p, name(*n)));
                }
            }
        }
        m.close_dev();
        out
    }

    /// Every card, chart, device and fact on every page has a button, its id says which item it
    /// is on any later run, and settings keep it.
    #[test]
    fn every_page_has_buttons_and_ids_last() {
        let mut m = machine();
        let fs = ready(&mut m, 96);
        let ids = all_ids(&mut m, 1400);
        for p in [None, Some(Dev::Cpu), Some(Dev::Mem), Some(Dev::Gpu), Some(Dev::Disk(0)), Some(Dev::Display(1)), Some(Dev::Net), Some(Dev::Battery), Some(Dev::Bluetooth), Some(Dev::Addons)] {
            let n = ids.iter().filter(|x| x.0 == p).count();
            println!("{p:?}: {n} buttons");
            assert!(n >= 3, "{p:?} has {n} buttons");
        }
        let has = |k: &str| ids.iter().any(|x| x.1 == k);
        for k in [
            "bt|{buds}", "bt|{mx}", "bt|{kb}", "drive|drive:C", "drive|drive:#Samsung 990 PRO 1", "screen|screen:LG ULTRAGEAR", "screen|screen:LG ULTRAGEAR~2", "net|{aa}", "net|{bb}", "counts", "vram",
            "sec|cpu", "sec|memory", "sec|gpu", "sec|disks", "sec|network", "sec|bluetooth", "sec|addons", "sec|pc", "chart|cpu", "chart|memory", "chart|gpu", "chart|net", "chart|battery", "chart|drive:C",
            "chart|screen:LG ULTRAGEAR", "part|cpu", "part|gpu", "card|cpu|cores", "card|cpu|apps-cpu", "card|memory|sticks", "card|gpu|engines", "card|drive:C|drive-health", "card|net|path", "card|battery|now",
            "fact|cpu|power|DPC", "fact|cpu|chip|BASE SPEED", "fact|memory|commit|HARD FAULTS", "fact|drive:C|drive-facts|RESPONSE", "addon|usb", "addon|privacy", "addon|thermal", "addon|reboot", "unit|usb|USB drive",
            "unit|usb|USB drive~2", "unit|thermal|Zone TZ00", "unit|privacy|Microphone", "unit|privacy|Camera", "recent",
        ] {
            // DPC needs a counter value to be listed.
            if k == "fact|cpu|power|DPC" {
                continue;
            }
            assert!(has(k), "no button for {k}");
        }
        // Every card a page shows is covered (all but the folder scan and the admin offer).
        for d in [Dev::Cpu, Dev::Mem, Dev::Gpu, Dev::Disk(0), Dev::Display(0), Dev::Net, Dev::Battery] {
            m.open_dev(d);
            for c in m.cards_for(d) {
                let k = m.item_id(&Item::Card(d, c));
                match c {
                    Card::Space | Card::Admin => assert!(k.is_none()),
                    _ => assert!(has(&k.unwrap()), "{d:?} {c:?} has no button"),
                }
            }
        }
        m.close_dev();
        // Ids survive a save and a load, and mean the same item on the "next run".
        let mut s = Settings::default();
        for (_, id) in &ids {
            if !s.hover_more.contains(id) {
                s.hover_flip(id);
            }
        }
        let again = Settings::from_text(&s.to_text());
        assert_eq!(again.hover_more, s.hover_more);
        let next = machine();
        for id in &again.hover_more {
            let it = next.item_of(id).unwrap_or_else(|| panic!("{id} not found again"));
            assert_eq!(next.item_id(&it).as_deref(), Some(id.as_str()));
        }
        println!("{} items in all", again.hover_more.len());
        fs.free();
    }

    /// Order of devices does not matter, and one that is gone is skipped without a trace.
    #[test]
    fn missing_devices_are_skipped() {
        let mut m = machine();
        Arc::make_mut(&mut m.det.deep.bt).reverse();
        m.det.adapters.reverse();
        let Some(Item::Bt(i)) = m.item_of("bt|{mx}") else { panic!("mouse not found") };
        assert_eq!(m.bt()[i].name, "MX Master 4");
        assert_eq!(m.item_of("net|{bb}"), Some(Item::Net(0)));
        m.det.deep.bt = Arc::default();
        m.det.adapters.clear();
        m.det.disks.clear();
        for id in ["bt|{mx}", "net|{aa}", "drive|drive:C", "card|drive:C|drive-health", "fact|drive:C|drive-facts|MODEL", "nonsense", "card|cpu|nonsense", ""] {
            assert_eq!(m.item_of(id), None, "{id}");
        }
        m.bt_on = false;
        assert_eq!(m.item_of("bt|{mx}"), None);
        let mut b = Board::default();
        b.m = m;
        b.layout(&["bt|{mx}".into(), "nonsense".into()], 96, 368);
        assert_eq!((b.h, b.blocks.len()), (0, 0));
    }

    /// The sensor thread is asked only for what the picked items show.
    #[test]
    fn only_what_is_picked_is_read() {
        let ids = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(needs(&[], None), Needs::default());
        assert_eq!(needs(&ids(&["net|{aa}", "counts", "vram"]), None), Needs { detail: true, ..Needs::default() });
        assert_eq!(needs(&ids(&["bt|{mx}"]), None), Needs { detail: true, bt: true, ..Needs::default() });
        let n = needs(&ids(&["card|net|path"]), None);
        assert!(n.ping && n.st && !n.app_net && !n.net);
        assert!(needs(&ids(&["card|drive:C|drive-apps"]), None).app_disk);
        assert!(!needs(&ids(&["card|drive:C|drive-health"]), None).app_disk);
        assert_eq!(needs(&ids(&["chart|screen:LG"]), Some(1)).screen, Some(1));
        assert!(needs(&ids(&["unit|usb|x"]), None).addons);
    }

    fn board(dpi: u32, ids: &[String]) -> Board {
        let mut b = Board::default();
        b.m = machine();
        b.m.in_hover = true;
        for _ in 0..60 {
            let d = b.m.det.clone();
            push_detail(&mut b.m.cores, &mut b.m.kern, &mut b.m.engines, &mut b.m.disks, &mut b.m.nets, &d);
        }
        b.layout(ids, dpi, 368 * dpi as i32 / 96);
        b
    }

    /// Any number of items: one column, in order, nothing overlapping, as tall as it takes.
    #[test]
    fn no_limit_on_items() {
        let mut m = machine();
        let fs = ready(&mut m, 96);
        let mut ids: Vec<String> = Vec::new();
        for (_, id) in all_ids(&mut m, 1400) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        fs.free();
        assert!(ids.len() > 90, "{} items", ids.len());
        for dpi in [96, 144, 192] {
            let b = board(dpi, &ids);
            let shown: usize = b.blocks.iter().map(|x| x.items.len()).sum();
            assert_eq!(shown, ids.len(), "every item is in the window");
            assert!(b.h > 5000, "{} px", b.h);
            assert_eq!(b.blocks.last().unwrap().r.b, b.h);
            for p in b.blocks.windows(2) {
                let side = p[1].r.t == p[0].r.t && p[1].r.l > p[0].r.r;
                assert!(side || p[1].r.t > p[0].r.b, "{:?} then {:?}", p[0].items, p[1].items);
            }
        }
    }

    /// Frame times of the hover window's picked items: 1 full redraw a second, and the strip a
    /// scroll frame adds. Printed (run with --nocapture); a scroll frame must fit in 60 Hz.
    #[test]
    fn frame_times() {
        assert!(crate::fonts::ready(), "bundled fonts did not load");
        let mut m = machine();
        let fs = ready(&mut m, 144);
        let mut ids: Vec<String> = Vec::new();
        for (_, id) in all_ids(&mut m, 1400) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        fs.free();
        let mut b = board(144, &ids);
        let mut cv = Canvas::new();
        // A 1440 p screen at 150 %: the tallest the window gets there.
        let (w, h) = (368 * 144 / 96 + 36, 1360);
        cv.resize(w, h);
        let full = Rect { l: 0, t: 0, r: w, b: h };
        let time = |f: &mut dyn FnMut(i32), n: i32| {
            let mut v: Vec<f32> = (0..n)
                .map(|i| {
                    let t = std::time::Instant::now();
                    f(i);
                    t.elapsed().as_secs_f32() * 1000.0
                })
                .collect();
            v.sort_by(f32::total_cmp);
            (v.iter().sum::<f32>() / n as f32, v[(n as usize * 95 / 100).min(n as usize - 1)], v[n as usize - 1])
        };
        let span = b.h - h;
        // Warm the glyph caches as the first paint does.
        b.draw(&mut cv, 18, 0, full, true, None);
        let a = time(&mut |i| drop(b.draw(&mut cv, 18, -(span * i / 120), full, true, None)), 120);
        let mut y = 0;
        let s = time(
            &mut |_| {
                // 40 px a frame: a fast wheel spin.
                let d = 40;
                y = (y + d) % span;
                cv.shift_rows(full, -d);
                let strip = Rect { t: h - d, ..full };
                cv.set_limit(Some(strip));
                b.draw(&mut cv, 18, -y, strip, true, None);
                cv.set_limit(None);
            },
            400,
        );
        let l = time(&mut |_| b.layout(&ids, 144, 368 * 144 / 96), 50);
        println!("hover items {}: content {} px; full redraw avg {:.2} p95 {:.2} max {:.2} ms; scroll frame avg {:.2} p95 {:.2} max {:.2} ms; layout avg {:.2} ms", ids.len(), b.h, a.0, a.1, a.2, s.0, s.1, s.2, l.0);
        // Debug builds are not what ships.
        if !cfg!(debug_assertions) {
            assert!(s.1 < 16.6, "scroll frame p95 {:.2} ms", s.1);
        }
        // RESMON_SHOT_DIR: save what the window shows, to look at.
        if let Ok(dir) = std::env::var("RESMON_SHOT_DIR") {
            let mut cv = Canvas::new();
            let step = 3000;
            let save = |cv: &mut Canvas, file: String| {
                let (w, h) = (cv.w, cv.h);
                let px: Vec<u8> = cv.pixels().iter().flat_map(|p| p.to_le_bytes()).collect();
                let mut o: Vec<u8> = b"BM".to_vec();
                o.extend((54 + px.len() as u32).to_le_bytes());
                o.extend([0; 4]);
                o.extend(54u32.to_le_bytes());
                o.extend(40u32.to_le_bytes());
                o.extend(w.to_le_bytes());
                o.extend((-h).to_le_bytes());
                o.extend(1u16.to_le_bytes());
                o.extend(32u16.to_le_bytes());
                o.extend([0; 24]);
                o.extend(px);
                let _ = std::fs::write(format!("{dir}/{file}.bmp"), o);
            };
            for k in 0..(b.h + step - 1) / step {
                cv.resize(w, step);
                cv.clear(crate::look::tokens(true).bg);
                b.draw(&mut cv, 18, 8 - k * step, Rect { l: 0, t: 0, r: w, b: step }, true, None);
                save(&mut cv, format!("hover-{k}"));
            }
            // And the pages with their buttons, every other one picked.
            let mut m = machine();
            let fs = ready(&mut m, 96);
            for (k, id) in ids.iter().enumerate() {
                if k % 2 == 0 {
                    m.hover_more.insert(intern(id));
                }
            }
            for (file, p, layout) in [
                ("overview", None, 1), ("cpu", Some(Dev::Cpu), 1), ("drives", Some(Dev::Disk(0)), 1), ("displays", Some(Dev::Display(0)), 1), ("net", Some(Dev::Net), 1), ("bt-list", Some(Dev::Bluetooth), 0),
                ("bt-rack", Some(Dev::Bluetooth), 1), ("bt-hero", Some(Dev::Bluetooth), 2), ("addons", Some(Dev::Addons), 1),
            ] {
                m.close_dev();
                m.bt_layout = layout;
                m.addon_open = Some(Addon::Usb);
                if let Some(d) = p {
                    m.open_dev(d);
                }
                let h = m.layout(96, 16, 1184, 16) + 16;
                cv.resize(1200, h);
                cv.clear(crate::look::tokens(true).bg);
                m.draw(&mut cv, &fs.view(), &crate::settings_ui::view_colors(true), 0, 0, h, None);
                save(&mut cv, format!("page-{file}"));
            }
            fs.free();
        }
    }
}
