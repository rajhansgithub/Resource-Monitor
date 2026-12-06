//! Settings: plain `key = value` file, hand-editable, hot-reloaded.

use crate::fmt::SpeedUnit;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Cpu,
    Ram,
    Gpu,
    Vram,
    GpuTemp,
    DiskRead,
    DiskWrite,
    DiskActive,
    DiskFree,
    Up,
    Down,
    TodayUp,
    TodayDown,
    TopProc,
    Battery,
}

impl Metric {
    /// Same order as the enum (index = discriminant).
    pub const ALL: [Metric; 15] = [
        Metric::Cpu,
        Metric::Ram,
        Metric::Gpu,
        Metric::Vram,
        Metric::GpuTemp,
        Metric::DiskRead,
        Metric::DiskWrite,
        Metric::DiskActive,
        Metric::DiskFree,
        Metric::Up,
        Metric::Down,
        Metric::TodayUp,
        Metric::TodayDown,
        Metric::TopProc,
        Metric::Battery,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Metric::Cpu => "cpu",
            Metric::Ram => "ram",
            Metric::Gpu => "gpu",
            Metric::Vram => "vram",
            Metric::GpuTemp => "gpu_temp",
            Metric::DiskFree => "disk_free",
            Metric::DiskRead => "disk_read",
            Metric::DiskWrite => "disk_write",
            Metric::DiskActive => "disk_active",
            Metric::Up => "net_up",
            Metric::Down => "net_down",
            Metric::TodayUp => "today_up",
            Metric::TodayDown => "today_down",
            Metric::TopProc => "top_process",
            Metric::Battery => "battery",
        }
    }
    pub fn menu_label(self) -> &'static str {
        match self {
            Metric::Cpu => "CPU",
            Metric::Ram => "Memory",
            Metric::Gpu => "GPU",
            Metric::Vram => "GPU memory",
            Metric::GpuTemp => "GPU temperature",
            Metric::DiskFree => "Disk space used (C:)",
            Metric::DiskRead => "Disk read",
            Metric::DiskWrite => "Disk write",
            Metric::DiskActive => "Disk active time",
            Metric::Up => "Upload speed",
            Metric::Down => "Download speed",
            Metric::TodayUp => "Uploaded today",
            Metric::TodayDown => "Downloaded today",
            Metric::TopProc => "Top process",
            Metric::Battery => "Battery",
        }
    }
    pub fn default_on(self) -> bool {
        matches!(
            self,
            Metric::Cpu | Metric::Ram | Metric::Gpu | Metric::Up | Metric::Down | Metric::TodayDown
        )
    }
    pub fn idx(self) -> usize {
        self as usize
    }
    pub fn from_key(k: &str) -> Option<Metric> {
        Metric::ALL.iter().copied().find(|m| m.key().eq_ignore_ascii_case(k.trim()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Auto,
    Dark,
    Light,
}

/// What sits before each value on the widget (when `labels` is on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelStyle {
    /// Short name ("CPU").
    Text,
    /// A tiny ring gauge.
    Meters,
    /// Ring, then the name.
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Docked next to the system tray, follows the taskbar.
    Dock,
    /// Free-floating, draggable anywhere.
    Float,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub show: [bool; Metric::ALL.len()],
    pub visible: bool,
    pub sparklines: bool,
    pub labels: bool,
    pub label_style: LabelStyle,
    /// Two (or three) metrics per column; off = one line, each metric its own column.
    pub stacked: bool,
    /// Per-display override of `stacked`, keyed by display ("DISPLAY2").
    pub stacked_on: Vec<(String, bool)>,
    /// Allow switching a one-line widget to stacked rows when it doesn't fit.
    pub auto_stack: bool,
    /// Check GitHub for a newer version once at startup and install it.
    pub auto_update: bool,
    /// Max widget width on the taskbar, % of taskbar width. 0 = auto (stay clear of app icons).
    pub max_width_pct: u32,
    pub unit: SpeedUnit,
    pub adapter: String,
    pub interval_ms: u32,
    pub mode: Mode,
    pub float_x: i32,
    pub float_y: i32,
    /// Dock mode: extra distance (px at 96 dpi) from the tray, set by dragging.
    pub dock_offset: i32,
    /// Same for secondary-monitor taskbars, keyed by display ("DISPLAY2").
    pub offsets: Vec<(String, i32)>,
    /// "primary", "all", or a comma list of displays ("DISPLAY1,DISPLAY3").
    pub displays: String,
    pub hide_fullscreen: bool,
    pub click_through: bool,
    pub text_scale: u32,
    pub theme: Theme,
    /// The look; None until the user picked one (first run shows the picker on Default).
    pub look: Option<crate::look::Look>,
    /// 1 = the 2.37 switch to the Default look has been made (once; any pick after it stays).
    pub look_rev: u8,
    /// 0 = invisible, 255 = solid.
    pub bg_opacity: u8,
    pub warn_pct: f32,
    pub crit_pct: f32,
    /// Monthly data cap in GB, 0 = off.
    pub data_cap_gb: f64,
    /// Display order of metrics on the widget (all metrics, shown or not).
    pub order: Vec<Metric>,
    /// Widget font face; empty = Segoe UI Variable / Segoe UI.
    pub font: String,
    /// Per-metric colour overrides (0xRRGGBB).
    pub colors: Vec<(Metric, u32)>,
    /// Use the Windows accent colour for every metric.
    pub windows_accent: bool,
    /// Track achievements (observer in `achievements::observer`).
    pub achievements: bool,
    /// Insights: incident cards, sleep verdict, held back, before/after, ghost memory.
    pub insights: bool,
    /// Tray notifications from Insights (sleep verdict on wake, big incidents).
    pub insight_toasts: bool,
    /// 1 = incidents and unlocks use the Windows notification even in the newer looks (which draw their own flyout).
    pub native_toasts: bool,
    /// UI sounds (Settings > Appearance); off by default.
    pub ui_sounds: bool,
    /// Bag Guard: hibernate when the lid is shut on battery and the PC keeps draining fast.
    pub bag_guard: bool,
    /// Alerts (tray notifications). 0 disables a rule.
    pub alerts: bool,
    pub alert_cpu_pct: f32,
    pub alert_ram_pct: f32,
    /// Seconds a CPU/RAM level must last before alerting.
    pub alert_secs: u32,
    /// Alert when the system drive has less than this % free.
    pub alert_disk_free_pct: f32,
    /// Alert when the battery is at or below this % and not charging.
    pub alert_battery_pct: u32,
    /// Alert at 90% and 100% of the monthly data cap.
    pub alert_cap: bool,
    /// Day of month the billing cycle resets (1..28).
    pub cap_reset_day: u32,
    pub first_run: bool,
    /// Main window placement (normal rectangle, maximized), remembered on close.
    pub window: Option<crate::nav::Placement>,
    /// Main window page last shown (`nav::Page::key`); empty = none yet.
    pub window_page: String,
    /// Monitor page: processes grouped by app (chrome.exe ×56 → one "Google Chrome" row).
    pub proc_groups: bool,
    /// Bluetooth module (built in): paired devices and their batteries on the Monitor page.
    pub mod_bluetooth: bool,
    /// AirPods and Beats add-on (`mod_bluetooth.exe`): may run when installed.
    pub mod_bt_extras: bool,
    /// Add-ons (built in) on the Monitor page's Add-ons tab, by `addons::Addon::idx`:
    /// USB, mic and camera, thermal zones, restart needed. `addon_<key> = 0|1`.
    pub addons: [bool; crate::sensors::deep::addons::ALL.len()],
    /// Bluetooth page layout: 0 list, 1 rack, 2 hero.
    pub bt_layout: u8,
    /// The user picked `bt_layout`; until then the look's own layout is used.
    pub bt_layout_set: bool,
    /// Monitor and popup tiles: false = ring gauges, true = lit part icons.
    pub tile_icons: bool,
    /// What the tray hover window shows, a bit per `HOVER_ITEMS`. `hover_items = cpu, memory, …`.
    pub hover_items: u8,
    /// Everything else picked for the hover window, in the order it was picked: ids made by
    /// `monitor::hover` ("bt|{id}", "drive|C", "card|cpu|cores"). No limit.
    pub hover_more: Vec<String>,
    /// Icon picks, indexes into `liticon::*_CHOICES` (0 = auto where offered).
    pub icon_mem: u8,
    pub icon_gpu: u8,
    pub icon_disk: u8,
    pub icon_eth: u8,
    pub icon_wifi: u8,
    /// Network icon kind: 0 auto (the connection in use), 1 Ethernet, 2 Wi-Fi.
    pub icon_net: u8,
}

impl Default for Settings {
    fn default() -> Self {
        let mut show = [false; Metric::ALL.len()];
        for m in Metric::ALL {
            show[m.idx()] = m.default_on();
        }
        Settings {
            show,
            visible: true,
            sparklines: true,
            labels: true,
            label_style: LabelStyle::Text,
            stacked: true,
            stacked_on: Vec::new(),
            auto_stack: false,
            auto_update: true,
            max_width_pct: 0,
            unit: SpeedUnit::AutoBytes,
            adapter: String::new(),
            interval_ms: 1000,
            mode: Mode::Dock,
            float_x: 100,
            float_y: 100,
            dock_offset: 0,
            offsets: Vec::new(),
            displays: "primary".into(),
            hide_fullscreen: true,
            click_through: false,
            text_scale: 100,
            theme: Theme::Dark,
            look: None,
            // A new install starts on Default already; a settings file without `look_rev` is from before 2.37.
            look_rev: 1,
            bg_opacity: 0,
            warn_pct: 75.0,
            crit_pct: 90.0,
            data_cap_gb: 0.0,
            order: Metric::ALL.to_vec(),
            font: String::new(),
            colors: Vec::new(),
            windows_accent: false,
            achievements: true,
            insights: true,
            insight_toasts: true,
            native_toasts: false,
            ui_sounds: false,
            bag_guard: false,
            alerts: true,
            alert_cpu_pct: 95.0,
            alert_ram_pct: 90.0,
            alert_secs: 60,
            alert_disk_free_pct: 10.0,
            alert_battery_pct: 15,
            alert_cap: true,
            cap_reset_day: 1,
            first_run: true,
            window: None,
            window_page: String::new(),
            proc_groups: true,
            mod_bluetooth: true,
            mod_bt_extras: true,
            addons: [true; crate::sensors::deep::addons::ALL.len()],
            bt_layout: 1,
            bt_layout_set: false,
            tile_icons: false,
            hover_items: HOVER_ALL,
            hover_more: Vec::new(),
            icon_mem: 0,
            icon_gpu: 0,
            icon_disk: 0,
            icon_eth: 0,
            icon_wifi: 0,
            icon_net: 0,
        }
    }
}

/// What the tray hover window can show, picked with the "show in hover" buttons on the
/// Monitor page. Bit `i` of `Settings::hover_items` is `HOVER_ITEMS[i]`.
pub const HOVER_ITEMS: [&str; 8] = ["cpu", "memory", "gpu", "disk", "network", "usage", "top", "battery"];
pub const HOVER_CPU: u8 = 0;
pub const HOVER_MEM: u8 = 1;
pub const HOVER_GPU: u8 = 2;
pub const HOVER_DISK: u8 = 3;
pub const HOVER_NET: u8 = 4;
pub const HOVER_USAGE: u8 = 5;
pub const HOVER_TOP: u8 = 6;
pub const HOVER_BAT: u8 = 7;
/// Everything, as before the buttons existed.
pub const HOVER_ALL: u8 = 0xFF;

impl Settings {
    /// The hover window shows this item.
    pub fn hover(&self, item: u8) -> bool {
        self.hover_items & (1 << item) != 0
    }

    /// Put `id` in the hover window (at the end) or take it out. Returns whether it is in now.
    pub fn hover_flip(&mut self, id: &str) -> bool {
        match self.hover_more.iter().position(|x| x == id) {
            Some(i) => {
                self.hover_more.remove(i);
                false
            }
            None => {
                self.hover_more.push(id.to_string());
                true
            }
        }
    }
}

fn hover_parse(v: &str) -> u8 {
    v.split(',').filter_map(|w| HOVER_ITEMS.iter().position(|k| k.eq_ignore_ascii_case(w.trim()))).fold(0, |m, i| m | 1 << i)
}

/// Ids hold device names: anything that could split the list or the line is %XX.
fn id_encode(id: &str) -> String {
    let mut o = String::with_capacity(id.len());
    for b in id.bytes() {
        match b {
            b'%' | b',' | b'=' | b';' | b'#' | b'"' | 0..=0x1F | 0x7F..=0xFF => o.push_str(&format!("%{b:02X}")),
            _ => o.push(b as char),
        }
    }
    o
}

fn id_decode(t: &str) -> String {
    let b = t.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = if b[i] == b'%' { b.get(i + 1..i + 3) } else { None };
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(v) => {
                o.push(v);
                i += 3;
            }
            None => {
                o.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}

fn more_parse(v: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in v.split(',').map(|t| id_decode(t.trim())).filter(|t| !t.is_empty()) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn hover_text(m: u8) -> String {
    let on: Vec<&str> = HOVER_ITEMS.iter().enumerate().filter(|(i, _)| m & (1 << i) != 0).map(|(_, k)| *k).collect();
    if on.is_empty() {
        "none".into()
    } else {
        on.join(", ")
    }
}

/// Index of the choice whose key is `v` (case-insensitive).
fn choice(t: &[(&str, &str)], v: &str) -> Option<u8> {
    t.iter().position(|(k, _)| k.eq_ignore_ascii_case(v)).map(|i| i as u8)
}

/// UTF-8 (with or without BOM), UTF-16 LE (Notepad "Unicode"), or ANSI.
fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let w: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&w);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn b(v: bool) -> &'static str {
    if v {
        "1"
    } else {
        "0"
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        crate::util::data_dir().join("settings.ini")
    }

    pub fn shown(&self, m: Metric) -> bool {
        self.show[m.idx()]
    }

    /// Stacked rows on this display? Per-display choice, else the default.
    pub fn stacked_for(&self, display: &str) -> bool {
        self.stacked_on.iter().find(|(k, _)| k.eq_ignore_ascii_case(display)).map_or(self.stacked, |e| e.1)
    }

    pub fn set_stacked(&mut self, display: &str, on: bool) {
        match self.stacked_on.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(display)) {
            Some(e) => e.1 = on,
            None => self.stacked_on.push((display.to_string(), on)),
        }
    }

    pub fn offset(&self, display: &str, primary: bool) -> i32 {
        if primary {
            return self.dock_offset;
        }
        self.offsets.iter().find(|(k, _)| k.eq_ignore_ascii_case(display)).map_or(0, |(_, v)| *v)
    }

    pub fn set_offset(&mut self, display: &str, primary: bool, v: i32) {
        if primary {
            self.dock_offset = v;
        } else if let Some(e) = self.offsets.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(display)) {
            e.1 = v;
        } else {
            self.offsets.push((display.to_string(), v));
        }
    }

    /// Should the taskbar on `display` get a widget?
    pub fn wants_display(&self, display: &str, primary: bool) -> bool {
        match self.displays.to_ascii_lowercase().as_str() {
            "all" => true,
            "primary" => primary,
            list => list.split(',').any(|d| d.trim().eq_ignore_ascii_case(display)),
        }
    }

    pub fn load() -> Self {
        let mut s = Settings::default();
        let path = Self::path();
        match std::fs::read(&path) {
            Ok(bytes) => {
                s.first_run = false;
                s.look_rev = 0;
                s.apply(&decode(&bytes));
                if s.default_look_once() {
                    s.save();
                }
            }
            Err(_) if !path.exists() => s.import_legacy(),
            Err(_) => s.first_run = false,
        }
        crate::shots::apply(&mut s);
        s
    }

    /// 2.37 made the clean early look ("Default") the default: everyone starts on it once after the
    /// update, then their own pick sticks (`look_rev`). True when the look was switched.
    pub fn default_look_once(&mut self) -> bool {
        if self.look_rev >= 1 {
            return false;
        }
        self.look_rev = 1;
        if self.look.is_some() {
            self.look = Some(crate::look::Look::DEFAULT);
        }
        true
    }

    /// Reload from disk on top of `self`; None if unreadable (e.g. mid-save).
    pub fn reload(&self) -> Option<Settings> {
        let bytes = std::fs::read(Self::path()).ok()?;
        let mut s = Settings {
            first_run: false,
            offsets: Vec::new(),
            stacked_on: Vec::new(),
            colors: Vec::new(),
            ..self.clone()
        };
        s.apply(&decode(&bytes));
        crate::shots::apply(&mut s);
        Some(s)
    }

    /// Settings from a settings file's text (tests).
    #[cfg(test)]
    pub fn from_text(txt: &str) -> Settings {
        let mut s = Settings::default();
        s.apply(txt);
        s
    }

    fn apply(&mut self, txt: &str) {
        for line in txt.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            if let Some(mk) = k.strip_prefix("color.") {
                let hex = v.trim_start_matches('#');
                if let (Some(m), Ok(rgb)) = (Metric::from_key(mk), u32::from_str_radix(hex, 16)) {
                    self.colors.retain(|(x, _)| *x != m);
                    self.colors.push((m, rgb & 0xFF_FFFF));
                }
                continue;
            }
            if let Some(d) = k.strip_prefix("stacked.") {
                if let Some(on) = parse_bool(v) {
                    self.set_stacked(d, on);
                }
                continue;
            }
            if let Some(d) = k.strip_prefix("dock_offset.") {
                if let Ok(v) = v.parse::<i32>() {
                    self.set_offset(d, false, v.max(0));
                }
                continue;
            }
            if let Some(m) = k.strip_prefix("show.") {
                if let (Some(m), Some(on)) = (Metric::ALL.iter().find(|x| x.key() == m), parse_bool(v)) {
                    self.show[m.idx()] = on;
                }
                continue;
            }
            match k {
                "visible" => self.visible = parse_bool(v).unwrap_or(self.visible),
                "sparklines" => self.sparklines = parse_bool(v).unwrap_or(self.sparklines),
                "labels" => self.labels = parse_bool(v).unwrap_or(self.labels),
                "label_style" => {
                    self.label_style = match v.to_ascii_lowercase().as_str() {
                        "meters" => LabelStyle::Meters,
                        "both" => LabelStyle::Both,
                        _ => LabelStyle::Text,
                    }
                }
                "stacked" => self.stacked = parse_bool(v).unwrap_or(self.stacked),
                "auto_stack" => self.auto_stack = parse_bool(v).unwrap_or(self.auto_stack),
                "auto_update" => self.auto_update = parse_bool(v).unwrap_or(self.auto_update),
                "order" => {
                    let mut o: Vec<Metric> = v.split(',').filter_map(Metric::from_key).collect();
                    o.dedup();
                    // Metrics missing from the list (e.g. new ones) go at the end.
                    for m in Metric::ALL {
                        if !o.contains(&m) {
                            o.push(m);
                        }
                    }
                    self.order = o;
                }
                "font" => self.font = v.to_string(),
                "windows_accent" => self.windows_accent = parse_bool(v).unwrap_or(self.windows_accent),
                "alerts" => self.alerts = parse_bool(v).unwrap_or(self.alerts),
                "achievements" => self.achievements = parse_bool(v).unwrap_or(self.achievements),
                "insights" => self.insights = parse_bool(v).unwrap_or(self.insights),
                "insight_toasts" => self.insight_toasts = parse_bool(v).unwrap_or(self.insight_toasts),
                "native_toasts" => self.native_toasts = parse_bool(v).unwrap_or(self.native_toasts),
                "ui_sounds" => self.ui_sounds = parse_bool(v).unwrap_or(self.ui_sounds),
                "bag_guard" => self.bag_guard = parse_bool(v).unwrap_or(self.bag_guard),
                "alert_cpu_pct" => self.alert_cpu_pct = v.parse().unwrap_or(self.alert_cpu_pct),
                "alert_ram_pct" => self.alert_ram_pct = v.parse().unwrap_or(self.alert_ram_pct),
                "alert_secs" => self.alert_secs = v.parse().map(|x: u32| x.clamp(5, 3600)).unwrap_or(self.alert_secs),
                "alert_disk_free_pct" => self.alert_disk_free_pct = v.parse().unwrap_or(self.alert_disk_free_pct),
                "alert_battery_pct" => self.alert_battery_pct = v.parse().unwrap_or(self.alert_battery_pct),
                "alert_cap" => self.alert_cap = parse_bool(v).unwrap_or(self.alert_cap),
                "window" => self.window = crate::nav::Placement::parse(v).or(self.window),
                "window_page" => self.window_page = v.to_string(),
                "proc_groups" => self.proc_groups = parse_bool(v).unwrap_or(self.proc_groups),
                "mod_bluetooth" => self.mod_bluetooth = parse_bool(v).unwrap_or(self.mod_bluetooth),
                "mod_bt_extras" => self.mod_bt_extras = parse_bool(v).unwrap_or(self.mod_bt_extras),
                k if k.starts_with("addon_") => {
                    if let Some(a) = crate::sensors::deep::addons::ALL.iter().find(|a| k == format!("addon_{}", a.key())) {
                        self.addons[a.idx()] = parse_bool(v).unwrap_or(self.addons[a.idx()]);
                    }
                }
                "bt_layout" => {
                    if let Ok(x) = v.parse::<u8>() {
                        self.bt_layout = x.min(2);
                        self.bt_layout_set = true;
                    }
                }
                "tile_style" => self.tile_icons = v.eq_ignore_ascii_case("icons"),
                "hover_items" => self.hover_items = hover_parse(v),
                "hover_more" => self.hover_more = more_parse(v),
                "icon_memory" => self.icon_mem = choice(&crate::liticon::MEM_CHOICES, v).unwrap_or(self.icon_mem),
                "icon_gpu" => self.icon_gpu = choice(&crate::liticon::GPU_CHOICES, v).unwrap_or(self.icon_gpu),
                "icon_disk" => self.icon_disk = choice(&crate::liticon::DISK_CHOICES, v).unwrap_or(self.icon_disk),
                "icon_ethernet" => self.icon_eth = choice(&crate::liticon::ETH_CHOICES, v).unwrap_or(self.icon_eth),
                "icon_wifi" => self.icon_wifi = choice(&crate::liticon::WIFI_CHOICES, v).unwrap_or(self.icon_wifi),
                "icon_network" => self.icon_net = choice(&crate::liticon::NET_CHOICES, v).unwrap_or(self.icon_net),
                "max_width_pct" => {
                    self.max_width_pct = v.parse().map(|x: u32| x.min(90)).unwrap_or(self.max_width_pct)
                }
                "speed_unit" => self.unit = SpeedUnit::from_key(v).unwrap_or(self.unit),
                "adapter" => self.adapter = v.to_string(),
                "interval_ms" => {
                    self.interval_ms = v.parse().map(|x: u32| x.clamp(250, 10_000)).unwrap_or(self.interval_ms)
                }
                "mode" => {
                    self.mode = if v.eq_ignore_ascii_case("float") { Mode::Float } else { Mode::Dock }
                }
                "float_x" => self.float_x = v.parse().unwrap_or(self.float_x),
                "float_y" => self.float_y = v.parse().unwrap_or(self.float_y),
                "dock_offset" => self.dock_offset = v.parse().map(|x: i32| x.max(0)).unwrap_or(self.dock_offset),
                "displays" => self.displays = if v.is_empty() { "primary".into() } else { v.to_string() },
                "hide_fullscreen" => self.hide_fullscreen = parse_bool(v).unwrap_or(self.hide_fullscreen),
                "click_through" => self.click_through = parse_bool(v).unwrap_or(self.click_through),
                "text_scale" => {
                    self.text_scale = v.parse().map(|x: u32| x.clamp(70, 200)).unwrap_or(self.text_scale)
                }
                "look" => self.look = crate::look::Look::parse(v),
                "look_rev" => self.look_rev = v.parse().unwrap_or(self.look_rev),
                "theme" => {
                    self.theme = match v.to_ascii_lowercase().as_str() {
                        "dark" => Theme::Dark,
                        "light" => Theme::Light,
                        _ => Theme::Auto,
                    }
                }
                "bg_opacity" => self.bg_opacity = v.parse().unwrap_or(self.bg_opacity),
                "warn_pct" => self.warn_pct = v.parse().unwrap_or(self.warn_pct),
                "crit_pct" => self.crit_pct = v.parse().unwrap_or(self.crit_pct),
                "data_cap_gb" => self.data_cap_gb = v.parse::<f64>().map(|x| x.max(0.0)).unwrap_or(self.data_cap_gb),
                "cap_reset_day" => {
                    self.cap_reset_day = v.parse().map(|x: u32| x.clamp(1, 28)).unwrap_or(self.cap_reset_day)
                }
                _ => {}
            }
        }
    }

    /// Carry over choices from the old .NET version (settings.json) on first run.
    fn import_legacy(&mut self) {
        let Some(dir) = crate::util::legacy_dir() else { return };
        let Ok(txt) = std::fs::read_to_string(dir.join("settings.json")) else { return };
        let get = |key: &str| -> Option<String> {
            let i = txt.find(&format!("\"{}\"", key))?;
            let rest = &txt[i + key.len() + 2..];
            let rest = rest[rest.find(':')? + 1..].trim_start();
            let end = rest.find([',', '}', '\n']).unwrap_or(rest.len());
            Some(rest[..end].trim().trim_matches('"').to_string())
        };
        let flag = |k: &str| get(k).and_then(|v| parse_bool(&v));
        let mut set = |m: Metric, k: &str| {
            if let Some(v) = flag(k) {
                self.show[m.idx()] = v;
            }
        };
        set(Metric::Cpu, "ShowCpu");
        set(Metric::Gpu, "ShowGpu");
        set(Metric::Ram, "ShowRam");
        set(Metric::TopProc, "ShowTopProcess");
        if let Some(v) = flag("ShowDisk") {
            self.show[Metric::DiskRead.idx()] = v;
            self.show[Metric::DiskWrite.idx()] = v;
        }
        if let Some(v) = flag("ShowNetwork") {
            self.show[Metric::Up.idx()] = v;
            self.show[Metric::Down.idx()] = v;
        }
        if let Some(v) = flag("ShowUsage") {
            self.show[Metric::TodayUp.idx()] = v;
            self.show[Metric::TodayDown.idx()] = v;
        }
        if let Some(v) = flag("ShowSparklines") {
            self.sparklines = v;
        }
        // .NET enum serialised as number: Mbps=0, MBs=1, Kbps=2, KBs=3
        if let Some(v) = get("NetworkSpeedUnit") {
            self.unit = match v.as_str() {
                "0" | "Mbps" => SpeedUnit::Mbps,
                "1" | "MBs" => SpeedUnit::MBs,
                "2" | "Kbps" => SpeedUnit::Kbps,
                _ => SpeedUnit::AutoBytes,
            };
        }
    }

    pub fn save(&self) {
        // CI screenshot runs force a look and mode and must leave the settings file alone.
        if crate::shots::on() {
            return;
        }
        let _ = crate::util::write_atomic(&Self::path(), self.to_text().as_bytes());
    }

    /// The settings file's text (what `save` writes and `apply` reads back).
    pub(crate) fn to_text(&self) -> String {
        let mut o = String::with_capacity(1024);
        o.push_str("# Resource Monitor settings. Edit freely; changes apply within a few seconds.\n");
        o.push_str("# Booleans: 1/0. Delete this file to reset everything.\n\n");
        o.push_str("# Metrics shown on the taskbar widget\n");
        for m in Metric::ALL {
            o.push_str(&format!("show.{} = {}\n", m.key(), b(self.shown(m))));
        }
        let theme = match self.theme {
            Theme::Auto => "auto",
            Theme::Dark => "dark",
            Theme::Light => "light",
        };
        let label_style = match self.label_style {
            LabelStyle::Text => "text",
            LabelStyle::Meters => "meters",
            LabelStyle::Both => "both",
        };
        let mode = match self.mode {
            Mode::Dock => "dock",
            Mode::Float => "float",
        };
        o.push_str(&format!(
            "\nvisible = {}\nsparklines = {}\nlabels = {}\n# what precedes each value: text | meters | both\nlabel_style = {}\n# 1 = metrics stacked in rows, 0 = one line, each metric its own column.\n\
             # Default for every display; per display: stacked.DISPLAY2 = 0\nstacked = {}\n\
             # 1 = a one-line widget may switch to stacked rows when it doesn't fit\nauto_stack = {}\n\
             # 1 = check GitHub for a new version once at startup and install it\nauto_update = {}\n\
             # widest the widget may get, % of taskbar width; 0 = auto (never cover app icons)\nmax_width_pct = {}\n\
             # auto | autobits | KB/s | MB/s | Kbps | Mbps\nspeed_unit = {}\n\
             # empty = all connected physical adapters; otherwise the adapter name (e.g. Wi-Fi)\nadapter = {}\n\
             interval_ms = {}\n\n\
             # dock = next to the tray, float = anywhere (drag it)\nmode = {}\nfloat_x = {}\nfloat_y = {}\ndock_offset = {}\n\
             # Taskbars that get a widget: primary | all | DISPLAY1,DISPLAY2,...\ndisplays = {}\n\
             hide_fullscreen = {}\nclick_through = {}\n\n\
             # percent, 70..200\ntext_scale = {}\n# auto | dark | light\ntheme = {}\n# 0 (invisible) .. 255 (solid)\nbg_opacity = {}\n\
             # value colours: amber at warn_pct, red at crit_pct\nwarn_pct = {}\ncrit_pct = {}\n\n\
             # Monthly data cap in GB (0 = off) and the day the billing cycle resets\ndata_cap_gb = {}\ncap_reset_day = {}\n",
            b(self.visible),
            b(self.sparklines),
            b(self.labels),
            label_style,
            b(self.stacked),
            b(self.auto_stack),
            b(self.auto_update),
            self.max_width_pct,
            self.unit.key(),
            self.adapter,
            self.interval_ms,
            mode,
            self.float_x,
            self.float_y,
            self.dock_offset,
            self.displays,
            b(self.hide_fullscreen),
            b(self.click_through),
            self.text_scale,
            theme,
            self.bg_opacity,
            self.warn_pct,
            self.crit_pct,
            self.data_cap_gb,
            self.cap_reset_day,
        ));
        let order: Vec<&str> = self.order.iter().map(|m| m.key()).collect();
        o.push_str(&format!(
            "\n# Widget order (comma list of metric names)\norder = {}\n\
             # Widget font; empty = Segoe UI Variable\nfont = {}\n\
             # 1 = colour every metric with the Windows accent colour\nwindows_accent = {}\n\
             # Per-metric colours: color.cpu = #4FC3F7\n",
            order.join(","),
            self.font,
            b(self.windows_accent)
        ));
        for (m, rgb) in &self.colors {
            o.push_str(&format!("color.{} = #{:06X}\n", m.key(), rgb));
        }
        o.push_str(&format!(
            "\n# Alerts (tray notifications). 0 turns a rule off.\nalerts = {}\nalert_cpu_pct = {}\nalert_ram_pct = {}\n\
             # seconds a CPU/RAM level must last\nalert_secs = {}\nalert_disk_free_pct = {}\nalert_battery_pct = {}\nalert_cap = {}\n\n\
             # 1 = keep the achievements (counts real use only)\nachievements = {}\n\n\
             # Insights: incident cards, sleep verdict, held back, before/after, ghost memory\n\
             insights = {}\ninsight_toasts = {}\n# 1 = use the Windows notification for incidents and unlocks even in the newer looks\nnative_toasts = {}\n# 1 = short UI sounds (Settings > Appearance)\nui_sounds = {}\n# 1 = hibernate a lid-shut laptop that keeps draining on battery\nbag_guard = {}\n\n",
            b(self.alerts),
            self.alert_cpu_pct,
            self.alert_ram_pct,
            self.alert_secs,
            self.alert_disk_free_pct,
            self.alert_battery_pct,
            b(self.alert_cap),
            b(self.achievements),
            b(self.insights),
            b(self.insight_toasts),
            b(self.native_toasts),
            b(self.ui_sounds),
            b(self.bag_guard)
        ));
        for (k, v) in &self.stacked_on {
            o.push_str(&format!("stacked.{} = {}\n", k, b(*v)));
        }
        for (k, v) in &self.offsets {
            o.push_str(&format!("dock_offset.{} = {}\n", k, v));
        }
        o.push_str(&format!("\n# Monitor page: 1 = processes grouped by app\nproc_groups = {}\n", b(self.proc_groups)));
        if let Some(l) = self.look {
            o.push_str(&format!("\n# Look of every window: default | lime | tactile | bento | lime_up | tactile_up | bento_up | hud | flash\nlook = {}\n", l.key()));
        }
        o.push_str(&format!("look_rev = {}\n", self.look_rev));
        o.push_str(&format!(
            "\n# Modules (Settings > Modules): 1 = Bluetooth devices on the Monitor page;\n# 1 = the AirPods and Beats add-on may run once installed\nmod_bluetooth = {}\nmod_bt_extras = {}\n",
            b(self.mod_bluetooth),
            b(self.mod_bt_extras)
        ));
        o.push_str("# Add-ons on the Monitor page's Add-ons tab: 1 = on\n");
        for a in crate::sensors::deep::addons::ALL {
            o.push_str(&format!("addon_{} = {}\n", a.key(), b(self.addons[a.idx()])));
        }
        // Written only once picked; otherwise each look opens its own layout.
        if self.bt_layout_set {
            o.push_str(&format!("# Bluetooth page layout: 0 list, 1 rack, 2 hero\nbt_layout = {}\n", self.bt_layout));
        }
        {
            use crate::liticon::*;
            fn k<'a>(t: &[(&'a str, &'a str)], i: u8) -> &'a str {
                t[(i as usize).min(t.len() - 1)].0
            }
            o.push_str(&format!(
                "\n# Tiles: gauges | icons; icon picks (auto = detected)\ntile_style = {}\nicon_memory = {}\nicon_gpu = {}\nicon_disk = {}\nicon_network = {}\nicon_ethernet = {}\nicon_wifi = {}\n",
                if self.tile_icons { "icons" } else { "gauges" },
                k(&MEM_CHOICES, self.icon_mem),
                k(&GPU_CHOICES, self.icon_gpu),
                k(&DISK_CHOICES, self.icon_disk),
                k(&NET_CHOICES, self.icon_net),
                k(&ETH_CHOICES, self.icon_eth),
                k(&WIFI_CHOICES, self.icon_wifi),
            ));
        }
        o.push_str(&format!(
            "\n# Tray hover window: cpu, memory, gpu, disk, network, usage, top, battery (or none)\nhover_items = {}\n",
            hover_text(self.hover_items)
        ));
        if !self.hover_more.is_empty() {
            let v: Vec<String> = self.hover_more.iter().map(|id| id_encode(id)).collect();
            o.push_str(&format!("# Anything else picked on the Monitor pages, in order\nhover_more = {}\n", v.join(", ")));
        }
        if self.window.is_some() || !self.window_page.is_empty() {
            o.push_str("\n# Main window: x,y,width,height,maximized (screen pixels) and the last page\n");
            if let Some(w) = &self.window {
                o.push_str(&format!("window = {}\n", w.format()));
            }
            if !self.window_page.is_empty() {
                o.push_str(&format!("window_page = {}\n", self.window_page));
            }
        }
        o
    }

    /// The Bluetooth layout to show: the user's pick, else the look's own
    /// (Lime list, Tactile rack, Bento hero).
    /// The add-ons that are on.
    pub fn addons_on(&self) -> crate::sensors::deep::addons::On {
        crate::sensors::deep::addons::On(self.addons)
    }

    pub fn bt_layout_now(&self) -> u8 {
        if self.bt_layout_set {
            self.bt_layout.min(2)
        } else {
            self.look.unwrap_or(crate::look::Look::DEFAULT).bt_layout()
        }
    }

    pub fn mtime() -> Option<SystemTime> {
        std::fs::metadata(Self::path()).and_then(|m| m.modified()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_parse() {
        let mut s = Settings::default();
        s.apply("show.cpu = 0\nspeed_unit = Mbps\nmode = float\ntext_scale = 999\n# x\nbogus\n");
        assert!(!s.shown(Metric::Cpu));
        assert_eq!(s.unit, SpeedUnit::Mbps);
        assert_eq!(s.mode, Mode::Float);
        assert_eq!(s.text_scale, 200);
        s.apply("displays = DISPLAY1, DISPLAY3\ndock_offset.DISPLAY3 = 40\n");
        assert!(s.wants_display("DISPLAY3", false));
        assert!(!s.wants_display("DISPLAY2", false));
        assert_eq!(s.offset("display3", false), 40);
        assert_eq!(s.offset("DISPLAY2", false), 0);
    }

    #[test]
    fn window_keys_are_tolerant() {
        let mut s = Settings::default();
        assert!(s.window.is_none() && s.window_page.is_empty());
        s.apply("window = 10,20,1200,800,1\nwindow_page = alerts\n");
        assert_eq!(s.window.map(|w| (w.x, w.y, w.w, w.h, w.max)), Some((10, 20, 1200, 800, true)));
        assert_eq!(s.window_page, "alerts");
        assert!(s.proc_groups, "grouped by default");
        s.apply("proc_groups = 0\n");
        assert!(!s.proc_groups);
        assert!(s.mod_bluetooth, "Bluetooth module on by default");
        s.apply("mod_bluetooth = 0\nbt_layout = 9\n");
        assert!(!s.mod_bluetooth);
        assert!(s.addons_on().any(), "add-ons on by default");
        s.apply("addon_usb = 0\naddon_reboot = 0\naddon_nonsense = 1\n");
        let on = s.addons_on();
        use crate::sensors::deep::addons::Addon;
        assert!(!on.has(Addon::Usb) && !on.has(Addon::Reboot) && on.has(Addon::Privacy) && on.has(Addon::Thermal));
        assert_eq!(s.bt_layout, 2, "clamped");
        assert!(s.bt_layout_set, "picked once it is in the file");
        // Garbage keeps the last good value.
        s.apply("window = nonsense\n");
        assert!(s.window.is_some());
    }

    #[test]
    fn module_switches_save_and_parse() {
        let mut s = Settings::default();
        assert!(s.mod_bluetooth && s.mod_bt_extras, "both modules on by default");
        s.apply("mod_bt_extras = 0\n");
        assert!(!s.mod_bt_extras && s.mod_bluetooth);
        s.apply("mod_bt_extras = nonsense\n");
        assert!(!s.mod_bt_extras, "garbage keeps the last good value");
        // What save writes comes back the same.
        let txt = s.to_text();
        assert!(txt.contains("mod_bt_extras = 0"), "{txt}");
        let mut back = Settings::default();
        back.apply(&txt);
        assert!(!back.mod_bt_extras && back.mod_bluetooth);
        s.mod_bt_extras = true;
        s.mod_bluetooth = false;
        let mut back = Settings::default();
        back.apply(&s.to_text());
        assert!(back.mod_bt_extras && !back.mod_bluetooth);
    }

    #[test]
    fn tile_icon_keys() {
        let mut s = Settings::default();
        assert!(!s.tile_icons, "gauges until picked");
        assert_eq!((s.icon_mem, s.icon_gpu, s.icon_disk, s.icon_eth, s.icon_wifi), (0, 0, 0, 0, 0));
        s.apply("tile_style = Icons\nicon_memory = camm\nicon_gpu = chip\nicon_disk = HDD\nicon_ethernet = cable\nicon_wifi = fan\nicon_network = wifi\n");
        assert!(s.tile_icons);
        assert_eq!(s.icon_net, 2);
        assert_eq!((s.icon_mem, s.icon_gpu, s.icon_disk, s.icon_eth, s.icon_wifi), (3, 3, 3, 2, 2));
        s.apply("icon_memory = floppy\n");
        assert_eq!(s.icon_mem, 3, "unknown word keeps the pick");
    }

    #[test]
    fn hover_items_round_trip() {
        let mut s = Settings::default();
        assert!((0..8).all(|i| s.hover(i)), "everything until picked");
        s.apply("hover_items = CPU, network ,top\n");
        assert!(s.hover(HOVER_CPU) && s.hover(HOVER_NET) && s.hover(HOVER_TOP));
        assert!(!s.hover(HOVER_GPU) && !s.hover(HOVER_BAT));
        let mut back = Settings::default();
        back.apply(&s.to_text());
        assert_eq!(back.hover_items, s.hover_items);
        s.apply("hover_items = none\n");
        back.apply(&s.to_text());
        assert_eq!(back.hover_items, 0);
    }

    /// Any number of picked items, with whatever is in a device's name, comes back the same
    /// and in the same order after a restart.
    #[test]
    fn hover_more_round_trip() {
        let mut s = Settings::default();
        assert!(s.hover_more.is_empty());
        let names = ["bt|{0a1b-22}", "drive|C", "screen|LG 27\" = \"Ultra\", #1; 50%", "screen|\u{30C6}\u{30EC}\u{30D3}", "net|{GUID}", "fact|cpu|power|DPC", "usb|A, B"];
        for n in names {
            assert!(s.hover_flip(n));
        }
        for i in 0..500 {
            assert!(s.hover_flip(&format!("card|drive-{i}|health")));
        }
        let mut back = Settings::default();
        back.apply(&s.to_text());
        assert_eq!(back.hover_more, s.hover_more);
        assert_eq!(&back.hover_more[..names.len()], &names[..]);
        // Taking one out keeps the others in place; a second write has no trace of it.
        assert!(!s.hover_flip("drive|C"));
        let mut back = Settings::default();
        back.apply(&s.to_text());
        assert_eq!(back.hover_more.len(), names.len() + 499);
        assert!(!back.hover_more.iter().any(|x| x == "drive|C"));
        // A line edited by hand: blanks and repeats are dropped.
        back.apply("hover_more = drive|C, , drive|C,net|x\n");
        assert_eq!(back.hover_more, ["drive|C", "net|x"]);
    }
}

/// Notify `hwnd` with `msg` whenever a file in the data folder is written.
/// Kernel change notification on a sleeping thread — no polling.
pub fn watch(hwnd: isize, msg: u32) {
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    let dir = crate::util::wide(&crate::util::data_dir().display().to_string());
    let _ = std::thread::Builder::new().name("settings-watch".into()).stack_size(64 * 1024).spawn(move || unsafe {
        let h = FindFirstChangeNotificationW(dir.as_ptr(), 0, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME);
        if h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return;
        }
        loop {
            if WaitForSingleObject(h, INFINITE) != 0 {
                return;
            }
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd as _, msg, 0, 0);
            if FindNextChangeNotification(h) == 0 {
                return;
            }
        }
    });
}
