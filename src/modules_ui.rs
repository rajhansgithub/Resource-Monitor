//! Settings > Modules, drawn as a cartridge rack (direction B of the design).
//!
//! * Rack: a card holding one cartridge per module in the rack (built-ins, and add-ons that
//!   are installed or on their way), then two dashed empty slots. As many cartridges a row as
//!   fit at 128 epx or more, stretched to the row (`modules::rack_cols`).
//! * Shelf: add-ons that are not installed, one row each, with "Slot in".
//! * Detail: the selected cartridge: big glyph, name, live reading, controls, and on the right
//!   its prompt (admin, failed check), the download's progress, key facts, what it reads, its
//!   file, and "Hold to pull out" for a downloaded add-on.
//!
//! A child module of `settings_ui`: it lays out into the window's controls (`Kind::Mods`)
//! and paints with its palette and fonts. The state comes from `crate::modules` (pure).
//!
//! Cost: nothing runs while idle. The page refreshes its inputs on the app tick while it is
//! shown; a 300 ms timer runs only while an LED blinks (and animations are on) or a download
//! moves, and a blink repaints only the LEDs. The slot-in drop and the hold fill use the
//! window's frame clock while they run.

use super::{Fonts, Pal};
use crate::look::{Bars, Tokens};
use crate::modules::{self, Act, Ctl, Fail, File, Get, Id, Inputs, Kind as MKind, Led, Needs, State};
use crate::render::{measure_text, wrap_lines, Canvas, Rgba};
use crate::sensors::deep::addons::Addon;
use crate::sensors::deep::btmod;
use crate::util::Rect;
use std::time::Instant;

/// Hold "Hold to pull out" this long.
pub(super) const HOLD_S: f32 = 0.8;
/// The slot-in drop.
const SLOT_S: f32 = 0.55;
/// Cartridges: at least this wide (epx), this tall, this far apart.
const CART_MIN: i32 = 128;
const CART_H: i32 = 196;
const CART_GAP: i32 = 10;
const EMPTY_SLOTS: usize = 2;
/// The detail panel splits into two columns from this width (epx).
const DET_SPLIT: i32 = 720;

/// A clickable part of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    /// A cartridge (selects it). Holds its own control: a hit on that wins.
    Select(Id),
    Toggle(Id),
    Act(Id, Act),
    /// "Hold to pull out".
    Hold(Id),
}

/// Live Bluetooth facts for the readings.
#[derive(Clone, Debug, Default, PartialEq)]
struct BtFacts {
    paired: usize,
    connected: usize,
    /// Lowest level of a connected device (name, %).
    lowest: Option<(String, u8)>,
    /// AirPods / Beats from the helper: left, case, right.
    pods: Option<[Option<u8>; 3]>,
    apple: bool,
}

/// What the page knows, refreshed on the app tick.
#[derive(Clone, Debug, PartialEq)]
struct Snap {
    inputs: Inputs,
    file: btmod::FileStatus,
    bt: BtFacts,
}

struct Cart {
    id: Id,
    rect: Rect,
    st: State,
    ctl: Ctl,
    ctl_rect: Rect,
    name: Vec<String>,
    line: String,
    glyph: Rect,
    led: (i32, i32),
}

struct ShelfRow {
    id: Id,
    rect: Rect,
    btn: Rect,
    label: String,
    blurb: String,
}

struct Prompt {
    rect: Rect,
    bad: bool,
    title: &'static str,
    lines: Vec<String>,
    /// (rect, label, accent)
    buttons: Vec<(Rect, &'static str, bool)>,
}

struct SubBox {
    rect: Rect,
    title: &'static str,
    /// (text, mono)
    lines: Vec<(String, bool)>,
}

#[derive(Default)]
struct Detail {
    rect: Rect,
    glyph: Rect,
    name: (i32, i32),
    big: (i32, i32),
    big_s: String,
    unit: String,
    sub: Vec<String>,
    sub_y: i32,
    ctl: Option<(Rect, Ctl)>,
    hold: Option<Rect>,
    prompt: Option<Prompt>,
    /// Progress cells and the SHA-256 line under them.
    prog: Option<(Rect, i32, String)>,
    kv: Vec<(Rect, &'static str, String)>,
    subs: Vec<SubBox>,
}

pub(super) struct ModPage {
    snap: Option<Snap>,
    /// The add-on's download, shared with the Bluetooth page (`Monitor::bt_get`).
    pub get: btmod::GetState,
    pub sel: Id,
    pub admin_later: bool,
    /// "Hold to pull out" held since, and by the keyboard (else the mouse).
    pub hold: Option<(Instant, bool)>,
    /// A cartridge that just slotted in (drops into place).
    fresh: Option<(Id, Instant)>,
    /// LED blink phase (true = lit).
    pub blink: bool,
    /// The 300 ms timer runs.
    pub timer: bool,
    /// Bluetooth devices from the last run's cache, read when the page opens (the live list
    /// only exists while the Monitor page samples).
    bt_cache: Option<Vec<crate::sensors::deep::bluetooth::BtDevice>>,
    pub hits: Vec<(Rect, Hit)>,
    rack: Rect,
    rack_label: (i32, String),
    carts: Vec<Cart>,
    empties: Vec<Rect>,
    shelf_label: (i32, String),
    shelf: Vec<ShelfRow>,
    det: Detail,
    dpi: u32,
}

impl ModPage {
    pub fn new(get: btmod::GetState) -> ModPage {
        ModPage {
            snap: None,
            get,
            sel: modules::MODULES[0].id,
            admin_later: false,
            hold: None,
            fresh: None,
            blink: true,
            timer: false,
            bt_cache: None,
            hits: Vec::new(),
            rack: Rect::default(),
            rack_label: (0, String::new()),
            carts: Vec::new(),
            empties: Vec::new(),
            shelf_label: (0, String::new()),
            shelf: Vec::new(),
            det: Detail::default(),
            dpi: 96,
        }
    }

    fn sc(&self, v: i32) -> i32 {
        (v * self.dpi as i32 + 48) / 96
    }

    /// The page came on screen: read everything fresh (the Bluetooth cache too).
    pub fn shown(&mut self) {
        self.snap = None;
        self.bt_cache = None;
    }

    /// Before a layout: read everything when nothing is known yet, else just take the
    /// window's draft switches (no app access in the middle of a settings apply).
    pub fn prepare(&mut self, a: Option<&crate::app::App>, bt_on: bool, extras_on: bool, addons: [bool; 4]) {
        match &mut self.snap {
            Some(s) => {
                s.inputs.bt_on = bt_on;
                s.inputs.extras_on = extras_on;
                s.inputs.addons = addons;
                s.inputs.admin_later = self.admin_later;
            }
            None => {
                self.refresh(a, bt_on, extras_on, addons);
            }
        }
    }

    /// Read the inputs again (the app tick, a timer beat, after an action). `bt_on` /
    /// `extras_on` are the window's draft switches. Returns true when anything shown changed.
    pub fn refresh(&mut self, a: Option<&crate::app::App>, bt_on: bool, extras_on: bool, addons: [bool; 4]) -> bool {
        use std::sync::OnceLock;
        static ELEVATED: OnceLock<bool> = OnceLock::new();
        let elevated = *ELEVATED.get_or_init(crate::sensors::deep::reader::elevated);
        let fs = btmod::file_status();
        let file = match (&fs.path, fs.trusted) {
            (None, _) => File::Missing,
            (Some(_), true) => File::Trusted { installer: fs.installer },
            (Some(_), false) => File::Stale { installer: fs.installer },
        };
        let get = match self.get.lock().map(|g| g.clone()).unwrap_or_default() {
            btmod::Get::Working => match btmod::progress() {
                (_, true) => Get::Checking,
                (f, false) => Get::Downloading(f),
            },
            btmod::Get::Failed(e, _) => Get::Failed(Fail::of(&e)),
            btmod::Get::Idle | btmod::Get::Done => Get::Idle,
        };
        let bt = self.bt_facts(a);
        let inputs = Inputs {
            elevated,
            bt_on,
            extras_on,
            file,
            get,
            running: btmod::running(),
            apple: bt.apple,
            admin_later: self.admin_later,
            addons,
        };
        let snap = Snap { inputs, file: fs, bt };
        if self.snap.as_ref() == Some(&snap) {
            return false;
        }
        // An add-on that was on its way and is now in: it slots in (and is selected).
        if let Some(old) = &self.snap {
            for m in modules::MODULES.iter().filter(|m| m.kind == MKind::AddOn) {
                let was = modules::state(m.id, &old.inputs);
                let now = modules::state(m.id, &snap.inputs);
                let arriving = matches!(was, State::Downloading(_) | State::Checking | State::Shelf | State::UpdateDue);
                let arrived = matches!(snap.inputs.file, File::Trusted { .. }) && !matches!(now, State::Downloading(_) | State::Checking);
                if arriving && arrived && was != now {
                    self.fresh = Some((m.id, Instant::now()));
                    self.sel = m.id;
                }
            }
        }
        self.snap = Some(snap);
        true
    }

    fn bt_facts(&mut self, a: Option<&crate::app::App>) -> BtFacts {
        use crate::sensors::deep::bluetooth::BtDevice;
        let live: Option<std::sync::Arc<Vec<BtDevice>>> = a.map(|a| a.detail().deep.bt.clone()).filter(|l| !l.is_empty());
        let cached;
        let list: &[BtDevice] = match &live {
            Some(l) => l,
            None => {
                cached = self.bt_cache.get_or_insert_with(crate::sensors::deep::bluetooth::load_cache);
                cached
            }
        };
        let level = |d: &BtDevice| match (d.left, d.right) {
            (Some(l), Some(r)) => Some(l.min(r)),
            _ => d.battery.or(d.left).or(d.right),
        };
        let lowest = list.iter().filter(|d| d.connected).filter_map(|d| level(d).map(|l| (d.name.clone(), l))).min_by_key(|x| x.1);
        let pods = list
            .iter()
            .filter(|d| btmod::is_apple(d) && (d.left.is_some() || d.right.is_some()))
            .map(|d| [d.left, d.case, d.right])
            .next();
        BtFacts {
            paired: list.len(),
            connected: list.iter().filter(|d| d.connected).count(),
            lowest,
            pods,
            apple: list.iter().any(btmod::is_apple),
        }
    }

    /// Something blinks (the LEDs need the slow timer).
    pub fn blinking(&self) -> bool {
        self.carts.iter().any(|c| c.st.busy())
    }

    /// A download is moving (its bar needs the slow timer).
    pub fn downloading(&self) -> bool {
        self.carts.iter().any(|c| matches!(c.st, State::Downloading(_) | State::Checking))
    }

    /// The frame clock is needed (slot-in drop, hold fill).
    pub fn animating(&self, motion: bool) -> bool {
        self.hold.is_some() || (motion && self.fresh.is_some_and(|(_, t)| t.elapsed().as_secs_f32() < SLOT_S))
    }

    /// LED dots of the cartridges (content coordinates), for a blink-only repaint.
    pub fn led_rects(&self) -> Vec<Rect> {
        let d = self.sc(10);
        self.carts.iter().filter(|c| c.st.busy()).map(|c| Rect { l: c.led.0 - d, t: c.led.1 - d, r: c.led.0 + d, b: c.led.1 + d }).collect()
    }

    /// Hold progress 0..1.
    pub fn hold_frac(&self) -> f32 {
        self.hold.map_or(0.0, |(t, _)| (t.elapsed().as_secs_f32() / HOLD_S).min(1.0))
    }

    /// Corner radius of the focus ring around hit `i`.
    pub fn ring_rad(&self, i: usize, r_card: i32, r_ctl: i32) -> f32 {
        match self.hits.get(i).map(|h| h.1) {
            Some(Hit::Select(_)) => self.sc(r_card) as f32 * 0.6,
            Some(Hit::Toggle(_)) => self.sc(10) as f32,
            _ => self.sc(r_ctl.min(99)) as f32,
        }
    }

    pub fn is_container(&self, i: usize) -> bool {
        matches!(self.hits.get(i), Some((_, Hit::Select(_))))
    }

    /// A stable id for hit `i` (so the focus survives a relayout).
    pub fn key(&self, i: usize) -> i32 {
        let Some(&(_, h)) = self.hits.get(i) else { return 0 };
        let m = |id: Id| modules::MODULES.iter().position(|x| x.id == id).unwrap_or(0) as i32 * 16;
        // Controls of the detail panel are keyed apart from the cartridge's own.
        let in_det = |r: Rect| self.det.rect.contains(r.l, r.t);
        let r = self.hits[i].0;
        let base = if in_det(r) { 8 } else { 0 };
        match h {
            Hit::Select(id) => m(id),
            Hit::Toggle(id) => m(id) + base + 1,
            Hit::Act(id, Act::Get) => m(id) + base + 2 + if self.shelf.iter().any(|s| s.btn == r) { 4 } else { 0 },
            Hit::Act(id, Act::Admin) => m(id) + base + 3,
            Hit::Act(id, Act::Later) => m(id) + base + 4,
            Hit::Hold(id) => m(id) + base + 5,
        }
    }

    // ------------------------------------------------------------------ layout

    /// Lay the page out from content y `y` between `l` and `r`; returns the bottom.
    pub fn layout(&mut self, f: &Fonts, dpi: u32, l: i32, r: i32, y: i32) -> i32 {
        self.dpi = dpi;
        self.hits.clear();
        self.carts.clear();
        self.empties.clear();
        self.shelf.clear();
        let Some(snap) = self.snap.clone() else {
            self.det = Detail::default();
            return y;
        };
        let size = snap.file.path.as_ref().map(|_| snap.file.size);
        let lh = |font| measure_text(font, "Ag").1;

        // ---- rack
        let pad = self.sc(14);
        let in_rack: Vec<(Id, State)> = modules::MODULES.iter().map(|m| (m.id, modules::state(m.id, &snap.inputs))).filter(|(_, s)| s.in_rack()).collect();
        let on_shelf: Vec<Id> = modules::MODULES.iter().filter(|m| !modules::state(m.id, &snap.inputs).in_rack()).map(|m| m.id).collect();
        if !modules::MODULES.iter().any(|m| m.id == self.sel) {
            self.sel = in_rack.first().map_or(modules::MODULES[0].id, |x| x.0);
        }
        let n = in_rack.len();
        self.rack_label = (y + pad, crate::look::label(&format!("Rack \u{00B7} {n} cartridge{}", if n == 1 { "" } else { "s" })));
        let top = y + pad + lh(f.cap) + self.sc(12);
        let (cells, bottom) = modules::rack_cells(l + pad, top, r - l - 2 * pad, self.sc(CART_MIN), self.sc(CART_GAP), self.sc(CART_H), n + EMPTY_SLOTS);
        self.rack = Rect { l, t: y, r, b: bottom + pad };
        for (k, &(x, t, w)) in cells.iter().enumerate() {
            let rect = Rect { l: x, t, r: x + w, b: t + self.sc(CART_H) };
            let Some((id, st)) = in_rack.get(k).cloned() else {
                self.empties.push(rect);
                continue;
            };
            let m = modules::module(id);
            let inner = w - self.sc(20);
            let name = wrap_lines(f.semi, m.name, inner, 2);
            let line = crate::render::ellipsize(f.small, &st.line(), inner).into_owned();
            let ctl = modules::control(id, &st, true, size);
            let ch = self.sc(28);
            let cb = rect.b - self.sc(14);
            let ctl_rect = match &ctl {
                Ctl::Switch(_) => {
                    let cx = (rect.l + rect.r) / 2;
                    Rect { l: cx - self.sc(20), t: cb - ch / 2 - self.sc(10), r: cx + self.sc(20), b: cb - ch / 2 + self.sc(10) }
                }
                Ctl::Button(t, ..) => {
                    let bw = (measure_text(f.small, t).0 + self.sc(24)).min(inner);
                    let cx = (rect.l + rect.r) / 2;
                    Rect { l: cx - bw / 2, t: cb - ch, r: cx - bw / 2 + bw, b: cb }
                }
                Ctl::Chip(t) => {
                    let bw = (measure_text(f.tiny, &crate::look::label(t)).0 + self.sc(16)).min(inner);
                    let cx = (rect.l + rect.r) / 2;
                    let h = self.sc(20);
                    Rect { l: cx - bw / 2, t: cb - ch / 2 - h / 2, r: cx - bw / 2 + bw, b: cb - ch / 2 + h / 2 }
                }
            };
            let gs = self.sc(52);
            let gx = (rect.l + rect.r) / 2 - gs / 2;
            let glyph = Rect { l: gx, t: rect.t + self.sc(30), r: gx + gs, b: rect.t + self.sc(30) + gs };
            let led = (rect.l + self.sc(16), rect.t + self.sc(15));
            self.hits.push((rect, Hit::Select(id)));
            match &ctl {
                Ctl::Switch(_) => self.hits.push((ctl_rect, Hit::Toggle(id))),
                Ctl::Button(_, _, act) => self.hits.push((ctl_rect, Hit::Act(id, *act))),
                Ctl::Chip(_) => {}
            }
            self.carts.push(Cart { id, rect, st, ctl, ctl_rect, name, line, glyph, led });
        }
        let mut y = self.rack.b + self.sc(18);

        // ---- shelf
        let label = if on_shelf.is_empty() { "Shelf is empty \u{00B7} every add-on is in the rack" } else { "Shelf \u{00B7} add-ons to slot in" };
        self.shelf_label = (y, crate::look::label(label));
        y += lh(f.cap) + self.sc(8);
        for id in on_shelf {
            let m = modules::module(id);
            let rect = Rect { l, t: y, r, b: y + self.sc(68) };
            let label = modules::slot_label(size, false);
            let bw = measure_text(f.body, &label).0 + self.sc(32);
            let ch = self.sc(32);
            let cy = (rect.t + rect.b) / 2;
            let btn = Rect { l: rect.r - self.sc(16) - bw, t: cy - ch / 2, r: rect.r - self.sc(16), b: cy - ch / 2 + ch };
            let tx = rect.l + self.sc(16) + self.sc(44) + self.sc(12);
            let blurb = crate::render::ellipsize(f.small, m.blurb, btn.l - self.sc(12) - tx).into_owned();
            self.hits.push((btn, Hit::Act(id, Act::Get)));
            self.shelf.push(ShelfRow { id, rect, btn, label, blurb });
            y = rect.b + self.sc(8);
        }
        y += self.sc(10);

        // ---- detail
        y = self.layout_detail(f, &snap, size, l, r, y);
        y
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_detail(&mut self, f: &Fonts, snap: &Snap, size: Option<u64>, l: i32, r: i32, y: i32) -> i32 {
        let lh = |font| measure_text(font, "Ag").1;
        let id = self.sel;
        let m = modules::module(id);
        let st = modules::state(id, &snap.inputs);
        let pad = self.sc(16);
        let gap = self.sc(16);
        let (il, ir) = (l + pad, r - pad);
        let split = r - l >= self.sc(DET_SPLIT);
        let lw = if split { ((ir - il) * 3 / 10).clamp(self.sc(220), self.sc(300)) } else { ir - il };
        let mut d = Detail::default();

        // Left: glyph, name, reading, sub line, controls.
        let mut ly = y + pad;
        let gs = self.sc(110);
        d.glyph = Rect { l: il, t: ly, r: il + gs, b: ly + gs };
        ly += gs + self.sc(10);
        d.name = (il, ly);
        ly += lh(f.semi) + self.sc(6);
        let (big, unit, sub) = reading(m, &st, snap);
        d.big = (il, ly);
        d.big_s = big;
        d.unit = unit;
        ly += lh(f.num) + self.sc(4);
        d.sub = wrap_lines(f.small, &sub, lw, 3);
        d.sub_y = ly;
        ly += d.sub.len() as i32 * lh(f.small) + self.sc(12);
        let ch = self.sc(32);
        let mut x = il;
        let ctl = modules::control(id, &st, false, size);
        let shelf_ctl = !st.in_rack();
        // The admin prompt carries "Restart as admin" itself.
        let in_prompt = st == State::NeedsAdmin { asking: true };
        if !in_prompt && !shelf_ctl {
            let rect = match &ctl {
                Ctl::Switch(_) => Rect { l: x, t: ly + ch / 2 - self.sc(10), r: x + self.sc(40), b: ly + ch / 2 + self.sc(10) },
                Ctl::Button(t, ..) => Rect { l: x, t: ly, r: x + (measure_text(f.body, t).0 + self.sc(32)).min(lw), b: ly + ch },
                Ctl::Chip(t) => {
                    let h = self.sc(22);
                    Rect { l: x, t: ly + (ch - h) / 2, r: x + measure_text(f.tiny, &crate::look::label(t)).0 + self.sc(18), b: ly + (ch - h) / 2 + h }
                }
            };
            match &ctl {
                Ctl::Switch(_) => self.hits.push((rect, Hit::Toggle(id))),
                Ctl::Button(_, _, act) => self.hits.push((rect, Hit::Act(id, *act))),
                Ctl::Chip(_) => {}
            }
            x = rect.r + self.sc(10);
            d.ctl = Some((rect, ctl));
        } else if let (true, Ctl::Button(t, ..)) = (shelf_ctl, &ctl) {
            let rect = Rect { l: x, t: ly, r: x + (measure_text(f.body, t).0 + self.sc(32)).min(lw), b: ly + ch };
            self.hits.push((rect, Hit::Act(id, Act::Get)));
            x = rect.r + self.sc(10);
            d.ctl = Some((rect, ctl));
        }
        let removable = m.kind == MKind::AddOn && snap.file.path.is_some() && !snap.file.installer && !matches!(st, State::Downloading(_) | State::Checking);
        if removable {
            let t = "Hold to pull out";
            let w = measure_text(f.body, t).0 + self.sc(28);
            // Next to the control when it fits, else under it.
            let (hx, hy) = if x + w <= il + lw { (x, ly) } else { (il, ly + ch + self.sc(8)) };
            let rect = Rect { l: hx, t: hy, r: hx + w, b: hy + ch };
            self.hits.push((rect, Hit::Hold(id)));
            d.hold = Some(rect);
            ly = rect.b;
        } else {
            ly += ch;
        }
        let left_b = ly + pad;

        // Right (or under, when narrow): prompt, progress, facts, what it reads, files.
        let (rl, rr) = if split { (il + lw + gap, ir) } else { (il, ir) };
        let mut ry = if split { y + pad } else { ly + self.sc(18) };
        let rw = rr - rl;
        if let Some((bad, title, text, buttons)) = prompt(&st) {
            let ip = self.sc(14);
            let tx = rl + ip + self.sc(30);
            let lines = wrap_lines(f.small, text, rr - ip - tx, 5);
            let mut h = ip + lh(f.semi) + self.sc(3) + lines.len() as i32 * lh(f.small) + ip;
            let mut bts = Vec::new();
            if !buttons.is_empty() {
                let by = ry + h - ip + self.sc(6);
                let mut bx = tx;
                for (label, accent, act) in buttons {
                    let w = measure_text(f.body, label).0 + self.sc(32);
                    let rc = Rect { l: bx, t: by, r: bx + w, b: by + ch };
                    self.hits.push((rc, Hit::Act(id, act)));
                    bts.push((rc, label, accent));
                    bx = rc.r + self.sc(8);
                }
                h += ch + self.sc(6);
            }
            d.prompt = Some(Prompt { rect: Rect { l: rl, t: ry, r: rr, b: ry + h }, bad, title, lines, buttons: bts });
            ry += h + self.sc(12);
        }
        if matches!(st, State::Downloading(_) | State::Checking) {
            let cells = Rect { l: rl, t: ry, r: rr, b: ry + self.sc(8) };
            let pin = btmod::pinned().map_or_else(|| "none pinned".to_string(), short_hash);
            let line = if st == State::Checking { format!("SHA-256 checking against {pin}") } else { format!("SHA-256 pinned {pin}") };
            let line = crate::render::ellipsize(f.mono, &line, rw).into_owned();
            d.prog = Some((cells, ry + self.sc(14), line));
            ry += self.sc(14) + lh(f.mono) + self.sc(12);
        }
        // Key facts: tiles of at least 118 epx.
        let facts = facts(m, &st, snap);
        let kh = self.sc(48);
        let (cells, kb) = modules::rack_cells(rl, ry, rw, self.sc(118), self.sc(6), kh, facts.len());
        for ((x, t, w), (k, v)) in cells.into_iter().zip(facts) {
            d.kv.push((Rect { l: x, t, r: x + w, b: t + kh }, k, v));
        }
        ry = kb + self.sc(12);
        // What it reads, and its file: side by side from 500 epx.
        let two = rw >= self.sc(500);
        let bw = if two { (rw - self.sc(12)) / 2 } else { rw };
        let ip = self.sc(12);
        let mut boxes: Vec<(&'static str, Vec<(String, bool)>)> = vec![("What it reads", wrap_lines(f.small, m.reads, bw - 2 * ip, 8).into_iter().map(|s| (s, false)).collect())];
        boxes.push(file_box(m, &st, snap, f, bw - 2 * ip));
        let heights: Vec<i32> = boxes
            .iter()
            .map(|(_, ls)| ip + lh(f.semi) + self.sc(6) + ls.iter().map(|(_, mono)| if *mono { lh(f.mono) } else { lh(f.small) }).sum::<i32>() + ip)
            .collect();
        let row_h = heights.iter().copied().max().unwrap_or(0);
        for (k, (title, lines)) in boxes.into_iter().enumerate() {
            let (bx, by, h) = if two { (rl + k as i32 * (bw + self.sc(12)), ry, row_h) } else { (rl, ry, heights[k]) };
            d.subs.push(SubBox { rect: Rect { l: bx, t: by, r: bx + bw, b: by + h }, title, lines });
            if !two {
                ry += h + self.sc(12);
            }
        }
        if two {
            ry += row_h + self.sc(12);
        }
        let right_b = ry - self.sc(12) + pad;
        let bottom = left_b.max(right_b);
        d.rect = Rect { l, t: y, r, b: bottom };
        self.det = d;
        bottom + self.sc(4)
    }

    // ------------------------------------------------------------------ input

    /// The hold finished (the caller checks the mouse is still on it): pull the add-on out.
    pub fn pull_out(&mut self) -> Result<(), btmod::RemoveErr> {
        self.hold = None;
        let r = btmod::remove();
        if r.is_ok() {
            if let Ok(mut g) = self.get.lock() {
                *g = btmod::Get::Idle;
            }
        }
        r
    }

    /// Start the add-on's download (slot in, try again, update).
    pub fn start_get(&mut self, id: Id) {
        self.sel = id;
        btmod::download_async(&self.get);
    }

    // ------------------------------------------------------------------ painting

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, cv: &mut Canvas, f: &Fonts, p: &Pal, dark: bool, dy: i32, vt: i32, vb: i32, hot: Option<usize>, down: Option<usize>, motion: bool) {
        let Some(snap) = &self.snap else { return };
        let tk = crate::look::tokens(dark);
        let sh = |r: Rect| Rect { t: r.t + dy, b: r.b + dy, ..r };
        let vis = |r: Rect| r.b + dy >= vt && r.t + dy <= vb;
        // Hover and press by rectangle: a cartridge's button and the detail panel's can mean
        // the same thing.
        let rect_of = |i: Option<usize>| i.and_then(|i| self.hits.get(i).map(|h| h.0));
        let (hot_r, down_r) = (rect_of(hot), rect_of(down));
        let is_hot = |r: Rect| hot_r == Some(r);
        let is_down = |r: Rect| hot_r == Some(r) && down_r == Some(r);
        let rad = self.sc(tk.r_card) as f32;
        let crad = rad * 0.6;
        let rctl = self.sc(tk.r_ctl.min(99)) as f32;

        // Rack panel.
        if vis(self.rack) {
            let r = sh(self.rack);
            cv.fill_round(r, rad, tk.raised);
            cv.stroke_round(r, rad, p.card_border);
            cv.text(f.cap, &self.rack_label.1, r.l + self.sc(14), self.rack_label.0 + dy, p.dim);
        }
        for c in &self.carts {
            if !vis(c.rect) {
                continue;
            }
            // Slot-in: drops in from above with a little overshoot.
            let mut off = 0;
            if let Some((id, t)) = self.fresh {
                let e = t.elapsed().as_secs_f32() / SLOT_S;
                if id == c.id && motion && e < 1.0 {
                    off = (-(1.0 - back_out(e)) * self.sc(22) as f32).round() as i32;
                }
            }
            let dyc = dy + off;
            let r = Rect { t: c.rect.t + dyc, b: c.rect.b + dyc, ..c.rect };
            let hov = is_hot(c.rect);
            // Body with a bottom lip.
            cv.fill_round(r, crad, p.card);
            cv.fill_round(Rect { t: r.b - self.sc(8), ..r }, crad, tk.track);
            cv.fill_round(Rect { b: r.b - self.sc(3), ..r }, crad, p.card);
            if hov {
                cv.fill_round(r, crad, if is_down(c.rect) { p.subtle_press } else { p.subtle_hover });
            }
            cv.stroke_round(r, crad, p.card_border);
            if self.sel == c.id {
                cv.stroke_round(r, crad, p.accent_ink);
                cv.stroke_round(inflate(r, -1), (crad - 1.0).max(0.0), p.accent_ink);
            }
            // LED.
            let (lx, ly) = (c.led.0 as f32, (c.led.1 + dyc) as f32);
            let lr = self.sc(4) as f32;
            match c.st.led() {
                Led::Lit => {
                    cv.fill_disc(lx, ly, lr * 2.2, tk.accent_fill.with_a(0x38));
                    cv.fill_disc(lx, ly, lr, tk.accent_fill);
                }
                Led::Blink => {
                    let on = self.blink || !motion;
                    cv.fill_disc(lx, ly, lr, if on { tk.warn } else { led_off(&tk) });
                }
                Led::Crit => cv.fill_disc(lx, ly, lr, tk.crit),
                Led::Dark => cv.fill_disc(lx, ly, lr, led_off(&tk)),
            }
            // Chip.
            let m = modules::module(c.id);
            let chip = crate::look::label(if m.kind == MKind::AddOn { "Add-on" } else { "Built in" });
            let cw = cv.measure(f.tiny, &chip).0 + self.sc(14);
            let ch = self.sc(18);
            let cr = Rect { l: r.r - self.sc(8) - cw, t: r.t + self.sc(7), r: r.r - self.sc(8), b: r.t + self.sc(7) + ch };
            cv.stroke_round(cr, ch as f32 / 2.0, p.ctl_border);
            let th = cv.measure(f.tiny, &chip).1;
            cv.text(f.tiny, &chip, cr.l + self.sc(7), (cr.t + cr.b - th) / 2, if m.kind == MKind::AddOn { p.fg } else { p.dim });
            // Glyph.
            let g = Rect { t: c.glyph.t + dyc, b: c.glyph.b + dyc, ..c.glyph };
            draw_glyph(cv, c.id, &c.st, snap, g, &tk);
            // Name (one or two lines, centred in a two-line band) and state.
            let nh = measure_text(f.semi, "Ag").1;
            let band_t = g.b + self.sc(8);
            let mut ny = band_t + (2 - c.name.len() as i32).max(0) * nh / 2;
            for line in &c.name {
                cv.text_center(f.semi, line, (r.l + r.r) / 2, ny, p.fg);
                ny += nh;
            }
            let sy = band_t + 2 * nh + self.sc(4);
            let sc = if matches!(c.st, State::Failed(_)) { tk.crit } else { p.dim };
            cv.text_center(f.small, &c.line, (r.l + r.r) / 2, sy, sc);
            let cr = Rect { t: c.ctl_rect.t + dyc, b: c.ctl_rect.b + dyc, ..c.ctl_rect };
            self.draw_ctl(cv, f, p, &c.ctl, cr, is_hot(c.ctl_rect), is_down(c.ctl_rect), true);
        }
        for e in &self.empties {
            if !vis(*e) {
                continue;
            }
            let r = sh(*e);
            dashed(cv, r, self.sc(6), self.sc(4), p.ctl_border);
            let s = "Empty slot";
            let th = cv.measure(f.small, s).1;
            cv.text_center(f.small, s, (r.l + r.r) / 2, (r.t + r.b - th) / 2, p.dim);
        }

        // Shelf.
        cv.text(f.cap, &self.shelf_label.1, self.rack.l + self.sc(2), self.shelf_label.0 + dy, p.dim);
        for s in &self.shelf {
            if !vis(s.rect) {
                continue;
            }
            let r = sh(s.rect);
            cv.fill_round(r, rad, p.card);
            cv.stroke_round(r, rad, p.card_border);
            let m = modules::module(s.id);
            let gs = self.sc(44);
            let g = Rect { l: r.l + self.sc(16), t: (r.t + r.b) / 2 - gs / 2, r: r.l + self.sc(16) + gs, b: (r.t + r.b) / 2 - gs / 2 + gs };
            draw_glyph(cv, s.id, &State::Shelf, snap, g, &tk);
            let tx = g.r + self.sc(12);
            let (nh, bh) = (measure_text(f.semi, "Ag").1, measure_text(f.small, "Ag").1);
            let ty = (r.t + r.b) / 2 - (nh + bh) / 2;
            let name = cv.ellipsize(f.semi, m.name, s.btn.l - self.sc(12) - tx);
            cv.text(f.semi, &name, tx, ty, p.fg);
            cv.text(f.small, &s.blurb, tx, ty + nh, p.dim);
            let b = sh(s.btn);
            let ctl = Ctl::Button(s.label.clone(), true, Act::Get);
            self.draw_ctl(cv, f, p, &ctl, b, is_hot(s.btn), is_down(s.btn), false);
        }

        // Detail.
        let d = &self.det;
        if d.rect.is_empty() || !vis(d.rect) {
            return;
        }
        let id = self.sel;
        let m = modules::module(id);
        let st = modules::state(id, &snap.inputs);
        let r = sh(d.rect);
        cv.fill_round(r, rad, p.card);
        cv.stroke_round(r, rad, p.card_border);
        draw_glyph(cv, id, &st, snap, sh(d.glyph), &tk);
        let name = cv.ellipsize(f.semi, m.name, r.r - d.name.0 - self.sc(16));
        cv.text(f.semi, &name, d.name.0, d.name.1 + dy, p.fg);
        let big = cv.ellipsize(f.num, &d.big_s, r.w() - self.sc(80));
        let w = cv.text(f.num, &big, d.big.0, d.big.1 + dy, if matches!(st, State::Failed(_)) { tk.crit } else { p.fg });
        if !d.unit.is_empty() {
            let (nh, uh) = (measure_text(f.num, "Ag").1, measure_text(f.small, "Ag").1);
            cv.text(f.small, &d.unit, d.big.0 + w + self.sc(5), d.big.1 + dy + nh - uh - self.sc(6), p.dim);
        }
        let sh_ = measure_text(f.small, "Ag").1;
        for (k, line) in d.sub.iter().enumerate() {
            cv.text(f.small, line, d.big.0, d.sub_y + dy + k as i32 * sh_, p.dim);
        }
        if let Some((rc, ctl)) = &d.ctl {
            self.draw_ctl(cv, f, p, ctl, sh(*rc), is_hot(*rc), is_down(*rc), false);
        }
        if let Some(h) = d.hold {
            let hr = sh(h);
            let crit = tk.crit;
            let hv = is_hot(h);
            cv.fill_round(hr, rctl, if hv { p.ctl_hover } else { p.ctl });
            let frac = self.hold_frac();
            if frac > 0.0 {
                let fr = Rect { r: hr.l + ((hr.w() as f32) * frac).round() as i32, ..hr };
                let old = cv.clip();
                let clip = match old {
                    Some(c) => Rect { l: c.l.max(fr.l), t: c.t.max(fr.t), r: c.r.min(fr.r), b: c.b.min(fr.b) },
                    None => fr,
                };
                cv.set_clip(Some(clip));
                cv.fill_round(hr, rctl, crit.with_a(0x40));
                cv.set_clip(old);
            }
            cv.stroke_round(hr, rctl, crit.with_a(0xA0));
            let t = "Hold to pull out";
            let (tw, th) = cv.measure(f.body, t);
            cv.text(f.body, t, (hr.l + hr.r - tw) / 2, (hr.t + hr.b - th) / 2, crit);
        }
        if let Some(pr) = &d.prompt {
            let rc = sh(pr.rect);
            let c = if pr.bad { tk.crit } else { tk.warn };
            let prad = rad * 0.6;
            cv.fill_round(rc, prad, c.with_a(0x1C));
            cv.stroke_round(rc, prad, c.with_a(0x90));
            let ip = self.sc(14);
            // Shield.
            super::glyph(cv, f.icon, '\u{EA18}', rc.l + ip + self.sc(10), rc.t + ip + self.sc(9), c);
            let tx = rc.l + ip + self.sc(30);
            cv.text(f.semi, pr.title, tx, rc.t + ip, p.fg);
            let mut ty = rc.t + ip + measure_text(f.semi, "Ag").1 + self.sc(3);
            for line in &pr.lines {
                cv.text(f.small, line, tx, ty, p.dim);
                ty += sh_;
            }
            for (b, label, accent) in &pr.buttons {
                let act = if *accent { Act::Admin } else { Act::Later };
                self.draw_ctl(cv, f, p, &Ctl::Button(label.to_string(), *accent, act), sh(*b), is_hot(*b), is_down(*b), false);
            }
        }
        if let Some((cells, ly, line)) = &d.prog {
            let cr = sh(*cells);
            let n = 24;
            let g = self.sc(2).max(1);
            let cw = ((cr.w() - g * (n - 1)) as f32 / n as f32).max(1.0);
            let frac = if st == State::Checking { 1.0 } else { st.level() };
            let lit = (frac * n as f32).round() as i32;
            let col = if st == State::Checking { tk.good } else { tk.accent_fill };
            for k in 0..n {
                let x0 = cr.l + (k as f32 * (cw + g as f32)).round() as i32;
                let x1 = cr.l + (k as f32 * (cw + g as f32) + cw).round() as i32;
                let c = Rect { l: x0, t: cr.t, r: x1.max(x0 + 1), b: cr.b };
                cv.fill_round(c, self.sc(2) as f32, if k < lit { col } else { tk.track });
            }
            cv.text(f.mono, line, cr.l, ly + dy, p.dim);
        }
        for (rc, k, v) in &d.kv {
            let rc = sh(*rc);
            cv.fill_round(rc, rad * 0.45, tk.raised);
            let kx = rc.l + self.sc(10);
            let kl = crate::look::label(k);
            cv.text(f.tiny, &kl, kx, rc.t + self.sc(7), p.dim);
            let v = cv.ellipsize(f.semi, v, rc.w() - self.sc(20));
            cv.text(f.semi, &v, kx, rc.t + self.sc(7) + measure_text(f.tiny, "Ag").1 + self.sc(2), p.fg);
        }
        for b in &d.subs {
            let rc = sh(b.rect);
            cv.fill_round(rc, rad * 0.6, tk.raised);
            let ip = self.sc(12);
            cv.text(f.semi, b.title, rc.l + ip, rc.t + ip, p.fg);
            let mut ty = rc.t + ip + measure_text(f.semi, "Ag").1 + self.sc(6);
            for (s, mono) in &b.lines {
                let font = if *mono { f.mono } else { f.small };
                cv.text(font, s, rc.l + ip, ty, p.dim);
                ty += measure_text(font, "Ag").1;
            }
        }
    }

    /// A switch, button or chip in `r` (client coordinates).
    #[allow(clippy::too_many_arguments)]
    fn draw_ctl(&self, cv: &mut Canvas, f: &Fonts, p: &Pal, ctl: &Ctl, r: Rect, hov: bool, pressed: bool, small: bool) {
        let tk = crate::look::tokens(p.dark);
        let rctl = self.sc(tk.r_ctl.min(99)) as f32;
        let cy = (r.t + r.b) / 2;
        match ctl {
            Ctl::Switch(on) => {
                let trad = r.h() as f32 / 2.0;
                let (kh, kw) = if pressed {
                    (self.sc(14), self.sc(17))
                } else if hov {
                    (self.sc(14), self.sc(14))
                } else {
                    (self.sc(12), self.sc(12))
                };
                if *on {
                    let fill = if pressed {
                        p.accent_press
                    } else if hov {
                        p.accent_hover
                    } else {
                        p.accent
                    };
                    cv.fill_round(r, trad, fill);
                    super::pill(cv, r.r - self.sc(10) - (kw - kh) / 2, cy, kw, kh, p.on_accent);
                } else {
                    cv.fill_round(r, trad, if hov { p.tog_fill_hover } else { p.tog_fill });
                    cv.stroke_round(r, trad, p.tog_stroke);
                    super::pill(cv, r.l + self.sc(10) + (kw - kh) / 2, cy, kw, kh, p.knob_off);
                }
            }
            Ctl::Button(text, accent, _) => {
                let fonts: &[_] = if small { &[f.small, f.tiny] } else { &[f.body, f.small] };
                if *accent {
                    let fill = if pressed {
                        p.accent_press
                    } else if hov {
                        p.accent_hover
                    } else {
                        p.accent
                    };
                    cv.fill_round(r, rctl, fill);
                    let (bf, t) = cv.fit_text(fonts, text, r.w() - self.sc(12));
                    let (tw, th) = cv.measure(bf, &t);
                    cv.text(bf, &t, (r.l + r.r - tw) / 2, cy - th / 2, p.on(fill));
                } else {
                    cv.fill_round(r, rctl, if pressed { p.ctl_press } else if hov { p.ctl_hover } else { p.ctl });
                    cv.stroke_round(r, rctl, p.ctl_border);
                    let (bf, t) = cv.fit_text(fonts, text, r.w() - self.sc(12));
                    let (tw, th) = cv.measure(bf, &t);
                    cv.text(bf, &t, (r.l + r.r - tw) / 2, cy - th / 2, if pressed { p.dim } else { p.fg });
                }
            }
            Ctl::Chip(t) => {
                cv.stroke_round(r, r.h() as f32 / 2.0, p.ctl_border);
                let t = crate::look::label(t);
                let (tw, th) = cv.measure(f.tiny, &t);
                cv.text(f.tiny, &t, (r.l + r.r - tw) / 2, cy - th / 2, p.dim);
            }
        }
    }
}

/// Text of the big reading, its unit and the line under it.
fn reading(m: &modules::Module, st: &State, s: &Snap) -> (String, String, String) {
    let bt = &s.bt;
    let pct = |v: u8| (v.to_string(), "%".to_string());
    let (big, sub): ((String, String), String) = match (m.id, st) {
        (Id::Bluetooth, State::On) => match &bt.lowest {
            Some((name, l)) => (pct(*l), format!("Lowest: {name} \u{00B7} {} paired, {} connected", bt.paired, bt.connected)),
            None => ((bt.paired.to_string(), "paired".into()), format!("{} connected \u{00B7} no level reported yet", bt.connected)),
        },
        (Id::Bluetooth, _) => (("Off".into(), String::new()), "Turn it on to see Bluetooth batteries on the Monitor page.".into()),
        (Id::BtExtras, State::Running) => match bt.pods {
            Some([l, c, r]) => {
                let v = match (l, r) {
                    (Some(a), Some(b)) => a.min(b),
                    (a, b) => a.or(b).unwrap_or(0),
                };
                let f = |x: Option<u8>| x.map_or("--".to_string(), |v| format!("{v}%"));
                (pct(v), format!("Left {} \u{00B7} Right {} \u{00B7} Case {}", f(l), f(r), f(c)))
            }
            None => (("On".into(), String::new()), "Running. Levels show when the AirPods case opens near this PC.".into()),
        },
        (Id::BtExtras, State::Waiting) => (
            ("On".into(), String::new()),
            if bt.apple { "Starts with the next Bluetooth read.".into() } else { "Starts when AirPods or Beats are paired.".into() },
        ),
        (Id::BtExtras, State::Paused) => (("Paused".into(), String::new()), "Turn on Bluetooth devices: this add-on reads through it.".into()),
        (Id::BtExtras, State::Off) => (("Off".into(), String::new()), "Installed, switched off. It does not run.".into()),
        (Id::BtExtras, State::Shelf) => (("Not in".into(), String::new()), "Slot it in: a small download, checked before it runs.".into()),
        (Id::BtExtras, State::Downloading(f)) => (
            (f.map_or("0".into(), |f| ((f * 100.0).round() as i32).to_string()), "%".into()),
            "From this version's GitHub release.".into(),
        ),
        (Id::BtExtras, State::Checking) => (("Checking".into(), String::new()), "Comparing its SHA-256 with the copy pinned in this app.".into()),
        (Id::BtExtras, State::Failed(Fail::Blocked)) => (("Blocked".into(), String::new()), "The download did not pass the check.".into()),
        (Id::BtExtras, State::Failed(_)) => (("Failed".into(), String::new()), "The download did not finish.".into()),
        (Id::BtExtras, State::UpdateDue) => (
            ("Update".into(), String::new()),
            format!("The file is another version's. Version {} runs only its own.", env!("CARGO_PKG_VERSION")),
        ),
        (Id::Admin, State::Admin) => (("On".into(), String::new()), "Running as administrator: drive health, per-app network and drive activity.".into()),
        (Id::Admin, _) => (("Off".into(), String::new()), "Needs administrator. Everything else works without it.".into()),
        (Id::Addon(_), State::On) => (("On".into(), String::new()), "Its panel is on the Monitor page, under Add-ons.".into()),
        (Id::Addon(_), _) => (("Off".into(), String::new()), "Switched off. It reads nothing and its slot on Add-ons stays empty.".into()),
        (_, _) => ((st.line(), String::new()), String::new()),
    };
    (big.0, big.1, sub)
}

/// A prompt: (bad, title, text, buttons as (label, accent, action)).
type PromptDef = (bool, &'static str, &'static str, Vec<(&'static str, bool, Act)>);

/// The prompt for a state.
fn prompt(st: &State) -> Option<PromptDef> {
    match st {
        State::NeedsAdmin { asking: true } => Some((
            false,
            "Needs administrator",
            "Windows only shares per-app network, drive activity and SATA health with apps running as admin. Everything else keeps working without it.",
            vec![("Restart as admin", true, Act::Admin), ("Not now", false, Act::Later)],
        )),
        State::Failed(Fail::Blocked) => Some((
            true,
            "Download blocked",
            "The file's SHA-256 did not match the copy pinned in this app, so it was deleted and never ran. Try again, or check your network.",
            Vec::new(),
        )),
        State::Failed(Fail::NoPin) => Some((
            true,
            "No pinned hash",
            "This build has no pinned module hash (local build), so it cannot check a download and does not get one. Release builds can.",
            Vec::new(),
        )),
        State::Failed(Fail::Other(_)) => Some((true, "Download failed", "The download did not finish. Check the network and try again. Details are in diagnostics.log.", Vec::new())),
        _ => None,
    }
}

/// Type / Size / Needs / Uses.
fn facts(m: &modules::Module, st: &State, s: &Snap) -> Vec<(&'static str, String)> {
    let size = match m.kind {
        MKind::BuiltIn => "In the app".to_string(),
        MKind::AddOn => s.file.path.as_ref().map_or_else(|| "Not installed".into(), |_| modules::kb(s.file.size)),
    };
    let needs = match m.needs {
        Needs::Nothing => "Nothing",
        Needs::Admin => "Admin",
        Needs::AppleDevice => "AirPods or Beats",
    };
    let uses = match (m.id, st) {
        (Id::Bluetooth, State::On) => "Its own thread",
        (Id::BtExtras, State::Running) => "1 small process",
        (Id::Admin, State::Admin) => "Event tracing",
        (Id::Addon(_), State::On) => "The add-ons thread",
        _ => "Nothing now",
    };
    vec![
        ("Type", if m.kind == MKind::BuiltIn { "Built in".into() } else { "Add-on".into() }),
        ("Size", size),
        ("Needs", needs.into()),
        ("Uses", uses.into()),
    ]
}

/// The "File and check" box (or "Files" for a built-in).
fn file_box(m: &modules::Module, st: &State, s: &Snap, f: &Fonts, w: i32) -> (&'static str, Vec<(String, bool)>) {
    let small = |t: &str| wrap_lines(f.small, t, w, 4).into_iter().map(|l| (l, false)).collect::<Vec<_>>();
    if m.kind == MKind::BuiltIn {
        return ("Files", small(&format!("None. It is part of {} and costs a few KB.", m.exe)));
    }
    let mut v = Vec::new();
    let path = s.file.path.clone().unwrap_or_else(btmod::download_path);
    for line in wrap_chars(f.mono, &path.display().to_string(), w, 3) {
        v.push((line, true));
    }
    let sha = match (st, &s.file.path) {
        (State::Downloading(_) | State::Checking, _) => format!("SHA-256 pinned {}", btmod::pinned().map_or_else(|| "none".into(), short_hash)),
        (_, Some(_)) if s.file.trusted => format!("SHA-256 {} matches", short_hash(&s.file.sha256)),
        (_, Some(_)) => format!("SHA-256 {} is another version's", short_hash(&s.file.sha256)),
        (_, None) => match btmod::pinned() {
            Some(h) => format!("SHA-256 pinned {}", short_hash(h)),
            None => "No SHA-256 pinned (local build)".into(),
        },
    };
    v.push((crate::render::ellipsize(f.mono, &sha, w).into_owned(), true));
    let hint = if s.file.installer && s.file.path.is_some() {
        "Came with the installer. Remove it in Windows Settings > Apps.".to_string()
    } else if s.file.path.is_some() {
        format!("Version {} \u{00B7} runs only while the app runs", env!("CARGO_PKG_VERSION"))
    } else {
        "Not installed yet".to_string()
    };
    v.extend(small(&hint));
    ("File and check", v)
}

/// "0a1b2c3d4e5f…9z8y7x6w".
fn short_hash(h: &str) -> String {
    let h = h.trim();
    if h.len() <= 24 || !h.is_ascii() {
        return h.to_string();
    }
    format!("{}\u{2026}{}", &h[..12], &h[h.len() - 8..])
}

/// `s` broken anywhere (paths have no spaces) into at most `max` lines `w` wide.
fn wrap_chars(font: windows_sys::Win32::Graphics::Gdi::HFONT, s: &str, w: i32, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        if out.len() + 1 == max || measure_text(font, rest).0 <= w {
            out.push(crate::render::ellipsize(font, rest, w).into_owned());
            break;
        }
        // Longest prefix that fits (prefer a break after a path separator).
        let ends: Vec<usize> = rest.char_indices().map(|(i, _)| i).skip(1).chain([rest.len()]).collect();
        let mut fit = ends[0];
        for &e in &ends {
            if measure_text(font, &rest[..e]).0 <= w {
                fit = e;
            } else {
                break;
            }
        }
        let cut = rest[..fit].rfind(['\\', '/']).map(|i| i + 1).filter(|&i| i > fit / 2).unwrap_or(fit);
        out.push(rest[..cut].to_string());
        rest = &rest[cut..];
    }
    out
}

/// Ease with a little overshoot (CSS cubic-bezier(.3, 1.4, .5, 1) in feel).
fn back_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let s = 1.7;
    t * t * ((s + 1.0) * t + s) + 1.0
}

fn inflate(r: Rect, d: i32) -> Rect {
    Rect { l: r.l - d, t: r.t - d, r: r.r + d, b: r.b + d }
}

/// An unlit LED: the track, made solid enough to read as a dot.
fn led_off(tk: &Tokens) -> Rgba {
    tk.fg.with_a(0x30)
}

/// A dashed outline (straight edges; the corners stay open, like a slot).
fn dashed(cv: &mut Canvas, r: Rect, dash: i32, gap: i32, c: Rgba) {
    let th = 1.max(dash / 6);
    let inset = dash;
    let mut x = r.l + inset;
    while x < r.r - inset {
        let x1 = (x + dash).min(r.r - inset);
        cv.fill_rect(Rect { l: x, t: r.t, r: x1, b: r.t + th }, c);
        cv.fill_rect(Rect { l: x, t: r.b - th, r: x1, b: r.b }, c);
        x += dash + gap;
    }
    let mut y = r.t + inset;
    while y < r.b - inset {
        let y1 = (y + dash).min(r.b - inset);
        cv.fill_rect(Rect { l: r.l, t: y, r: r.l + th, b: y1 }, c);
        cv.fill_rect(Rect { l: r.r - th, t: y, r: r.r, b: y1 }, c);
        y += dash + gap;
    }
}

/// The module's lit-part glyph in `g`, lit to its live reading or the download's progress.
fn draw_glyph(cv: &mut Canvas, id: Id, st: &State, s: &Snap, g: Rect, tk: &Tokens) {
    let size = g.w().min(g.h()) as f32;
    if size < 8.0 {
        return;
    }
    // Failed: lit red; checking: lit green; otherwise the look's accent.
    let mut t = *tk;
    match st {
        State::Failed(_) => t.accent_fill = tk.crit,
        State::Checking => t.accent_fill = tk.good,
        _ => {}
    }
    let fill = |dev: crate::liquid::Dev, vals: [f32; 3], cv: &mut Canvas| {
        let [x0, y0, x1, y1] = dev.frame();
        let k = size / (x1 - x0).max(y1 - y0);
        let x = g.l as f32 + (size - (x1 - x0) * k) / 2.0 - x0 * k;
        let y = g.t as f32 + (size - (y1 - y0) * k) / 2.0 - y0 * k;
        let th = (1.6 * size / 100.0).round().max(1.0);
        crate::liquid::draw(cv, dev, x, y, k, vals, crate::liquid::St::Normal, 0.0, &t, th);
    };
    match id {
        Id::Bluetooth => {
            let v = match st {
                State::On => s.bt.lowest.as_ref().map_or(if s.bt.paired > 0 { 100.0 } else { 0.0 }, |x| x.1 as f32),
                _ => 0.0,
            };
            fill(crate::liquid::Dev::Headphones, [v; 3], cv);
        }
        Id::BtExtras => {
            let vals = match (st, s.bt.pods) {
                (State::Running, Some([l, c, r])) => [l.unwrap_or(0) as f32, c.unwrap_or(0) as f32, r.unwrap_or(0) as f32],
                (State::Running | State::Waiting, None) => [100.0; 3],
                _ => [st.level() * 100.0; 3],
            };
            fill(crate::liquid::Dev::Pods, vals, cv);
        }
        Id::Admin => admin_glyph(cv, g, st.level(), &t),
        Id::Addon(a) => addon_glyph(cv, a, g, *st == State::On, &t),
    }
}

/// The add-on's sign, in the accent when on, the off ink when off.
fn addon_glyph(cv: &mut Canvas, a: Addon, g: Rect, on: bool, tk: &Tokens) {
    use std::f32::consts::PI;
    let k = g.w().min(g.h()) as f32 / 100.0;
    let (cx, cy) = ((g.l + g.r) as f32 / 2.0, (g.t + g.b) as f32 / 2.0);
    let th = (5.0 * k).max(1.0);
    let c = if on { tk.accent_fill } else { tk.off };
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Rect { l: (cx + x0 * k) as i32, t: (cy + y0 * k) as i32, r: (cx + x1 * k) as i32, b: (cy + y1 * k) as i32 };
    match a {
        Addon::Usb => {
            // A plug: body, metal shell and its two windows, the cable.
            cv.fill_round(rect(-18.0, -10.0, 18.0, 24.0), 5.0 * k, c);
            cv.stroke_round(rect(-13.0, -36.0, 13.0, -10.0), 2.0 * k, c);
            cv.fill_rect(rect(-7.0, -28.0, -2.0, -22.0), c);
            cv.fill_rect(rect(2.0, -28.0, 7.0, -22.0), c);
            cv.stroke_poly(&[(cx, cy + 24.0 * k), (cx, cy + 42.0 * k)], th, |_, _| c);
        }
        Addon::Privacy => crate::monitor::mic_glyph(cv, cx, cy, 42.0 * k, c, on, th),
        Addon::Thermal => {
            // A thermometer: stem, bulb, the level inside.
            cv.stroke_round(rect(-9.0, -42.0, 9.0, 18.0), 9.0 * k, c);
            cv.fill_disc(cx, cy + 26.0 * k, 16.0 * k, c);
            cv.fill_round(rect(-3.5, if on { -24.0 } else { 4.0 }, 3.5, 20.0), 3.5 * k, c);
            for y in [-30.0f32, -18.0, -6.0] {
                cv.stroke_poly(&[(cx + 16.0 * k, cy + y * k), (cx + 26.0 * k, cy + y * k)], th * 0.7, |_, _| c);
            }
        }
        Addon::Reboot => {
            // A circular arrow.
            let r = 32.0 * k;
            cv.stroke_arc(cx, cy, r, th, -0.35 * PI, 1.35 * PI, c);
            let (ax, ay) = (cx + r * (-0.35 * PI).cos(), cy + r * (-0.35 * PI).sin());
            cv.stroke_poly(&[(ax - 14.0 * k, ay - 6.0 * k), (ax, ay), (ax - 4.0 * k, ay + 14.0 * k)], th, |_, _| c);
        }
    }
}

/// A window with three rows of cells (per-app network, drive activity, drive health) under a
/// title bar: the rows light with `lv` (1 when running as admin).
fn admin_glyph(cv: &mut Canvas, g: Rect, lv: f32, tk: &Tokens) {
    let k = g.w().min(g.h()) as f32 / 100.0;
    let px = |x: f32| g.l + (x * k).round() as i32;
    let py = |y: f32| g.t + (y * k).round() as i32;
    let th = (1.6 * k).round().max(1.0) as i32;
    let ink = tk.fg.with_a(225);
    let outline = |cv: &mut Canvas, r: Rect, rad: f32| {
        for i in 0..th {
            let q = inflate(r, -i);
            if !q.is_empty() {
                cv.stroke_round(q, (rad - i as f32).max(0.0), ink);
            }
        }
    };
    outline(cv, Rect { l: px(10.0), t: py(16.0), r: px(90.0), b: py(84.0) }, 6.0 * k);
    cv.fill_rect(Rect { l: px(10.0), t: py(29.0), r: px(90.0), b: py(29.0) + th }, ink);
    cv.fill_disc(px(17.0) as f32, py(22.5) as f32, 1.6 * k, tk.fg.with_a(150));
    cv.fill_disc(px(23.0) as f32, py(22.5) as f32, 1.6 * k, tk.fg.with_a(150));
    for (ri, f) in [1.0f32, 0.7, 0.45].iter().enumerate() {
        let (y0, y1) = (38.0 + ri as f32 * 14.0, 46.0 + ri as f32 * 14.0);
        let n = 8;
        let gap = 2.0;
        let w = (60.0 - gap * (n as f32 - 1.0)) / n as f32;
        let lit = (n as f32 * (lv * f * 1.4).min(1.0)).round() as i32;
        for c in 0..n {
            let x0 = 20.0 + c as f32 * (w + gap);
            let r = Rect { l: px(x0), t: py(y0), r: px(x0 + w), b: py(y1) };
            cell(cv, r, c < lit, tk, k);
        }
    }
}

/// One cell lit or not, in the look's style (Lime dots, Tactile glowing segments, Bento soft cells).
fn cell(cv: &mut Canvas, r: Rect, on: bool, tk: &Tokens, k: f32) {
    if r.is_empty() {
        return;
    }
    let rad = match tk.bars.base() {
        Bars::Pill => (2.2 * k).min(r.w() as f32 / 2.0).min(r.h() as f32 / 2.0),
        Bars::Ladder => k.min(1.5),
        _ => 0.0,
    };
    let track = match tk.bars.base() {
        Bars::Dots => tk.off.with_a(90),
        _ => tk.track,
    };
    cv.fill_round(r, rad, track);
    if !on {
        return;
    }
    let col = tk.accent_fill;
    match tk.bars.base() {
        Bars::Ladder => {
            cv.fill_round(inflate(r, 1), rad + 1.0, col.with_a(70));
            cv.fill_round(r, rad, col);
        }
        Bars::Dots => {
            let band = ((2.6 * k).round() as i32).max(2);
            let mut t = r.t;
            while t < r.b {
                cv.fill_rect(Rect { t, b: (t + band).min(r.b), ..r }, col);
                t += band + 1;
            }
        }
        _ => cv.fill_round(r, rad, col),
    }
}
