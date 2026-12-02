//! The modules of the app, for Settings > Modules (the cartridge rack): a small registry of
//! what exists, and the pure mapping from what the app knows (switches, files on disk, the
//! download, elevation) to what each cartridge shows. No Win32 here; unit-tested.
//!
//! Only real modules are listed. A new one drops in by adding an `Id`, its `Module` row and
//! its arm in `state`; the page lays out and draws whatever is here.

use crate::sensors::deep::addons::Addon;

/// Which module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    /// Built in: paired Bluetooth devices and their batteries (`Settings::mod_bluetooth`).
    Bluetooth,
    /// Add-on `mod_bluetooth.exe`: per-bud, case and nearby levels from BLE advertisements (`Settings::mod_bt_extras`).
    BtExtras,
    /// Built in: the readings Windows only gives an elevated app (SATA SMART, per-app network
    /// bytes, busiest apps per drive).
    Admin,
    /// Built in: one of the Monitor's Add-ons tab panels (`Settings::addons`).
    Addon(Addon),
}

/// Part of the app, or a separate download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    BuiltIn,
    AddOn,
}

/// What a module needs from Windows or the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Nothing,
    Admin,
    /// A paired Apple or Beats device (and the Bluetooth devices module on).
    AppleDevice,
}

/// One row of the registry.
#[derive(Clone, Copy, Debug)]
pub struct Module {
    pub id: Id,
    pub name: &'static str,
    pub kind: Kind,
    pub needs: Needs,
    /// One line for the shelf.
    pub blurb: &'static str,
    /// "What it reads", a few sentences.
    pub reads: &'static str,
    /// The file it lives in.
    pub exe: &'static str,
}

/// Every module, in rack order.
pub const MODULES: [Module; 7] = [
    Module {
        id: Id::Bluetooth,
        name: "Bluetooth devices",
        kind: Kind::BuiltIn,
        needs: Needs::Nothing,
        blurb: "Battery of earbuds, mice, keyboards and controllers on the Monitor page.",
        reads: "The paired Bluetooth devices Windows knows: name, kind, connected or not, and the battery level each one reports. Logitech receivers over HID++ and Sony earbuds over their own channel. Read on a thread of its own, only while the Monitor page wants it.",
        exe: "ResourceMonitor.exe",
    },
    Module {
        id: Id::BtExtras,
        name: "Earbuds nearby",
        kind: Kind::AddOn,
        needs: Needs::AppleDevice,
        blurb: "Left, right and case levels for AirPods, Beats and Fast Pair earbuds near this PC, paired or not.",
        reads: "The Bluetooth LE advertisements AirPods and Beats send near this PC: left, right and case levels and charging. A separate small program, so its Windows Runtime code never loads into the app. Also Google Fast Pair battery fields (Sony, Pixel Buds, JBL and others set up with an Android phone). Listens only, never connects; runs while the Monitor page is open.",
        exe: "mod_bluetooth.exe",
    },
    Module {
        id: Id::Admin,
        name: "Admin readings",
        kind: Kind::BuiltIn,
        needs: Needs::Admin,
        blurb: "SATA drive health, network bytes per app and the busiest apps per drive.",
        reads: "SMART health of SATA drives, network bytes per app and the busiest apps per drive (Windows event tracing). Windows only shares these with apps running as administrator; everything else keeps working without it.",
        exe: "ResourceMonitor.exe",
    },
    Module {
        id: Id::Addon(Addon::Usb),
        name: "USB",
        kind: Kind::BuiltIn,
        needs: Needs::Nothing,
        blurb: "Spots devices stuck on a slow USB port.",
        reads: "Every USB device and the speed its port runs at, from the hub ports Windows lists. Flags a fast drive or dock running on a slow port. Read on the add-ons thread: every 2 s while the Add-ons tab is open, every 20 s otherwise.",
        exe: "ResourceMonitor.exe",
    },
    Module {
        id: Id::Addon(Addon::Privacy),
        name: "Mic and camera",
        kind: Kind::BuiltIn,
        needs: Needs::Nothing,
        blurb: "Shows which app uses your mic or camera.",
        reads: "The apps Windows lists as using the microphone or camera, now and recently, from its privacy records. Nothing is recorded or listened to.",
        exe: "ResourceMonitor.exe",
    },
    Module {
        id: Id::Addon(Addon::Thermal),
        name: "Thermal zones",
        kind: Kind::BuiltIn,
        needs: Needs::Nothing,
        blurb: "Shows when Windows slows the CPU for heat.",
        reads: "The thermal zones the firmware reports: temperature, how far the CPU is held back, and why. Some PCs report one zone, some none.",
        exe: "ResourceMonitor.exe",
    },
    Module {
        id: Id::Addon(Addon::Reboot),
        name: "Restart needed",
        kind: Kind::BuiltIn,
        needs: Needs::Nothing,
        blurb: "Tells you when updates wait for a restart.",
        reads: "Whether Windows Update or a component install waits for a restart, from the flags Windows sets in the registry.",
        exe: "ResourceMonitor.exe",
    },
];

pub fn module(id: Id) -> &'static Module {
    MODULES.iter().find(|m| m.id == id).unwrap_or(&MODULES[0])
}

/// The helper file on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Missing,
    /// Matches this build's pinned SHA-256. `installer`: the installer's copy (a standard user
    /// cannot remove it).
    Trusted { installer: bool },
    /// A file is there but its hash is another version's (the app updated since).
    Stale { installer: bool },
}

/// Why the last download failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// The SHA-256 did not match the pinned one: deleted, never ran.
    Blocked,
    /// A local build has no pinned hash to check against.
    NoPin,
    /// Anything else (no connection, disk full), in the words it came with.
    Other(String),
}

impl Fail {
    /// From the error text `btmod` reports.
    pub fn of(e: &str) -> Fail {
        if e == crate::sensors::deep::btmod::ERR_HASH {
            Fail::Blocked
        } else if e == crate::sensors::deep::btmod::ERR_NO_PIN {
            Fail::NoPin
        } else {
            Fail::Other(e.to_string())
        }
    }
}

/// The add-on's download, as the page sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum Get {
    Idle,
    /// Fraction 0..1 when the size is known.
    Downloading(Option<f32>),
    /// The bytes are in; the SHA-256 is being compared.
    Checking,
    Failed(Fail),
}

/// Everything the cartridges are made from.
#[derive(Clone, Debug, PartialEq)]
pub struct Inputs {
    pub elevated: bool,
    /// `Settings::mod_bluetooth`.
    pub bt_on: bool,
    /// `Settings::mod_bt_extras`.
    pub extras_on: bool,
    pub file: File,
    pub get: Get,
    /// The helper process runs.
    pub running: bool,
    /// An Apple or Beats device is paired.
    pub apple: bool,
    /// "Not now" on the admin prompt (this session).
    pub admin_later: bool,
    /// `Settings::addons`, by `Addon::idx`.
    pub addons: [bool; 4],
}

/// What a cartridge shows.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Built in, switched on.
    On,
    /// Switched off.
    Off,
    /// Add-on: running now.
    Running,
    /// Add-on: installed and on, waiting for an Apple or Beats device.
    Waiting,
    /// Add-on: installed and on, but the Bluetooth devices module it reads through is off.
    Paused,
    /// Add-on: not installed; it sits on the shelf.
    Shelf,
    Downloading(Option<f32>),
    Checking,
    Failed(Fail),
    /// Add-on: the file is an older version's.
    UpdateDue,
    /// Admin readings without elevation. `asking`: the prompt is up (not "Not now").
    NeedsAdmin { asking: bool },
    /// Admin readings, running as admin.
    Admin,
}

/// The status light of a cartridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Led {
    /// Accent, lit: on or running.
    Lit,
    /// Warn, blinking: downloading, checking, needs admin, update due.
    Blink,
    /// Crit: the check failed.
    Crit,
    /// Track colour: off.
    Dark,
}

pub fn state(id: Id, i: &Inputs) -> State {
    match id {
        Id::Bluetooth => {
            if i.bt_on {
                State::On
            } else {
                State::Off
            }
        }
        Id::Addon(a) => {
            if i.addons[a.idx()] {
                State::On
            } else {
                State::Off
            }
        }
        Id::Admin => {
            if i.elevated {
                State::Admin
            } else {
                State::NeedsAdmin { asking: !i.admin_later }
            }
        }
        Id::BtExtras => match (&i.get, i.file) {
            (Get::Downloading(f), _) => State::Downloading(*f),
            (Get::Checking, _) => State::Checking,
            (_, File::Trusted { .. }) if !i.extras_on => State::Off,
            (_, File::Trusted { .. }) if i.running => State::Running,
            (_, File::Trusted { .. }) if !i.bt_on => State::Paused,
            (_, File::Trusted { .. }) => State::Waiting,
            (Get::Failed(f), _) => State::Failed(f.clone()),
            (_, File::Stale { .. }) => State::UpdateDue,
            (_, File::Missing) => State::Shelf,
        },
    }
}

impl State {
    pub fn led(&self) -> Led {
        match self {
            State::On | State::Running | State::Waiting | State::Admin => Led::Lit,
            State::Downloading(_) | State::Checking | State::UpdateDue | State::NeedsAdmin { asking: true } => Led::Blink,
            State::Failed(_) => Led::Crit,
            State::Off | State::Paused | State::Shelf | State::NeedsAdmin { asking: false } => Led::Dark,
        }
    }

    /// In the rack (anything but an add-on that is not installed).
    pub fn in_rack(&self) -> bool {
        *self != State::Shelf
    }

    /// The one-line state under the cartridge's name.
    pub fn line(&self) -> String {
        match self {
            State::On => "On".into(),
            State::Off => "Off".into(),
            State::Running => "Running".into(),
            State::Waiting => "On, listening soon".into(),
            State::Paused => "Needs Bluetooth devices on".into(),
            State::Shelf => "Not installed".into(),
            State::Downloading(Some(f)) => format!("Downloading {}%", (f * 100.0).round() as i32),
            State::Downloading(None) => "Downloading".into(),
            State::Checking => "Checking SHA-256".into(),
            State::Failed(Fail::Blocked) => "Check failed, deleted".into(),
            State::Failed(Fail::NoPin) => "No pinned hash (local build)".into(),
            State::Failed(Fail::Other(_)) => "Download failed".into(),
            State::UpdateDue => "Update due".into(),
            State::NeedsAdmin { .. } => "Needs administrator".into(),
            State::Admin => "On, running as admin".into(),
        }
    }

    /// The glyph's lit level 0..1 when no live reading says otherwise.
    pub fn level(&self) -> f32 {
        match self {
            State::Downloading(f) => f.unwrap_or(0.0),
            State::Checking | State::Failed(_) | State::Admin => 1.0,
            _ => 0.0,
        }
    }

    /// The LED blinks or a bar moves: the page needs its slow timer.
    pub fn busy(&self) -> bool {
        self.led() == Led::Blink
    }
}

/// What a cartridge's (or the detail panel's) main control is.
#[derive(Clone, Debug, PartialEq)]
pub enum Ctl {
    /// A switch, on or off.
    Switch(bool),
    /// A button: label, accent (filled) style, what it does.
    Button(String, bool, Act),
    /// A small read-only chip ("Checking").
    Chip(&'static str),
}

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Download the add-on (slot in, try again, update).
    Get,
    /// Restart the app as administrator.
    Admin,
    /// Dismiss the admin prompt.
    Later,
}

/// The control for module `id` in state `st`. `small`: inside a cartridge (short labels).
/// `size`: the add-on's size in bytes, when known.
pub fn control(id: Id, st: &State, small: bool, size: Option<u64>) -> Ctl {
    let ver = env!("CARGO_PKG_VERSION");
    match (id, st) {
        (Id::Admin, State::Admin) => Ctl::Chip("On"),
        (Id::Admin, _) => Ctl::Button(if small { "Run as admin".into() } else { "Restart as admin".into() }, true, Act::Admin),
        (_, State::On) => Ctl::Switch(true),
        (_, State::Off) => Ctl::Switch(false),
        (_, State::Running | State::Waiting | State::Paused) => Ctl::Switch(true),
        (_, State::Shelf) => Ctl::Button(slot_label(size, small), true, Act::Get),
        (_, State::Downloading(_)) => Ctl::Chip("Downloading"),
        (_, State::Checking) => Ctl::Chip("Checking"),
        (_, State::Failed(_)) => Ctl::Button("Try again".into(), true, Act::Get),
        (_, State::UpdateDue) => Ctl::Button(if small { "Update".into() } else { format!("Update to {ver}") }, true, Act::Get),
        (_, State::NeedsAdmin { .. }) => Ctl::Button("Restart as admin".into(), true, Act::Admin),
        (_, State::Admin) => Ctl::Chip("On"),
    }
}

/// "Slot in · 412 KB" (the size only when it is known).
pub fn slot_label(size: Option<u64>, small: bool) -> String {
    match size.filter(|s| *s > 0 && !small) {
        Some(b) => format!("Slot in \u{00B7} {}", kb(b)),
        None => "Slot in".into(),
    }
}

/// Bytes as "412 KB" / "1.4 MB".
pub fn kb(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", b.div_ceil(1024))
    }
}

/// Columns of the rack and the width of each cartridge for a row `w` px wide: as many
/// cartridges of at least `min` px as fit with `gap` between them, stretched to fill the
/// row (CSS `repeat(auto-fill, minmax(min, 1fr))`). At least one column.
pub fn rack_cols(w: i32, min: i32, gap: i32) -> (usize, i32) {
    let min = min.max(1);
    let n = ((w + gap) / (min + gap)).max(1);
    let cw = ((w - gap * (n - 1)) / n).max(1);
    (n as usize, cw)
}

/// Rack slots laid out from (l, t): (x, y) of each of `count` cartridges `h` tall in rows of
/// `rack_cols`, and the bottom of the last row.
pub fn rack_cells(l: i32, t: i32, w: i32, min: i32, gap: i32, h: i32, count: usize) -> (Vec<(i32, i32, i32)>, i32) {
    let (n, cw) = rack_cols(w, min, gap);
    let mut v = Vec::with_capacity(count);
    for i in 0..count {
        let (c, r) = ((i % n) as i32, (i / n) as i32);
        // The last column takes the rounding remainder so the row ends flush right.
        let x = l + c * (cw + gap);
        let x1 = if c as usize == n - 1 { l + w } else { x + cw };
        v.push((x, t + r * (h + gap), x1 - x));
    }
    let rows = count.div_ceil(n) as i32;
    (v, t + rows * h + (rows - 1).max(0) * gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Inputs {
        Inputs { elevated: false, bt_on: true, extras_on: true, file: File::Missing, get: Get::Idle, running: false, apple: true, admin_later: false, addons: [true; 4] }
    }

    #[test]
    fn registry_lists_only_real_modules() {
        assert_eq!(MODULES.len(), 7);
        assert_eq!(MODULES.iter().filter(|m| m.kind == Kind::AddOn).count(), 1);
        assert_eq!(module(Id::BtExtras).exe, "mod_bluetooth.exe");
        assert_eq!(module(Id::Admin).needs, Needs::Admin);
        for m in MODULES {
            assert_eq!(module(m.id).name, m.name);
            assert!(!m.reads.is_empty() && !m.blurb.is_empty());
        }
    }

    #[test]
    fn built_ins() {
        let mut i = base();
        assert_eq!(state(Id::Bluetooth, &i), State::On);
        assert_eq!(state(Id::Bluetooth, &i).led(), Led::Lit);
        i.bt_on = false;
        assert_eq!(state(Id::Bluetooth, &i), State::Off);
        assert_eq!(state(Id::Bluetooth, &i).led(), Led::Dark);
        assert_eq!(control(Id::Bluetooth, &State::Off, true, None), Ctl::Switch(false));
        // Admin readings: no switch, only the prompt.
        let st = state(Id::Admin, &i);
        assert_eq!(st, State::NeedsAdmin { asking: true });
        assert_eq!(st.led(), Led::Blink);
        assert!(matches!(control(Id::Admin, &st, false, None), Ctl::Button(ref l, true, Act::Admin) if l == "Restart as admin"));
        i.admin_later = true;
        assert_eq!(state(Id::Admin, &i).led(), Led::Dark, "Not now stops the blink");
        assert_eq!(state(Id::Admin, &i).line(), "Needs administrator");
        i.elevated = true;
        let st = state(Id::Admin, &i);
        assert_eq!((st.led(), st.line().as_str()), (Led::Lit, "On, running as admin"));
        assert_eq!(control(Id::Admin, &st, true, None), Ctl::Chip("On"));
    }

    #[test]
    fn add_on_panels_follow_their_switch() {
        let mut i = base();
        for a in crate::sensors::deep::addons::ALL {
            let id = Id::Addon(a);
            assert_eq!(module(id).name, a.name());
            assert_eq!(module(id).blurb, a.reads());
            assert_eq!(state(id, &i), State::On);
            assert_eq!(control(id, &State::On, true, None), Ctl::Switch(true));
        }
        i.addons[1] = false;
        assert_eq!(state(Id::Addon(Addon::Privacy), &i), State::Off);
        assert_eq!(state(Id::Addon(Addon::Usb), &i), State::On);
    }

    #[test]
    fn add_on_states() {
        let mut i = base();
        // Not installed: on the shelf, not in the rack.
        let st = state(Id::BtExtras, &i);
        assert_eq!(st, State::Shelf);
        assert!(!st.in_rack());
        assert_eq!(control(Id::BtExtras, &st, false, Some(421_000)), Ctl::Button("Slot in \u{00B7} 412 KB".into(), true, Act::Get));
        assert_eq!(control(Id::BtExtras, &st, false, None), Ctl::Button("Slot in".into(), true, Act::Get));
        // Downloading, then checking: blinking, in the rack.
        i.get = Get::Downloading(Some(0.42));
        let st = state(Id::BtExtras, &i);
        assert_eq!((st.led(), st.in_rack(), st.line().as_str()), (Led::Blink, true, "Downloading 42%"));
        assert!((st.level() - 0.42).abs() < 1e-6);
        i.get = Get::Checking;
        assert_eq!(state(Id::BtExtras, &i), State::Checking);
        // Failed check: crit, Try again.
        i.get = Get::Failed(Fail::Blocked);
        let st = state(Id::BtExtras, &i);
        assert_eq!(st.led(), Led::Crit);
        assert!(st.in_rack());
        assert_eq!(control(Id::BtExtras, &st, true, None), Ctl::Button("Try again".into(), true, Act::Get));
        // Installed and matching: running or waiting, and its switch.
        i.get = Get::Idle;
        i.file = File::Trusted { installer: false };
        assert_eq!(state(Id::BtExtras, &i), State::Waiting);
        i.running = true;
        assert_eq!(state(Id::BtExtras, &i), State::Running);
        assert_eq!(state(Id::BtExtras, &i).led(), Led::Lit);
        // An old failure does not hide a good file.
        i.get = Get::Failed(Fail::Other("no connection".into()));
        assert_eq!(state(Id::BtExtras, &i), State::Running);
        i.extras_on = false;
        assert_eq!(state(Id::BtExtras, &i), State::Off);
        assert_eq!(control(Id::BtExtras, &State::Off, true, None), Ctl::Switch(false));
        i.extras_on = true;
        i.running = false;
        i.bt_on = false;
        assert_eq!(state(Id::BtExtras, &i), State::Paused);
        // Present but another version's hash: update.
        i.bt_on = true;
        i.get = Get::Idle;
        i.file = File::Stale { installer: true };
        let st = state(Id::BtExtras, &i);
        assert_eq!((st.clone(), st.led()), (State::UpdateDue, Led::Blink));
        let want = format!("Update to {}", env!("CARGO_PKG_VERSION"));
        assert_eq!(control(Id::BtExtras, &st, false, None), Ctl::Button(want, true, Act::Get));
        assert_eq!(control(Id::BtExtras, &st, true, None), Ctl::Button("Update".into(), true, Act::Get));
        // A failed update shows the failure.
        i.get = Get::Failed(Fail::NoPin);
        assert_eq!(state(Id::BtExtras, &i), State::Failed(Fail::NoPin));
    }

    #[test]
    fn failures_from_error_text() {
        use crate::sensors::deep::btmod::{ERR_HASH, ERR_NO_PIN};
        assert_eq!(Fail::of(ERR_HASH), Fail::Blocked);
        assert_eq!(Fail::of(ERR_NO_PIN), Fail::NoPin);
        assert_eq!(Fail::of("no connection"), Fail::Other("no connection".into()));
    }

    #[test]
    fn sizes() {
        assert_eq!(kb(421_000), "412 KB");
        assert_eq!(kb(1), "1 KB");
        assert_eq!(kb(1_500_000), "1.4 MB");
    }

    /// Cartridges at least 128 epx wide, 10 apart, stretched to fill the row at every width.
    #[test]
    fn rack_columns_at_widths() {
        assert_eq!(rack_cols(128, 128, 10), (1, 128));
        assert_eq!(rack_cols(100, 128, 10), (1, 100), "narrower than one: one column");
        assert_eq!(rack_cols(265, 128, 10), (1, 265));
        assert_eq!(rack_cols(266, 128, 10), (2, 128));
        // The narrowest window's content column (720 - 48 pane - 2 x 24 margins = 624) and
        // the default window's (1080 - 296 pane - 48 = 736): 4 and 5 a row.
        assert_eq!(rack_cols(624, 128, 10), (4, 148));
        assert_eq!(rack_cols(736, 128, 10), (5, 139));
        // Maximized on a 1920 / 3840 px screen: more a row, none narrower than 128.
        let (n, cw) = rack_cols(1920 - 296 - 48, 128, 10);
        assert_eq!(n, 11);
        assert!(cw >= 128 && n as i32 * cw + (n as i32 - 1) * 10 <= 1576);
        let (n, cw) = rack_cols(3840 - 296 - 48, 256, 20);
        assert_eq!(n, 12);
        assert!(cw >= 256);
        for w in (60..4000).step_by(7) {
            let (n, cw) = rack_cols(w, 128, 10);
            let used = n as i32 * cw + (n as i32 - 1) * 10;
            assert!(used <= w.max(cw), "w {w}: {n} x {cw}");
            assert!(n == 1 || cw >= 128, "w {w}: {n} x {cw}");
            // One more column would not fit.
            assert!((n as i32 + 1) * 128 + n as i32 * 10 > w, "w {w}: room for another");
        }
    }

    #[test]
    fn rack_cells_wrap_and_end_flush() {
        // 3 cartridges + 2 empty slots at 4 a row: two rows, the last column flush right.
        let (cells, bottom) = rack_cells(24, 0, 624, 128, 10, 190, 5);
        assert_eq!(cells.len(), 5);
        assert_eq!(cells[0], (24, 0, 148));
        assert_eq!(cells[3].0 + cells[3].2, 24 + 624, "row ends flush");
        assert_eq!(cells[4], (24, 200, 148));
        assert_eq!(bottom, 390);
        let (cells, bottom) = rack_cells(0, 10, 1576, 128, 10, 190, 5);
        assert!(cells.iter().all(|c| c.1 == 10), "one row when wide");
        assert_eq!(bottom, 200);
        let (_, bottom) = rack_cells(0, 10, 1576, 128, 10, 190, 0);
        assert_eq!(bottom, 10);
    }
}
