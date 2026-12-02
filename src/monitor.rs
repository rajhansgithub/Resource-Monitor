//! The Monitor page of the main window: a detailed, live view of the whole machine.
//! Opened from the tray System popup. Everything is drawn here; `settings_ui` only
//! places it in the page column, scrolls it and forwards clicks (`Hit`).
//!
//! The layout reflows by width: vitals 2 / 3 / all across, sections in 1 to 4 columns
//! (CPU spans two), so it fills a maximized window instead of leaving a thin column.
//! Per-core, per-engine, per-disk and per-adapter history is kept only while the page
//! is on screen; whole-machine history comes from the app's hour of samples.

use crate::app::{accent, heat, heat_text, App, HIST};
use crate::fmt;
use crate::insights::view::{Colors, Fonts};
use crate::liticon::{self, Glyph, Live};
use crate::popup::{avatar_col, dial, log_frac};
use crate::render::{Canvas, Rgba};
use crate::sensors::appname;
use crate::sensors::detail::{ghz, Detail, ProcRow};
use crate::sensors::Snapshot;
use crate::settings::Metric;
use crate::usage;
use crate::util::Rect;
use std::collections::{HashMap, HashSet, VecDeque};
use windows_sys::Win32::Graphics::Gdi::HFONT;

mod addonpage;
pub(crate) use addonpage::mic_glyph;
mod btpage;
mod devpage;
pub mod hover;
mod speedpage;
pub use crate::sensors::deep::Dev;

/// Process rows shown.
const TOPN: usize = 14;
/// Memory slot tile: narrowest width before the tiles wrap (when the page
/// font is not known yet; see `Monitor::dimm_min_w`), and height (DIP).
pub(crate) const DIMM_MIN_W: i32 = 72;
/// The longest GPU engine name (sizes the engine column).
pub(crate) const ENGINE_WORST: &str = "Video Processing";
/// The widest size a slot tile must show whole in the semibold face.
pub(crate) const DIMM_WORST: &str = "88.8 GB";
pub(crate) const DIMM_H: i32 = 56;
const DIMM_MAX_W: i32 = 130;
/// Chart ranges, seconds.
const RANGES: [(&str, usize); 3] = [("1m", 60), ("5m", 300), ("1h", 3600)];
/// Sort tabs (sort keys 0..=4); headers also sort by threads (5) and PID (6).
const SORTS: [&str; 5] = ["CPU", "Memory", "Disk", "GPU", "Name"];
/// Reflow animation length, seconds.
const MOVE_S: f32 = 0.34;
/// App names asked for per tick (each reads one executable's version resource, off the UI thread).
const NAMES_PER_TICK: usize = 6;

/// What a click on the page does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Range(usize),
    /// Sort tab.
    Tab(u8),
    /// Column header.
    Sort(u8),
    /// Stop / resume reordering the process list.
    Pause,
    /// Top rows / every process.
    ShowAll,
    /// Group processes by app / list every process on its own.
    Grouping,
    /// Open / close the app group on this row (index into the rows).
    App(u32),
    Proc(u32),
    TaskMgr,
    ResMon,
    /// Open a device page (a tile, a card or a tab).
    Open(Dev),
    /// Device page: back to the overview.
    Overview,
    /// Device page chart: the app that was busiest at the hovered second.
    Spike,
    /// Network page: copy the outage log.
    CopyOutages,
    /// Admin-only details: restart the app elevated.
    Elevate,
    /// "Run as administrator": 0 = the device tabs row, 1 = the drive-scan card.
    RunAdmin(u8),
    /// Disk page: start (or redo) the "what fills this drive" scan.
    Scan,
    /// Disk page: open this folder of the scan.
    Folder(u32),
    /// Disk page: up one folder.
    FolderUp,
    /// Bluetooth page: layout 0 list, 1 rack, 2 hero.
    BtLayout(u8),
    /// Bluetooth page: open Windows Bluetooth settings.
    BtSettings,
    /// Bluetooth page: save a debug report and open it.
    BtDebug,
    /// Bluetooth page: the earbud fix button (battery on + mic off, or mic back on).
    BtFix,
    /// Bluetooth page: download the helper module (AirPods / Beats per-bud levels).
    BtModule,
    /// Full speed page: check again.
    SpScan,
    /// Full speed page: get the missing drivers.
    SpDriver,
    /// Full speed page: show this check's details.
    SpPick(u8),
    /// Full speed page: the detail card's fix button.
    SpAct,
    /// Tiles as ring gauges (false) or lit part icons (true).
    TileStyle(bool),
    /// Icon tile's style menu: 0 memory, 1 GPU, 2 disk, 3 network.
    IconPick(u8),
    /// "Show in hover" button: puts item `settings::HOVER_*` in the tray hover window or takes it out.
    HoverPin(u8),
    /// "Show in hover" button of any other item (`hover::name` is its id).
    HoverItem(u32),
    /// The same on one fact of a card.
    HoverFact(u32),
    /// Add-ons page: open / close this add-on's tile (`addons::Addon::idx`).
    AddonOpen(u8),
    /// Add-ons page: this add-on's on / off switch.
    AddonSwitch(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sec {
    Cpu,
    Mem,
    Gpu,
    Disk,
    Net,
    /// Paired Bluetooth devices (the Bluetooth module).
    Bt,
    /// The add-ons that are on, one line each.
    Addons,
    Sys,
    Procs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vit {
    Cpu,
    Mem,
    /// In the icon view: the GPU group (load, VRAM, temperature in one card).
    Gpu,
    Vram,
    Disk,
    Net,
    /// Icon view only, on machines with a battery.
    Bat,
}

/// A card on the page (for the reflow animation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Vit(Vit),
    Sec(Sec),
}

/// Ease-out cubic.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    let f = |x: i32, y: i32| x + ((y - x) as f32 * t).round() as i32;
    Rect { l: f(a.l, b.l), t: f(a.t, b.t), r: f(a.r, b.r), b: f(a.b, b.b) }
}

/// One row of the process table: a process, an app group, or a process inside an open group.
#[derive(Clone, Debug, Default)]
struct Line {
    /// Values; summed over the processes of a group (`pid` is then the first one's).
    p: ProcRow,
    /// Group key: the image name, lower case.
    key: String,
    /// Shown name: the app's description when grouped ("Google Chrome"), else the image name.
    title: String,
    /// Processes in this row (more than 1: an app group).
    n: u32,
    /// A process inside an open group.
    child: bool,
    /// An open group (its processes follow).
    open: bool,
}

impl Line {
    fn group(&self) -> bool {
        self.n > 1 && !self.child
    }
}

/// What keeps a row's place while the order is held.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Pin {
    Pid(u32),
    App(String),
}

/// History of one named device (two traces).
struct Series {
    key: String,
    a: VecDeque<f32>,
    b: VecDeque<f32>,
}

impl Series {
    fn new(key: &str) -> Series {
        Series { key: key.to_string(), a: VecDeque::new(), b: VecDeque::new() }
    }
    fn push(&mut self, a: f32, b: f32) {
        push(&mut self.a, a);
        push(&mut self.b, b);
    }
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HIST {
        q.pop_front();
    }
    q.push_back(v);
}

/// Keep `list` in step with `keys` (same order); returns whether the set changed.
fn sync_series(list: &mut Vec<Series>, keys: &[&str]) -> bool {
    let same = list.len() == keys.len() && list.iter().zip(keys).all(|(s, k)| s.key == *k);
    if !same {
        let mut old = std::mem::take(list);
        for k in keys {
            match old.iter().position(|s| s.key == *k) {
                Some(i) => list.push(old.swap_remove(i)),
                None => list.push(Series::new(k)),
            }
        }
    }
    !same
}

/// Add one sample's per-device values to their histories.
fn push_detail(
    cores: &mut Vec<VecDeque<f32>>,
    kern: &mut VecDeque<f32>,
    engines: &mut Vec<Series>,
    disks: &mut Vec<Series>,
    nets: &mut Vec<Series>,
    d: &Detail,
) {
    // A sample without per-core values (counters still priming) adds no zero dip.
    if d.core_pct.is_empty() {
        return;
    }
    if cores.len() != d.core_pct.len() {
        *cores = vec![VecDeque::new(); d.core_pct.len()];
    }
    for (q, v) in cores.iter_mut().zip(&d.core_pct) {
        push(q, *v);
    }
    push(kern, d.kernel.unwrap_or(0.0));
    let keys: Vec<&str> = d.engines.iter().map(|e| e.0.as_str()).collect();
    sync_series(engines, &keys);
    for (s, e) in engines.iter_mut().zip(&d.engines) {
        s.push(e.1, 0.0);
    }
    // Physical disks ("Disk 0") then lettered volumes ("C:") share one list.
    let keys: Vec<&str> = d.disks.iter().chain(&d.vols).map(|x| x.name.as_str()).collect();
    sync_series(disks, &keys);
    for (s, x) in disks.iter_mut().zip(d.disks.iter().chain(&d.vols)) {
        s.push(x.read as f32, x.write as f32);
    }
    let keys: Vec<&str> = d.adapters.iter().map(|x| x.alias.as_str()).collect();
    sync_series(nets, &keys);
    for (s, x) in nets.iter_mut().zip(&d.adapters) {
        s.push(x.down as f32, x.up as f32);
    }
}

/// The page's per-device history and app names, kept for a while after the window closes
/// (and fed meanwhile) so a reopen shows full, unbroken charts at once.
#[derive(Default)]
pub struct Warm {
    cores: Vec<VecDeque<f32>>,
    kern: VecDeque<f32>,
    engines: Vec<Series>,
    disks: Vec<Series>,
    nets: Vec<Series>,
    names: HashMap<String, String>,
    name_fails: HashMap<String, u8>,
    /// `App::m.samples` of the last sample added.
    fed: u64,
}

impl Warm {
    /// Add the sample just taken while the window is closed.
    pub fn push(&mut self, a: &App) {
        if self.fed != a.m.samples {
            self.fed = a.m.samples;
            push_detail(&mut self.cores, &mut self.kern, &mut self.engines, &mut self.disks, &mut self.nets, a.detail());
        }
    }
}

pub struct Monitor {
    pub range: usize,
    pub sort: u8,
    /// Ascending (A-Z, smallest first).
    pub asc: bool,
    /// Process order frozen (values still update).
    pub paused: bool,
    /// Every process instead of the top rows.
    pub all: bool,
    /// Processes grouped by app (saved in the settings).
    pub grouped: bool,
    /// `grouped` taken from the settings yet.
    grouped_init: bool,
    /// Open app groups (keys).
    open: HashSet<String>,
    /// App names by group key; looked up a few per tick.
    names: HashMap<String, String>,
    /// Failed name lookups by key (gives up after a few).
    name_fails: HashMap<String, u8>,
    /// Names asked of the name thread, not answered yet.
    asked: HashSet<String>,
    /// `App::m.samples` of the last sample added to the per-device history.
    fed: u64,
    /// Apps (groups) in the last sample.
    apps: usize,
    /// Row order while paused.
    pinned: Vec<Pin>,
    /// Animate reflows (system animation setting).
    pub motion: bool,
    /// Reflow animation: start and where each card was.
    anim: Option<(std::time::Instant, Vec<(Key, Rect)>)>,
    dpi: u32,
    warn: f32,
    crit: f32,
    /// Sample interval, ms (history samples per second).
    ms: usize,
    snap: Snapshot,
    det: Detail,
    // Whole-machine history (copied from the app each tick, newest last).
    h_cpu: Vec<f32>,
    h_ram: Vec<f32>,
    h_gpu: Vec<f32>,
    h_vram: Vec<f32>,
    h_dact: Vec<f32>,
    h_down: Vec<f32>,
    h_up: Vec<f32>,
    // Kept here while the page is open.
    cores: Vec<VecDeque<f32>>,
    kern: VecDeque<f32>,
    engines: Vec<Series>,
    disks: Vec<Series>,
    nets: Vec<Series>,
    /// Last 14 days (recv, sent), oldest first; month total.
    days: Vec<(u64, u64)>,
    month: u64,
    top: Vec<Line>,
    has_data: bool,
    // ---- layout (content coordinates)
    l: i32,
    r: i32,
    y0: i32,
    vits: Vec<(Vit, Rect)>,
    boxes: Vec<(Sec, Rect)>,
    pub hits: Vec<(Rect, Hit)>,
    /// The device page on screen (None = the overview).
    pub view: Option<Dev>,
    dp: devpage::DevPage,
    /// Font the device tabs are drawn with (set by the host before `layout`).
    pub tab_font: HFONT,
    /// Big light numerals (Bluetooth levels), large and small; set with `tab_font`.
    pub num_font: HFONT,
    pub num_sm_font: HFONT,
    /// The page's semibold face (memory slot sizes); set with `tab_font`.
    pub semi_font: HFONT,
    /// Short memory slot names (`slot_labels`), keyed by a hash of the
    /// slot names they were made from.
    slot_short: std::cell::RefCell<(u64, Vec<String>)>,
    /// Bluetooth module on (from the settings each tick).
    pub bt_on: bool,
    /// Bluetooth page layout: 0 list, 1 rack, 2 hero.
    pub bt_layout: u8,
    /// Add-ons that are on (from the settings each tick).
    pub addons_on: crate::sensors::deep::addons::On,
    /// The add-on tile opened across the Add-ons page.
    pub addon_open: Option<crate::sensors::deep::addons::Addon>,
    /// Earbud "battery on, mic off" fix in progress / its outcome.
    bt_fix: btpage::FixState,
    /// Download of the Bluetooth helper module (AirPods per-bud levels).
    pub(crate) bt_get: crate::sensors::deep::btmod::GetState,
    /// Full speed page.
    sp: speedpage::SpeedState,
    /// Laid out and drawn as the Full speed page instead of the Monitor page.
    pub speed: bool,
    /// Tiles drawn as lit part icons (from the settings each tick).
    pub icons: bool,
    /// What the tray hover window shows (`Settings::hover_items`, from the settings each tick).
    pub hover: u8,
    /// Everything else it shows (`Settings::hover_more`, as `hover::intern` numbers).
    pub hover_more: HashSet<u32>,
    /// Facts with a "show in hover" button: where they are, and their id.
    fact_tiles: Vec<(Rect, u32)>,
    /// This one draws the hover window's items: no buttons, no "click for" hints.
    in_hover: bool,
    /// Icon picks from the settings: memory, GPU, disk, Ethernet style, Wi-Fi style.
    pub icon_picks: [u8; 6],
    /// Moving parts of the icons, stepped by the host each frame.
    pub ianim: liticon::Anim,
}

/// 14 days of data usage (received, sent), oldest first, and this month's total.
fn usage_days(a: &App) -> (Vec<(u64, u64)>, u64) {
    let mut k = usage::today();
    let (yy, mm, _) = usage::ymd(k);
    let month = a.m.usage.month(yy, mm).total();
    let mut days = Vec::with_capacity(14);
    for _ in 0..14 {
        let u = a.m.usage.get(k);
        days.push((u.recv, u.sent));
        k = usage::prev_day(k);
    }
    days.reverse();
    (days, month)
}

impl Monitor {
    pub fn new() -> Monitor {
        Monitor {
            range: 60,
            sort: 0,
            asc: false,
            paused: false,
            all: false,
            grouped: true,
            grouped_init: false,
            open: HashSet::new(),
            names: HashMap::new(),
            name_fails: HashMap::new(),
            asked: HashSet::new(),
            fed: 0,
            apps: 0,
            pinned: Vec::new(),
            motion: true,
            anim: None,
            dpi: 96,
            warn: 75.0,
            crit: 90.0,
            ms: 1000,
            snap: Snapshot::default(),
            det: Detail::default(),
            h_cpu: Vec::new(),
            h_ram: Vec::new(),
            h_gpu: Vec::new(),
            h_vram: Vec::new(),
            h_dact: Vec::new(),
            h_down: Vec::new(),
            h_up: Vec::new(),
            cores: Vec::new(),
            kern: VecDeque::new(),
            engines: Vec::new(),
            disks: Vec::new(),
            nets: Vec::new(),
            days: Vec::new(),
            month: 0,
            top: Vec::new(),
            has_data: false,
            l: 0,
            r: 0,
            y0: 0,
            vits: Vec::new(),
            boxes: Vec::new(),
            hits: Vec::new(),
            // CI screenshots and the frame-time benchmark open a device page directly.
            view: std::env::var("RESMON_DEV").ok().and_then(|k| Dev::from_key(&k)),
            dp: devpage::DevPage::default(),
            tab_font: std::ptr::null_mut(),
            num_font: std::ptr::null_mut(),
            num_sm_font: std::ptr::null_mut(),
            semi_font: std::ptr::null_mut(),
            slot_short: Default::default(),
            bt_on: true,
            bt_layout: 1,
            addons_on: crate::sensors::deep::addons::On::default(),
            addon_open: crate::shots::addon(),
            bt_fix: btpage::FixState::default(),
            bt_get: Default::default(),
            sp: speedpage::SpeedState::default(),
            speed: false,
            icons: false,
            hover: crate::settings::HOVER_ALL,
            hover_more: HashSet::new(),
            fact_tiles: Vec::new(),
            in_hover: false,
            icon_picks: [0; 6],
            ianim: liticon::Anim::default(),
        }
    }

    /// Forget per-device history (the page closed).
    pub fn clear(&mut self) {
        self.cores.clear();
        self.kern.clear();
        self.engines.clear();
        self.disks.clear();
        self.nets.clear();
        self.det.procs = Vec::new();
        self.top.clear();
        self.pinned.clear();
        self.paused = false;
        self.anim = None;
        self.has_data = false;
        self.close_dev();
        self.dp.clear();
    }

    /// Move the history out (the window is closing while the data stays warm).
    pub fn take_warm(&mut self) -> Warm {
        Warm {
            cores: std::mem::take(&mut self.cores),
            kern: std::mem::take(&mut self.kern),
            engines: std::mem::take(&mut self.engines),
            disks: std::mem::take(&mut self.disks),
            nets: std::mem::take(&mut self.nets),
            names: std::mem::take(&mut self.names),
            name_fails: std::mem::take(&mut self.name_fails),
            fed: self.fed,
        }
    }

    /// Take history kept while the window was closed.
    pub fn put_warm(&mut self, w: Warm) {
        self.cores = w.cores;
        self.kern = w.kern;
        self.engines = w.engines;
        self.disks = w.disks;
        self.nets = w.nets;
        self.names = w.names;
        self.name_fails = w.name_fails;
        self.fed = w.fed;
    }

    /// The page is not on screen but its data is still warm: keep the history going
    /// (no layout, no drawing).
    pub fn feed_hidden(&mut self, a: &App) {
        if self.fed != a.m.samples {
            self.fed = a.m.samples;
            push_detail(&mut self.cores, &mut self.kern, &mut self.engines, &mut self.disks, &mut self.nets, a.detail());
        }
    }

    fn sc(&self, v: i32) -> i32 {
        (v * self.dpi as i32 + 48) / 96
    }

    fn scf(&self, v: f32) -> f32 {
        v * self.dpi as f32 / 96.0
    }

    /// Samples covering the chart range.
    fn n(&self) -> usize {
        (self.range * 1000 / self.ms.max(1)).clamp(2, HIST)
    }

    /// Take the sample the app just made. Returns true when the page must be laid out
    /// again (a device appeared or went away).
    pub fn feed(&mut self, a: &App) -> bool {
        let shape = self.shape();
        self.ms = a.m.s.interval_ms.max(100) as usize;
        self.bt_on = a.m.s.mod_bluetooth;
        self.bt_layout = a.m.s.bt_layout_now();
        self.addons_on = a.m.s.addons_on();
        // RESMON_TILES=icons: the CI frame-time benchmark of the icon tiles.
        static FORCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        self.icons = a.m.s.tile_icons || *FORCE.get_or_init(|| std::env::var("RESMON_TILES").is_ok_and(|v| v == "icons"));
        self.icon_picks = [a.m.s.icon_mem, a.m.s.icon_gpu, a.m.s.icon_disk, a.m.s.icon_eth, a.m.s.icon_wifi, a.m.s.icon_net];
        self.hover = a.m.s.hover_items;
        self.set_hover_more(&a.m.s.hover_more);
        if !self.bt_on && self.view == Some(Dev::Bluetooth) {
            self.close_dev();
        }
        self.warn = a.m.s.warn_pct;
        self.crit = a.m.s.crit_pct;
        self.snap = a.m.snap.clone();
        self.det = a.detail().clone();
        let copy = |m: Metric| a.m.hist[m.idx()].iter().copied().collect::<Vec<f32>>();
        self.h_cpu = copy(Metric::Cpu);
        self.h_ram = copy(Metric::Ram);
        self.h_gpu = copy(Metric::Gpu);
        self.h_vram = copy(Metric::Vram);
        self.h_dact = copy(Metric::DiskActive);
        self.h_down = copy(Metric::Down);
        self.h_up = copy(Metric::Up);

        // Once per sample: an immediate refill on open must not repeat the last point.
        if self.fed != a.m.samples {
            self.fed = a.m.samples;
            push_detail(&mut self.cores, &mut self.kern, &mut self.engines, &mut self.disks, &mut self.nets, &self.det);
        }

        (self.days, self.month) = usage_days(a);

        if !self.grouped_init {
            self.grouped_init = true;
            self.grouped = a.m.s.proc_groups;
        }
        if self.grouped {
            self.lookup_names();
        }
        self.sort_top();
        self.feed_dev();
        self.has_data = true;
        // A device page's cards follow its facts (outages, screens, adapters): lay it out each tick.
        shape != self.shape() || self.view.is_some()
    }

    /// Friendly names of apps not named yet: asked of the name thread (a few per tick),
    /// answers picked up on later ticks. Nothing here reads a file on the UI thread.
    fn lookup_names(&mut self) {
        for (k, n) in appname::answers() {
            self.asked.remove(&k);
            match n {
                Some(n) => {
                    self.names.insert(k, n);
                }
                None => {
                    // Another process of the app may be readable next time; give up after 3.
                    let f = self.name_fails.entry(k.clone()).or_insert(0);
                    *f += 1;
                    if *f >= 3 {
                        let bare = self.det.procs.iter().find(|p| p.name.eq_ignore_ascii_case(&k)).map_or(k.clone(), |p| appname::bare(&p.name).to_string());
                        self.names.insert(k, bare);
                    }
                }
            }
        }
        let mut n = 0;
        for p in &self.det.procs {
            if n >= NAMES_PER_TICK {
                break;
            }
            let k = p.name.to_lowercase();
            if !self.names.contains_key(&k) && !self.asked.contains(&k) {
                appname::ask(&k, p.pid);
                self.asked.insert(k);
                n += 1;
            }
        }
    }

    fn title_of(&self, name: &str, key: &str) -> String {
        self.names.get(key).cloned().unwrap_or_else(|| appname::bare(name).to_string())
    }

    /// Sort by key `k` (0 CPU, 1 memory, 2 disk, 3 GPU, 4 name, 5 threads, 6 PID); the
    /// current key again flips the direction.
    pub fn set_sort(&mut self, k: u8) {
        let k = k.min(6);
        if k == self.sort {
            self.asc = !self.asc;
        } else {
            self.sort = k;
            self.asc = k == 4;
        }
        self.resort();
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if !self.paused {
            self.sort_top();
        }
    }

    pub fn toggle_all(&mut self) {
        self.all = !self.all;
        self.resort();
    }

    /// Group by app / flat list. Returns the new state (to save).
    pub fn toggle_grouped(&mut self) -> bool {
        self.grouped = !self.grouped;
        self.grouped_init = true;
        self.pinned.clear();
        if self.grouped {
            self.lookup_names();
        }
        self.resort();
        self.grouped
    }

    /// Open or close the app group on row `i`.
    pub fn toggle_open(&mut self, i: u32) {
        let Some(l) = self.top.get(i as usize).filter(|l| l.group()) else { return };
        let k = l.key.clone();
        if !self.open.remove(&k) {
            self.open.insert(k);
        }
        // Keep the held order; only the children change.
        let p = self.paused;
        self.paused = !self.pinned.is_empty();
        self.sort_top();
        self.paused = p;
    }

    /// Re-sort now, even while paused (the user asked for a new order).
    fn resort(&mut self) {
        let p = self.paused;
        self.paused = false;
        self.sort_top();
        self.paused = p;
    }

    fn sort_top(&mut self) {
        // Top-level rows: one per app when grouped, else one per process.
        let lines: Vec<Line> = if self.grouped {
            let mut by: HashMap<String, usize> = HashMap::new();
            let mut v: Vec<Line> = Vec::new();
            for p in &self.det.procs {
                let k = p.name.to_lowercase();
                match by.get(&k) {
                    Some(&i) => {
                        let g = &mut v[i];
                        g.n += 1;
                        g.p.cpu = (g.p.cpu + p.cpu).min(100.0);
                        g.p.mem += p.mem;
                        g.p.io += p.io;
                        g.p.gpu = (g.p.gpu + p.gpu).min(100.0);
                        g.p.threads += p.threads;
                    }
                    None => {
                        by.insert(k.clone(), v.len());
                        let title = self.title_of(&p.name, &k);
                        v.push(Line { p: p.clone(), key: k, title, n: 1, ..Line::default() });
                    }
                }
            }
            v
        } else {
            self.det.procs.iter().map(|p| Line { p: p.clone(), key: p.name.to_lowercase(), title: p.name.clone(), n: 1, ..Line::default() }).collect()
        };
        self.apps = lines.len();
        let pin = |l: &Line| if self.grouped { Pin::App(l.key.clone()) } else { Pin::Pid(l.p.pid) };
        let tops: Vec<Line> = if self.paused && !self.pinned.is_empty() {
            let mut by: HashMap<Pin, Line> = lines.into_iter().map(|l| (pin(&l), l)).collect();
            self.pinned.iter().filter_map(|k| by.remove(k)).collect()
        } else {
            let mut v = lines;
            self.order(&mut v);
            let n = if self.all { v.len() } else { TOPN };
            v.truncate(n);
            self.pinned = v.iter().map(pin).collect();
            v
        };
        // Open groups list their processes right below.
        let mut out = Vec::with_capacity(tops.len());
        for mut l in tops {
            if !(l.group() && self.open.contains(&l.key)) {
                out.push(l);
                continue;
            }
            l.open = true;
            let key = l.key.clone();
            out.push(l);
            let mut kids: Vec<Line> = self
                .det
                .procs
                .iter()
                .filter(|p| p.name.to_lowercase() == key)
                .map(|p| Line { p: p.clone(), key: key.clone(), title: p.name.clone(), n: 1, child: true, open: false })
                .collect();
            if self.paused {
                kids.sort_by_key(|k| k.p.pid);
            } else {
                self.order(&mut kids);
            }
            out.extend(kids);
        }
        self.top = out;
    }

    /// Sort rows by the current key and direction.
    fn order(&self, v: &mut [Line]) {
        let num = |l: &Line| -> f64 {
            let p = &l.p;
            match self.sort {
                1 => p.mem as f64,
                2 => p.io,
                3 => f64::from(p.gpu),
                5 => f64::from(p.threads),
                6 => f64::from(p.pid),
                _ => f64::from(p.cpu),
            }
        };
        if self.sort == 4 {
            v.sort_by_cached_key(|l| (l.title.to_lowercase(), l.p.pid));
        } else {
            // Ascending, ties by memory; reversed below for "largest first".
            v.sort_by(|a, b| num(a).partial_cmp(&num(b)).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.p.mem.cmp(&b.p.mem)));
        }
        if !self.asc {
            v.reverse();
        }
    }

    /// Process rows the table is laid out for.
    fn rows(&self) -> usize {
        if self.all {
            self.top.len().max(1)
        } else {
            TOPN + self.top.iter().filter(|l| l.child).count()
        }
    }

    /// What decides the layout besides the width.
    fn shape(&self) -> [usize; 14] {
        let hw = &self.det.hw;
        [
            self.det.core_pct.len(),
            self.det.engines.len(),
            self.det.disks.len(),
            self.det.adapters.len(),
            hw.vols.len(),
            usize::from(self.snap.gpu.is_some()) + 2 * usize::from(self.det.vram_total > 0),
            self.sys_tiles().len(),
            hw.dimms.len(),
            hw.displays.len(),
            self.rows(),
            self.det.adapters.iter().filter(|a| a.connected).count(),
            if self.bt_on { self.bt().len() } else { 0 } + 100 * self.addons_on.0.iter().filter(|b| **b).count(),
            usize::from(self.icons),
            usize::from(self.snap.battery.is_some()),
        ]
    }

    /// Key facts of the machine for the "This PC" card.
    fn sys_tiles(&self) -> Vec<(&'static str, String)> {
        let hw = &self.det.hw;
        let mut v: Vec<(&'static str, String)> = Vec::new();
        let mut add = |k: &'static str, val: &str| {
            if !val.is_empty() {
                v.push((k, val.to_string()));
            }
        };
        add("WINDOWS", &hw.os);
        add("VERSION", &hw.os_ver);
        add("DEVICE", &hw.device);
        add("MOTHERBOARD", &hw.board);
        add("BIOS", &hw.bios);
        add("GPU DRIVER", &hw.gpu_driver);
        if let Some(b) = &self.snap.battery {
            let st = if b.charging { "charging" } else if b.on_ac { "plugged in" } else { "on battery" };
            v.push(("BATTERY", format!("{}% \u{00B7} {}", b.percent, st)));
        }
        v
    }

    /// Tiles of a key/value grid (see `Draw::kv_grid`).
    fn kv_rects(&self, l: i32, t: i32, w: i32, cols: i32, n: usize) -> Vec<Rect> {
        let g = self.sc(8);
        let tw = (w - g * (cols - 1)) / cols;
        let th = self.sc(48);
        (0..n as i32)
            .map(|i| {
                let (cx, cy) = (i % cols, i / cols);
                let x = l + cx * (tw + g);
                Rect { l: x, t: t + cy * (th + g), r: if cx == cols - 1 { l + w } else { x + tw }, b: t + cy * (th + g) + th }
            })
            .collect()
    }

    fn sys_cols(&self, w: i32) -> i32 {
        (w / self.sc(200)).clamp(1, 4)
    }

    /// Memory slot tiles across width `w`: (columns, rows, tile width).
    /// Tiles never get narrower than `DIMM_MIN_W` (a size such as "12.0 GB"
    /// and a slot name need that much in every look); more slots than fit
    /// wrap into balanced rows (8 slots: 4 x 2).
    pub(crate) fn dimm_grid(&self, w: i32) -> (i32, i32, i32) {
        dimm_grid(self.det.hw.dimms.len() as i32, w, self.dpi, self.dimm_min_w())
    }

    /// Narrowest slot tile: the widest size ("88.8 GB") in the look's
    /// semibold face plus the tile's padding, so Lime's wide mono wraps
    /// sooner than Tactile's condensed face.
    /// A fixed control width of `base` DIP, wider when `text` in the page's face needs more than the
    /// control has beside `pad` px of room (the wide mono faces of HUD, Flash and Lime Up; the three
    /// older looks never reach it, so their layouts stay as they were).
    pub(crate) fn fit_w(&self, base: i32, text: &str, pad: i32) -> i32 {
        let w = self.sc(base);
        if self.tab_font.is_null() {
            return w;
        }
        w.max(crate::render::measure_text(self.tab_font, text).0 + pad)
    }

    pub(crate) fn dimm_min_w(&self) -> i32 {
        if self.semi_font.is_null() {
            return self.sc(DIMM_MIN_W);
        }
        (crate::render::measure_text(self.semi_font, DIMM_WORST).0 + self.sc(8 + 8)).max(self.sc(56))
    }

    /// `slot_labels` of the memory slots, made again only when the slots change.
    fn slot_short(&self) -> std::cell::Ref<'_, (u64, Vec<String>)> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for d in &self.det.hw.dimms {
            d.slot.hash(&mut h);
        }
        let key = h.finish() | 1;
        if self.slot_short.borrow().0 != key {
            let v = slot_labels(&self.det.hw.dimms.iter().map(|d| d.slot.as_str()).collect::<Vec<_>>());
            *self.slot_short.borrow_mut() = (key, v);
        }
        self.slot_short.borrow()
    }

    /// Name drawn under memory slot tile `i`, `avail` px wide in `font`: the
    /// short form (`slot_labels`, "P0 CHANNEL A DIMM 0" -> "A") in every
    /// layout, wide or narrow, so the tiles read alike everywhere; ellipsized
    /// only when even that does not fit.
    pub(crate) fn slot_label(&self, i: usize, font: HFONT, avail: i32) -> String {
        let short = self.slot_short();
        let name = short.1.get(i).map(String::as_str).or_else(|| self.det.hw.dimms.get(i).map(|d| d.slot.as_str())).unwrap_or("");
        crate::render::ellipsize(font, name, avail).into_owned()
    }

    /// Height of the memory slots block (caption, tiles, maker line) at width `w`.
    pub(crate) fn dimm_h(&self, w: i32) -> i32 {
        let (_, rows, _) = self.dimm_grid(w);
        self.sc(20) + rows * self.sc(DIMM_H) + (rows - 1) * self.sc(8) + self.sc(8 + 18)
    }

    /// Width of the memory slots column of "This PC" at inner width `iw`
    /// (half of it, past the two-column break, as `system` draws it).
    fn sys_mem_w(&self, iw: i32) -> i32 {
        if iw >= self.sc(640) {
            iw / 2 - self.sc(14)
        } else {
            iw
        }
    }

    /// Where a card is drawn now (moving toward its new place after a reflow).
    fn cur(&self, k: Key, r: Rect) -> Rect {
        match &self.anim {
            Some((t0, from)) => {
                let t = t0.elapsed().as_secs_f32() / MOVE_S;
                match from.iter().find(|x| x.0 == k) {
                    Some((_, a)) if t < 1.0 => lerp_rect(*a, r, ease(t)),
                    _ => r,
                }
            }
            None => r,
        }
    }

    /// Cards still moving after a reflow.
    pub fn animating(&self) -> bool {
        if self.speed {
            return self.speed_animating();
        }
        self.anim.as_ref().is_some_and(|a| a.0.elapsed().as_secs_f32() < MOVE_S)
    }

    fn shown(&self) -> Vec<(Key, Rect)> {
        let v = self.vits.iter().map(|(k, r)| (Key::Vit(*k), self.cur(Key::Vit(*k), *r)));
        v.chain(self.boxes.iter().map(|(k, r)| (Key::Sec(*k), self.cur(Key::Sec(*k), *r)))).collect()
    }

    fn has_gpu(&self) -> bool {
        self.snap.gpu.is_some() || !self.det.engines.is_empty()
    }

    // ------------------------------------------------------------------ layout

    /// Lay the page out between `l` and `r` from `y0` (content coordinates); returns the bottom.
    pub fn layout(&mut self, dpi: u32, l: i32, r: i32, y0: i32) -> i32 {
        // A big width change (maximize, restore, snap) glides the cards to their new places;
        // small steps (dragging the border) follow at once.
        let old_w = self.r - self.l;
        let jump = self.motion && !self.boxes.is_empty() && dpi == self.dpi && ((r - l) - old_w).abs() >= self.sc(80);
        if jump {
            self.anim = Some((std::time::Instant::now(), self.shown()));
        } else if !self.animating() {
            self.anim = None;
        }
        self.dpi = dpi;
        self.l = l;
        self.r = r;
        self.y0 = y0;
        self.vits.clear();
        self.boxes.clear();
        self.hits.clear();
        self.fact_tiles.clear();
        if self.speed {
            self.anim = None;
            return self.speed_layout(l, r, y0);
        }
        if self.view.is_some() {
            self.anim = None;
            return self.layout_dev(l, r, y0);
        }
        let gap = self.sc(12);
        let w = r - l;
        let mut y = y0;

        // Strip: chips on the left (drawn only), range control on the right.
        let sh = self.sc(28);
        let segw = self.sc(40);
        let mut x = r - segw * RANGES.len() as i32 - self.sc(4);
        let range_l = x;
        for (_, secs) in RANGES {
            let seg = Rect { l: x, t: y + self.sc(2), r: x + segw, b: y + sh - self.sc(2) };
            self.hits.push((seg, Hit::Range(secs)));
            x += segw;
        }
        // Gauges | Icons, left of the range control.
        let tw = self.sc(58);
        let mut x = range_l - self.sc(12) - tw * 2;
        for on in [false, true] {
            let seg = Rect { l: x, t: y + self.sc(2), r: x + tw, b: y + sh - self.sc(2) };
            self.hits.push((seg, Hit::TileStyle(on)));
            x += tw;
        }
        // "Show in hover" for the chips (up time, processes, threads, handles).
        let pr = range_l - self.sc(12) - tw * 2 - self.sc(10);
        self.pin(hover::Item::Counts, pr, y + self.sc(2));
        y += sh + gap;

        // Vitals.
        if self.icons {
            y = self.layout_icon_tiles(l, r, y, gap);
        } else {
        let mut vk = vec![Vit::Cpu, Vit::Mem];
        if self.has_gpu() {
            vk.push(Vit::Gpu);
        }
        if self.det.vram_total > 0 && self.snap.vram_used.is_some() {
            vk.push(Vit::Vram);
        }
        vk.push(Vit::Disk);
        vk.push(Vit::Net);
        let per = if w >= self.sc(1100) {
            vk.len()
        } else if w >= self.sc(560) {
            3
        } else {
            2
        };
        let th = self.sc(150);
        for (row, chunk) in vk.chunks(per).enumerate() {
            // A short last row stretches its tiles so no gap is left.
            let n = chunk.len() as i32;
            let tw = (w - gap * (n - 1)) / n;
            let t = y + row as i32 * (th + gap);
            for (i, v) in chunk.iter().enumerate() {
                let x = l + i as i32 * (tw + gap);
                let rr = if i as i32 == n - 1 { r } else { x + tw };
                let rc = Rect { l: x, t, r: rr, b: t + th };
                self.vits.push((*v, rc));
                self.push_pin(rc, rc.r - self.sc(6), *v);
                if let Some(d) = self.vit_dev(*v) {
                    self.hits.push((rc, Hit::Open(d)));
                }
            }
        }
        y += vk.len().div_ceil(per) as i32 * (th + gap);
        }

        // Sections: 1 to 4 columns, 6 on a wide or ultrawide window (CPU, memory,
        // GPU, disks and network side by side in one row; Bluetooth beside This PC).
        let cols = sec_cols(w, self.dpi);
        let mut items: Vec<(Sec, i32)> = vec![(Sec::Cpu, cols.min(2)), (Sec::Mem, 1)];
        if self.has_gpu() {
            items.push((Sec::Gpu, 1));
        }
        let wide = if cols == 4 { 2 } else { 1 };
        items.push((Sec::Disk, wide));
        items.push((Sec::Net, wide));
        if self.has_bt() {
            items.push((Sec::Bt, if cols >= 6 { 2 } else { 1 }));
        }
        if self.has_addons() {
            items.push((Sec::Addons, 1));
        }
        let sys = if cols >= 6 && self.has_bt() { cols - 2 } else { cols };
        items.push((Sec::Sys, sys));
        items.push((Sec::Procs, cols));
        // Pack into rows; the last card of a short row takes the rest of it.
        let mut rows: Vec<Vec<(Sec, i32)>> = Vec::new();
        let mut used = cols;
        for it in items {
            if used + it.1 > cols {
                rows.push(Vec::new());
                used = 0;
            }
            used += it.1;
            rows.last_mut().unwrap().push(it);
        }
        let colw = (w - gap * (cols - 1)) as f32 / cols as f32;
        for row in rows.iter_mut() {
            let sum: i32 = row.iter().map(|x| x.1).sum();
            if sum < cols {
                row.last_mut().unwrap().1 += cols - sum;
            }
            let mut c0 = 0;
            let mut rects = Vec::new();
            let mut h = 0;
            for (sec, span) in row.iter() {
                let x0 = l + (c0 as f32 * (colw + gap as f32)).round() as i32;
                let x1 = l + ((c0 + span) as f32 * (colw + gap as f32) - gap as f32).round() as i32;
                let x1 = if c0 + span == cols { r } else { x1 };
                h = h.max(self.need_h(*sec, x1 - x0));
                rects.push((*sec, x0, x1));
                c0 += span;
            }
            for (sec, x0, x1) in rects {
                let rc = Rect { l: x0, t: y, r: x1, b: y + h };
                self.boxes.push((sec, rc));
                self.section_hits(sec, rc);
            }
            y += h + gap;
        }
        y
    }

    /// Height a section needs at width `w`.
    fn need_h(&self, sec: Sec, w: i32) -> i32 {
        let s = |v: i32| self.sc(v);
        let head = s(14 + 20 + 12);
        let foot = s(16);
        match sec {
            Sec::Cpu => {
                let left = s(170 + 18 + 14 + 86);
                let right = s(170 + 18 + 14 + 48 * 2 + 8);
                if w >= s(640) {
                    head + left.max(right) + foot
                } else {
                    head + left + s(16) + right + foot
                }
            }
            Sec::Mem => head + s(36 + 26 + 44 + 14) + s(48 * 3 + 8 * 2) + s(12 + 64) + foot,
            Sec::Gpu => {
                let n = self.det.engines.len().max(1) as i32;
                head + n * s(26) + s(24) + s(2 * 26) + s(12 + 64) + foot
            }
            Sec::Disk => {
                let n = self.det.disks.len().max(1) as i32;
                let v = self.det.hw.vols.len() as i32;
                head + n * s(84) + if v > 0 { s(24) + v * s(24) } else { 0 } + foot
            }
            Sec::Net => {
                let on = self.det.adapters.iter().filter(|a| a.connected).count();
                let off = if on < self.det.adapters.len() { s(26) } else { 0 };
                head + on.max(1) as i32 * s(84) + off + s(24 + 70) + foot
            }
            Sec::Sys => {
                let iw = w - s(32);
                let n = self.sys_tiles().len() as i32;
                if n == 0 {
                    return head + s(40) + foot;
                }
                let tc = self.sys_cols(iw);
                let tiles = (n + tc - 1) / tc * s(48 + 8);
                let mem = self.dimm_h(self.sys_mem_w(iw));
                let disp = s(20) + self.det.hw.displays.len().max(1) as i32 * s(44);
                let rest = if iw >= s(640) { mem.max(disp) } else { mem + s(16) + disp };
                head + tiles + s(8) + rest + foot
            }
            Sec::Bt => self.bt_card_h(),
            Sec::Addons => self.sc(14 + 20 + 12) + (self.addons_on.0.iter().filter(|b| **b).count().max(1) as i32) * self.sc(34) + self.sc(12),
            Sec::Procs => head + s(28) + self.rows() as i32 * s(30) + s(8 + 24) + foot,
        }
    }

    fn proc_cols(&self, r: Rect) -> Vec<(usize, i32, i32)> {
        // (column, left, right): 0 avatar, 1 name, 2 cpu, 3 mem, 4 disk, 5 gpu, 6 threads, 7 pid
        let s = |v: i32| self.sc(v);
        let (l, rr) = (r.l + s(16), r.r - s(16));
        let gap = s(12);
        let full = r.w() >= s(900);
        // Grouped: a chevron slot before the avatar.
        let chev = if self.grouped { s(16) } else { 0 };
        let l = l + chev;
        let fixed = s(22) + chev + if full { 2 * s(58) } else { 0 };
        let flex: Vec<f32> = if full { vec![1.4, 1.0, 1.0, 1.0, 0.7] } else { vec![1.4, 1.0, 1.0, 1.0] };
        let ncol = 1 + flex.len() + if full { 2 } else { 0 };
        let room = (rr - l - fixed - gap * (ncol as i32 - 1)).max(0) as f32;
        let tot: f32 = flex.iter().sum();
        let mut out = Vec::new();
        let mut x = l;
        out.push((0, x, x + s(22)));
        x += s(22) + gap;
        for (i, f) in flex.iter().enumerate() {
            let cw = (room * f / tot).round() as i32;
            out.push((i + 1, x, x + cw));
            x += cw + gap;
        }
        if full {
            out.push((6, x, x + s(58)));
            x += s(58) + gap;
            out.push((7, x, rr));
        }
        out
    }

    /// The device page a vital tile opens.
    /// Icon view tiles: CPU, memory, the GPU group (one to three parts wide),
    /// disk, network and battery, packed into rows of about equal weight that
    /// fill the width. Returns the bottom (with the gap under it).
    fn layout_icon_tiles(&mut self, l: i32, r: i32, y: i32, gap: i32) -> i32 {
        let mut vk: Vec<(Vit, i32)> = vec![(Vit::Cpu, 1), (Vit::Mem, 1)];
        if self.has_gpu() {
            vk.push((Vit::Gpu, self.gpu_parts().len() as i32));
        }
        vk.push((Vit::Disk, 1));
        vk.push((Vit::Net, 1));
        if self.snap.battery.is_some() {
            vk.push((Vit::Bat, 1));
        }
        let w = r - l;
        let total: i32 = vk.iter().map(|v| v.1).sum();
        let cap = (w / self.sc(150)).clamp(2, total.max(2));
        let nrows = (total + cap - 1) / cap;
        let target = (total + nrows - 1) / nrows;
        let mut rows: Vec<Vec<(Vit, i32)>> = vec![Vec::new()];
        for v in vk {
            let used: i32 = rows.last().map_or(0, |r| r.iter().map(|x| x.1).sum());
            if used > 0 && used + v.1 > target {
                rows.push(Vec::new());
            }
            if let Some(r) = rows.last_mut() {
                r.push(v);
            }
        }
        let th = self.sc(150);
        let mut t = y;
        for row in &rows {
            let n = row.len() as i32;
            let units: i32 = row.iter().map(|x| x.1).sum::<i32>().max(1);
            let avail = w - gap * (n - 1);
            let mut x = l;
            let mut acc = 0;
            for (i, (v, wt)) in row.iter().enumerate() {
                acc += wt;
                let rr = if i as i32 == n - 1 { r } else { l + avail * acc / units + gap * i as i32 };
                let rc = Rect { l: x, t, r: rr, b: t + th };
                self.vits.push((*v, rc));
                // The style button first: it wins over the tile's own click.
                let pick = match v {
                    Vit::Mem => Some(0),
                    Vit::Gpu => Some(1),
                    Vit::Disk => Some(2),
                    Vit::Net => Some(3),
                    _ => None,
                };
                let b = self.sc(24);
                if let Some(k) = pick {
                    self.hits.push((Rect { l: rc.r - b - self.sc(6), t: rc.t + self.sc(6), r: rc.r - self.sc(6), b: rc.t + self.sc(6) + b }, Hit::IconPick(k)));
                }
                // "Show in hover" sits left of the style button (or in its place).
                let pin_r = if pick.is_some() { rc.r - self.sc(6) - b - self.sc(2) } else { rc.r - self.sc(6) };
                self.push_pin(rc, pin_r, *v);
                if let Some(d) = self.vit_dev(*v) {
                    self.hits.push((rc, Hit::Open(d)));
                }
                x = rr + gap;
            }
            t += th + gap;
        }
        t
    }

    /// The hover-window item a tile stands for.
    fn vit_hover(v: Vit) -> u8 {
        use crate::settings::*;
        match v {
            Vit::Cpu => HOVER_CPU,
            Vit::Mem => HOVER_MEM,
            Vit::Gpu | Vit::Vram => HOVER_GPU, // the VRAM tile has an item of its own (`push_pin`)
            Vit::Disk => HOVER_DISK,
            Vit::Net => HOVER_NET,
            Vit::Bat => HOVER_BAT,
        }
    }

    /// A tile's "show in hover" button, 24 px, top right of `tile` ending at `right`.
    fn push_pin(&mut self, tile: Rect, right: i32, v: Vit) {
        let b = self.sc(24);
        let t = tile.t + self.sc(6);
        if v == Vit::Vram {
            return self.pin(hover::Item::Vram, right, t);
        }
        self.hits.push((Rect { l: right - b, t, r: right, b: t + b }, Hit::HoverPin(Self::vit_hover(v))));
    }

    /// Parts of the GPU group in the icon view: load, then VRAM and temperature when known.
    fn gpu_parts(&self) -> Vec<u8> {
        let mut v = vec![0];
        if self.det.vram_total > 0 && self.snap.vram_used.is_some() || self.det.vram_shared.is_some() {
            v.push(1);
        }
        if self.snap.gpu_temp.is_some() {
            v.push(2);
        }
        v
    }

    /// Glyphs for this machine (settings picks, auto ones detected).
    fn picks(&self) -> liticon::Picks {
        liticon::resolve(self.icon_picks, liticon::detect(&self.det, &self.snap))
    }

    /// Icon tiles on screen with parts that move: the host steps `ianim` and
    /// repaints just the tiles.
    pub fn icons_moving(&self) -> bool {
        if !self.motion || self.speed {
            return false;
        }
        match self.view {
            // A device page: its part card, or the Bluetooth cards (charging, low).
            Some(_) => self.part_moving() || self.bt_moving() || self.addons_moving(),
            None => self.icons && !self.vits.is_empty() && self.icons_busy(),
        }
    }

    /// A tile on screen has a glyph whose parts move at the current values.
    fn icons_busy(&self) -> bool {
        let s = &self.snap;
        let pk = self.picks();
        let lv = |v: f32| Live { v, ..Live::default() };
        self.vits.iter().any(|(v, _)| match v {
            Vit::Gpu => pk.gpu.moves(&lv(s.gpu.unwrap_or(0.0))) || Glyph::Temp.moves(&lv(s.gpu_temp.unwrap_or(0.0))),
            Vit::Disk => pk.disk.moves(&lv(s.disk_active.unwrap_or(0.0))),
            Vit::Net => pk.net.moves(&Live { down: log_frac(s.net_down), up: log_frac(s.net_up), ..Live::default() }),
            Vit::Bat => s.battery.as_ref().is_some_and(|b| {
                Glyph::Battery.moves(&Live { v: b.percent as f32, charging: b.charging, on_ac: b.on_ac, ..Live::default() })
            }),
            _ => false,
        })
    }

    /// The tiles band (content coordinates).
    pub fn tiles_band(&self) -> Option<Rect> {
        if self.view.is_some() {
            if matches!(self.view, Some(Dev::Disk(_))) {
                return self.drives_band().map(|b| Rect { l: self.l, r: self.r, ..b });
            }
            if !self.dp.part.is_empty() {
                return Some(Rect { l: self.l, r: self.r, ..self.dp.part });
            }
            if self.view == Some(Dev::Addons) {
                return self.addons_band();
            }
            return self.bt_band();
        }
        let t = self.vits.iter().map(|v| v.1.t).min()?;
        let b = self.vits.iter().map(|v| v.1.b).max()?;
        Some(Rect { l: self.l, t, r: self.r, b })
    }

    /// Step the icons' moving parts.
    pub fn step_icons(&mut self, dt: f32) {
        let s = &self.snap;
        self.ianim.step(dt, log_frac(s.net_down), log_frac(s.net_up), s.gpu.unwrap_or(0.0), s.disk_active.unwrap_or(0.0));
    }

    /// Style menu for the icon tile `k` (0 memory, 1 GPU, 2 disk, 3 network):
    /// (label, setting slot, value, checked); slot 255 = a heading.
    pub fn icon_menu(&self, k: u8) -> Vec<(String, u8, u8, bool)> {
        let seen = liticon::detect(&self.det, &self.snap);
        let p = self.icon_picks;
        let mut v = Vec::new();
        fn list(v: &mut Vec<(String, u8, u8, bool)>, p: [u8; 6], slot: usize, t: &[(&str, &str)], auto: Option<&str>) {
            for (i, (_, name)) in t.iter().enumerate() {
                let label = match (i, auto) {
                    (0, Some(a)) => format!("Auto ({a})"),
                    _ => (*name).to_string(),
                };
                v.push((label, slot as u8, i as u8, p[slot] as usize == i));
            }
        }
        // "Soldered (LPDDR on the board)" -> "Soldered": no nested brackets in "Auto (...)".
        let det_name = |t: &[(&str, &str)], i: u8| {
            if i == 0 {
                "detecting".to_string()
            } else {
                let n = t[(i as usize).min(t.len() - 1)].1;
                n.split(" (").next().unwrap_or(n).to_string()
            }
        };
        match k {
            0 => list(&mut v, p, 0, &liticon::MEM_CHOICES, Some(&det_name(&liticon::MEM_CHOICES, seen[0]))),
            1 => list(&mut v, p, 1, &liticon::GPU_CHOICES, Some(&det_name(&liticon::GPU_CHOICES, seen[1]))),
            2 => list(&mut v, p, 2, &liticon::DISK_CHOICES, Some(&det_name(&liticon::DISK_CHOICES, seen[2]))),
            _ => {
                let now = match seen[3] {
                    1 => "Wi-Fi",
                    2 => "Ethernet",
                    _ => "detecting",
                };
                list(&mut v, p, 5, &liticon::NET_CHOICES, Some(&format!("{now} in use")));
                v.push(("Ethernet style".into(), 255, 0, false));
                list(&mut v, p, 3, &liticon::ETH_CHOICES, None);
                v.push(("Wi-Fi style".into(), 255, 0, false));
                list(&mut v, p, 4, &liticon::WIFI_CHOICES, None);
            }
        }
        v
    }

    fn vit_dev(&self, v: Vit) -> Option<Dev> {
        Some(match v {
            Vit::Cpu => Dev::Cpu,
            Vit::Mem => Dev::Mem,
            Vit::Gpu | Vit::Vram => Dev::Gpu,
            Vit::Disk => Dev::Disk(self.det.disks.iter().find_map(|d| d.num)?),
            Vit::Net => Dev::Net,
            Vit::Bat => return None,
        })
    }

    fn section_hits(&mut self, sec: Sec, r: Rect) {
        let head = self.sc(14 + 20 + 12);
        // "Show in hover" first: it wins over what is under it.
        if sec != Sec::Procs {
            self.pin_card(hover::Item::Sec(sec), r);
        }
        match sec {
            Sec::Cpu => self.hits.push((r, Hit::Open(Dev::Cpu))),
            Sec::Mem => self.hits.push((r, Hit::Open(Dev::Mem))),
            Sec::Gpu => self.hits.push((r, Hit::Open(Dev::Gpu))),
            Sec::Net => {
                // "Show in hover" for data usage, right of the 14-day bars (see `nets`).
                let on = self.det.adapters.iter().filter(|a| a.connected).count();
                let off = if on < self.det.adapters.len() { self.sc(26) } else { 0 };
                for i in 0..on {
                    self.pin(hover::Item::Net(i), r.r - self.sc(12), r.t + head + i as i32 * self.sc(84));
                }
                let t = r.t + head + on.max(1) as i32 * self.sc(84) + off + self.sc(24);
                let b = self.sc(24);
                self.hits.push((Rect { l: r.r - self.sc(12) - b, t, r: r.r - self.sc(12), b: t + b }, Hit::HoverPin(crate::settings::HOVER_USAGE)));
                self.hits.push((r, Hit::Open(Dev::Net)));
            }
            Sec::Bt => self.hits.push((r, Hit::Open(Dev::Bluetooth))),
            Sec::Addons => self.hits.push((r, Hit::Open(Dev::Addons))),
            Sec::Disk => {
                let rows: Vec<u32> = self.det.disks.iter().map(|d| d.num.unwrap_or(u32::MAX)).collect();
                let mut y = r.t + head;
                for n in rows {
                    let rh = self.sc(84);
                    if n != u32::MAX {
                        self.pin(hover::Item::Drive(n), r.r - self.sc(12), y);
                        self.hits.push((Rect { l: r.l + self.sc(8), t: y, r: r.r - self.sc(8), b: y + rh }, Hit::Open(Dev::Disk(n))));
                    }
                    y += rh;
                }
            }
            Sec::Sys => {
                let screens = self.det.hw.displays.len();
                let iw = r.w() - self.sc(32);
                let n = self.sys_tiles().len() as i32;
                let tc = self.sys_cols(iw).max(1);
                let tiles = (n + tc - 1) / tc * self.sc(48 + 8);
                let top = r.t + head + tiles + self.sc(8);
                // Displays list: right half when wide, below memory when narrow (as `system` draws it).
                let (l, rr) = (r.l + self.sc(16), r.r - self.sc(16));
                let (dl, dt) = if iw >= self.sc(640) { ((l + rr) / 2 + self.sc(14), top) } else { (l, top + self.dimm_h(self.sys_mem_w(iw)) + self.sc(16)) };
                let mut y = dt + self.sc(20);
                for i in 0..screens {
                    self.pin(hover::Item::Screen(i as u32), r.r - self.sc(12), y + self.sc(6));
                    self.hits.push((Rect { l: dl, t: y, r: r.r - self.sc(16), b: y + self.sc(44) }, Hit::Open(Dev::Display(i as u32))));
                    y += self.sc(44);
                }
                if self.snap.battery.is_some() {
                    // The battery tile is the last of the facts tiles.
                    let k = n - 1;
                    let tw = (iw - self.sc(8) * (tc - 1)) / tc;
                    let (row, colx) = (k / tc, k % tc);
                    let x = r.l + self.sc(16) + colx * (tw + self.sc(8));
                    let t = r.t + head + row * self.sc(48 + 8);
                    self.hits.push((Rect { l: x, t, r: x + tw, b: t + self.sc(48) }, Hit::Open(Dev::Battery)));
                }
            }
            Sec::Procs => {}
        }
        if sec != Sec::Procs {
            return;
        }
        let dpi = self.dpi as i32;
        let s = move |v: i32| (v * dpi + 48) / 96;
        // Pause + sort tabs at the top right.
        let tw = if r.w() < s(700) { s(60) } else { s(70) };
        let mut x = r.r - s(16) - tw * SORTS.len() as i32 - s(4);
        let t = r.t + s(14);
        let pl = x - s(12) - s(84);
        self.hits.push((Rect { l: pl - s(8) - s(30) - s(8) - s(24), t: t - s(1), r: pl - s(8) - s(30) - s(8), b: t + s(23) }, Hit::HoverPin(crate::settings::HOVER_TOP)));
        self.hits.push((Rect { l: pl - s(8) - s(30), t, r: pl - s(8), b: t + s(22) }, Hit::Grouping));
        self.hits.push((Rect { l: pl, t, r: x - s(12), b: t + s(22) }, Hit::Pause));
        for i in 0..SORTS.len() as u8 {
            self.hits.push((Rect { l: x, t, r: x + tw, b: t + s(22) }, Hit::Tab(i)));
            x += tw;
        }
        // Column headers sort too (again = other direction).
        let cols = self.proc_cols(r);
        let ht = r.t + s(46);
        for (c, l, rr) in &cols {
            let k = match c {
                1 => 4,
                2..=5 => (*c - 2) as u8,
                6 => 5,
                7 => 6,
                _ => continue,
            };
            self.hits.push((Rect { l: *l, t: ht, r: *rr, b: ht + s(28) }, Hit::Sort(k)));
        }
        let mut y = ht + s(28) + s(4);
        let rows: Vec<Hit> = self.top.iter().enumerate().map(|(i, l)| if l.group() { Hit::App(i as u32) } else { Hit::Proc(l.p.pid) }).collect();
        for h in rows {
            self.hits.push((Rect { l: r.l + s(8), t: y, r: r.r - s(8), b: y + s(30) }, h));
            y += s(30);
        }
        // Footer: show all on the left, links on the right.
        let fy = r.b - s(16) - s(22);
        self.hits.push((Rect { l: r.l + s(16), t: fy, r: r.l + s(16) + s(150), b: fy + s(22) }, Hit::ShowAll));
        let w2 = s(130);
        self.hits.push((Rect { l: r.r - s(16) - w2, t: fy, r: r.r - s(16), b: fy + s(22) }, Hit::ResMon));
        self.hits.push((Rect { l: r.r - s(16) - 2 * w2 - s(8), t: fy, r: r.r - s(16) - w2 - s(8), b: fy + s(22) }, Hit::TaskMgr));
    }

    // ------------------------------------------------------------------ drawing

    /// Draw the page; `dy` maps content to client y, `vt..vb` is the visible band,
    /// `hot` indexes `hits`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, cv: &mut Canvas, f: &Fonts, col: &Colors, dy: i32, vt: i32, vb: i32, hot: Option<usize>) {
        if self.speed {
            self.speed_draw(cv, f, col, dy, hot);
            return;
        }
        if self.view.is_some() {
            self.draw_dev(cv, f, col, dy, vt, vb, hot);
            return;
        }
        let d = Draw { m: self, f, col: *col, dx: 0, dy, hot, track: col.line, sub: col.fg.with_a(if col.dark { 10 } else { 14 }) };
        let s = |v: i32| self.sc(v);
        let vis = |r: Rect| r.b + dy >= vt && r.t + dy <= vb;

        // Strip.
        let sy = self.y0 + dy;
        if sy + s(28) >= vt && sy <= vb {
            d.strip(cv, sy);
            d.pins(cv, Rect { l: self.l, t: sy, r: self.r, b: sy + s(28) });
        }
        for (v, r) in &self.vits {
            let r = self.cur(Key::Vit(*v), *r);
            if vis(r) {
                d.vital(cv, *v, d.sh(r));
                d.pins(cv, d.sh(r));
                if self.vit_dev(*v).is_some_and(|dv| d.hot_open(dv, r)) {
                    d.open_ring(cv, d.sh(r));
                }
            }
        }
        for (sec, to) in &self.boxes {
            let r = self.cur(Key::Sec(*sec), *to);
            if !vis(r) {
                continue;
            }
            // Controls drawn from hit rects ride along with their (moving) card.
            let d = Draw { dx: r.r - to.r, dy: dy + r.t - to.t, ..d };
            let r = Rect { t: r.t + dy, b: r.b + dy, ..r };
            d.card(cv, r);
            match sec {
                Sec::Cpu => d.cpu(cv, r),
                Sec::Mem => d.mem(cv, r),
                Sec::Gpu => d.gpu(cv, r),
                Sec::Disk => d.disks(cv, r),
                Sec::Net => d.nets(cv, r),
                Sec::Sys => d.system(cv, r),
                Sec::Bt => d.bt_card(cv, r),
                Sec::Addons => d.addons_card(cv, r),
                Sec::Procs => d.procs(cv, r),
            }
            d.pins(cv, r);
            let whole = match sec {
                Sec::Bt => Some(Dev::Bluetooth),
                Sec::Addons => Some(Dev::Addons),
                Sec::Cpu => Some(Dev::Cpu),
                Sec::Mem => Some(Dev::Mem),
                Sec::Gpu => Some(Dev::Gpu),
                Sec::Net => Some(Dev::Net),
                _ => None,
            };
            if whole.is_some_and(|dv| d.hot_open(dv, *to)) {
                d.open_ring(cv, r);
            }
        }
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

/// Columns of the Monitor page's section grid for a content width `w` px: 1
/// below 720 DIP, 2 below 1240, 3 below 1720, 4 below 2600, then 6, so a column
/// is never narrower than at the 3-column break.
pub(crate) fn sec_cols(w: i32, dpi: u32) -> i32 {
    let s = |v: i32| (v * dpi as i32 + 48) / 96;
    match w {
        w if w < s(720) => 1,
        w if w < s(1240) => 2,
        w if w < s(1720) => 3,
        w if w < s(2600) => 4,
        _ => 6,
    }
}

/// Average (or peak) of `n` newest samples squeezed into `cols` points, oldest first.
/// Fewer samples than `n` give fewer points (the chart is right-aligned).
fn reduce(h: &[f32], n: usize, cols: usize, peak: bool) -> Vec<f32> {
    let have = h.len().min(n);
    if have == 0 || cols == 0 {
        return Vec::new();
    }
    let data = &h[h.len() - have..];
    let m = ((cols as f64 * have as f64 / n as f64).round() as usize).clamp(1, have);
    (0..m)
        .map(|k| {
            let lo = k * have / m;
            let hi = ((k + 1) * have / m).max(lo + 1);
            let w = &data[lo..hi];
            if peak {
                w.iter().copied().fold(0.0, f32::max)
            } else {
                w.iter().sum::<f32>() / w.len() as f32
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Draw<'a> {
    m: &'a Monitor,
    f: &'a Fonts,
    col: Colors,
    /// Content -> client offset of hit rects (x only while a card moves).
    dx: i32,
    dy: i32,
    hot: Option<usize>,
    track: Rgba,
    /// Raised sub-tile fill.
    sub: Rgba,
}

impl Draw<'_> {
    fn s(&self, v: i32) -> i32 {
        self.m.sc(v)
    }
    fn sf(&self, v: f32) -> f32 {
        self.m.scf(v)
    }
    fn sh(&self, r: Rect) -> Rect {
        Rect { l: r.l + self.dx, r: r.r + self.dx, t: r.t + self.dy, b: r.b + self.dy }
    }
    fn dark(&self) -> bool {
        self.col.dark
    }
    fn acc(&self, m: Metric) -> Rgba {
        accent(m, self.dark())
    }
    fn heat(&self, base: Rgba, p: f32) -> Rgba {
        heat(base, p, self.m.warn, self.m.crit)
    }
    fn heat_text(&self, p: f32) -> Rgba {
        heat_text(self.col.fg, p, self.m.warn, self.m.crit, self.dark())
    }
    /// Text over a tile that fills from the bottom up to `fill_top`: the
    /// glyphs above the fill line take `above`, the part on the fill takes
    /// `on_fill` (two clipped passes, so a label stays readable at any load).
    fn split_ink(&self, cv: &mut Canvas, tile: Rect, fill_top: i32, above: Rgba, on_fill: Rgba, draw: impl Fn(&mut Canvas, Rgba)) {
        if fill_top >= tile.b || above == on_fill {
            return draw(cv, above);
        }
        if fill_top <= tile.t {
            return draw(cv, on_fill);
        }
        let prev = cv.clip();
        cv.set_clip(Some(clip_and(prev, Rect { b: fill_top, ..tile })));
        draw(cv, above);
        cv.set_clip(Some(clip_and(prev, Rect { t: fill_top, ..tile })));
        draw(cv, on_fill);
        cv.set_clip(prev);
    }
    fn is_hot(&self, h: Hit) -> bool {
        self.hot.and_then(|i| self.m.hits.get(i)).is_some_and(|x| x.1 == h)
    }
    fn hit_rect(&self, h: Hit) -> Option<Rect> {
        self.m.hits.iter().find(|x| x.1 == h).map(|x| self.sh(x.0))
    }

    /// The "show in hover" buttons inside `area`: a small window over a taskbar line.
    /// Filled with the accent when the item is in the hover window, an outline when not.
    fn pins(&self, cv: &mut Canvas, area: Rect) {
        for (i, (hr, h)) in self.m.hits.iter().enumerate() {
            let on = match *h {
                Hit::HoverPin(item) => self.m.hover & (1 << item) != 0,
                Hit::HoverItem(id) | Hit::HoverFact(id) => self.m.hover_more.contains(&id),
                _ => continue,
            };
            let b = self.sh(*hr);
            if !area.contains(b.l, b.t) {
                continue;
            }
            let hot = self.hot == Some(i);
            if let Hit::HoverFact(_) = h {
                // A fact's button: there while the pointer is on the fact, or once picked.
                let over = self.m.dp.hover.is_some_and(|(x, y)| self.m.fact_tiles.iter().any(|(t, _)| t.contains(hr.l, hr.t) && t.contains(x, y)));
                if !(on || hot || over) {
                    continue;
                }
                cv.fill_round(b, self.sf(6.0), crate::look::over(self.sub, crate::look::over(self.col.card, crate::look::tokens(self.dark()).panel)));
            }
            if hot {
                cv.fill_round(b, b.h() as f32 / 2.0, self.col.fg.with_a(if self.dark() { 30 } else { 22 }));
            }
            let (cx, cy) = ((b.l + b.r) / 2, (b.t + b.b) / 2);
            let win = Rect { l: cx - self.s(6), t: cy - self.s(6), r: cx + self.s(6), b: cy + self.s(2) };
            let bar = Rect { l: cx - self.s(6), t: cy + self.s(4), r: cx + self.s(6), b: cy + self.s(4) + self.s(2).max(1) };
            if on {
                cv.fill_round(win, self.sf(2.0), self.col.accent);
                cv.fill_round(bar, self.sf(1.0), self.col.accent);
            } else {
                let c = if hot { self.col.fg } else { self.col.dim.with_a(170) };
                cv.stroke_round(win, self.sf(2.0), c);
                cv.fill_round(bar, self.sf(1.0), c.with_a(110));
            }
        }
    }

    /// The pointer is on the `Open(d)` hit that covers exactly `r` (content coordinates).
    fn hot_open(&self, d: Dev, r: Rect) -> bool {
        self.hot.and_then(|i| self.m.hits.get(i)).is_some_and(|x| x.1 == Hit::Open(d) && x.0 == r)
    }

    /// Hover outline of a card that opens a device page.
    fn open_ring(&self, cv: &mut Canvas, r: Rect) {
        cv.stroke_round(r, self.sf(8.0), self.col.fg.with_a(if self.dark() { 90 } else { 70 }));
    }

    fn card(&self, cv: &mut Canvas, r: Rect) {
        let rad = self.sf(crate::look::current_card_radius() as f32);
        cv.fill_round(r, rad, self.col.card);
        cv.stroke_round(r, rad, self.col.card_border);
        let tk = crate::look::tokens(self.dark());
        if tk.look.is_new() {
            let ctx = crate::looks::DecorCtx { zone: crate::looks::Zone::Card, rect: r, tk: &tk, scale: self.sf(1.0), t: 0.0, reduced: true };
            crate::looks::decor(cv, tk.look, &ctx);
        }
    }

    /// Room the "show in hover" button takes at a card's top right.
    fn pin_w(&self) -> i32 {
        if self.m.in_hover {
            0
        } else {
            self.s(28)
        }
    }

    /// Small uppercase label.
    fn cap(&self, cv: &mut Canvas, s: &str, x: i32, y: i32) {
        cv.text(self.f.tiny, s, x, y, self.col.dim);
    }

    /// Section title + dim subtitle; returns the y below the header.
    fn header(&self, cv: &mut Canvas, r: Rect, title: &str, sub: &str, right_w: i32) -> i32 {
        let (x, y) = (r.l + self.s(16), r.t + self.s(14));
        let right_w = right_w + self.pin_w();
        let title = cv.ellipsize(self.f.semi, title, r.r - self.s(16) - right_w - x);
        let tw = cv.text(self.f.semi, &title, x, y, self.col.fg);
        let tw = tw.max(cv.measure(self.f.semi, &title).0);
        if !sub.is_empty() {
            let sx = x + tw + self.s(10);
            let max = r.r - self.s(16) - right_w - sx;
            if max > self.s(30) {
                let t = cv.ellipsize(self.f.small, sub, max);
                cv.text(self.f.small, &t, sx, y + self.s(2), self.col.dim);
            }
        }
        r.t + self.s(14 + 20 + 12)
    }

    /// A chip / segmented control / segment in a 2.32 look's own style; the ink of a label on it.
    fn look_chip(&self, cv: &mut Canvas, r: Rect, selected: bool, hover: bool) -> Option<Rgba> {
        let tk = crate::look::tokens(self.dark());
        if !tk.look.is_new() {
            return None;
        }
        crate::looks::chip(cv, tk.look, &crate::looks::ChipPaint { rect: r, selected, hover, scale: self.sf(1.0), tk: &tk })
    }

    /// Pill at the top right of a card: returns its width.
    fn pill(&self, cv: &mut Canvas, r: Rect, text: &str, c: Rgba, dot: bool) -> i32 {
        let (tw, th) = cv.measure(self.f.small, text);
        let h = self.s(20);
        let w = tw + self.s(if dot { 26 } else { 16 });
        let right = r.r - self.s(16) - self.pin_w();
        let pr = Rect { l: right - w, t: r.t + self.s(14), r: right, b: r.t + self.s(14) + h };
        let mut tint = c.with_a(if self.dark() { 40 } else { 32 });
        if self.look_chip(cv, pr, false, false).is_some() {
            // The look's own chip ground: the tone stays in the dot and the (legible) text.
            let tk = crate::look::tokens(self.dark());
            tint = crate::look::over(tk.raised, tk.panel);
        } else {
            cv.fill_round(pr, h as f32 / 2.0, tint);
        }
        let mut x = pr.l + self.s(8);
        if dot {
            let cy = (pr.t + pr.b) / 2;
            cv.fill_round(Rect { l: x, t: cy - self.s(3), r: x + self.s(6), b: cy + self.s(3) }, self.sf(3.0), c);
            x += self.s(10);
        }
        cv.text(self.f.small, text, x, pr.t + (h - th) / 2, self.col.legible(c, tint));
        w
    }

    /// Dashed horizontal guide lines at the given fractions of `r`.
    fn guides(&self, cv: &mut Canvas, r: Rect, fr: &[f32]) {
        let (dash, gap) = (self.s(2).max(1), self.s(4));
        let c = self.track;
        for f in fr {
            let y = r.t + (r.h() as f32 * f).round() as i32;
            let mut x = r.l;
            while x < r.r {
                cv.fill_rect(Rect { l: x, t: y, r: (x + dash).min(r.r), b: y + 1 }, c);
                x += dash + gap;
            }
        }
    }

    /// Area chart of `h` (scaled by `max`) right-aligned in `r`.
    fn area(&self, cv: &mut Canvas, r: Rect, h: &[f32], max: f32, c: Rgba, down: bool, peak: bool) {
        if r.is_empty() {
            return;
        }
        let n = self.m.n();
        let cols = (r.w() / self.s(2).max(1)).max(2) as usize;
        let v: Vec<f32> = reduce(h, n, cols, peak).into_iter().map(|x| (x / max.max(1e-6)).clamp(0.0, 1.0)).collect();
        if v.len() < 2 {
            return;
        }
        // Right-align partial history.
        let have = h.len().min(n);
        let w = (r.w() as f64 * have as f64 / n as f64).round() as i32;
        let rr = Rect { l: r.r - w.max(2), ..r };
        cv.spark_dir(rr, &v, c, down);
    }

    /// Two traces mirrored around a mid line (rates), common scale.
    fn mirror(&self, cv: &mut Canvas, r: Rect, a: &[f32], b: &[f32], ca: Rgba, cb: Rgba) {
        let n = self.m.n();
        let peak = |h: &[f32]| h[h.len().saturating_sub(n)..].iter().copied().fold(0.0f32, f32::max);
        let top = peak(a).max(peak(b)).max(64.0 * 1024.0);
        let mid = r.t + (r.h() as f32 * 0.56).round() as i32;
        cv.fill_rect(Rect { l: r.l, t: mid, r: r.r, b: mid + 1 }, self.track);
        self.area(cv, Rect { b: mid, ..r }, a, top, ca, false, true);
        self.area(cv, Rect { t: mid + 1, ..r }, b, top, cb, true, true);
    }

    fn ring(&self, cv: &mut Canvas, cx: f32, cy: f32, rad: f32, thick: f32, frac: f32, c: Rgba) {
        cv.ring(cx, cy, rad, thick, 1.0, self.track);
        cv.ring(cx, cy, rad, thick, frac, c);
    }

    fn text_c(&self, cv: &mut Canvas, font: windows_sys::Win32::Graphics::Gdi::HFONT, s: &str, cx: i32, cy: i32, c: Rgba) {
        let (_, h) = cv.measure(font, s);
        cv.numeral_center(font, s, cx, cy - h / 2, c);
    }

    /// Key/value tile.
    fn kv(&self, cv: &mut Canvas, r: Rect, k: &str, v: &str) {
        cv.fill_round(r, self.sf(6.0), self.sub);
        let full = r.w() - self.s(20);
        // A picked fact's button sits at the right of its label.
        let picked = self.m.fact_tiles.iter().any(|(t, id)| t.l == r.l && t.t + self.dy == r.t && self.m.hover_more.contains(id));
        let room = if picked { full - self.s(18) } else { full };
        // A key too wide for the tile closes up ("CORES / THREADS" -> "CORES/THREADS"), then takes its short
        // form ("CORES/THR", "PERF"), before it loses letters (the wide faces of HUD and Bento at some scales).
        let closed = k.replace(" / ", "/");
        let draw = if cv.measure(self.f.tiny, k).0 <= room {
            k
        } else if cv.measure(self.f.tiny, &closed).0 <= room {
            &closed
        } else {
            short_key(&closed).unwrap_or(&closed)
        };
        let k = cv.ellipsize(self.f.tiny, draw, room);
        self.cap(cv, &k, r.l + self.s(10), r.t + self.s(6));
        // A long value steps down a size before it loses characters.
        let (f, v) = cv.fit_text(&[self.f.semi, self.f.small, self.f.tiny], v, full);
        let dy = (cv.measure(self.f.semi, "0").1 - cv.measure(f, "0").1) / 2;
        cv.text(f, &v, r.l + self.s(10), r.t + self.s(22) + dy, self.col.fg);
    }

    /// Grid of key/value tiles in `cols` columns starting at (l, t) across width `w`.
    fn kv_grid(&self, cv: &mut Canvas, l: i32, t: i32, w: i32, cols: i32, items: &[(&str, String)]) {
        for (r, (k, v)) in self.m.kv_rects(l, t, w, cols, items.len()).into_iter().zip(items) {
            self.kv(cv, r, k, v);
        }
    }

    /// Tree icon of the group toggle: an app bar with two processes hung under it
    /// (open) or three flat rows (a plain list).
    fn group_icon(&self, cv: &mut Canvas, cx: i32, cy: i32, tree: bool, c: Rgba) {
        let s = |v: i32| self.s(v);
        let bh = s(2).max(2);
        let (l, r) = (cx - s(7), cx + s(7));
        if tree {
            cv.fill_rect(Rect { l, t: cy - s(5), r, b: cy - s(5) + bh }, c);
            let gx = l + s(2);
            cv.fill_rect(Rect { l: gx, t: cy - s(5), r: gx + s(1).max(1), b: cy + s(4) + bh / 2 }, c.with_a(170));
            for t in [cy, cy + s(4)] {
                cv.fill_rect(Rect { l: gx, t: t + bh / 2 - 1, r: l + s(5), b: t + bh / 2 }, c.with_a(170));
                cv.fill_rect(Rect { l: l + s(5), t: t - bh / 2 + 1, r, b: t - bh / 2 + 1 + bh }, c);
            }
        } else {
            for t in [cy - s(5), cy - s(1), cy + s(3)] {
                cv.fill_rect(Rect { l, t, r, b: t + bh }, c);
            }
        }
    }

    fn hbar(&self, cv: &mut Canvas, r: Rect, frac: f32, c: Rgba) {
        cv.meter(r, frac, c, self.track);
    }

    /// A one-line note (dim) from `x` to `right`, centred on `cy`: a size
    /// smaller before it is shortened with "…".
    fn note_line(&self, cv: &mut Canvas, t: &str, x: i32, cy: i32, right: i32) {
        let (f, t) = cv.fit_text(&[self.f.small, self.f.tiny], t, right - x);
        text_mid(cv, f, &t, x, cy, self.col.dim);
    }

    /// The engine name column: room for the longest name Windows uses
    /// ("Video Processing") in the look's face, 92 DIP at least, at most 2/5
    /// of `w` (a narrow card shrinks the name a size instead).
    fn engine_lab_w(&self, cv: &Canvas, w: i32) -> i32 {
        (cv.measure(self.f.small, ENGINE_WORST).0 + self.s(8)).max(self.s(92)).min(w * 2 / 5)
    }

    /// Width `legend` takes for one entry (without the gap after it).
    fn legend_w(&self, cv: &Canvas, label: &str, val: &str) -> i32 {
        self.s(8 + 5 + 4) + cv.measure(self.f.small, label).0 + cv.measure(self.f.cap, val).0
    }

    fn legend(&self, cv: &mut Canvas, x: &mut i32, y: i32, c: Rgba, label: &str, val: &str) {
        let sq = self.s(8);
        let (_, th) = cv.measure(self.f.small, label);
        cv.fill_round(Rect { l: *x, t: y + (th - sq) / 2, r: *x + sq, b: y + (th - sq) / 2 + sq }, self.sf(2.0), c);
        *x += sq + self.s(5);
        *x += cv.text(self.f.small, label, *x, y, self.col.dim).max(cv.measure(self.f.small, label).0) + self.s(4);
        *x += cv.text(self.f.cap, val, *x, y, self.col.fg).max(cv.measure(self.f.cap, val).0) + self.s(14);
    }

    // ---- strip

    fn strip(&self, cv: &mut Canvas, y: i32) {
        let m = self.m;
        let h = self.s(24);
        let mut x = m.l;
        let d = &m.det;
        let chips = [
            (fmt::duration(m.snap.uptime_secs), "up"),
            (format!("{}", if d.processes > 0 { d.processes } else { m.snap.proc_count }), "processes"),
            (group(d.threads as u64), "threads"),
            (format!("{}k", (d.handles + 500) / 1000), "handles"),
        ];
        for (v, label) in chips.iter() {
            let (vw, th) = cv.measure(self.f.cap, v);
            let lw = cv.measure(self.f.small, label).0;
            let w = vw + lw + self.s(26);
            let stop = self.hit_rect(Hit::TileStyle(false)).map_or(m.r - self.s(140), |h| h.l - self.s(8 + 30));
            if x + w > stop {
                break;
            }
            let r = Rect { l: x, t: y + self.s(2), r: x + w, b: y + self.s(2) + h };
            if self.look_chip(cv, r, false, false).is_none() {
                cv.fill_round(r, h as f32 / 2.0, self.col.card);
                cv.stroke_round(r, h as f32 / 2.0, self.col.card_border);
            }
            cv.text(self.f.cap, v, r.l + self.s(10), r.t + (h - th) / 2, self.col.fg);
            cv.text(self.f.small, label, r.l + self.s(16) + vw, r.t + (h - th) / 2 + self.s(1), self.col.dim);
            x += w + self.s(8);
        }
        // Gauges | Icons.
        if let (Some(a), Some(b)) = (self.hit_rect(Hit::TileStyle(false)), self.hit_rect(Hit::TileStyle(true))) {
            let r = Rect { l: a.l - self.s(2), t: a.t - self.s(2), r: b.r + self.s(2), b: b.b + self.s(2) };
            if self.look_chip(cv, r, false, false).is_none() {
                cv.fill_round(r, r.h() as f32 / 2.0, self.col.card);
                cv.stroke_round(r, r.h() as f32 / 2.0, self.col.card_border);
            }
            for (seg, on, label) in [(a, false, "Gauges"), (b, true, "Icons")] {
                let sel = m.icons == on;
                let mut sel_ink = None;
                if sel {
                    sel_ink = self.look_chip(cv, seg, true, self.is_hot(Hit::TileStyle(on)));
                    if sel_ink.is_none() {
                        cv.fill_round(seg, seg.h() as f32 / 2.0, self.col.fg.with_a(if self.dark() { 40 } else { 30 }));
                    }
                }
                let c = sel_ink.unwrap_or(if sel || self.is_hot(Hit::TileStyle(on)) { self.col.fg } else { self.col.dim });
                self.text_c(cv, self.f.small, label, (seg.l + seg.r) / 2, (seg.t + seg.b) / 2, c);
            }
        }
        // Range control.
        if let (Some(first), Some(last)) = (self.hit_rect(Hit::Range(RANGES[0].1)), self.hit_rect(Hit::Range(RANGES[2].1))) {
            let r = Rect { l: first.l - self.s(2), t: first.t - self.s(2), r: last.r + self.s(2), b: last.b + self.s(2) };
            if self.look_chip(cv, r, false, false).is_none() {
                cv.fill_round(r, r.h() as f32 / 2.0, self.col.card);
                cv.stroke_round(r, r.h() as f32 / 2.0, self.col.card_border);
            }
            for (label, secs) in RANGES {
                let Some(seg) = self.hit_rect(Hit::Range(secs)) else { continue };
                let on = m.range == secs;
                let mut sel_ink = None;
                if on {
                    sel_ink = self.look_chip(cv, seg, true, self.is_hot(Hit::Range(secs)));
                    if sel_ink.is_none() {
                        cv.fill_round(seg, seg.h() as f32 / 2.0, self.col.fg.with_a(if self.dark() { 40 } else { 30 }));
                    }
                }
                let c = sel_ink.unwrap_or(if on || self.is_hot(Hit::Range(secs)) { self.col.fg } else { self.col.dim });
                self.text_c(cv, self.f.small, label, (seg.l + seg.r) / 2, (seg.t + seg.b) / 2, c);
            }
        }
    }

    // ---- vitals

    fn vital(&self, cv: &mut Canvas, v: Vit, r: Rect) {
        if self.m.icons {
            return self.vital_icon(cv, v, r);
        }
        self.card(cv, r);
        let m = self.m;
        let s = &m.snap;
        let d = &m.det;
        let cx = (r.l + r.r) / 2;
        let cy = r.t + self.s(48);
        let rad = self.sf(36.0);
        let thick = self.sf(7.0);
        let (label, sub, hist, metric, scale): (&str, String, &[f32], Metric, f32) = match v {
            Vit::Cpu => ("CPU", d.base_mhz.gt(&0.0).then(|| ghz(cur_mhz(s, d))).unwrap_or_default(), &m.h_cpu, Metric::Cpu, 100.0),
            Vit::Mem => ("MEMORY", format!("{} / {}", fmt::bytes(s.ram_used), fmt::bytes(s.ram_total)), &m.h_ram, Metric::Ram, 100.0),
            Vit::Gpu => ("GPU", s.gpu_temp.map_or(String::new(), |t| format!("{:.0} \u{00B0}C", t)), &m.h_gpu, Metric::Gpu, 100.0),
            Vit::Vram => (
                "VRAM",
                format!("{} / {}", fmt::bytes(s.vram_used.unwrap_or(0)), fmt::bytes(d.vram_total)),
                &m.h_vram,
                Metric::Vram,
                d.vram_total.max(1) as f32,
            ),
            Vit::Disk => ("DISK", format!("{} read", fmt::rate(s.disk_read)), &m.h_dact, Metric::DiskActive, 100.0),
            Vit::Net => ("NETWORK", format!("\u{2193} {}", fmt::rate(s.net_down)), &m.h_down, Metric::Down, 0.0),
            Vit::Bat => return,
        };
        let base = self.acc(metric);
        if v == Vit::Net {
            let (fx, fy) = (cx as f32, cy as f32);
            dial(cv, fx, fy, rad - thick / 2.0, thick, log_frac(s.net_down), base, self.track);
            dial(cv, fx, fy, rad - thick * 1.6, thick * 0.7, log_frac(s.net_up), self.acc(Metric::Up), self.track);
            let t = fmt::rate(s.net_down);
            let (n, u) = t.rsplit_once(' ').unwrap_or((&t, ""));
            self.text_c(cv, self.f.cap, n, cx, cy - self.s(5), self.col.fg);
            self.text_c(cv, self.f.tiny, u, cx, cy + self.s(9), self.col.dim);
        } else {
            let pct = match v {
                Vit::Cpu => s.cpu,
                Vit::Mem => s.ram_pct,
                Vit::Gpu => s.gpu.unwrap_or(0.0),
                Vit::Vram => (s.vram_used.unwrap_or(0) as f64 / d.vram_total.max(1) as f64 * 100.0) as f32,
                _ => s.disk_active.unwrap_or(0.0),
            };
            self.ring(cv, cx as f32, cy as f32, rad, thick, pct / 100.0, self.heat(base, pct));
            self.text_c(cv, self.f.semi, &format!("{:.0}%", pct), cx, cy, self.heat_text(pct));
        }
        self.text_c(cv, self.f.tiny, label, cx, r.t + self.s(96), self.col.dim);
        let sub = cv.ellipsize(self.f.small, &sub, r.w() - self.s(16));
        self.text_c(cv, self.f.small, &sub, cx, r.t + self.s(112), self.col.dim);
        let cr = Rect { l: r.l + self.s(12), t: r.b - self.s(30), r: r.r - self.s(12), b: r.b - self.s(8) };
        let max = if scale > 0.0 { scale } else { hist[hist.len().saturating_sub(m.n())..].iter().copied().fold(64.0 * 1024.0, f32::max) };
        self.area(cv, cr, hist, max, base, false, v == Vit::Net || v == Vit::Disk);
    }

    // ---- icon view

    /// Icon view tile: the part's drawing lit by its value, the numbers under it
    /// (or right of a tall drawing), never on top of it.
    fn vital_icon(&self, cv: &mut Canvas, v: Vit, r: Rect) {
        self.card(cv, r);
        let m = self.m;
        let s = &m.snap;
        let d = &m.det;
        let tk = crate::look::tokens(self.dark());
        let pk = m.picks();
        let base = Live { warn: m.warn, crit: m.crit, ..Live::default() };
        let label = match v {
            Vit::Cpu => "CPU",
            Vit::Mem => "Memory",
            Vit::Gpu | Vit::Vram => "GPU",
            Vit::Disk => "Disk",
            Vit::Net => "Network",
            Vit::Bat => "Battery",
        };
        cv.text(self.f.tiny, &crate::look::label(label), r.l + self.s(12), r.t + self.s(9), self.col.dim);
        // Style menu button (three dots), brighter on hover.
        let pick = match v {
            Vit::Mem => Some(0),
            Vit::Gpu => Some(1),
            Vit::Disk => Some(2),
            Vit::Net => Some(3),
            _ => None,
        };
        if let Some(b) = pick.and_then(|k| self.hit_rect(Hit::IconPick(k)).filter(|b| r.contains(b.l, b.t)).map(|b| (k, b))) {
            let hot = self.is_hot(Hit::IconPick(b.0));
            if hot {
                cv.fill_round(b.1, b.1.h() as f32 / 2.0, self.col.fg.with_a(if self.dark() { 30 } else { 22 }));
            }
            let c = if hot { self.col.fg } else { self.col.dim.with_a(150) };
            let (cx, cy) = ((b.1.l + b.1.r) as f32 / 2.0, (b.1.t + b.1.b) as f32 / 2.0);
            for i in -1..=1 {
                cv.fill_disc(cx + i as f32 * self.sf(4.5), cy, self.sf(1.6), c);
            }
        }
        let chart = Rect { l: r.l + self.s(12), t: r.b - self.s(30), r: r.r - self.s(12), b: r.b - self.s(8) };
        let pct = |x: f32| format!("{:.0}%", x);
        match v {
            Vit::Gpu | Vit::Vram => {
                let parts = m.gpu_parts();
                let n = parts.len() as i32;
                let inner = Rect { l: r.l + self.s(4), r: r.r - self.s(4), ..r };
                let cw = inner.w() / n.max(1);
                let gpu = s.gpu.unwrap_or(0.0);
                let (vram, shared) = if pk.vram == Glyph::VramShared {
                    (d.vram_shared.map_or(0.0, |u| u as f32 / d.shared_total.max(1) as f32 * 100.0), true)
                } else {
                    (s.vram_used.map_or(0.0, |u| u as f32 / d.vram_total.max(1) as f32 * 100.0), false)
                };
                for (i, p) in parts.iter().enumerate() {
                    let col = Rect { l: inner.l + i as i32 * cw, r: if i as i32 == n - 1 { inner.r } else { inner.l + (i as i32 + 1) * cw }, ..r };
                    if i > 0 {
                        cv.fill_rect(Rect { l: col.l, r: col.l + 1, t: r.t + self.s(26), b: r.b - self.s(36) }, self.col.card_border);
                    }
                    let (g, lv, num, numc, sub) = match p {
                        0 => (pk.gpu, Live { v: gpu, v2: vram, ..base }, pct(gpu), self.heat_text(gpu), "load".to_string()),
                        1 => (
                            pk.vram,
                            Live { v: vram, v2: s.ram_pct, ..base },
                            pct(vram),
                            self.heat_text(vram),
                            if shared {
                                format!("shared {}", fmt::bytes(d.vram_shared.unwrap_or(0)))
                            } else {
                                format!("{} / {}", fmt::bytes(s.vram_used.unwrap_or(0)), fmt::bytes(d.vram_total))
                            },
                        ),
                        _ => {
                            let t = s.gpu_temp.unwrap_or(0.0);
                            let hot = (t - 20.0) / 80.0 * 100.0;
                            (Glyph::Temp, Live { v: t, ..base }, format!("{:.0} \u{00B0}C", t), self.heat_text(hot), "temp".to_string())
                        }
                    };
                    self.icon_cell(cv, col, g, &lv, &tk, &num, numc, &sub);
                }
                self.area(cv, chart, &m.h_gpu, 100.0, self.acc(Metric::Gpu), false, false);
            }
            Vit::Net => {
                let lv = Live { down: log_frac(s.net_down), up: log_frac(s.net_up), ..base };
                let (dn, up) = (format!("\u{2193} {}", fmt::rate(s.net_down)), format!("\u{2191} {}", fmt::rate(s.net_up)));
                if pk.net.beside() {
                    self.icon_tall(cv, r, pk.net, &lv, &tk, &dn, &up);
                } else {
                    self.icon_cell(cv, r, pk.net, &lv, &tk, &dn, self.col.fg, &up);
                }
                let max = m.h_down[m.h_down.len().saturating_sub(m.n())..].iter().copied().fold(64.0 * 1024.0, f32::max);
                self.area(cv, chart, &m.h_down, max, self.acc(Metric::Down), false, true);
            }
            Vit::Bat => {
                let Some(b) = &s.battery else { return };
                let p = b.percent as f32;
                let lv = Live { v: p, charging: b.charging, on_ac: b.on_ac, ..base };
                let sub = match (b.charging, b.on_ac, b.secs_left) {
                    (true, _, _) => "charging".to_string(),
                    (false, true, _) => "plugged in".to_string(),
                    (false, false, Some(t)) => format!("{} left", fmt::duration(t as u64)),
                    _ => "on battery".to_string(),
                };
                let c = if p < 15.0 && !b.on_ac { self.col.crit } else { self.col.fg };
                self.icon_cell(cv, r, Glyph::Battery, &lv, &tk, &pct(p), c, &sub);
            }
            _ => {
                let (g, val, sub, hist, metric) = match v {
                    Vit::Cpu => (Glyph::Cpu, s.cpu, d.base_mhz.gt(&0.0).then(|| ghz(cur_mhz(s, d))).unwrap_or_default(), &m.h_cpu, Metric::Cpu),
                    Vit::Mem => (pk.mem, s.ram_pct, format!("{} / {}", fmt::bytes(s.ram_used), fmt::bytes(s.ram_total)), &m.h_ram, Metric::Ram),
                    _ => (pk.disk, s.disk_active.unwrap_or(0.0), format!("{} read", fmt::rate(s.disk_read)), &m.h_dact, Metric::DiskActive),
                };
                let lv = Live { v: val, cores: &d.core_pct, ..base };
                self.icon_cell(cv, r, g, &lv, &tk, &pct(val), self.heat_text(val), &sub);
                self.area(cv, chart, hist, 100.0, self.acc(metric), false, v == Vit::Disk);
            }
        }
    }

    /// Icon centred at the top of `r`, the number and a sub line under it.
    #[allow(clippy::too_many_arguments)]
    fn icon_cell(&self, cv: &mut Canvas, r: Rect, g: Glyph, lv: &Live, tk: &crate::look::Tokens, num: &str, numc: Rgba, sub: &str) {
        let size = (self.sf(60.0)).min((r.w() - self.s(20)) as f32).max(0.0);
        let cx = (r.l + r.r) as f32 / 2.0;
        liticon::draw(cv, g, cx - size / 2.0, (r.t + self.s(22)) as f32, size, lv, &self.m.ianim, tk);
        let num = cv.ellipsize(self.f.semi, num, r.w() - self.s(10));
        self.text_c(cv, self.f.semi, &num, (r.l + r.r) / 2, r.t + self.s(95), numc);
        let sub = cv.ellipsize(self.f.small, sub, r.w() - self.s(12));
        self.text_c(cv, self.f.small, &sub, (r.l + r.r) / 2, r.t + self.s(112), self.col.dim);
    }

    /// Tall, narrow drawing (duplex cable): big on the left, its plug's top on
    /// the line where the other tiles' icons start (the top of the RJ45
    /// socket), the numbers on the same rows as theirs in a fixed column at the
    /// tile's right edge. Placed from a fixed typical number width, so nothing
    /// shifts as the values change.
    #[allow(clippy::too_many_arguments)]
    fn icon_tall(&self, cv: &mut Canvas, r: Rect, g: Glyph, lv: &Live, tk: &crate::look::Tokens, a: &str, b: &str) {
        // A wide tile (Network alone on a row): lay out in a centred column the
        // width of a normal tile, so plug and numbers stay together like A and B.
        let cw = self.s(220);
        let r = if r.w() > cw { Rect { l: r.l + (r.w() - cw) / 2, r: r.l + (r.w() - cw) / 2 + cw, ..r } } else { r };
        // Placed from a typical width ("88.8 KB/s"; wider values use the margin).
        let tw = cv.measure(self.f.semi, "\u{2193} 88.8 KB/s").0;
        let gap = self.s(8);
        let (_, nh) = cv.measure(self.f.semi, "8");
        // The other tiles' icon (see `icon_cell`): the socket outline starts 16% down its box.
        let isz = self.sf(60.0).min((r.w() - self.s(20)) as f32).max(0.0);
        let line = (r.t + self.s(22)) as f32 + isz * 0.16;
        // The plug spans 30..70 of the drawing's box, its latch starts 2 down, the boot
        // ends at 53 (above the numbers) and the cable at 78 (above the chart).
        let num_top = (r.t + self.s(95) - nh / 2 - self.s(4)) as f32;
        let size = (((r.b - self.s(34)) as f32 - line) / 0.76)
            .min((r.w() - self.s(12) - gap - tw) as f32 / 0.28)
            .min((num_top - line) / 0.51)
            .max(self.sf(40.0));
        let group = ((size * 0.28) as i32 + gap + tw).max((size * 0.4) as i32);
        let left = r.l + ((r.w() - group) / 2).max(self.s(4));
        liticon::draw(cv, g, left as f32 - size * 0.3, line - size * 0.02, size, lv, &self.m.ianim, tk);
        let tx = (left + (size * 0.28) as i32 + gap).max(r.r - self.s(12) - tw);
        let a = cv.ellipsize(self.f.semi, a, r.r - tx - self.s(4));
        let b = cv.ellipsize(self.f.small, b, r.r - tx - self.s(4));
        let (_, ah) = cv.measure(self.f.semi, &a);
        let (_, bh) = cv.measure(self.f.small, &b);
        cv.text(self.f.semi, &a, tx, r.t + self.s(95) - ah / 2, self.col.fg);
        cv.text(self.f.small, &b, tx, r.t + self.s(112) - bh / 2, self.col.dim);
    }

    // ---- CPU

    fn cpu(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let s = &m.snap;
        let d = &m.det;
        let base = self.acc(Metric::Cpu);
        // Throttle pill.
        let limit = s.cpu_perf_limit.filter(|l| *l < 99.0).or(s.thermal_passive_limit.filter(|l| *l < 99.0));
        let pw = match limit {
            Some(l) => self.pill(cv, r, &format!("Limited to {:.0}%", l), self.col.warn, true),
            None => self.pill(cv, r, "Full power", self.col.good, true),
        };
        let y = self.header(cv, r, "CPU", &d.cpu_name, pw + self.s(8));
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let two = r.w() >= self.s(640);
        let (lw, rx, ry) = if two {
            let lw = ((rr - l - self.s(16)) as f32 * 0.6) as i32;
            (lw, l + lw + self.s(16), y)
        } else {
            (rr - l, l, y + self.s(170 + 18 + 14 + 86 + 16))
        };
        // Left: history (total + kernel), axis, speed dial + user/kernel/idle split.
        let ch = Rect { l, t: y, r: l + lw, b: y + self.s(170) };
        self.guides(cv, ch, &[0.25, 0.5, 0.75]);
        self.area(cv, ch, &m.h_cpu, 100.0, base, false, false);
        self.area(cv, ch, &m.kern.iter().copied().collect::<Vec<_>>(), 100.0, base.mix(self.col.fg, 0.55), false, false);
        let ay = ch.b + self.s(3);
        cv.text(self.f.tiny, range_label(m.range), l, ay, self.col.dim);
        cv.text_right(self.f.tiny, "now", ch.r, ay, self.col.dim);
        let sy = ch.b + self.s(18 + 14);
        let (dcx, dcy) = ((l + self.s(43)) as f32, (sy + self.s(43)) as f32);
        let mhz = cur_mhz(s, d);
        let maxmhz = (d.base_mhz * 1.35).max(1.0);
        dial(cv, dcx, dcy, self.sf(36.0), self.sf(7.0), mhz / maxmhz, base, self.track);
        if mhz > 0.0 {
            self.text_c(cv, self.f.semi, &format!("{:.2}", mhz / 1000.0), dcx as i32, dcy as i32 - self.s(4), self.col.fg);
            self.text_c(cv, self.f.tiny, "GHz", dcx as i32, dcy as i32 + self.s(12), self.col.dim);
        }
        let bx = l + self.s(86 + 12);
        let bw = l + lw - bx;
        if bw > self.s(60) {
            let kern = d.kernel.unwrap_or(0.0).min(s.cpu);
            let user = (s.cpu - kern).max(0.0);
            let br = Rect { l: bx, t: sy + self.s(30), r: bx + bw, b: sy + self.s(38) };
            cv.fill_round(br, self.sf(4.0), self.track);
            let uw = (bw as f32 * user / 100.0).round() as i32;
            let kw = (bw as f32 * kern / 100.0).round() as i32;
            if uw > 0 {
                cv.fill_rect(Rect { l: bx, r: bx + uw, ..br }, base);
            }
            if kw > 0 {
                cv.fill_rect(Rect { l: bx + uw, r: bx + uw + kw, ..br }, base.mix(self.col.fg, 0.55));
            }
            let mut x = bx;
            let ly = br.b + self.s(8);
            // Each entry only where it fits whole before the bar's end.
            let items = [
                (base, "User", format!("{:.0}%", user)),
                (base.mix(self.col.fg, 0.55), "Kernel", format!("{:.0}%", kern)),
                (self.track, "Idle", format!("{:.0}%", 100.0 - s.cpu)),
            ];
            for (c, label, val) in &items {
                if x + self.legend_w(cv, label, val) > bx + bw {
                    break;
                }
                self.legend(cv, &mut x, ly, *c, label, val);
            }
        }
        // Right: per-core tiles + facts.
        let tr = Rect { l: rx, t: ry, r: rr, b: ry + self.s(170) };
        let hottest = self.cores(cv, tr);
        let ay = tr.b + self.s(3);
        let lp = format!("{} logical processors", d.core_pct.len().max(d.logical as usize));
        let lw = cv.text(self.f.tiny, &lp, rx, ay, self.col.dim).max(cv.measure(self.f.tiny, &lp).0);
        if let Some(h) = hottest {
            // The busiest core on the right, shortened (or left out) before it meets the count.
            let room = rr - rx - lw - self.s(12);
            let long = format!("busiest: core {}", h);
            let short = format!("core {}", h);
            if let Some(t) = [long, short].into_iter().find(|t| cv.measure(self.f.tiny, t).0 <= room) {
                cv.text_right(self.f.tiny, &t, rr, ay, self.col.dim);
            }
        }
        let facts = [
            ("BASE SPEED", if d.base_mhz > 0.0 { ghz(d.base_mhz) } else { "\u{2013}".into() }),
            ("CORES / THREADS", format!("{} / {}", d.cores, d.logical)),
            ("L3 CACHE", if d.l3 > 0 { fmt::bytes(d.l3) } else { "\u{2013}".into() }),
            ("PERFORMANCE", s.cpu_perf_pct.map_or("\u{2013}".into(), |p| format!("{:.0}%", p))),
        ];
        self.kv_grid(cv, rx, tr.b + self.s(18 + 14), rr - rx, 2, &facts);
    }

    /// Per-core tiles with their own history; returns the busiest core.
    fn cores(&self, cv: &mut Canvas, r: Rect) -> Option<usize> {
        let m = self.m;
        let n = m.det.core_pct.len();
        if n == 0 {
            self.text_c(cv, self.f.small, "Collecting\u{2026}", (r.l + r.r) / 2, (r.t + r.b) / 2, self.col.dim);
            return None;
        }
        let g = self.s(6);
        let (w, h) = (r.w() as f32, r.h() as f32);
        // Columns that make tiles closest to square.
        let mut best = (f32::MAX, 1usize);
        for cols in 1..=n {
            let rows = n.div_ceil(cols);
            let tw = (w - g as f32 * (cols as f32 - 1.0)) / cols as f32;
            let th = (h - g as f32 * (rows as f32 - 1.0)) / rows as f32;
            if tw <= 0.0 || th <= 0.0 {
                continue;
            }
            // A short last row reads as a missing core: avoid it unless nothing else fits.
            let score = (tw / th).ln().abs() + if n % cols != 0 { 1.0 } else { 0.0 };
            if score < best.0 {
                best = (score, cols);
            }
        }
        let cols = best.1 as i32;
        let rows = n.div_ceil(best.1) as i32;
        let tw = (r.w() - g * (cols - 1)) / cols;
        let th = (r.h() - g * (rows - 1)) / rows;
        let base = self.acc(Metric::Cpu);
        let mut hot = 0;
        for (i, v) in m.det.core_pct.iter().enumerate() {
            if *v > m.det.core_pct[hot] {
                hot = i;
            }
            let (cx, cy) = (i as i32 % cols, i as i32 / cols);
            let t = Rect { l: r.l + cx * (tw + g), t: r.t + cy * (th + g), r: r.l + cx * (tw + g) + tw, b: r.t + cy * (th + g) + th };
            cv.fill_round(t, self.sf(5.0), self.sub);
            let c = self.heat(base, *v);
            let mut fh = 0;
            if th >= self.s(26) {
                let hist: Vec<f32> = m.cores.get(i).map_or(Vec::new(), |q| q.iter().copied().collect());
                let cr = Rect { l: t.l + self.s(2), t: t.t + (th as f32 * 0.14) as i32, r: t.r - self.s(2), b: t.b - self.s(2) };
                let prev = cv.clip();
                cv.set_clip(Some(clip_and(prev, t)));
                self.area_n(cv, cr, &hist, 60.min(m.n()), 100.0, c);
                cv.set_clip(prev);
            } else {
                fh = (th as f32 * v / 100.0).round() as i32;
                cv.fill_round(Rect { t: t.b - fh.max(1), ..t }, self.sf(3.0), c);
            }
            let p = format!("{:.0}%", v);
            let pw = cv.measure(self.f.tiny, &p).0;
            if pw + self.s(8) <= tw && th >= self.s(22) {
                // Where the load fill has risen behind the labels, they take their ink from it.
                let (fill_top, on) = (if fh > 0 { t.b - fh.max(1) } else { t.b }, self.col.on(c));
                let px = if pw + self.s(12) <= tw { t.r - self.s(6) } else { t.r - (tw - pw) / 2 };
                self.split_ink(cv, t, fill_top, self.col.fg, on, |cv, ink| cv.text_right(self.f.tiny, &p, px, t.t + self.s(4), ink));
                let n = i.to_string();
                if tw >= self.s(64) && cv.measure(self.f.tiny, &n).0 + pw + self.s(18) <= tw {
                    self.split_ink(cv, t, fill_top, self.col.dim, on, |cv, ink| {
                        cv.text(self.f.tiny, &n, t.l + self.s(6), t.t + self.s(4), ink);
                    });
                }
            }
        }
        Some(hot)
    }

    /// Like `area` with an explicit sample count.
    fn area_n(&self, cv: &mut Canvas, r: Rect, h: &[f32], n: usize, max: f32, c: Rgba) {
        let cols = (r.w() / self.s(3).max(1)).max(2) as usize;
        let v: Vec<f32> = reduce(h, n, cols, false).into_iter().map(|x| (x / max).clamp(0.0, 1.0)).collect();
        if v.len() < 2 {
            return;
        }
        let have = h.len().min(n);
        let w = (r.w() as f64 * have as f64 / n as f64).round() as i32;
        cv.spark(Rect { l: r.r - w.max(2), ..r }, &v, c);
    }

    // ---- memory

    fn mem(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let s = &m.snap;
        let d = &m.det;
        let base = self.acc(Metric::Ram);
        let y = self.header(cv, r, "Memory", &fmt::bytes(s.ram_total), 0);
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        // Big figure.
        let big = fmt::bytes(s.ram_used);
        let bw = cv.numeral(self.f.head, &big, l, y, self.col.fg).max(cv.measure(self.f.head, &big).0);
        let bh = cv.measure(self.f.head, &big).1;
        let rest = format!("/ {} in use \u{00B7} {:.0}%", fmt::bytes(s.ram_total), s.ram_pct);
        let rest = cv.ellipsize(self.f.small, &rest, rr - (l + bw + self.s(8)));
        let sh = cv.measure(self.f.small, &rest).1;
        cv.text(self.f.small, &rest, l + bw + self.s(8), y + bh - sh - self.s(2), self.col.dim);
        // Composition bar: in use, modified, standby, free.
        let total = s.ram_total.max(1) as f64;
        let modified = d.modified.unwrap_or(0).min(s.ram_used);
        let in_use = s.ram_used.saturating_sub(modified);
        let standby = d.standby.unwrap_or(0);
        let free = d.free.unwrap_or_else(|| s.ram_total.saturating_sub(s.ram_used + standby));
        let parts = [
            (in_use, base, "In use"),
            (modified, base.mix(self.col.warn, 0.45), "Modified"),
            (standby, base.with_a(if self.dark() { 110 } else { 120 }), "Standby"),
            (free, self.track, "Free"),
        ];
        let br = Rect { l, t: y + self.s(36), r: rr, b: y + self.s(36 + 26) };
        cv.fill_round(br, self.sf(6.0), self.track);
        let mut x = br.l as f64;
        let prev = cv.clip();
        cv.set_clip(Some(clip_and(prev, br)));
        for (v, c, _) in parts.iter().take(3) {
            let w = br.w() as f64 * *v as f64 / total;
            let x1 = (x + w).round() as i32;
            if x1 > x.round() as i32 {
                cv.fill_round(Rect { l: x.round() as i32, r: (x1 - self.s(1)).max(x.round() as i32 + 1), ..br }, self.sf(2.0), *c);
            }
            x += w;
        }
        cv.set_clip(prev);
        let mut lx = l;
        let mut ly = br.b + self.s(8);
        for (v, c, label) in parts {
            let val = fmt::bytes(v);
            let need = self.s(8 + 5 + 4 + 14) + cv.measure(self.f.small, label).0 + cv.measure(self.f.cap, &val).0;
            if lx + need > rr && lx > l {
                lx = l;
                ly += self.s(18);
            }
            self.legend(cv, &mut lx, ly, c, label, &val);
        }
        // Commit dial + facts.
        let ky = y + self.s(36 + 26 + 44 + 14);
        let (dcx, dcy) = ((l + self.s(43)) as f32, (ky + self.s(50)) as f32);
        let cp = if d.commit_limit > 0 { (d.commit as f64 / d.commit_limit as f64 * 100.0) as f32 } else { 0.0 };
        dial(cv, dcx, dcy, self.sf(36.0), self.sf(7.0), cp / 100.0, self.heat(base, cp), self.track);
        self.text_c(cv, self.f.semi, &format!("{:.0}%", cp), dcx as i32, dcy as i32 - self.s(4), self.heat_text(cp));
        self.text_c(cv, self.f.tiny, "commit", dcx as i32, dcy as i32 + self.s(12), self.col.dim);
        let facts = [
            ("COMMITTED", of(&fmt::bytes(d.commit), &fmt::bytes(d.commit_limit))),
            ("CACHED", fmt::bytes(d.cached.max(standby + modified))),
            ("AVAILABLE", fmt::bytes(s.ram_total.saturating_sub(s.ram_used))),
            ("PAGED POOL", fmt::bytes(d.paged)),
            ("NON-PAGED", fmt::bytes(d.nonpaged)),
            ("HARD FAULTS", d.hard_faults.map_or("\u{2013}".into(), |v| format!("{:.0} /s", v))),
        ];
        let kx = l + self.s(86 + 12);
        self.kv_grid(cv, kx, ky, rr - kx, 2, &facts);
        // History fills the rest.
        let ct = ky + self.s(48 * 3 + 16 + 12);
        let cr = Rect { l, t: ct, r: rr, b: r.b - self.s(16) };
        self.guides(cv, cr, &[0.5]);
        self.area(cv, cr, &m.h_ram, 100.0, base, false, false);
    }

    // ---- GPU

    fn gpu(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let s = &m.snap;
        let d = &m.det;
        let base = self.acc(Metric::Gpu);
        let pw = match s.gpu_temp {
            Some(t) => {
                let c = m.snap.gpu_temp.map_or(self.col.dim, |t| self.heat(self.col.dim, ((t - 40.0) / 55.0 * 100.0).clamp(0.0, 100.0)));
                self.pill(cv, r, &format!("{:.0} \u{00B0}C", t), c, false)
            }
            None => 0,
        };
        let name = if d.gpu_name.is_empty() { "Graphics" } else { d.gpu_name.as_str() };
        let mut y = self.header(cv, r, "GPU", name, pw + self.s(8));
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let lab_w = self.engine_lab_w(cv, rr - l);
        let pct_w = self.s(40);
        for (i, (ty, v)) in d.engines.iter().enumerate() {
            let label = engine_label(ty);
            let cy = y + self.s(13);
            let (f, label) = cv.fit_text(&[self.f.small, self.f.tiny], &label, lab_w - self.s(6));
            text_mid(cv, f, &label, l, cy, self.col.fg);
            let cr = Rect { l: l + lab_w, t: y + self.s(3), r: rr - pct_w - self.s(8), b: y + self.s(23) };
            if let Some(sr) = m.engines.get(i) {
                let h: Vec<f32> = sr.a.iter().copied().collect();
                self.area(cv, cr, &h, 100.0, base, false, false);
            }
            let p = format!("{:.0}%", v);
            let (pw2, ph) = cv.measure(self.f.cap, &p);
            cv.text(self.f.cap, &p, rr - pw2, cy - ph / 2, self.col.fg);
            y += self.s(26);
        }
        if d.engines.is_empty() {
            self.text_c(cv, self.f.small, "No engine data", (l + rr) / 2, y + self.s(13), self.col.dim);
            y += self.s(26);
        }
        y += self.s(12);
        cv.fill_rect(Rect { l, t: y, r: rr, b: y + 1 }, self.col.card_border);
        y += self.s(12);
        let used = s.vram_used.unwrap_or(0);
        let rows = [
            ("Dedicated", used, d.vram_total, base),
            ("Shared", d.vram_shared.unwrap_or(0), d.shared_total, base.mix(self.col.dim, 0.5)),
        ];
        for (label, v, tot, c) in rows {
            let cy = y + self.s(13);
            let (f, label) = cv.fit_text(&[self.f.small, self.f.tiny], label, lab_w - self.s(6));
            text_mid(cv, f, &label, l, cy, self.col.fg);
            let t = if tot > 0 { format!("{} / {}", fmt::bytes(v), fmt::bytes(tot)) } else { fmt::bytes(v) };
            let tw = cv.measure(self.f.small, &t).0;
            text_mid(cv, self.f.small, &t, rr - tw, cy, self.col.dim);
            let br = Rect { l: l + lab_w, t: cy - self.s(4), r: rr - tw - self.s(12), b: cy + self.s(4) };
            if br.w() > self.s(20) {
                self.hbar(cv, br, if tot > 0 { v as f32 / tot as f32 } else { 0.0 }, c);
            }
            y += self.s(26);
        }
        let cr = Rect { l, t: y + self.s(12), r: rr, b: r.b - self.s(16) };
        self.guides(cv, cr, &[0.5]);
        self.area(cv, cr, &m.h_gpu, 100.0, base, false, false);
    }

    // ---- disks

    fn disks(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let d = &m.det;
        let hw = &d.hw;
        let sub = format!("{} physical \u{00B7} {} volumes", d.disks.len().max(hw.drives.len()), hw.vols.len());
        let mut y = self.header(cv, r, "Disks", &sub, 0);
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let (rd, wr) = (self.acc(Metric::DiskRead), self.acc(Metric::DiskWrite));
        let wr = if wr == rd { rd.mix(self.col.fg, 0.5) } else { wr };
        for (i, x) in d.disks.iter().enumerate() {
            if i > 0 {
                cv.fill_rect(Rect { l, t: y - self.s(6), r: rr, b: y - self.s(5) }, self.col.card_border);
            }
            let h = m.disks.get(i);
            let a: Vec<f32> = h.map_or(Vec::new(), |s| s.a.iter().copied().collect());
            let b: Vec<f32> = h.map_or(Vec::new(), |s| s.b.iter().copied().collect());
            let drv = x.num.and_then(|n| hw.drive(n));
            let name = drv.filter(|v| !v.model.is_empty()).map_or(x.name.clone(), |v| v.model.clone());
            // "NVMe SSD · 1 TB · C: E:"
            let mut sub: Vec<String> = Vec::new();
            if let Some(v) = drv {
                let kind = match v.ssd {
                    Some(true) => "SSD",
                    Some(false) => "HDD",
                    None => "",
                };
                let t = format!("{} {}", v.bus, kind).trim().to_string();
                if !t.is_empty() {
                    sub.push(t);
                }
                if v.size > 0 {
                    sub.push(fmt::bytes(v.size));
                }
            }
            if !x.letters.is_empty() {
                sub.push(x.letters.clone());
            }
            if sub.is_empty() {
                sub.push(x.name.clone());
            }
            let mut note = format!("{:.1} ms \u{00B7} queue {:.0}", x.latency_ms, x.queue);
            if let Some(t) = drv.and_then(|v| v.temp) {
                note = format!("{t}\u{00B0}C \u{00B7} {note}");
            }
            self.device_row(cv, l, rr, y, x.active / 100.0, self.heat(rd, x.active), &format!("{:.0}%", x.active), "ACTIVE", &name, [("R", x.read, rd), ("W", x.write, wr)], &sub.join(" \u{00B7} "), &note, &a, &b, false);
            y += self.s(84);
        }
        if d.disks.is_empty() {
            self.text_c(cv, self.f.small, "Collecting\u{2026}", (l + rr) / 2, y + self.s(36), self.col.dim);
            y += self.s(84);
        }
        if hw.vols.is_empty() {
            return;
        }
        y += self.s(6);
        cv.fill_rect(Rect { l, t: y, r: rr, b: y + 1 }, self.col.card_border);
        y += self.s(18);
        let base = self.acc(Metric::DiskFree);
        // Label column grows with the card.
        let lw = ((rr - l) / 4).clamp(self.s(96), self.s(220));
        for v in &hw.vols {
            let cy = y + self.s(12);
            let letter = cv.ellipsize(self.f.cap, &v.letter, self.s(26));
            text_mid(cv, self.f.cap, &letter, l, cy, self.col.fg);
            let t = if v.total > 0 { format!("{} free of {}", fmt::bytes(v.free), fmt::bytes(v.total)) } else { v.kind.to_string() };
            let tw = cv.measure(self.f.small, &t).0;
            text_mid(cv, self.f.small, &t, rr - tw, cy, self.col.dim);
            // "Windows · NTFS", "USB stick · exFAT · Removable", "Network".
            let mut parts: Vec<&str> = Vec::new();
            if !v.label.is_empty() {
                parts.push(&v.label);
            }
            if !v.fs.is_empty() {
                parts.push(&v.fs);
            }
            if v.kind != "Fixed" && v.total > 0 {
                parts.push(v.kind);
            }
            let lab = cv.ellipsize(self.f.small, &parts.join(" \u{00B7} "), (lw - self.s(6)).min(rr - tw - self.s(12) - (l + self.s(30))));
            text_mid(cv, self.f.small, &lab, l + self.s(30), cy, self.col.dim);
            let (bl, br) = (l + self.s(30) + lw, rr - tw - self.s(12));
            if v.total > 0 && br - bl > self.s(40) {
                let used = 1.0 - v.free as f32 / v.total.max(1) as f32;
                self.cells(cv, bl, br, cy, used, self.heat(base, used * 100.0));
            }
            y += self.s(24);
        }
    }

    /// Row of drive-space cells, `frac` filled.
    fn cells(&self, cv: &mut Canvas, l: i32, r: i32, cy: i32, frac: f32, c: Rgba) {
        let g = self.s(2);
        let n = ((r - l) / self.s(12)).clamp(8, 40);
        let cw = (r - l - g * (n - 1)) as f32 / n as f32;
        if cw < 1.0 {
            return;
        }
        let filled = (frac.clamp(0.0, 1.0) * n as f32).round() as i32;
        let (t, b) = (cy - self.s(5), cy + self.s(5));
        for i in 0..n {
            let x0 = l + (i as f32 * (cw + g as f32)).round() as i32;
            let x1 = l + (i as f32 * (cw + g as f32) + cw).round() as i32;
            cv.fill_round(Rect { l: x0, t, r: x1, b }, self.sf(2.0), if i < filled { c } else { self.track });
        }
    }

    /// Dial + two values + mirror chart (one disk or one adapter).
    #[allow(clippy::too_many_arguments)]
    fn device_row(
        &self,
        cv: &mut Canvas,
        l: i32,
        rr: i32,
        y: i32,
        frac: f32,
        c: Rgba,
        center: &str,
        cap: &str,
        name: &str,
        vals: [(&str, f64, Rgba); 2],
        sub: &str,
        note: &str,
        a: &[f32],
        b: &[f32],
        net: bool,
    ) {
        let (cx, cy) = ((l + self.s(36)) as f32, (y + self.s(36)) as f32);
        if net {
            dial(cv, cx, cy, self.sf(30.0), self.sf(6.0), log_frac(vals[0].1), vals[0].2, self.track);
            dial(cv, cx, cy, self.sf(22.5), self.sf(4.5), log_frac(vals[1].1), vals[1].2, self.track);
        } else {
            dial(cv, cx, cy, self.sf(30.0), self.sf(6.0), frac, c, self.track);
        }
        if net {
            // Down and up marks in their ring colours.
            let ty = cy as i32 - self.s(1);
            self.text_c(cv, self.f.tiny, vals[0].0, cx as i32 - self.s(5), ty, self.col.legible(vals[0].2, self.col.card));
            self.text_c(cv, self.f.tiny, vals[1].0, cx as i32 + self.s(5), ty, self.col.legible(vals[1].2, self.col.card));
        } else {
            self.text_c(cv, self.f.cap, center, cx as i32, cy as i32 - self.s(2), self.col.fg);
        }
        self.text_c(cv, self.f.tiny, cap, cx as i32, cy as i32 + self.s(26), self.col.dim);
        let vx = l + self.s(84);
        let vw = self.s(132);
        let nm = cv.ellipsize(self.f.cap, name, vw);
        cv.text(self.f.cap, &nm, vx, y, self.col.fg);
        for (i, (mark, v, col)) in vals.iter().enumerate() {
            let ty = y + self.s(18 + i as i32 * 18);
            cv.text(self.f.tiny, mark, vx, ty + self.s(2), self.col.legible(*col, self.col.card));
            let t = fmt::rate(*v);
            let (n, u) = t.rsplit_once(' ').unwrap_or((&t, ""));
            let nw = cv.text(if i == 0 { self.f.semi } else { self.f.cap }, n, vx + self.s(14), ty, self.col.fg).max(cv.measure(self.f.cap, n).0);
            cv.text(self.f.tiny, u, vx + self.s(18) + nw, ty + self.s(3), self.col.dim);
        }
        let st = cv.ellipsize(self.f.tiny, sub, vw);
        cv.text(self.f.tiny, &st, vx, y + self.s(56), self.col.dim);
        // The button at the row's right end keeps clear of the chart.
        let cr = Rect { l: vx + vw + self.s(12), t: y + self.s(4), r: rr - self.pin_w(), b: y + self.s(68) };
        if cr.w() > self.s(40) {
            self.mirror(cv, cr, a, b, vals[0].2, vals[1].2);
            if !note.is_empty() && cr.w() > self.s(160) {
                cv.text_right(self.f.tiny, note, cr.r, y + self.s(56), self.col.dim);
            }
        }
    }

    // ---- this PC

    fn system(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let hw = &m.det.hw;
        let mut y = self.header(cv, r, "This PC", &hw.host, 0);
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let tiles = m.sys_tiles();
        if tiles.is_empty() {
            self.text_c(cv, self.f.small, "Reading hardware\u{2026}", (l + rr) / 2, y + self.s(16), self.col.dim);
            return;
        }
        let tc = m.sys_cols(rr - l);
        self.kv_grid(cv, l, y, rr - l, tc, &tiles);
        y += (tiles.len() as i32 + tc - 1) / tc * self.s(48 + 8) + self.s(8);
        let two = rr - l >= self.s(640);
        let mid = (l + rr) / 2;
        // Same width as `need_h` measures the slots for (their rows set the height).
        let (ml, mr) = (l, l + m.sys_mem_w(rr - l));
        self.dimms(cv, ml, mr, y);
        let (dl, dr, dy) = if two { (mid + self.s(14), rr, y) } else { (l, rr, y + m.dimm_h(mr - ml) + self.s(16)) };
        if two {
            cv.fill_rect(Rect { l: mid, t: y, r: mid + 1, b: r.b - self.s(16) }, self.col.card_border);
        }
        self.displays(cv, dl, dr, dy);
    }

    /// Memory slots: filled ones show their size, empty ones are outlined.
    /// The tiles wrap into rows (8 slots: 4 x 2) rather than shrink below
    /// `DIMM_MIN_W`; see `Monitor::dimm_grid` / `dimm_h` for the height.
    fn dimms(&self, cv: &mut Canvas, l: i32, r: i32, y: i32) {
        let hw = &self.m.det.hw;
        let (used, total) = hw.slots();
        self.cap(cv, "MEMORY SLOTS", l, y);
        let speed = hw.dimms.iter().map(|d| d.speed).max().unwrap_or(0);
        let mut info: Vec<String> = Vec::new();
        if total > 0 {
            info.push(format!("{used} of {total} used"));
        }
        if !hw.mem_type.is_empty() {
            info.push(hw.mem_type.clone());
        }
        if speed > 0 {
            info.push(format!("{speed} MT/s"));
        }
        // Right of the caption, never over it.
        let room = r - l - cv.measure(self.f.tiny, "MEMORY SLOTS").0 - self.s(12);
        if room > self.s(30) {
            let t = cv.ellipsize(self.f.tiny, &info.join(" \u{00B7} "), room);
            cv.text_right(self.f.tiny, &t, r, y, self.col.dim);
        }
        let t0 = y + self.s(20);
        if hw.dimms.is_empty() {
            text_mid(cv, self.f.small, "No slot information from the firmware", l, t0 + self.s(28), self.col.dim);
            return;
        }
        let g = self.s(8);
        let th = self.s(DIMM_H);
        let (cols, rows, bw) = self.m.dimm_grid(r - l);
        let avail = bw - self.s(8);
        let ram = self.acc(Metric::Ram);
        for (i, dm) in hw.dimms.iter().enumerate() {
            let (cx, cy) = (i as i32 % cols, i as i32 / cols);
            let x = l + cx * (bw + g);
            let t = t0 + cy * (th + g);
            let b = Rect { l: x, t, r: x + bw, b: t + th };
            let rad = self.sf(6.0);
            if dm.size > 0 {
                cv.fill_round(b, rad, ram.with_a(if self.dark() { 46 } else { 40 }));
                cv.stroke_round(b, rad, ram.with_a(150));
                // Contact pins along the bottom edge.
                let pins = Rect { l: b.l + self.s(6), t: b.b - self.s(7), r: b.r - self.s(6), b: b.b - self.s(4) };
                let mut px = pins.l;
                while px + self.s(2) <= pins.r {
                    cv.fill_rect(Rect { l: px, t: pins.t, r: px + self.s(2).max(1), b: pins.b }, ram.with_a(170));
                    px += self.s(4);
                }
                let full = fmt::bytes(dm.size);
                let (f, txt) = if cv.measure(self.f.semi, &full).0 <= avail {
                    (self.f.semi, std::borrow::Cow::Borrowed(full.as_str()))
                } else {
                    let (short, tight) = size_short(&full);
                    let (f, t) = cv.fit_first(&[(self.f.small, full.as_str()), (self.f.semi, short.as_str()), (self.f.small, short.as_str()), (self.f.tiny, short.as_str()), (self.f.tiny, tight.as_str())], avail);
                    (f, std::borrow::Cow::Owned(t.into_owned()))
                };
                self.text_c(cv, f, &txt, (b.l + b.r) / 2, b.t + self.s(18), self.col.fg);
            } else {
                let (f, e) = cv.fit_text(&[self.f.tiny], "Empty", avail);
                self.text_c(cv, f, &e, (b.l + b.r) / 2, b.t + self.s(18), self.col.dim);
            }
            let sl = self.m.slot_label(i, self.f.tiny, avail);
            self.text_c(cv, self.f.tiny, &sl, (b.l + b.r) / 2, b.t + self.s(36), self.col.dim);
        }
        // Maker and part number of the sticks (they usually match).
        let mut names: Vec<String> = Vec::new();
        for dm in hw.dimms.iter().filter(|d| d.size > 0) {
            let s = format!("{} {}", dm.maker, dm.part).trim().to_string();
            if !s.is_empty() && !names.contains(&s) {
                names.push(s);
            }
        }
        if !names.is_empty() {
            let s = cv.ellipsize(self.f.small, &names.join(", "), r - l);
            cv.text(self.f.small, &s, l, t0 + rows * th + (rows - 1) * g + self.s(8), self.col.dim);
        }
    }

    /// Each display as a little screen in its own aspect ratio.
    fn displays(&self, cv: &mut Canvas, l: i32, r: i32, y: i32) {
        let ds = &self.m.det.hw.displays;
        self.cap(cv, "DISPLAYS", l, y);
        let mut t = y + self.s(20);
        if ds.is_empty() {
            text_mid(cv, self.f.small, "No display information", l, t + self.s(16), self.col.dim);
            return;
        }
        let acc = self.col.accent;
        for d in ds {
            let h = self.s(26);
            let w = if d.h > 0 { (h as f32 * d.w as f32 / d.h as f32).round() as i32 } else { self.s(46) };
            let w = w.clamp(self.s(20), self.s(62));
            let sx = l + (self.s(62) - w) / 2;
            let scr = Rect { l: sx, t: t + self.s(4), r: sx + w, b: t + self.s(4) + h };
            cv.fill_round(scr, self.sf(3.0), acc.with_a(if d.primary { 60 } else { 26 }));
            cv.stroke_round(scr, self.sf(3.0), acc.with_a(if d.primary { 200 } else { 110 }));
            // Stand.
            let cx = (scr.l + scr.r) / 2;
            cv.fill_rect(Rect { l: cx - self.s(1), t: scr.b, r: cx + self.s(1), b: scr.b + self.s(4) }, acc.with_a(110));
            cv.fill_rect(Rect { l: cx - self.s(6), t: scr.b + self.s(4), r: cx + self.s(6), b: scr.b + self.s(5) }, acc.with_a(110));
            let tx = l + self.s(74);
            let nm = cv.ellipsize(self.f.cap, &d.name, r - self.pin_w() - tx);
            cv.text(self.f.cap, &nm, tx, t + self.s(2), self.col.fg);
            let mut sub: Vec<String> = Vec::new();
            if d.w > 0 {
                sub.push(format!("{} \u{00D7} {}", d.w, d.h));
            }
            if d.hz > 0.0 {
                sub.push(format!("{:.0} Hz", d.hz));
            }
            if !d.link.is_empty() {
                sub.push(d.link.clone());
            }
            if d.primary && ds.len() > 1 {
                sub.push("Main".into());
            }
            let st = cv.ellipsize(self.f.small, &sub.join(" \u{00B7} "), r - self.pin_w() - tx);
            cv.text(self.f.small, &st, tx, t + self.s(20), self.col.dim);
            t += self.s(44);
        }
    }

    // ---- network

    fn nets(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let d = &m.det;
        let first = d.adapters.iter().find(|a| a.connected);
        let sub = first.map_or(String::new(), |a| if a.ipv4.is_empty() { a.alias.clone() } else { format!("{} \u{00B7} {}", a.alias, a.ipv4) });
        let mut y = self.header(cv, r, "Network", &sub, 0);
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        let (dn, up) = (self.acc(Metric::Down), self.acc(Metric::Up));
        // Connected adapters come first; the rest collapse to one line.
        for (i, _) in d.adapters.iter().enumerate().filter(|(_, x)| x.connected) {
            if i > 0 {
                cv.fill_rect(Rect { l, t: y - self.s(6), r: rr, b: y - self.s(5) }, self.col.card_border);
            }
            self.adapter_row(cv, i, l, rr, y);
            y += self.s(84);
        }
        let off: Vec<&str> = d.adapters.iter().filter(|a| !a.connected).map(|a| a.alias.as_str()).collect();
        if first.is_none() {
            let msg = if d.adapters.is_empty() { "Collecting\u{2026}" } else { "No network connected" };
            self.text_c(cv, self.f.small, msg, (l + rr) / 2, y + self.s(36), self.col.dim);
            y += self.s(84);
        }
        if !off.is_empty() {
            let dot = self.s(4);
            cv.fill_round(Rect { l, t: y + self.s(5), r: l + dot * 2, b: y + self.s(5) + dot * 2 }, dot as f32, self.col.off);
            let line = format!("{} disconnected \u{00B7} {}", off.len(), off.join(", "));
            let t = cv.ellipsize(self.f.small, &line, rr - l - self.s(16));
            cv.text(self.f.small, &t, l + self.s(16), y, self.col.dim);
            y += self.s(26);
        }
        y += self.s(6);
        cv.fill_rect(Rect { l, t: y, r: rr, b: y + 1 }, self.col.card_border);
        y += self.s(18);
        // Data usage: today + month, 14-day bars.
        let (today_r, today_s) = m.days.last().copied().unwrap_or((0, 0));
        self.cap(cv, "TODAY", l, y);
        cv.numeral(self.f.head, &fmt::bytes(today_r + today_s), l, y + self.s(14), self.col.fg);
        self.cap(cv, "MONTH", l + self.s(120), y);
        cv.numeral(self.f.head, &fmt::bytes(m.month), l + self.s(120), y + self.s(14), self.col.fg);
        let br = Rect { l: l + self.s(230), t: y, r: rr - self.s(28), b: y + self.s(58) };
        if br.w() > self.s(80) && !m.days.is_empty() {
            let n = m.days.len() as i32;
            let g = self.s(4);
            let bw = (br.w() - g * (n - 1)) as f32 / n as f32;
            let max = m.days.iter().map(|d| d.0 + d.1).max().unwrap_or(1).max(1) as f32;
            for (i, (rcv, snt)) in m.days.iter().enumerate() {
                let x0 = br.l + (i as f32 * (bw + g as f32)).round() as i32;
                let x1 = br.l + (i as f32 * (bw + g as f32) + bw).round() as i32;
                let tot = ((rcv + snt) as f32 / max * br.h() as f32).round() as i32;
                let so = (*snt as f32 / max * br.h() as f32).round() as i32;
                let a = if i as i32 == n - 1 { 255 } else { 160 };
                if tot > 0 {
                    cv.fill_round(Rect { l: x0, t: br.b - tot.max(2), r: x1, b: br.b }, self.sf(2.5), dn.with_a(a));
                }
                if so > 0 {
                    cv.fill_rect(Rect { l: x0, t: br.b - so, r: x1, b: br.b }, up.with_a(a));
                }
            }
        }
    }

    /// One network adapter: dial, down and up, its chart.
    fn adapter_row(&self, cv: &mut Canvas, i: usize, l: i32, rr: i32, y: i32) {
        let m = self.m;
        let Some(x) = m.det.adapters.get(i) else { return };
        let (dn, up) = (self.acc(Metric::Down), self.acc(Metric::Up));
        let h = m.nets.get(i);
        let a: Vec<f32> = h.map_or(Vec::new(), |s| s.a.iter().copied().collect());
        let b: Vec<f32> = h.map_or(Vec::new(), |s| s.b.iter().copied().collect());
        let mut sub = Vec::new();
        if !x.connected {
            sub.push("Not connected".to_string());
        }
        if !x.description.is_empty() {
            sub.push(x.description.clone());
        }
        if x.link_bps > 0 {
            sub.push(link(x.link_bps));
        }
        if !x.ipv4.is_empty() {
            sub.push(x.ipv4.clone());
        }
        let cap = if x.wifi { "WI-FI" } else { "" };
        self.device_row(cv, l, rr, y, 0.0, dn, "", cap, &x.alias, [("\u{25BC}", x.down, dn), ("\u{25B2}", x.up, up)], &sub.join(" \u{00B7} "), "", &a, &b, true);
    }

    // ---- processes

    fn procs(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let d = &m.det;
        let count = if d.processes > 0 { d.processes as usize } else { d.procs.len() };
        let tabs: Vec<Rect> = (0..SORTS.len() as u8).filter_map(|i| self.hit_rect(Hit::Tab(i))).collect();
        let pause = self.hit_rect(Hit::Pause);
        let grp = self.hit_rect(Hit::Grouping);
        let right = grp.or(pause).map_or(r.r, |p| p.l);
        let shown = m.top.iter().filter(|l| !l.child).count();
        let sub = match (m.grouped, m.all) {
            (true, true) => format!("All {} apps \u{00B7} {} processes", m.apps, count),
            (true, false) => format!("Top {} of {} apps \u{00B7} {} processes", shown, m.apps, count),
            (false, true) => format!("All {}", shown),
            (false, false) => format!("Top {} of {}", shown, count),
        };
        let sub = if m.paused { format!("{sub} \u{00B7} order held") } else { sub };
        let y = self.header(cv, r, "Processes", &sub, r.r - right);
        let tab_cols = [self.acc(Metric::Cpu), self.acc(Metric::Ram), self.acc(Metric::DiskRead), self.acc(Metric::Gpu), self.col.fg.with_a(150)];
        if let (Some(f), Some(l)) = (tabs.first(), tabs.last()) {
            let tr = Rect { l: f.l - self.s(2), t: f.t - self.s(2), r: l.r + self.s(2), b: l.b + self.s(2) };
            cv.fill_round(tr, tr.h() as f32 / 2.0, self.sub);
            for (i, t) in tabs.iter().enumerate() {
                let on = m.sort == i as u8;
                if on {
                    cv.fill_round(*t, t.h() as f32 / 2.0, self.col.fg.with_a(if self.dark() { 40 } else { 30 }));
                }
                let dot = self.s(6);
                let (tf, label) = cv.fit_text(&[self.f.small, self.f.tiny], SORTS[i], t.w() - dot - self.s(5 + 4));
                let (lw, _) = cv.measure(tf, &label);
                let x = (t.l + t.r - lw - dot - self.s(5)) / 2;
                let cy = (t.t + t.b) / 2;
                cv.fill_round(Rect { l: x, t: cy - dot / 2, r: x + dot, b: cy - dot / 2 + dot }, dot as f32 / 2.0, tab_cols[i]);
                let c = if on || self.is_hot(Hit::Tab(i as u8)) { self.col.fg } else { self.col.dim };
                text_mid(cv, tf, &label, x + dot + self.s(5), cy, c);
            }
        }
        // Pause: holds the row order so rows stop jumping around.
        if let Some(p) = pause {
            let hot = self.is_hot(Hit::Pause);
            let acc = self.col.accent;
            let tint = acc.with_a(if self.dark() { 60 } else { 44 });
            let (bg, fg) = if m.paused { (tint, self.col.legible(acc, tint)) } else { (self.sub, if hot { self.col.fg } else { self.col.dim }) };
            cv.fill_round(p, p.h() as f32 / 2.0, if hot && !m.paused { self.col.fg.with_a(if self.dark() { 26 } else { 22 }) } else { bg });
            let label = if m.paused { "Resume" } else { "Pause" };
            let (lw, _) = cv.measure(self.f.small, label);
            let iw = self.s(8);
            let x = (p.l + p.r - lw - iw - self.s(6)) / 2;
            let cy = (p.t + p.b) / 2;
            if m.paused {
                // Play triangle from thin bars.
                for k in 0..iw {
                    let hh = ((iw - k) as f32 * 0.6).round() as i32;
                    cv.fill_rect(Rect { l: x + k, t: cy - hh, r: x + k + 1, b: cy + hh }, fg);
                }
            } else {
                let bw = self.s(3);
                cv.fill_rect(Rect { l: x, t: cy - self.s(5), r: x + bw, b: cy + self.s(5) }, fg);
                cv.fill_rect(Rect { l: x + iw - bw, t: cy - self.s(5), r: x + iw, b: cy + self.s(5) }, fg);
            }
            text_mid(cv, self.f.small, label, x + iw + self.s(6), cy, fg);
        }
        // Group by app: one click on the small tree icon.
        if let Some(p) = grp {
            let hot = self.is_hot(Hit::Grouping);
            let acc = self.col.accent;
            let tint = acc.with_a(if self.dark() { 60 } else { 44 });
            let (bg, fg) = if m.grouped { (tint, self.col.legible(acc, tint)) } else { (self.sub, if hot { self.col.fg } else { self.col.dim }) };
            cv.fill_round(p, p.h() as f32 / 2.0, if hot && !m.grouped { self.col.fg.with_a(if self.dark() { 26 } else { 22 }) } else { bg });
            self.group_icon(cv, (p.l + p.r) / 2, (p.t + p.b) / 2, m.grouped, fg);
        }
        let cols = m.proc_cols(r);
        let ht = y;
        let names = ["", "NAME", "CPU", "MEMORY", "DISK", "GPU", "THREADS", "PID"];
        let key = |c: usize| match c {
            1 => Some(4u8),
            2..=5 => Some((c - 2) as u8),
            6 => Some(5),
            7 => Some(6),
            _ => None,
        };
        let arrow = if m.asc { "\u{25B2}" } else { "\u{25BC}" };
        for (c, l, rr) in &cols {
            let on = key(*c) == Some(m.sort);
            let hot = key(*c).is_some_and(|k| self.is_hot(Hit::Sort(k)));
            let col = if on || hot { self.col.fg } else { self.col.dim };
            let ty = ht + self.s(8);
            if *c >= 6 {
                let w = cv.measure(self.f.tiny, names[*c]).0;
                cv.text_right(self.f.tiny, names[*c], *rr, ty, col);
                if on {
                    cv.text_right(self.f.tiny, arrow, *rr - w - self.s(4), ty, self.col.accent);
                }
            } else {
                let w = cv.text(self.f.tiny, names[*c], *l, ty, col).max(cv.measure(self.f.tiny, names[*c]).0);
                if on {
                    cv.text(self.f.tiny, arrow, *l + w + self.s(4), ty, self.col.accent);
                }
            }
        }
        cv.fill_rect(Rect { l: r.l + self.s(16), t: ht + self.s(27), r: r.r - self.s(16), b: ht + self.s(28) }, self.col.card_border);
        // Bars scale to the top-level rows (a group's sum is the largest of its processes).
        let mx = |f: &dyn Fn(&ProcRow) -> f64, floor: f64| m.top.iter().map(|l| f(&l.p)).fold(floor, f64::max);
        let max_cpu = mx(&|p| f64::from(p.cpu), 10.0);
        let max_mem = mx(&|p| p.mem as f64, 1.0);
        let max_io = mx(&|p| p.io, 64.0 * 1024.0);
        let max_gpu = mx(&|p| f64::from(p.gpu), 10.0);
        let mut y = ht + self.s(32);
        let chev_x = r.l + self.s(16);
        for (i, ln) in m.top.iter().enumerate() {
            let p = &ln.p;
            let row = Rect { l: r.l + self.s(8), t: y, r: r.r - self.s(8), b: y + self.s(30) };
            // An open group and its processes sit on one soft band.
            if ln.open {
                let kids = m.top[i + 1..].iter().take_while(|l| l.child).count() as i32;
                let band = Rect { b: row.b + kids * self.s(30), ..row };
                cv.fill_round(band, self.sf(6.0), self.col.fg.with_a(if self.dark() { 7 } else { 9 }));
            }
            let hit = if ln.group() { Hit::App(i as u32) } else { Hit::Proc(p.pid) };
            if self.is_hot(hit) {
                cv.fill_round(row, self.sf(5.0), self.sub);
            }
            let cy = y + self.s(15);
            if ln.group() {
                let c = if self.is_hot(hit) { self.col.fg } else { self.col.dim };
                chevron(cv, chev_x + self.s(5), cy, self.s(4), ln.open, c);
            } else if ln.child {
                // Tree guide from the group's chevron.
                let gx = chev_x + self.s(5);
                let last = !m.top.get(i + 1).is_some_and(|l| l.child);
                let gb = if last { cy } else { row.b };
                cv.fill_rect(Rect { l: gx, t: row.t, r: gx + 1, b: gb }, self.col.card_border);
                cv.fill_rect(Rect { l: gx, t: cy, r: gx + self.s(9), b: cy + 1 }, self.col.card_border);
            }
            for (c, l, rr) in &cols {
                match c {
                    0 => {
                        let (sz, off) = if ln.child { (self.s(16), self.s(6)) } else { (self.s(22), 0) };
                        let a = Rect { l: *l + off, t: cy - sz / 2, r: *l + off + sz, b: cy - sz / 2 + sz };
                        cv.fill_round(a, self.sf(if ln.child { 4.5 } else { 6.0 }), avatar_col(&p.name));
                        let ch: String = ln.title.chars().next().map_or(String::from("?"), |c| c.to_uppercase().collect());
                        let font = if ln.child { self.f.tiny } else { self.f.cap };
                        self.text_c(cv, font, &ch, (a.l + a.r) / 2, cy, self.col.on(avatar_col(&p.name)));
                    }
                    1 => {
                        let w = rr - l;
                        let count = if ln.group() { format!("({})", ln.n) } else { String::new() };
                        let cw = if count.is_empty() { 0 } else { cv.measure(self.f.small, &count).0 + self.s(6) };
                        let n = cv.ellipsize(self.f.small, &ln.title, (w - cw).max(self.s(20)));
                        let fg = if ln.child { self.col.fg.with_a(200) } else { self.col.fg };
                        text_mid(cv, self.f.small, &n, *l, cy, fg);
                        if cw > 0 {
                            let nw = cv.measure(self.f.small, &n).0;
                            text_mid(cv, self.f.small, &count, *l + nw + self.s(6), cy, self.col.dim);
                        }
                    }
                    2..=5 => {
                        let (f, t, c2) = match c {
                            2 => ((f64::from(p.cpu) / max_cpu) as f32, format!("{:.1}%", p.cpu), self.acc(Metric::Cpu)),
                            3 => ((p.mem as f64 / max_mem) as f32, fmt::bytes(p.mem), self.acc(Metric::Ram)),
                            4 => ((p.io / max_io) as f32, if p.io > 0.0 { fmt::rate(p.io) } else { "0".into() }, self.acc(Metric::DiskRead)),
                            _ => ((f64::from(p.gpu) / max_gpu) as f32, format!("{:.0}%", p.gpu), self.acc(Metric::Gpu)),
                        };
                        let tw = self.s(64).min((rr - l) / 2);
                        let (vf, t) = cv.fit_text(&[self.f.small, self.f.tiny], &t, rr - l);
                        cv.text_right(vf, &t, *rr, cy - cv.measure(vf, &t).1 / 2, self.col.dim);
                        let br = Rect { l: *l, t: cy - self.s(3), r: rr - tw - self.s(6), b: cy + self.s(3) };
                        if br.w() > self.s(12) {
                            self.hbar(cv, br, f, c2);
                        }
                    }
                    6 => {
                        let t = p.threads.to_string();
                        cv.text_right(self.f.small, &t, *rr, cy - cv.measure(self.f.small, &t).1 / 2, self.col.dim);
                    }
                    _ => {
                        // A group has many PIDs: show none.
                        if !ln.group() {
                            let t = p.pid.to_string();
                            cv.text_right(self.f.small, &t, *rr, cy - cv.measure(self.f.small, &t).1 / 2, self.col.dim);
                        }
                    }
                }
            }
            y += self.s(30);
        }
        if m.top.is_empty() {
            self.text_c(cv, self.f.small, "Collecting\u{2026}", (r.l + r.r) / 2, y + self.s(40), self.col.dim);
        }
        if let Some(t) = self.hit_rect(Hit::ShowAll) {
            let label = match (m.all, m.grouped) {
                (true, _) => format!("Show top {TOPN}"),
                (false, true) => format!("Show all {} apps", m.apps),
                (false, false) => format!("Show all {count}"),
            };
            let c = if self.is_hot(Hit::ShowAll) { self.col.accent.mix(self.col.fg, 0.25) } else { self.col.accent };
            text_mid(cv, self.f.small, &label, t.l, (t.t + t.b) / 2, c);
        }
        for (h, label) in [(Hit::TaskMgr, "Task Manager"), (Hit::ResMon, "Resource Monitor")] {
            if let Some(t) = self.hit_rect(h) {
                let c = if self.is_hot(h) { self.col.accent.mix(self.col.fg, 0.25) } else { self.col.accent };
                let tw = cv.measure(self.f.small, label).0;
                text_mid(cv, self.f.small, label, t.r - tw, (t.t + t.b) / 2, c);
            }
        }
    }
}

/// Small solid chevron: pointing right (closed) or down (open), centred on `cx, cy`.
fn chevron(cv: &mut Canvas, cx: i32, cy: i32, h: i32, down: bool, c: Rgba) {
    for k in 0..h {
        let half = h - k;
        if down {
            cv.fill_rect(Rect { l: cx - half, t: cy - h / 2 + k, r: cx + half, b: cy - h / 2 + k + 1 }, c);
        } else {
            cv.fill_rect(Rect { l: cx - h / 2 + k, t: cy - half, r: cx - h / 2 + k + 1, b: cy + half }, c);
        }
    }
}

fn text_mid(cv: &mut Canvas, font: windows_sys::Win32::Graphics::Gdi::HFONT, s: &str, x: i32, cy: i32, c: Rgba) {
    let (_, h) = cv.measure(font, s);
    cv.text(font, s, x, cy - h / 2, c);
}

fn clip_and(prev: Option<Rect>, r: Rect) -> Rect {
    match prev {
        Some(p) => Rect { l: p.l.max(r.l), t: p.t.max(r.t), r: p.r.min(r.r), b: p.b.min(r.b) },
        None => r,
    }
}

/// Current clock: nominal × `% Processor Performance`.
fn cur_mhz(s: &Snapshot, d: &Detail) -> f32 {
    match s.cpu_perf_pct {
        Some(p) if d.base_mhz > 0.0 => d.base_mhz * p / 100.0,
        _ => d.base_mhz,
    }
}

fn range_label(secs: usize) -> &'static str {
    match secs {
        s if s >= 3600 => "1 h",
        s if s >= 300 => "5 min",
        _ => "60 s",
    }
}

/// "VideoDecode" -> "Video Decode", "Compute_0" -> "Compute 0".
fn engine_label(t: &str) -> String {
    let mut out = String::new();
    for (i, c) in t.char_indices() {
        if c == '_' {
            out.push(' ');
            continue;
        }
        if i > 0 && c.is_ascii_uppercase() && t[..i].ends_with(|p: char| p.is_ascii_lowercase()) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// "2.7 GB" of "18.9 GB" -> "2.7 / 18.9 GB" (one unit when both share it).
fn of(a: &str, b: &str) -> String {
    match (a.rsplit_once(' '), b.rsplit_once(' ')) {
        (Some((an, au)), Some((_, bu))) if au == bu => format!("{an} / {b}"),
        _ => format!("{a} / {b}"),
    }
}

/// Memory slot tiles for `n` slots across `w` px at `dpi`, none narrower
/// than `min_w` px (unless `w` itself is): (columns, rows, tile width).
pub(crate) fn dimm_grid(n: i32, w: i32, dpi: u32, min_w: i32) -> (i32, i32, i32) {
    let s = |v: i32| (v * dpi as i32 + 48) / 96;
    let n = n.max(1);
    let g = s(8);
    let fit = ((w + g) / (min_w + g)).clamp(1, n);
    let rows = (n + fit - 1) / fit;
    // Balanced rows: 8 slots that fit 5 across go 4 + 4, not 5 + 3.
    let cols = (n + rows - 1) / rows;
    let bw = ((w - g * (cols - 1)) / cols).min(s(DIMM_MAX_W).max(min_w)).max(1);
    (cols, rows, bw)
}

/// Shorter spellings of a size from `fmt::bytes`: "12.0 GB" -> ("12 GB", "12G").
fn size_short(full: &str) -> (String, String) {
    let (num, unit) = full.rsplit_once(' ').unwrap_or((full, ""));
    let whole = match num.parse::<f64>() {
        Ok(v) => format!("{:.0}", v),
        Err(_) => num.to_string(),
    };
    let u1 = unit.chars().next().map_or(String::new(), |c| c.to_string());
    (format!("{whole} {unit}").trim().to_string(), format!("{whole}{u1}"))
}

/// The part of each memory slot name that tells it from the others:
/// "ChannelA-DIMM0" -> "A0", "DIMM_A1" -> "A1",
/// "Controller0-ChannelA-DIMM0" (LPDDR, every slot "DIMM0") -> "0A".
/// Words such as Channel / DIMM / Controller keep only their letter or
/// number, and a field that is the same in every slot is dropped.
pub(crate) fn slot_labels(slots: &[&str]) -> Vec<String> {
    const WORDS: [&str; 13] = ["controller", "channel", "socket", "ctrl", "chan", "dimm", "slot", "bank", "node", "cpu", "mc", "ch", "p"];
    let fields = |s: &str| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut pending = false; // a bare word ("DIMM 0"): the next token is its value
        for tok in s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty()) {
            let low = tok.to_ascii_lowercase();
            if pending {
                out.push(tok.to_string());
                pending = false;
                continue;
            }
            match WORDS.iter().find(|w| low.starts_with(**w) && low[w.len()..].chars().all(|c| c.is_ascii_alphanumeric())) {
                // "ChannelA" -> "A"; "P0" -> "0" only when the rest is short (not "Physical").
                Some(w) if low.len() == w.len() => pending = true,
                Some(w) if low.len() - w.len() <= 2 => out.push(tok[w.len()..].to_string()),
                _ => out.push(tok.to_string()),
            }
        }
        out
    };
    let all: Vec<Vec<String>> = slots.iter().map(|s| fields(s)).collect();
    let n = all.first().map_or(0, |f| f.len());
    let same_shape = all.iter().all(|f| f.len() == n);
    let keep: Vec<bool> = (0..n).map(|i| !same_shape || slots.len() < 2 || all.iter().any(|f| f[i] != all[0][i])).collect();
    all.iter()
        .zip(slots)
        .map(|(f, orig)| {
            let parts: Vec<&str> = f.iter().enumerate().filter(|(i, _)| !same_shape || keep[*i]).map(|(_, s)| s.as_str()).collect();
            if parts.is_empty() {
                return orig.to_string();
            }
            // One-character fields run together ("A0"); longer ones keep a space.
            if parts.iter().all(|p| p.chars().count() <= 2) {
                parts.concat()
            } else {
                parts.join(" ")
            }
        })
        .collect()
}

/// "1 Gbps" style link speed.
fn link(bps: u64) -> String {
    let b = bps as f64;
    if b >= 1e9 {
        let g = b / 1e9;
        if (g - g.round()).abs() < 0.05 { format!("{:.0} Gbps", g) } else { format!("{:.1} Gbps", g) }
    } else if b >= 1e6 {
        format!("{:.0} Mbps", b / 1e6)
    } else {
        format!("{:.0} Kbps", b / 1e3)
    }
}

/// 5212 -> "5,212".
fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_labels() {
        assert_eq!(engine_label("3D"), "3D");
        assert_eq!(engine_label("VideoDecode"), "Video Decode");
        assert_eq!(engine_label("Compute_0"), "Compute 0");
    }

    #[test]
    fn formats() {
        assert_eq!(group(5212), "5,212");
        assert_eq!(group(999), "999");
        assert_eq!(link(1_000_000_000), "1 Gbps");
        assert_eq!(link(2_500_000_000), "2.5 Gbps");
        assert_eq!(link(866_700_000), "867 Mbps");
        assert_eq!(of("2.70 GB", "18.9 GB"), "2.70 / 18.9 GB");
        assert_eq!(of("900 MB", "18.9 GB"), "900 MB / 18.9 GB");
    }

    #[test]
    fn reduce_right_aligns_partial_history() {
        let h: Vec<f32> = (0..30).map(|i| i as f32).collect();
        // 30 samples of a 60-sample range into 60 columns: 30 points.
        assert_eq!(reduce(&h, 60, 60, false).len(), 30);
        let p = reduce(&h, 30, 3, true);
        assert_eq!(p, vec![9.0, 19.0, 29.0]);
    }

    fn mon(w: i32) -> (Monitor, i32) {
        let mut m = Monitor::new();
        m.det.core_pct = vec![1.0; 16];
        m.det.disks = vec![Default::default(); 2];
        m.det.adapters = vec![Default::default(); 2];
        m.det.engines = vec![("3D".into(), 1.0)];
        m.snap.gpu = Some(1.0);
        let b = m.layout(96, 0, w, 0);
        (m, b)
    }

    #[test]
    fn layout_fills_every_width_without_gaps() {
        for w in [400, 700, 1000, 1500, 2400, 3400] {
            let (m, _) = mon(w);
            // Every grid row ends at the right edge.
            let mut rows: Vec<i32> = m.boxes.iter().map(|b| b.1.t).collect();
            rows.dedup();
            for t in rows {
                let right = m.boxes.iter().filter(|b| b.1.t == t).map(|b| b.1.r).max().unwrap();
                assert_eq!(right, w, "row at {} ends at {} (width {})", t, right, w);
            }
            for (_, r) in &m.vits {
                assert!(r.r <= w && r.l >= 0);
            }
        }
    }

    #[test]
    fn icon_tiles_fill_rows_and_group_the_gpu() {
        for w in [300, 400, 700, 1000, 1500, 2400] {
            let mut m = Monitor::new();
            m.icons = true;
            m.det.vram_total = 8 << 30;
            m.snap.vram_used = Some(1 << 30);
            m.snap.gpu = Some(10.0);
            m.snap.gpu_temp = Some(50.0);
            m.snap.battery = Some(crate::sensors::Battery { percent: 50, charging: false, on_ac: false, secs_left: None });
            m.layout(96, 0, w, 0);
            let kinds: Vec<Vit> = m.vits.iter().map(|v| v.0).collect();
            assert_eq!(kinds, [Vit::Cpu, Vit::Mem, Vit::Gpu, Vit::Disk, Vit::Net, Vit::Bat], "one GPU card, no VRAM tile");
            let mut rows: Vec<i32> = m.vits.iter().map(|v| v.1.t).collect();
            rows.dedup();
            for t in rows {
                let right = m.vits.iter().filter(|v| v.1.t == t).map(|v| v.1.r).max().unwrap();
                assert_eq!(right, w, "icon row at {} ends at {} (width {})", t, right, w);
            }
            // The GPU card (three parts) is wider than a one-part tile in its row.
            let gpu = m.vits.iter().find(|v| v.0 == Vit::Gpu).unwrap().1;
            if let Some(one) = m.vits.iter().find(|v| v.1.t == gpu.t && v.0 != Vit::Gpu) {
                assert!(gpu.w() > one.1.w(), "width {w}");
            }
            // The style buttons come before the tiles' own clicks.
            let pick = m.hits.iter().position(|h| h.1 == Hit::IconPick(1)).unwrap();
            let open = m.hits.iter().position(|h| h.1 == Hit::Open(Dev::Gpu)).unwrap();
            assert!(pick < open);
            // Every tile has a "show in hover" button, inside the tile, clear of the style
            // button, and ahead of the tile's own click.
            use crate::settings::*;
            for (v, item) in [(Vit::Cpu, HOVER_CPU), (Vit::Mem, HOVER_MEM), (Vit::Gpu, HOVER_GPU), (Vit::Disk, HOVER_DISK), (Vit::Net, HOVER_NET), (Vit::Bat, HOVER_BAT)] {
                let tile = m.vits.iter().find(|x| x.0 == v).unwrap().1;
                let (i, pin) = m.hits.iter().enumerate().find(|(_, h)| h.1 == Hit::HoverPin(item)).map(|(i, h)| (i, h.0)).unwrap();
                assert!(pin.l >= tile.l && pin.r <= tile.r && pin.t >= tile.t && pin.b <= tile.b, "{v:?} pin inside its tile");
                if let Some(o) = m.vit_dev(v).and_then(|d| m.hits.iter().position(|h| h.1 == Hit::Open(d))) {
                    assert!(i < o, "{v:?} pin wins over the tile click");
                }
                if let Some(p) = m.hits.iter().find(|h| matches!(h.1, Hit::IconPick(_)) && tile.contains(h.0.l, h.0.t)) {
                    assert!(pin.r <= p.0.l, "{v:?} pin left of the style button");
                }
            }
        }
    }

    #[test]
    fn columns_grow_with_width() {
        let count = |w| {
            let (m, _) = mon(w);
            let t = m.boxes.iter().find(|b| b.0 == Sec::Disk).unwrap().1.t;
            m.boxes.iter().filter(|b| b.1.t == t).count()
        };
        assert_eq!(count(600), 1);
        assert!(count(1500) >= 2);
    }

    fn pr(pid: u32, name: &str, cpu: f32, mb: u64) -> ProcRow {
        ProcRow { pid, name: name.into(), cpu, mem: mb << 20, threads: 10, ..ProcRow::default() }
    }

    fn sample() -> Monitor {
        let mut m = Monitor::new();
        m.det.procs = vec![
            pr(10, "chrome.exe", 1.0, 300),
            pr(11, "chrome.exe", 2.0, 200),
            pr(12, "Chrome.exe", 0.5, 100),
            pr(20, "Code.exe", 5.0, 400),
            pr(30, "explorer.exe", 0.1, 50),
        ];
        m.sort = 1; // memory, largest first
        m
    }

    #[test]
    fn groups_sum_by_app() {
        let mut m = sample();
        m.names.insert("chrome.exe".into(), "Google Chrome".into());
        m.sort_top();
        assert_eq!(m.apps, 3);
        let g = &m.top[0];
        assert!(g.group());
        assert_eq!((g.title.as_str(), g.n), ("Google Chrome", 3));
        assert_eq!(g.p.mem, 600 << 20);
        assert!((g.p.cpu - 3.5).abs() < 1e-4);
        assert_eq!(g.p.threads, 30);
        assert_eq!(m.top[1].title, "Code", "unnamed apps show the bare image name");
        assert!(!m.top[1].group());
        assert_eq!(m.top.len(), 3);
    }

    #[test]
    fn open_group_lists_its_processes() {
        let mut m = sample();
        m.sort_top();
        m.toggle_open(0);
        assert!(m.top[0].open);
        let kids: Vec<u32> = m.top[1..4].iter().map(|l| (l.child as u32) * l.p.pid).collect();
        assert_eq!(kids, vec![10, 11, 12], "children sorted by memory");
        assert!(!m.top[4].child);
        assert_eq!(m.rows(), TOPN + 3);
        // Closing it again.
        m.toggle_open(0);
        assert_eq!(m.top.len(), 3);
        // A non-group row does nothing.
        m.toggle_open(2);
        assert_eq!(m.top.len(), 3);
    }

    #[test]
    fn flat_list_when_ungrouped() {
        let mut m = sample();
        assert!(!m.toggle_grouped());
        assert_eq!(m.top.len(), 5);
        assert!(m.top.iter().all(|l| l.n == 1 && !l.child));
        assert_eq!(m.top[0].p.pid, 20);
        assert!(m.toggle_grouped());
        assert_eq!(m.top.len(), 3);
    }

    #[test]
    fn held_order_keeps_groups_in_place() {
        let mut m = sample();
        m.sort_top();
        m.toggle_pause();
        // Explorer suddenly uses the most memory; the order stays.
        m.det.procs[4].mem = 9 << 30;
        m.sort_top();
        assert_eq!(m.top.iter().map(|l| l.key.as_str()).collect::<Vec<_>>(), ["chrome.exe", "code.exe", "explorer.exe"]);
        assert_eq!(m.top[2].p.mem, 9 << 30, "values still update");
    }
}

/// Short form of a closed-up fact-tile key, for tiles too narrow for it whole.
pub(crate) fn short_key(k: &str) -> Option<&'static str> {
    match k {
        "CORES/THREADS" => Some("CORES/THR"),
        "PERFORMANCE" => Some("PERF"),
        "AVAILABLE" => Some("AVAIL"),
        "COMMITTED" => Some("COMMIT"),
        "HARD FAULTS" => Some("FAULTS"),
        "PAGED POOL" => Some("PAGED"),
        "BASE SPEED" => Some("BASE"),
        _ => None,
    }
}
