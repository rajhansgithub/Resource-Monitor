//! Bluetooth page (the Bluetooth module): every paired device with its battery, in one of
//! three layouts the user switches between on the page.
//!
//! - List: one row per device, a segmented level bar and the percent. Fits the most.
//! - Rack: a card per device, the device drawn as its own shape and filled with its
//!   charge (Liquid); earbuds that report each bud show left, case and right.
//! - Hero: the device in use large on top with rings, the rest as small tiles.
//!
//! The levels are what Windows itself shows in Settings (`sensors::deep::bluetooth`), read
//! every 10 s while this page is open and every 30 s on the overview. A child module of
//! `monitor`, so it draws with the same `Draw` helpers and palette. Icons are drawn as
//! strokes so they need no icon font and scale with the DPI.

use super::*;
use crate::liquid::{Dev, St};
use crate::sensors::deep::bluetooth::{BtDevice, Kind};

/// Layout segments on the page's top row (`Hit::BtLayout`).
pub(super) const BT_LAYOUTS: [&str; 3] = ["List", "Rack", "Hero"];
/// At or below this percent a connected device is called low.
const LOW_PCT: u8 = 20;
/// Rows on the overview card.
const CARD_ROWS: usize = 4;
/// Height of a device card (Rack) and of the small cards under the hero, unscaled.
pub(super) const TILE_H: i32 = 190;
/// Padding on every side of a device card, unscaled: icon, numbers and name all keep it.
const BOXPAD: i32 = 18;
/// Cards narrower than this (three a row in the hover window) are laid out tighter (DIP).
const NARROW_W: i32 = 150;

/// Laid-out pieces of the Bluetooth page: (index into the device list, rect).
#[derive(Clone, Default)]
pub(super) struct BtLayout {
    /// The single card of the List layout.
    pub list: Option<Rect>,
    pub tiles: Vec<(usize, Rect)>,
    /// Hero layout: the device in use.
    pub hero: Option<(usize, Rect)>,
    /// Nothing paired: the empty card.
    pub empty: Option<Rect>,
}

/// The level that decides a device's colour and order: the lower bud when both report.
pub(super) fn level(d: &BtDevice) -> Option<u8> {
    match (d.left, d.right) {
        (Some(l), Some(r)) => Some(l.min(r)),
        _ => d.battery.or(d.left).or(d.right),
    }
}

/// Reports left, right and case separately (the helper module fills these).
pub(super) fn per_bud(d: &BtDevice) -> bool {
    d.left.is_some() || d.right.is_some()
}

/// The levels shown are live: connected, heard nearby now, or per-bud levels the helper
/// hears from the open case. Last-read levels (`levels_at`) are not.
fn fresh(d: &BtDevice) -> bool {
    d.levels_at.is_none() && (d.connected || d.nearby || per_bud(d))
}

fn is_low(d: &BtDevice) -> bool {
    fresh(d) && level(d).is_some_and(|l| l <= LOW_PCT)
}

/// Charging flags older than this say nothing about now: the buds are full by then.
const CHARGE_KEEP: u64 = 3 * 3600;

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What is known about one part's charging (0 left, 1 case, 2 right).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Chg {
    No,
    /// It says so now.
    Live,
    /// It said so in its last message, then went quiet (buds in the closed case).
    Was,
}

fn chg(d: &BtDevice, part: usize) -> Chg {
    match (d.parts[part], d.levels_at) {
        (Some(true), None) if fresh(d) => Chg::Live,
        (Some(true), Some(t)) if now_unix().saturating_sub(t) < CHARGE_KEEP => Chg::Was,
        _ => Chg::No,
    }
}

/// A single battery charging now (mouse, keyboard, headphones).
fn chg_one(d: &BtDevice) -> bool {
    fresh(d) && d.charging == Some(true)
}

/// A bud charged in its last message: buds charge only in their case.
fn in_case(d: &BtDevice) -> bool {
    !d.connected && d.levels_at.is_some() && (d.parts[0] == Some(true) || d.parts[2] == Some(true))
}

/// What charges now, in words ("Buds and case charging"); None = nothing says so.
fn chg_words(d: &BtDevice) -> Option<String> {
    let on = |p: usize| chg(d, p) == Chg::Live;
    let buds = match (on(0), on(2)) {
        (true, true) => "Buds",
        (true, false) => "Left bud",
        (false, true) => "Right bud",
        _ => "",
    };
    match (buds, on(1)) {
        ("", true) => Some("Case charging".into()),
        ("", false) => chg_one(d).then(|| "Charging".into()),
        (b, true) => Some(format!("{b} and case charging")),
        (b, false) => Some(format!("{b} charging")),
    }
}

/// "20 min ago" -> "20m", "3 h ago" -> "3h": for a narrow cell.
fn ago_short(unix: u64) -> String {
    let t = ago(unix);
    let t = t.strip_suffix(" ago").unwrap_or("now");
    t.replace(" min", "m").replace(" h", "h").replace(" d", "d")
}

/// How old the levels on an earbud card are, longest wording first (empty = live).
fn age_words(d: &BtDevice) -> Vec<String> {
    let Some(t) = d.levels_at else { return Vec::new() };
    if in_case(d) {
        vec![format!("In case \u{00B7} {}", ago(t)), format!("In case {}", ago_short(t)), ago_short(t)]
    } else {
        vec![format!("Last read {}", ago(t)), ago(t), ago_short(t)]
    }
}

/// A part with charge of its own on a device that is low.
fn part_calm(d: &BtDevice, v: Option<u8>) -> bool {
    is_low(d) && v.is_some_and(|v| v > LOW_PCT)
}

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Earbuds => "EARBUDS",
        Kind::Headphones => "HEADPHONES",
        Kind::Headset => "HEADSET",
        Kind::Speaker => "SPEAKER",
        Kind::Mouse => "MOUSE",
        Kind::Keyboard => "KEYBOARD",
        Kind::Gamepad => "CONTROLLER",
        Kind::Pen => "PEN",
        Kind::Phone => "PHONE",
        Kind::Watch => "WATCH",
        Kind::Computer => "COMPUTER",
        Kind::Other => "DEVICE",
    }
}

/// "3 h", "2 d": how long ago, short.
fn ago(unix: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let s = now.saturating_sub(unix);
    if s < 90 {
        "just now".into()
    } else if s < 3600 {
        format!("{} min ago", s / 60)
    } else if s < 48 * 3600 {
        format!("{} h ago", s / 3600)
    } else {
        format!("{} d ago", s / 86400)
    }
}

/// Connection state in words.
fn state(d: &BtDevice) -> String {
    let s = state_only(d);
    // Earbuds report the case only while a bud is in it: say how old the case level is.
    match d.case_at {
        Some(t) if d.levels_at.is_none() && d.case.is_some() => format!("{s} \u{00B7} case {}", ago(t)),
        _ => s,
    }
}

fn state_only(d: &BtDevice) -> String {
    if d.nearby {
        return match chg_words(d) {
            Some(w) => format!("Nearby \u{00B7} {}", w.to_lowercase()),
            None => "Nearby \u{00B7} not paired".into(),
        };
    }
    if let (Some(t), false) = (d.levels_at, d.connected) {
        return if in_case(d) {
            if chg(d, 0) == Chg::Was || chg(d, 2) == Chg::Was {
                format!("In the case, was charging {}", ago(t))
            } else {
                format!("In the case {}", ago(t))
            }
        } else {
            format!("Last read {}", ago(t))
        };
    }
    if d.connected {
        if let Some(w) = chg_words(d) {
            w
        } else if d.hands_free_off {
            "Connected \u{00B7} Hands-Free off, no level".into()
        } else if d.hands_free_idle {
            "Connected \u{00B7} Hands-Free not linked, no level".into()
        } else if d.receiver {
            "Connected \u{00B7} via receiver".into()
        } else {
            "Connected".into()
        }
    } else if per_bud(d) {
        // Heard from the open case near this PC.
        chg_words(d).map_or("In the case, nearby".into(), |w| format!("In the case \u{00B7} {}", w.to_lowercase()))
    } else {
        match d.last_seen {
            Some(t) => format!("Seen {}", ago(t)),
            None => "Not connected".into(),
        }
    }
}

/// Why a device shows no level, in a few words; its state when it has one.
fn note(d: &BtDevice) -> String {
    if level(d).is_some() || !d.connected && !crate::sensors::deep::btmod::is_apple(d) {
        return state(d);
    }
    if crate::sensors::deep::btmod::is_apple(d) {
        return if !crate::sensors::deep::btmod::enabled() {
            "No level \u{00B7} AirPods add-on is off in Settings > Modules".into()
        } else if !crate::sensors::deep::btmod::available() {
            "No level \u{00B7} get AirPods L / R levels above".into()
        } else if d.connected {
            "Waiting for the AirPods signal".into()
        } else {
            "Open the case near this PC".into()
        };
    }
    if d.hands_free_off || d.hands_free_idle {
        "No level \u{00B7} press Fix battery above".into()
    } else if d.receiver {
        "Connected \u{00B7} receiver gives no level".into()
    } else {
        "Connected \u{00B7} sends Windows no level".into()
    }
}

/// The earbud fix running on its own thread, shared with the page.
pub(super) type FixState = std::sync::Arc<std::sync::Mutex<Fix>>;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Fix {
    #[default]
    Idle,
    /// Working on this device; `mic_on` = turning the mic back on.
    Working { name: String, mic_on: bool },
    Ended { name: String, mic_on: bool, r: Outcome, at: std::time::Instant },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Done,
    /// Admin prompt declined.
    Cancelled,
    /// Even elevated, Windows refused.
    Refused,
    NoEndpoint,
    Failed,
}

/// The verdict card's fix button.
pub(super) struct Action {
    pub dev: usize,
    /// true: turn the mic back on; false: battery on, mic off.
    pub mic_on: bool,
    pub label: &'static str,
}

fn is_audio(d: &BtDevice) -> bool {
    matches!(d.kind, Kind::Earbuds | Kind::Headphones | Kind::Headset)
}

fn pct_text(v: Option<u8>) -> String {
    v.map_or("--".into(), |v| v.to_string())
}

impl Monitor {
    /// Paired Bluetooth devices from the last sample (connected first).
    pub(super) fn bt(&self) -> &[BtDevice] {
        &self.det.deep.bt
    }

    /// The Bluetooth module is on and something is paired.
    pub(super) fn has_bt(&self) -> bool {
        self.bt_on && !self.bt().is_empty()
    }

    /// The device the Hero layout puts on top: connected earbuds or headphones first,
    /// then any connected device with a level.
    fn hero_dev(&self) -> Option<usize> {
        let b = self.bt();
        let audio = |d: &BtDevice| matches!(d.kind, Kind::Earbuds | Kind::Headphones | Kind::Headset);
        b.iter()
            .position(|d| d.connected && per_bud(d))
            .or_else(|| b.iter().position(|d| d.connected && audio(d) && d.battery.is_some()))
            .or_else(|| b.iter().position(|d| d.connected && level(d).is_some()))
            // No level anywhere: still put the device in use on top, with why it has none.
            .or_else(|| b.iter().position(|d| d.connected && audio(d)))
            .or_else(|| b.iter().position(|d| d.connected))
    }

    fn fix_state(&self) -> Fix {
        self.bt_fix.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// What the fix button does now: battery for a headset with Hands-Free off, else a mic
    /// on / off switch for the first Classic headset (connected ones first).
    pub(super) fn bt_action(&self) -> Option<Action> {
        if matches!(self.fix_state(), Fix::Working { .. }) {
            return Some(Action { dev: usize::MAX, mic_on: false, label: "Working\u{2026}" });
        }
        let b = self.bt();
        let classic = |d: &&BtDevice| is_audio(d) && d.classic && d.addr.is_some();
        if let Some(i) = b.iter().position(|d| classic(&d) && (d.hands_free_off || d.hands_free_idle) && level(d).is_none()) {
            return Some(Action { dev: i, mic_on: false, label: "Fix battery" });
        }
        let i = b.iter().position(|d| classic(&d) && d.connected).or_else(|| b.iter().position(|d| classic(&d)))?;
        Some(if b[i].mic_off { Action { dev: i, mic_on: true, label: "Mic: off" } } else { Action { dev: i, mic_on: false, label: "Mic: on" } })
    }

    /// The fix button was clicked: run the fix on a thread of its own (it can take ~20 s and
    /// may ask for admin rights once).
    pub fn bt_fix_click(&mut self) {
        let Some(a) = self.bt_action() else { return };
        let Some(d) = self.bt().get(a.dev) else { return };
        let (Some(addr), Some(cid)) = (d.addr, crate::sensors::deep::btaudio::parse_guid(&d.id)) else { return };
        let (name, mic_on) = (d.name.clone(), a.mic_on);
        if let Ok(mut g) = self.bt_fix.lock() {
            *g = Fix::Working { name: name.clone(), mic_on };
        }
        let st = self.bt_fix.clone();
        let _ = std::thread::Builder::new().name("bt-fix".into()).spawn(move || {
            use crate::sensors::deep::btaudio::{fix, run_fix_elevated, FixResult};
            let r = match fix(addr, cid, mic_on) {
                FixResult::NeedsAdmin if !crate::sensors::deep::reader::elevated() => match run_fix_elevated(addr, cid, mic_on) {
                    None => Outcome::Cancelled,
                    Some(FixResult::Done) => Outcome::Done,
                    Some(FixResult::NeedsAdmin) => Outcome::Refused,
                    Some(FixResult::NoEndpoint) => Outcome::NoEndpoint,
                    Some(FixResult::Failed) => Outcome::Failed,
                },
                FixResult::Done => Outcome::Done,
                FixResult::NeedsAdmin => Outcome::Refused,
                FixResult::NoEndpoint => Outcome::NoEndpoint,
                FixResult::Failed => Outcome::Failed,
            };
            crate::util::diag(&format!("bluetooth fix ({name}, mic_on {mic_on}): {r:?}"));
            if let Ok(mut g) = st.lock() {
                *g = Fix::Ended { name, mic_on, r, at: std::time::Instant::now() };
            }
        });
    }

    /// The module button's label, when it has something to offer.
    pub(super) fn bt_module_label(&self) -> Option<&'static str> {
        use crate::sensors::deep::btmod::{available, is_apple, Get};
        // Switched off on the Modules page: nothing to offer here.
        // Earbuds or headphones paired: the helper hears their case and nearby buds.
        if !self.bt().iter().any(|d| is_apple(d) || is_audio(d)) || available() || !crate::sensors::deep::btmod::enabled() {
            return None;
        }
        match self.bt_get.lock().map(|g| g.clone()).unwrap_or_default() {
            Get::Working => Some("Downloading\u{2026}"),
            Get::Done => None,
            Get::Idle | Get::Failed(..) => Some("Case + nearby levels"),
        }
    }

    pub fn bt_module_click(&mut self) {
        if self.bt_module_label().is_some() {
            crate::sensors::deep::btmod::download_async(&self.bt_get);
        }
    }

    /// The fix's progress or outcome as the verdict, while it is news.
    fn fix_verdict(&self) -> Option<(crate::insights::Tone, String, String)> {
        use crate::insights::Tone;
        match self.fix_state() {
            Fix::Idle => None,
            Fix::Working { name, mic_on: false } => Some((Tone::Info, format!("{name}: turning Hands-Free on, mic off\u{2026}"), "Windows adds the headset endpoints first. Takes up to 20 s.".into())),
            Fix::Working { name, mic_on: true } => Some((Tone::Info, format!("{name}: turning the mic back on\u{2026}"), String::new())),
            // News for a minute; then the normal verdict again.
            Fix::Ended { at, .. } if at.elapsed().as_secs() > 60 => None,
            Fix::Ended { name, mic_on, r, .. } => {
                let d = self.bt().iter().find(|d| d.name == name);
                Some(match (r, mic_on) {
                    (Outcome::Done, false) => match d.and_then(level) {
                        Some(l) => (Tone::Good, format!("{name}: {l}%, mic off."), "Battery comes over Hands-Free; with its mic disabled, audio stays in music mode. Mic: off to undo.".into()),
                        None => (Tone::Good, format!("{name}: Hands-Free on, mic off."), "The level shows once the earbuds send it (reconnect them if it takes over a minute).".into()),
                    },
                    (Outcome::Done, true) => (Tone::Info, format!("{name}: mic back on."), "Apps can use it again; Windows switches to call mode while they do.".into()),
                    (Outcome::Cancelled, _) => (Tone::Info, "Admin prompt declined. Nothing changed.".into(), "Turning a Bluetooth service on needs admin rights once.".into()),
                    (Outcome::Refused, _) => (Tone::Bad, "Windows refused the change.".into(), "Turn Hands-Free on in Control Panel > Devices and Printers > the device > Services, then press the button again.".into()),
                    (Outcome::NoEndpoint, _) => (Tone::Info, format!("{name}: Hands-Free is on, mic off, but not linked yet."), "Put the earbuds in the case for 10 s, take them out, then check again. The level arrives once Hands-Free links.".into()),
                    (Outcome::Failed, _) => (Tone::Bad, "The change did not go through.".into(), "Details in diagnostics.log. The Debug report shows the endpoints.".into()),
                })
            }
        }
    }

    pub(super) fn bt_verdict(&self) -> (crate::insights::Tone, String, String) {
        use crate::insights::Tone;
        if let Some(v) = self.fix_verdict() {
            return v;
        }
        {
            use crate::sensors::deep::btmod::Get;
            match self.bt_get.lock().map(|g| g.clone()).unwrap_or_default() {
                Get::Working => return (Tone::Info, "Getting the Bluetooth extras module\u{2026}".into(), "About 500 KB from this version's GitHub release, checked against its built-in checksum.".into()),
                Get::Failed(e, at) if at.elapsed().as_secs() < 60 => return (Tone::Bad, "The Bluetooth extras module did not download.".into(), e),
                Get::Done if !self.bt().iter().any(|d| d.left.is_some() || d.right.is_some()) => {
                    return (Tone::Good, "Bluetooth extras installed.".into(), "AirPods, Beats and Fast Pair earbuds show left, right and case once their case opens or they are in use near this PC.".into())
                }
                _ => {}
            }
        }
        let b = self.bt();
        let on = b.iter().filter(|d| d.connected).count();
        let paired = b.iter().filter(|d| !d.nearby).count();
        let near = b.len() - paired;
        let near_t = if near > 0 { format!(" \u{00B7} {near} nearby") } else { String::new() };
        let sub = format!("{on} connected \u{00B7} {paired} paired{near_t} \u{00B7} whole percents, as the devices send them");
        // Someone else's buds nearby are not a reason to warn.
        if let Some(d) = b.iter().filter(|d| is_low(d) && !d.nearby).min_by_key(|d| level(d)) {
            let l = level(d).unwrap_or(0);
            return (Tone::Bad, format!("{} is at {l}%. Charge it soon.", d.name), sub);
        }
        if on == 0 {
            return (Tone::Info, "No Bluetooth device is connected.".into(), format!("{paired} paired{near_t}. Dim levels are the last ones read."));
        }
        match b.iter().filter(|d| d.connected).filter_map(|d| level(d).map(|l| (l, d))).min_by_key(|x| x.0) {
            Some((l, d)) => (Tone::Good, "Every connected device has charge.".into(), format!("Lowest: {} at {l}% \u{00B7} {sub}", d.name)),
            None => match b.iter().find(|d| d.connected && d.hands_free_idle) {
                Some(d) => (
                    Tone::Info,
                    format!("{}: Hands-Free is on but not linked, so no battery level.", d.name),
                    "Fix battery reconnects Hands-Free for the level and turns its mic off, so audio never drops to call mode.".into(),
                ),
                None => match b.iter().find(|d| d.connected && d.hands_free_off) {
                // Classic levels come over Hands-Free: say so instead of a bare "no level".
                Some(d) => (
                    Tone::Info,
                    format!("{}: Hands-Free is off, so Windows gets no battery level.", d.name),
                    "Fix battery turns Hands-Free on for the level and its mic off, so audio never drops to call mode.".into(),
                ),
                None => (Tone::Info, format!("{on} connected. None report a battery level."), sub),
                },
            },
        }
    }

    /// Lay the Bluetooth page body out from `y`; returns the bottom.
    pub(super) fn layout_bt(&mut self, l: i32, r: i32, y: i32) -> i32 {
        let gap = self.sc(12);
        let w = r - l;
        let n = self.bt().len();
        let mut lay = BtLayout::default();
        if n == 0 {
            let rc = Rect { l, t: y, r, b: y + self.sc(120) };
            lay.empty = Some(rc);
            self.dp.bt = lay;
            return rc.b;
        }
        let bottom = match self.bt_layout {
            0 => {
                let h = self.sc(14 + 20 + 12) + n as i32 * self.sc(58) + self.sc(10);
                let rc = Rect { l, t: y, r, b: y + h };
                lay.list = Some(rc);
                rc.b
            }
            1 => {
                // Cards of at least 230 px; double width for earbuds with per-bud levels.
                // Never more columns than the cards take, so a few devices share the row.
                let spans: i32 = self.bt().iter().map(|d| if per_bud(d) { 2 } else { 1 }).sum();
                let cols = ((w + gap) / (self.sc(230) + gap)).clamp(1, 6).min(spans.max(1));
                let colw = (w - gap * (cols - 1)) as f32 / cols as f32;
                let h = self.sc(TILE_H);
                let (mut c, mut t) = (0, y);
                let mut row: Vec<(usize, i32, i32)> = Vec::new();
                let flush = |row: &mut Vec<(usize, i32, i32)>, t: i32, lay: &mut BtLayout| {
                    // A short row: its last card takes the rest of the row.
                    let used: i32 = row.iter().map(|x| x.2).sum();
                    if let Some(last) = row.last_mut() {
                        last.2 += cols - used;
                    }
                    let mut c0 = 0;
                    for (i, _, span) in row.drain(..) {
                        let x0 = l + (c0 as f32 * (colw + gap as f32)).round() as i32;
                        let x1 = if c0 + span == cols { r } else { l + ((c0 + span) as f32 * (colw + gap as f32) - gap as f32).round() as i32 };
                        lay.tiles.push((i, Rect { l: x0, t, r: x1, b: t + h }));
                        c0 += span;
                    }
                };
                for (i, d) in self.bt().iter().enumerate() {
                    let span = if per_bud(d) && cols >= 2 { 2 } else { 1 };
                    if c + span > cols {
                        flush(&mut row, t, &mut lay);
                        t += h + gap;
                        c = 0;
                    }
                    row.push((i, c, span));
                    c += span;
                }
                flush(&mut row, t, &mut lay);
                t + h
            }
            _ => {
                let mut t = y;
                let hero = self.hero_dev();
                if let Some(i) = hero {
                    let wide = w >= self.sc(520);
                    let h = if wide { self.sc(150) } else { self.sc(250) };
                    lay.hero = Some((i, Rect { l, t, r, b: t + h }));
                    t += h + gap;
                }
                let rest: Vec<usize> = (0..n).filter(|i| Some(*i) != hero).collect();
                if !rest.is_empty() {
                    let cols = ((w + gap) / (self.sc(160) + gap)).clamp(1, 8).min(rest.len() as i32);
                    let h = self.sc(TILE_H);
                    // Balanced rows (9 in room for 8: 5 + 4), and a short last row spans the page too.
                    let cols = rest.len().div_ceil(rest.len().div_ceil(cols as usize)) as i32;
                    let tw = (w - gap * (cols - 1)) as f32 / cols as f32;
                    let last_row = (rest.len() as i32 - 1) / cols;
                    let last_n = rest.len() as i32 - last_row * cols;
                    let tw_last = (w - gap * (last_n - 1)) as f32 / last_n as f32;
                    for (k, i) in rest.iter().enumerate() {
                        let (row, c) = (k as i32 / cols, k as i32 % cols);
                        let (n_row, tw) = if row == last_row { (last_n, tw_last) } else { (cols, tw) };
                        let x0 = l + (c as f32 * (tw + gap as f32)).round() as i32;
                        let x1 = if c == n_row - 1 { r } else { l + ((c + 1) as f32 * (tw + gap as f32) - gap as f32).round() as i32 };
                        let tt = t + row * (h + gap);
                        lay.tiles.push((*i, Rect { l: x0, t: tt, r: x1, b: tt + h }));
                    }
                    t += (rest.len() as i32 + cols - 1) / cols * (h + gap) - gap;
                } else {
                    t -= gap;
                }
                t
            }
        };
        // "Show in hover" on every device, in every layout.
        if let Some(rc) = lay.list {
            for k in 0..n {
                self.pin(hover::Item::Bt(k), rc.r - self.sc(16), rc.t + self.sc(46) + k as i32 * self.sc(58) + self.sc(17));
            }
        }
        let tiles: Vec<(usize, Rect)> = lay.hero.into_iter().chain(lay.tiles.iter().copied()).collect();
        for (i, rc) in tiles {
            self.pin(hover::Item::Bt(i), rc.r - self.sc(8), rc.t + self.sc(8));
        }
        self.dp.bt = lay;
        bottom
    }

    /// Height of the overview's Bluetooth card.
    pub(super) fn bt_card_h(&self) -> i32 {
        let rows = self.bt().len().clamp(1, CARD_ROWS) as i32;
        let more = if self.bt().len() > CARD_ROWS { self.sc(22) } else { 0 };
        self.sc(14 + 20 + 12) + rows * self.sc(34) + more + self.sc(12)
    }
}

/// The Liquid drawing for a device: earbuds with "pods" in the name are the stem kind.
fn liq_dev(d: &BtDevice) -> Dev {
    match d.kind {
        Kind::Earbuds if d.name.to_ascii_lowercase().contains("pods") => Dev::Pods,
        Kind::Earbuds => Dev::Earbuds,
        Kind::Headphones | Kind::Headset => Dev::Headphones,
        Kind::Speaker => Dev::Speaker,
        Kind::Mouse => Dev::Mouse,
        Kind::Keyboard => Dev::Keyboard,
        Kind::Gamepad => Dev::Gamepad,
        Kind::Pen => Dev::Pen,
        _ => Dev::Battery,
    }
}

/// Levels (left, case, right for earbuds) and what each part is doing.
fn liq_vals(d: &BtDevice) -> ([f32; 3], [St; 3]) {
    let f = |v: Option<u8>| v.map_or(0.0, f32::from);
    let dev = liq_dev(d);
    let low = d.connected && is_low(d);
    if !dev.three() {
        let st = if d.connected && d.charging == Some(true) {
            St::Charging
        } else if low {
            St::Low
        } else {
            St::Normal
        };
        return ([f(level(d)); 3], [st; 3]);
    }
    let vals = [f(d.left), f(d.case), f(d.right)];
    let mut sts = vals.map(|v| if low { crate::liquid::part_state(dev, St::Low, v) } else { St::Normal });
    for (p, st) in sts.iter_mut().enumerate() {
        // Moves only while the part says it charges now.
        if chg(d, p) == Chg::Live {
            *st = St::Charging;
        }
    }
    (vals, sts)
}

impl Monitor {
    /// A device card on the Bluetooth page moves (charging, low).
    pub(super) fn bt_moving(&self) -> bool {
        self.view == Some(crate::sensors::deep::Dev::Bluetooth) && self.bt_layout != 0 && self.bt().iter().any(|d| liq_vals(d).1.iter().any(|s| s.moves()))
    }

    /// The band of device cards on the Bluetooth page (content coordinates).
    pub(super) fn bt_band(&self) -> Option<Rect> {
        let tiles = &self.dp.bt.tiles;
        let t = tiles.iter().map(|x| x.1.t).min()?;
        let b = tiles.iter().map(|x| x.1.b).max()?;
        Some(Rect { l: self.l, t, r: self.r, b })
    }
}

/// Padding of a device card `w` px wide: less in the hover window's narrow cells.
fn tile_pad(m: &Monitor, w: i32) -> i32 {
    m.sc(if w < m.sc(NARROW_W) { 8 } else { BOXPAD })
}

/// Distance between the left, case and right numbers of a card `w` px wide.
pub(super) fn three_step(m: &Monitor, dev: Dev, w: i32) -> i32 {
    let f = dev.frame();
    let xs = dev.cols();
    let k = ((w - 2 * tile_pad(m, w)) as f32 / (f[2] - f[0])).min(m.scf(2.0));
    ((xs[1] - xs[0]) * k) as i32
}

/// The numbers' face when they are `step` px apart: the large one if three full levels fit.
pub(super) fn level_font(m: &Monitor, f: &Fonts, step: i32) -> HFONT {
    let fits = |x: HFONT| crate::render::measure_text(x, "100").0 + m.sc(4) <= step;
    [m.num_sm_font, f.semi, f.small].into_iter().find(|x| fits(*x)).unwrap_or(f.tiny)
}

impl Draw<'_> {
    /// Battery colour: low red, charging green, else the accent; dim when disconnected.
    fn bt_col(&self, d: &BtDevice) -> Rgba {
        if !fresh(d) {
            self.col.dim
        } else if chg_words(d).is_some() {
            // Charging says more than low: it is being taken care of.
            self.col.good
        } else if is_low(d) {
            self.col.crit
        } else {
            self.col.accent
        }
    }

    /// Colour of one part's level (left, right or case): a low device's other parts are not red.
    fn part_col(&self, d: &BtDevice, v: Option<u8>) -> Rgba {
        if part_calm(d, v) {
            self.col.accent
        } else {
            self.bt_col(d)
        }
    }

    pub(super) fn draw_bt(&self, cv: &mut Canvas, vis: &dyn Fn(Rect) -> bool) {
        let m = self.m;
        let lay = &m.dp.bt;
        let sh = |r: Rect| Rect { t: r.t + self.dy, b: r.b + self.dy, ..r };
        if let Some(r) = lay.empty.filter(|r| vis(*r)) {
            let r = sh(r);
            self.card(cv, r);
            let y = self.header(cv, r, "No paired Bluetooth devices", "", 0);
            let long = "Pair earbuds, a mouse or a controller in Windows Settings and they show up here.";
            let short = "Pair a device in Windows Settings to see it here.";
            let (f, t) = cv.fit_first(&[(self.f.small, long), (self.f.small, short), (self.f.tiny, short)], r.w() - self.s(32));
            cv.text(f, &t, r.l + self.s(16), y, self.col.dim);
        }
        if let Some(r) = lay.list.filter(|r| vis(*r)) {
            self.bt_list(cv, sh(r));
            self.pins(cv, sh(r));
        }
        if let Some((i, r)) = lay.hero.filter(|x| vis(x.1)) {
            if let Some(d) = m.bt().get(i) {
                self.bt_hero(cv, d, sh(r));
                // The tile is filled with the text colour: the button sits on a card-coloured disc.
                let c = self.s(12);
                let rr = sh(r);
                cv.fill_disc((rr.r - self.s(8) - c) as f32, (rr.t + self.s(8) + c) as f32, self.sf(13.0), self.col.bubble);
                self.pins(cv, rr);
            }
        }
        for (i, r) in &lay.tiles {
            let (Some(d), true) = (m.bt().get(*i), vis(*r)) else { continue };
            let r = sh(*r);
            self.bt_icon_tile(cv, d, r);
            self.pins(cv, r);
        }
    }

    // ---- List

    fn bt_list(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        self.card(cv, r);
        let on = m.bt().iter().filter(|d| d.connected).count();
        let y = self.header(cv, r, "Paired devices", &format!("{on} connected"), 0);
        // Each row ends with its "show in hover" button.
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16) - self.pin_w());
        let rh = self.s(58);
        let name_w = ((rr - l) as f32 * 0.34).clamp(self.sf(150.0), self.sf(300.0)) as i32;
        let pct_w = self.s(64);
        for (k, d) in m.bt().iter().enumerate() {
            let t = y + k as i32 * rh;
            if k > 0 {
                cv.fill_rect(Rect { l, t, r: rr, b: t + 1 }, self.col.line);
            }
            let cy = t + rh / 2;
            let ic = if fresh(d) { self.col.fg } else { self.col.dim };
            bt_icon(cv, d.kind, (l + self.s(12)) as f32, cy as f32, self.sf(22.0), ic);
            let nx = l + self.s(36);
            let nm = cv.ellipsize(self.f.semi, &d.name, name_w - self.s(40));
            cv.text(self.f.semi, &nm, nx, cy - self.s(17), ic);
            let sub = format!("{} \u{00B7} {}", note(d).to_uppercase(), kind_label(d.kind));
            let sub = cv.ellipsize(self.f.tiny, &sub, name_w - self.s(40));
            cv.text(self.f.tiny, &sub, nx, cy + self.s(3), self.bt_col(d));
            // Level: big number on the right, segmented bars between.
            let c = self.bt_col(d);
            let pt = pct_text(level(d));
            let (pw, ph) = cv.measure(m.num_sm_font, &pt);
            let px = rr - self.s(14) - pw;
            cv.numeral(m.num_sm_font, &pt, px, cy - ph / 2, if level(d).is_some() { c } else { self.col.dim });
            cv.text(self.f.tiny, "%", rr - self.s(12), cy - self.s(1), self.col.dim);
            let bl = l + name_w;
            let br = rr - pct_w - self.s(12);
            if br - bl < self.s(40) {
                continue;
            }
            if per_bud(d) {
                let bh = self.s(5);
                for (j, (lab, v)) in [("L", d.left), ("R", d.right), ("C", d.case)].iter().enumerate() {
                    let bt = cy - self.s(13) + j as i32 * self.s(9);
                    cv.text(self.f.tiny, lab, bl, bt - self.s(5), self.col.dim);
                    self.segs(cv, Rect { l: bl + self.s(12), t: bt, r: br, b: bt + bh }, *v, self.part_col(d, *v));
                }
            } else {
                self.segs(cv, Rect { l: bl, t: cy - self.s(5), r: br, b: cy + self.s(5) }, level(d), c);
            }
        }
    }

    /// Dot-matrix level bar: square-ended segments, lit up to `v` percent.
    fn segs(&self, cv: &mut Canvas, r: Rect, v: Option<u8>, c: Rgba) {
        let sw = self.s(4).max(2);
        let gap = self.s(2).max(1);
        let n = ((r.w() + gap) / (sw + gap)).max(1);
        let lit = v.map_or(0, |v| ((f32::from(v) / 100.0) * n as f32).round() as i32);
        let off = self.col.fg.with_a(if self.dark() { 22 } else { 26 });
        for i in 0..n {
            let x = r.l + i * (sw + gap);
            cv.fill_rect(Rect { l: x, t: r.t, r: x + sw, b: r.b }, if i < lit { c } else { off });
        }
    }

    // ---- Hero

    fn bt_hero(&self, cv: &mut Canvas, d: &BtDevice, r: Rect) {
        let m = self.m;
        // Inverted tile: the text colour as the fill, so it stands apart in both themes.
        let fill = self.col.fg;
        // Opaque: `card` is translucent white under Mica in dark mode, which vanished on this fill.
        let ink = self.col.bubble;
        let dim = self.col.legible(ink.mix(fill, 0.45), fill);
        cv.fill_round(r, self.sf(16.0), fill);
        let (l, rr) = (r.l + self.s(20), r.r - self.s(20));
        let wide = r.w() >= self.s(520);
        // Chip, name, state.
        let chip = "In use";
        let (cw, ch) = cv.measure(self.f.tiny, chip);
        let cr = Rect { l, t: r.t + self.s(20), r: l + cw + self.s(34), b: r.t + self.s(20) + ch + self.s(8) };
        cv.fill_round(cr, cr.h() as f32 / 2.0, self.col.accent_fill);
        let chip_ink = self.col.on(self.col.accent_fill);
        bt_icon(cv, d.kind, (cr.l + self.s(12)) as f32, ((cr.t + cr.b) / 2) as f32, self.sf(12.0), chip_ink);
        text_mid(cv, self.f.tiny, chip, cr.l + self.s(22), (cr.t + cr.b) / 2, chip_ink);
        let text_r = if wide { r.l + r.w() / 2 } else { rr };
        let nm = cv.ellipsize(self.f.head, &d.name, text_r - l);
        cv.text(self.f.head, &nm, l, cr.b + self.s(10), ink);
        let sub = if per_bud(d) { format!("{} \u{00B7} left, right and case", state(d)) } else if level(d).is_none() { note(d) } else { format!("{} \u{00B7} {}", state(d), kind_label(d.kind).to_lowercase()) };
        let sub = cv.ellipsize(self.f.small, &sub, text_r - l);
        cv.text(self.f.small, &sub, l, cr.b + self.s(38), dim);
        // Rings: right half when wide, a row below when narrow.
        let rings: Vec<(&str, Option<u8>)> = if per_bud(d) { vec![("LEFT", d.left), ("RIGHT", d.right), ("CASE", d.case)] } else { vec![("LEVEL", level(d))] };
        let rad = self.sf(38.0);
        let thick = self.sf(5.0);
        let step = rad * 2.0 + self.sf(16.0);
        let (mut cx, cy) = if wide {
            (rr as f32 - rad - (rings.len() as f32 - 1.0) * step, (r.t + r.b) as f32 / 2.0)
        } else {
            (l as f32 + rad, r.b as f32 - self.sf(20.0) - rad)
        };
        for (lab, v) in rings {
            cv.ring(cx, cy, rad, thick, 1.0, ink.with_a(40));
            let c = if v.is_some_and(|v| v <= LOW_PCT) { self.col.crit } else { self.col.accent };
            if let Some(v) = v {
                cv.ring(cx, cy, rad, thick, f32::from(v) / 100.0, c);
            }
            let t = pct_text(v);
            let (_, th) = cv.measure(m.num_sm_font, &t);
            cv.numeral_center(m.num_sm_font, &t, cx as i32, cy as i32 - th / 2 - self.s(5), ink);
            cv.text_center(self.f.tiny, lab, cx as i32, cy as i32 + self.s(11), dim);
            let part = match lab {
                "LEFT" => chg(d, 0),
                "RIGHT" => chg(d, 2),
                "CASE" => chg(d, 1),
                _ if chg_one(d) => Chg::Live,
                _ => Chg::No,
            };
            if part != Chg::No {
                let h = self.sf(9.0);
                crate::liquid::bolt(cv, cx - h * 0.3, cy + self.sf(23.0), h, ink, &crate::look::tokens(self.dark()));
            }
            cx += step;
        }
    }

    /// A device card: the device drawn as its own shape, filled with its charge (Liquid);
    /// the numbers on one row at the same height in every card, below the drawing; the
    /// name at the foot. Tall shapes (speaker, mouse) stand full height on the left with
    /// their number on the right. One padding on every side.
    pub(super) fn bt_icon_tile(&self, cv: &mut Canvas, d: &BtDevice, r: Rect) {
        let m = self.m;
        self.card(cv, r);
        let tk = crate::look::tokens(self.dark());
        let dev = liq_dev(d);
        let (vals, sts) = liq_vals(d);
        let narrow = r.w() < self.s(NARROW_W);
        let p = tile_pad(m, r.w());
        // A little higher in the hover window: Flash's tall digits keep clear of the line below.
        let ny = r.b - self.s(if m.in_hover { 61 } else { 58 });
        let sy = r.b - self.s(39);
        let f = dev.frame();
        let (cw, ch) = (f[2] - f[0], f[3] - f[1]);
        let max = self.sf(match dev {
            Dev::Speaker | Dev::Mouse => 240.0,
            Dev::Headphones | Dev::Earbuds | Dev::Pods => 200.0,
            _ => 170.0,
        });
        // Fit the drawing in (x0, y0)-(x1, y1); `left` aligns it to x0 instead of centring.
        let fit = |x0: i32, y0: i32, x1: i32, y1: i32, left: bool| -> (f32, f32, f32) {
            let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
            let w = ((x1 - x0) / cw).min((y1 - y0) / ch).min(max / 100.0).max(0.05) * 100.0;
            let k = w / 100.0;
            let ix = if left { x0 } else { (x0 + x1 - cw * k) / 2.0 } - f[0] * k;
            let iy = (y0 + y1 - ch * k) / 2.0 - f[1] * k;
            (ix, iy, k)
        };
        let on = fresh(d);
        let numc = |v: Option<u8>| match v {
            None => self.col.dim,
            Some(_) if !on => self.col.dim,
            Some(v) if v <= LOW_PCT => self.col.crit,
            Some(_) => self.col.fg,
        };
        let th = self.sf(1.7);
        let font = if dev.three() { level_font(m, self.f, three_step(m, dev, r.w())) } else { m.num_sm_font };
        let mid = |cv: &mut Canvas, t: &str, x: i32, y: i32, c: Rgba, centre: bool| {
            let (w, h) = cv.measure(font, t);
            cv.numeral(font, t, if centre { x - w / 2 } else { x }, y - h / 2, c);
            w
        };
        let pct_sign = |cv: &mut Canvas, x: i32, y: i32| {
            let (_, h) = cv.measure(self.f.tiny, "%");
            cv.text(self.f.tiny, "%", x + self.s(3), y - h / 2 + self.s(3), self.col.dim);
        };
        let sub = note(d);
        // Charging: a bolt, dim when it is what the buds last said.
        let bolt_h = self.sf(9.0);
        let bolt = |cv: &mut Canvas, x: i32, cy: i32, c: Chg| {
            if c != Chg::No {
                let col = if c == Chg::Live { self.col.good } else { self.col.dim };
                crate::liquid::bolt(cv, x as f32, cy as f32 - bolt_h / 2.0, bolt_h, col, &tk);
            }
        };
        let one = if chg_one(d) && !dev.three() { Chg::Live } else { Chg::No };
        // A tall shape needs the width for its number beside it; in a narrow cell it goes on top.
        if dev.tall() && !narrow {
            let num_w = cv.measure(font, "100").0 + cv.measure(self.f.tiny, "%").0 + self.s(3);
            let col_w = num_w.max(cv.measure(self.f.small, &sub).0.min(r.w() / 2 - p));
            let tx = r.r - p - col_w;
            let (ix, iy, k) = fit(r.l + p, r.t + p, tx - self.s(12), r.b - self.s(34), true);
            crate::liquid::draw_parts(cv, dev, ix, iy, k, vals, sts, m.ianim.t, &tk, th);
            let t = pct_text(level(d));
            let w = mid(cv, &t, tx, ny, numc(level(d)), false);
            if level(d).is_some() {
                pct_sign(cv, tx + w, ny);
                bolt(cv, tx + w + self.s(4) + cv.measure(self.f.tiny, "%").0 + self.s(3), ny, one);
            }
            let st = cv.ellipsize(self.f.small, &sub, r.r - p - tx);
            text_mid(cv, self.f.small, &st, tx, sy, if on { self.bt_col(d) } else { self.col.dim });
        } else {
            let (ix, iy, k) = fit(r.l + p, r.t + p, r.r - p, ny - self.s(22), false);
            crate::liquid::draw_parts(cv, dev, ix, iy, k, vals, sts, m.ianim.t, &tk, th);
            if dev.three() {
                let xs = dev.cols();
                for (i, (lab, v)) in [("L", d.left), ("CASE", d.case), ("R", d.right)].iter().enumerate() {
                    let x = (ix + xs[i] * k) as i32;
                    // A case level from earlier (buds out of the case) is drawn dim.
                    let c = if i == 1 && d.case_at.is_some() { self.col.dim } else { numc(*v) };
                    mid(cv, &pct_text(*v), x, ny, c, true);
                    let (lw, lh) = cv.measure(self.f.tiny, lab);
                    // The bolt stands right of the label; both stay centred under the number.
                    let c = chg(d, i);
                    let bw = if c == Chg::No { 0 } else { (bolt_h * 0.6) as i32 + self.s(2) };
                    cv.text(self.f.tiny, lab, x - (lw + bw) / 2, sy - self.s(2) - lh / 2, self.col.dim);
                    bolt(cv, x - (lw + bw) / 2 + lw + self.s(2), sy - self.s(2), c);
                }
            } else {
                let t = pct_text(level(d));
                let has = level(d).is_some();
                let sw = if has { cv.measure(self.f.tiny, "%").0 + self.s(3) } else { 0 };
                let cx = (r.l + r.r) / 2;
                let w = cv.measure(font, &t).0;
                let x = cx - (w + sw) / 2;
                mid(cv, &t, x, ny, numc(level(d)), false);
                if has {
                    pct_sign(cv, x + w, ny);
                    bolt(cv, x + w + sw + self.s(3), ny, one);
                }
                // Too long for a narrow cell ("Connected \u{00B7} via receiver"): its first part, whole.
                let short = sub.split(" \u{00B7} ").next().unwrap_or(&sub);
                let tiny = if narrow { self.f.tiny } else { self.f.small };
                let (sf, st) = cv.fit_first(&[(self.f.small, &sub), (tiny, &sub), (self.f.small, short), (tiny, short)], r.w() - 2 * p);
                let (sw, _) = cv.measure(sf, &st);
                text_mid(cv, sf, &st, cx - sw / 2, sy, if on { self.bt_col(d) } else { self.col.dim });
            }
        }
        // Name at the foot, with the connection lamp.
        let fy = r.b - self.s(16);
        let lamp = if on { self.bt_col(d) } else { self.col.off };
        cv.fill_disc((r.l + p + self.s(3)) as f32, fy as f32, self.sf(3.5), lamp);
        // Earbuds have no state line: the age of old levels, or what charges, at the right of the
        // name, in the longest wording that leaves the name whole.
        let room = r.w() - 2 * p - self.s(12);
        let mut words = if dev.three() { age_words(d) } else { Vec::new() };
        if dev.three() && words.is_empty() {
            words.extend(chg_words(d));
        }
        let name_w = cv.measure(self.f.cap, &d.name).0;
        let side = words.iter().find(|t| name_w + self.s(8) + cv.measure(self.f.tiny, t).0 <= room).or(words.last().filter(|_| d.levels_at.is_some()));
        let mut used = 0;
        if let Some(t) = side {
            let w = cv.measure(self.f.tiny, t).0;
            used = w + self.s(8);
            text_mid(cv, self.f.tiny, t, r.r - p - w, fy, if d.levels_at.is_none() { self.col.good } else { self.col.dim });
        }
        let nm = cv.ellipsize(self.f.cap, &d.name, room - used);
        text_mid(cv, self.f.cap, &nm, r.l + p + self.s(12), fy, if on { self.col.fg } else { self.col.dim });
    }

    // ---- Overview card

    pub(super) fn bt_card(&self, cv: &mut Canvas, r: Rect) {
        let m = self.m;
        let b = m.bt();
        let on = b.iter().filter(|d| d.connected).count();
        let low = b.iter().filter(|d| is_low(d) && !d.nearby).count();
        let pw = if low > 0 { self.pill(cv, r, &format!("{low} low"), self.col.crit, true) } else { 0 };
        let y = self.header(cv, r, "Bluetooth", &format!("{on} connected"), pw + self.s(8));
        let (l, rr) = (r.l + self.s(16), r.r - self.s(16));
        for (k, d) in b.iter().take(CARD_ROWS).enumerate() {
            let cy = y + k as i32 * self.s(34) + self.s(14);
            let ic = if d.connected { self.col.fg } else { self.col.dim };
            bt_icon(cv, d.kind, (l + self.s(9)) as f32, cy as f32, self.sf(17.0), ic);
            let pct = level(d).map_or("--".into(), |v| format!("{v}%"));
            let (pw, _) = cv.measure(self.f.cap, &pct);
            text_mid(cv, self.f.cap, &pct, rr - pw, cy, if d.connected { if is_low(d) { self.col.crit } else { self.col.fg } } else { self.col.dim });
            let nx = l + self.s(28);
            let bar_w = ((rr - nx) as f32 * 0.32) as i32;
            let bar_r = rr - pw - self.s(10);
            let nm = cv.ellipsize(self.f.small, &d.name, bar_r - bar_w - self.s(10) - nx);
            text_mid(cv, self.f.small, &nm, nx, cy, ic);
            let bar = Rect { l: bar_r - bar_w, t: cy - self.s(3), r: bar_r, b: cy + self.s(3) };
            match level(d) {
                Some(v) => self.hbar(cv, bar, f32::from(v) / 100.0, self.bt_col(d)),
                None => cv.meter(bar, 0.0, self.track, self.track),
            }
        }
        if b.len() > CARD_ROWS {
            let t = y + CARD_ROWS as i32 * self.s(34) + self.s(2);
            self.cap(cv, &format!("+{} MORE \u{00B7} OPEN FOR ALL", b.len() - CARD_ROWS), l, t);
        }
    }
}

// ------------------------------------------------------------------ icons

/// Points of a rounded rectangle outline in icon units (24 x 24 box), closed.
fn rrect(x: f32, y: f32, w: f32, h: f32, rad: f32) -> Vec<(f32, f32)> {
    let rad = rad.min(w / 2.0).min(h / 2.0);
    let mut v = Vec::with_capacity(36);
    let corners = [(x + w - rad, y + rad, -90.0f32), (x + w - rad, y + h - rad, 0.0), (x + rad, y + h - rad, 90.0), (x + rad, y + rad, 180.0)];
    for (cx, cy, a0) in corners {
        for k in 0..=6 {
            let a = (a0 + k as f32 * 15.0).to_radians();
            v.push((cx + rad * a.cos(), cy + rad * a.sin()));
        }
    }
    v.push(v[0]);
    v
}

/// Arc points (degrees, clockwise from 3 o'clock, y down) in icon units.
fn arc(cx: f32, cy: f32, rad: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() / 12.0).ceil() as usize).max(2);
    (0..=n)
        .map(|k| {
            let a = (a0 + (a1 - a0) * k as f32 / n as f32).to_radians();
            (cx + rad * a.cos(), cy + rad * a.sin())
        })
        .collect()
}

/// Stroked device icon centred on (cx, cy), `size` px across.
pub(super) fn bt_icon(cv: &mut Canvas, k: Kind, cx: f32, cy: f32, size: f32, c: Rgba) {
    let sc = size / 24.0;
    let th = (1.7 * sc).max(1.2);
    let mut paths: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut dots: Vec<(f32, f32)> = Vec::new();
    match k {
        Kind::Earbuds => {
            paths.push(rrect(3.0, 3.5, 7.0, 8.5, 3.5));
            paths.push(rrect(6.0, 10.5, 3.2, 10.0, 1.6));
            paths.push(rrect(14.0, 3.5, 7.0, 8.5, 3.5));
            paths.push(rrect(14.8, 10.5, 3.2, 10.0, 1.6));
        }
        Kind::Headphones | Kind::Headset => {
            paths.push(arc(12.0, 13.0, 8.5, 180.0, 360.0));
            paths.push(rrect(2.5, 13.5, 4.5, 7.0, 2.0));
            paths.push(rrect(17.0, 13.5, 4.5, 7.0, 2.0));
            if k == Kind::Headset {
                paths.push(vec![(19.3, 20.5), (19.3, 21.5), (13.5, 21.8)]);
            }
        }
        Kind::Speaker => {
            paths.push(rrect(5.5, 2.5, 13.0, 19.0, 3.0));
            paths.push(arc(12.0, 14.5, 3.3, 0.0, 360.0));
            dots.push((12.0, 7.0));
        }
        Kind::Mouse => {
            paths.push(rrect(6.5, 3.0, 11.0, 18.0, 5.5));
            paths.push(vec![(12.0, 7.0), (12.0, 10.0)]);
        }
        Kind::Keyboard => {
            paths.push(rrect(2.5, 6.5, 19.0, 11.0, 2.5));
            dots.extend([(6.0, 10.0), (9.5, 10.0), (13.0, 10.0), (16.5, 10.0)]);
            paths.push(vec![(7.5, 14.0), (16.5, 14.0)]);
        }
        Kind::Gamepad => {
            paths.push(rrect(2.0, 7.0, 20.0, 10.5, 5.0));
            paths.push(vec![(7.5, 10.5), (7.5, 14.0)]);
            paths.push(vec![(5.75, 12.25), (9.25, 12.25)]);
            dots.extend([(16.0, 11.0), (18.0, 13.5)]);
        }
        Kind::Pen => {
            paths.push(vec![(16.5, 3.5), (20.5, 7.5), (9.0, 19.0), (4.0, 20.0), (5.0, 15.0), (16.5, 3.5)]);
            paths.push(vec![(14.0, 6.0), (18.0, 10.0)]);
        }
        Kind::Phone => {
            paths.push(rrect(6.5, 2.5, 11.0, 19.0, 2.8));
            paths.push(vec![(10.5, 18.5), (13.5, 18.5)]);
        }
        Kind::Watch => {
            paths.push(rrect(6.5, 6.0, 11.0, 12.0, 3.0));
            paths.push(vec![(9.0, 6.0), (9.5, 2.5), (14.5, 2.5), (15.0, 6.0)]);
            paths.push(vec![(9.0, 18.0), (9.5, 21.5), (14.5, 21.5), (15.0, 18.0)]);
        }
        Kind::Computer => {
            paths.push(rrect(3.0, 4.5, 18.0, 12.0, 2.0));
            paths.push(vec![(12.0, 16.5), (12.0, 20.0)]);
            paths.push(vec![(8.0, 20.0), (16.0, 20.0)]);
        }
        Kind::Other => {
            // The Bluetooth rune.
            paths.push(vec![(7.0, 7.5), (17.0, 16.5), (12.0, 21.0), (12.0, 3.0), (17.0, 7.5), (7.0, 16.5)]);
        }
    }
    let (ox, oy) = (cx - 12.0 * sc, cy - 12.0 * sc);
    for p in paths {
        let pts: Vec<(f32, f32)> = p.iter().map(|(x, y)| (ox + x * sc, oy + y * sc)).collect();
        cv.stroke_poly(&pts, th, |_, _| c);
    }
    for (x, y) in dots {
        cv.fill_disc(ox + x * sc, oy + y * sc, th * 0.65, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(battery: Option<u8>, left: Option<u8>, right: Option<u8>) -> BtDevice {
        BtDevice { battery, left, right, connected: true, ..Default::default() }
    }

    #[test]
    fn level_takes_the_lower_bud() {
        assert_eq!(level(&dev(Some(70), Some(90), Some(40))), Some(40));
        assert_eq!(level(&dev(Some(70), None, None)), Some(70));
        assert_eq!(level(&dev(None, None, None)), None);
    }

    #[test]
    fn old_levels_say_when() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let mut d = dev(None, Some(78), Some(80));
        d.kind = Kind::Earbuds;
        d.case = Some(60);
        d.case_at = Some(now - 1200);
        assert_eq!(state(&d), "Connected \u{00B7} case 20 min ago");
        d.connected = false;
        d.levels_at = Some(now - 7200);
        assert_eq!(state(&d), "Last read 2 h ago");
        assert!(!fresh(&d) && !is_low(&d));
        let n = BtDevice { nearby: true, left: Some(10), right: Some(30), ..Default::default() };
        assert!(fresh(&n) && is_low(&n));
        assert_eq!(state(&n), "Nearby \u{00B7} not paired");
    }

    /// Buds at 10 %, case at 100 %: only the buds take the low colour.
    #[test]
    fn a_full_case_is_not_low() {
        let mut d = dev(None, Some(10), Some(10));
        d.case = Some(100);
        assert!(is_low(&d));
        assert!(part_calm(&d, d.case));
        assert!(!part_calm(&d, d.left) && !part_calm(&d, None));
        d.left = Some(90);
        d.right = Some(90);
        assert!(!part_calm(&d, d.case), "nothing is low: as before");
        assert_eq!(f32::from(LOW_PCT), crate::liquid::LOW);
    }

    /// Charging is said only where a flag says so, per part; old flags carry their age.
    #[test]
    fn charging_words_are_honest() {
        let now = now_unix();
        let mut d = dev(None, Some(10), Some(10));
        d.case = Some(100);
        assert_eq!(chg_words(&d), None);
        d.parts = [Some(true), Some(false), Some(true)];
        assert_eq!(chg_words(&d).as_deref(), Some("Buds charging"));
        assert_eq!(state(&d), "Buds charging");
        d.parts = [Some(true), Some(true), Some(false)];
        assert_eq!(chg_words(&d).as_deref(), Some("Left bud and case charging"));
        d.parts = [None, Some(true), None];
        assert_eq!(chg_words(&d).as_deref(), Some("Case charging"));
        // Lid closed five minutes ago while they charged: in the case, never "charging" now.
        d.connected = false;
        d.levels_at = Some(now - 300);
        d.parts = [Some(true), Some(false), Some(true)];
        assert_eq!(chg_words(&d), None);
        assert_eq!((chg(&d, 0), chg(&d, 1), chg(&d, 2)), (Chg::Was, Chg::No, Chg::Was));
        assert_eq!(state(&d), "In the case, was charging 5 min ago");
        assert_eq!(age_words(&d)[0], "In case \u{00B7} 5 min ago");
        assert_eq!(age_words(&d)[2], "5m");
        assert!(liq_vals(&d).1.iter().all(|s| !s.moves()), "old flags do not move");
        // Hours later the flag is worth nothing; being in the case still holds.
        d.levels_at = Some(now - 5 * 3600);
        assert_eq!(chg(&d, 0), Chg::No);
        assert_eq!(state(&d), "In the case 5 h ago");
        // Gone without a charging flag: in the case or out of range, so neither is claimed.
        d.parts = [Some(false), Some(false), Some(false)];
        assert_eq!(state(&d), "Last read 5 h ago");
        assert_eq!(age_words(&d).last().map(String::as_str), Some("5h"));
        // One battery: its own flag.
        let mut m = dev(Some(70), None, None);
        m.kind = Kind::Mouse;
        m.charging = Some(true);
        assert_eq!(state(&m), "Charging");
        assert_eq!(liq_vals(&m).1, [St::Charging; 3]);
        m.connected = false;
        assert_eq!(chg_words(&m), None);
    }

    /// Only the part that charges moves; a low bud that charges is charging, the rest keep theirs.
    #[test]
    fn parts_move_by_their_own_flag() {
        let mut d = dev(None, Some(10), Some(10));
        d.kind = Kind::Earbuds;
        d.case = Some(100);
        d.parts = [Some(true), Some(false), Some(false)];
        assert_eq!(liq_vals(&d).1, [St::Charging, St::Normal, St::Low]);
    }

    #[test]
    fn low_only_when_connected() {
        let mut d = dev(Some(15), None, None);
        assert!(is_low(&d));
        d.connected = false;
        assert!(!is_low(&d));
    }

    /// A card with no level always says why (the v2.23.1 cards only showed "--").
    #[test]
    fn no_level_says_why() {
        let mut d = dev(None, None, None);
        d.name = "WF-C510".into();
        d.kind = Kind::Earbuds;
        d.hands_free_idle = true;
        assert!(note(&d).contains("Fix battery"));
        d.hands_free_idle = false;
        d.receiver = true;
        assert!(note(&d).contains("receiver"));
        d.connected = false;
        assert_eq!(note(&d), "Not connected");
        d.battery = Some(60);
        d.connected = true;
        d.receiver = false;
        assert_eq!(note(&d), "Connected");
    }
}
