//! Add-ons: small built-in readers that each switch on and off on their own (Monitor >
//! Add-ons). None needs admin, a driver or a helper program.
//!
//! - USB: every device on a USB port, the speed it runs at and the speed it can do
//!   (hub port queries, shared with the Full speed page).
//! - Mic and camera: which apps use them now and which did last, from the privacy
//!   records Windows keeps (`CapabilityAccessManager\ConsentStore`, the same source as the
//!   mic icon in the taskbar). Undocumented but stable since Windows 10 1903.
//! - Thermal zones: the ACPI zones Windows reads (`Thermal Zone Information` counters) and
//!   whether Windows is slowing the CPU for heat. Not the CPU die sensor; many desktops
//!   have none.
//! - Restart needed: the registry marks Windows Update and servicing leave when they wait
//!   for a restart.
//!
//! Read on a thread of their own (hub queries take tens of milliseconds) every few seconds
//! while the Add-ons page is open, rarely otherwise, and never while every add-on is off.

use super::speed::{usb_devices, UsbDev};
use crate::util::wide;
use std::sync::{Arc, Condvar, Mutex};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY,
};

/// One add-on. Declaration order is the shelf order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Addon {
    Usb,
    Privacy,
    Thermal,
    Reboot,
}

pub const ALL: [Addon; 4] = [Addon::Usb, Addon::Privacy, Addon::Thermal, Addon::Reboot];

impl Addon {
    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn from_idx(i: usize) -> Option<Addon> {
        ALL.get(i).copied()
    }

    /// Settings key (`addon_<key> = 1`).
    pub fn key(self) -> &'static str {
        match self {
            Addon::Usb => "usb",
            Addon::Privacy => "privacy",
            Addon::Thermal => "thermal",
            Addon::Reboot => "reboot",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Addon::Usb => "USB",
            Addon::Privacy => "Mic and camera",
            Addon::Thermal => "Thermal zones",
            Addon::Reboot => "Restart needed",
        }
    }

    /// What it reads, one line (the off tile and the Modules page).
    pub fn reads(self) -> &'static str {
        match self {
            Addon::Usb => "Spots devices stuck on a slow USB port.",
            Addon::Privacy => "Shows which app uses your mic or camera.",
            Addon::Thermal => "Shows when Windows slows the CPU for heat.",
            Addon::Reboot => "Tells you when updates wait for a restart.",
        }
    }
}

/// Which add-ons are on, by `Addon::idx`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct On(pub [bool; ALL.len()]);

impl On {
    pub fn has(self, a: Addon) -> bool {
        self.0[a.idx()]
    }
    pub fn any(self) -> bool {
        self.0.iter().any(|&b| b)
    }
}

/// An app's use of the mic or camera.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Use {
    /// Display name ("Zoom", "Camera").
    pub app: String,
    /// Unix seconds it started (last time).
    pub start: u64,
    /// Unix seconds it stopped; None = in use now.
    pub stop: Option<u64>,
}

impl Use {
    pub fn now(&self) -> bool {
        self.stop.is_none()
    }
}

/// One ACPI thermal zone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    /// "TZ00", "THRM", ...
    pub name: String,
    pub celsius: f32,
    /// % of full CPU speed Windows allows for this zone (100 = not slowed).
    pub limit_pct: Option<f32>,
    /// Throttle reasons bit mask (0 = none).
    pub reasons: Option<u32>,
}

impl Zone {
    /// Windows is slowing the CPU for this zone.
    pub fn slowed(&self) -> bool {
        self.limit_pct.is_some_and(|p| p < 99.5) || self.reasons.is_some_and(|r| r != 0)
    }
}

/// Why a restart is pending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Windows Update installed updates that finish on restart.
    Update,
    /// Component servicing (features, cumulative updates).
    Servicing,
}

impl Why {
    pub fn text(self) -> &'static str {
        match self {
            Why::Update => "Windows Update",
            Why::Servicing => "Windows components",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reboot {
    /// (reason, unix seconds the mark was written).
    pub reasons: Vec<(Why, Option<u64>)>,
    /// Files queued to be replaced at the next start (installers leave these often; not
    /// a reason on its own).
    pub file_ops: bool,
    /// Seconds since Windows started.
    pub uptime: u64,
}

impl Reboot {
    pub fn needed(&self) -> bool {
        !self.reasons.is_empty()
    }
    /// The oldest mark, unix seconds.
    pub fn since(&self) -> Option<u64> {
        self.reasons.iter().filter_map(|r| r.1).min()
    }
}

/// Everything the add-ons read last. A field stays empty while its add-on is off.
#[derive(Clone, Debug, Default)]
pub struct Addons {
    /// The add-ons this read covered.
    pub on: On,
    pub usb: Vec<UsbDev>,
    pub mic: Vec<Use>,
    pub cam: Vec<Use>,
    pub zones: Vec<Zone>,
    pub reboot: Option<Reboot>,
}

impl Addons {
    /// Devices on a port slower than they can do.
    pub fn slow_usb(&self) -> impl Iterator<Item = &UsbDev> {
        self.usb.iter().filter(|d| usb_slow(d))
    }
    pub fn mic_now(&self) -> impl Iterator<Item = &Use> {
        self.mic.iter().filter(|u| u.now())
    }
    pub fn cam_now(&self) -> impl Iterator<Item = &Use> {
        self.cam.iter().filter(|u| u.now())
    }
    pub fn hottest(&self) -> Option<&Zone> {
        self.zones.iter().max_by(|a, b| a.celsius.total_cmp(&b.celsius))
    }
}

/// A device that can do USB 3 (5 Gb/s) but runs slower, or can do 10 Gb/s and runs at 5.
pub fn usb_slow(d: &UsbDev) -> bool {
    (d.can_ss && !d.runs_ss) || (d.can_ssp && d.runs_ss && !d.runs_ssp)
}

/// Link speed now, Mb/s.
pub fn usb_now_mbps(d: &UsbDev) -> f32 {
    if d.runs_ssp {
        10_000.0
    } else if d.runs_ss {
        5_000.0
    } else {
        match d.speed {
            0 => 1.5,
            1 => 12.0,
            _ => 480.0,
        }
    }
}

/// Fastest link the device can do, Mb/s.
pub fn usb_can_mbps(d: &UsbDev) -> f32 {
    if d.can_ssp {
        10_000.0
    } else if d.can_ss {
        5_000.0
    } else {
        usb_now_mbps(d)
    }
}

/// "480 Mb/s", "5 Gb/s", "1.5 Mb/s".
pub fn speed_text(mbps: f32) -> (String, &'static str) {
    if mbps >= 1000.0 {
        (format!("{}", (mbps / 1000.0).round() as u32), "Gb/s")
    } else if mbps < 10.0 {
        (format!("{mbps:.1}"), "Mb/s")
    } else {
        (format!("{}", mbps.round() as u32), "Mb/s")
    }
}

// ------------------------------------------------------------------ reader thread

#[derive(Default)]
struct State {
    job: Option<On>,
    done: Option<Arc<Addons>>,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

/// Reads the add-ons off the sensor thread. Cheap until the first `request`.
#[derive(Default)]
pub struct AddonReader {
    s: Option<Shared>,
    latest: Arc<Addons>,
}

impl AddonReader {
    /// Ask for a fresh read of the add-ons that are on. Never blocks.
    pub fn request(&mut self, on: On) {
        let s = self.s.get_or_insert_with(spawn);
        let (m, cv) = &**s;
        m.lock().unwrap_or_else(|e| e.into_inner()).job = Some(on);
        cv.notify_one();
    }

    /// The newest finished read.
    pub fn latest(&mut self) -> Arc<Addons> {
        if let Some(s) = &self.s {
            if let Some(d) = s.0.lock().unwrap_or_else(|e| e.into_inner()).done.take() {
                self.latest = d;
            }
        }
        self.latest.clone()
    }

    pub fn clear(&mut self) {
        self.latest = Arc::default();
    }
}

fn spawn() -> Shared {
    let s: Shared = Arc::default();
    let t = s.clone();
    let _ = std::thread::Builder::new().name("addons".into()).spawn(move || {
        let mut th = Thermal::default();
        loop {
            let on = {
                let (m, cv) = &*t;
                let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(j) = g.job.take() {
                        break j;
                    }
                    g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
                }
            };
            let a = read(on, &mut th);
            t.0.lock().unwrap_or_else(|e| e.into_inner()).done = Some(Arc::new(a));
        }
    });
    s
}

fn read(on: On, th: &mut Thermal) -> Addons {
    let mut a = Addons { on, ..Default::default() };
    if on.has(Addon::Usb) {
        a.usb = usb_devices();
        // Slow ones first, then the fastest links.
        a.usb.sort_by(|x, y| usb_slow(y).cmp(&usb_slow(x)).then(usb_can_mbps(y).total_cmp(&usb_can_mbps(x))));
    }
    if on.has(Addon::Privacy) {
        a.mic = uses("microphone");
        a.cam = uses("webcam");
    }
    if on.has(Addon::Thermal) {
        a.zones = th.read();
    } else {
        th.q = None;
    }
    if on.has(Addon::Reboot) {
        a.reboot = Some(reboot());
    }
    a
}

// ------------------------------------------------------------------ registry helpers

struct Key(HKEY);

impl Key {
    fn open(root: HKEY, path: &str) -> Option<Key> {
        let p = wide(path);
        let mut k: HKEY = std::ptr::null_mut();
        // SAFETY: valid path and out key.
        (unsafe { RegOpenKeyExW(root, p.as_ptr(), 0, KEY_READ | KEY_WOW64_64KEY, &mut k) } == 0).then_some(Key(k))
    }

    fn sub(&self, name: &str) -> Option<Key> {
        Key::open(self.0, name)
    }

    fn subkeys(&self) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0..1024u32 {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            // SAFETY: buffer and length agree.
            let r = unsafe {
                RegEnumKeyExW(self.0, i, buf.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
            };
            if r != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        out
    }

    /// A REG_QWORD (or any 8-byte value).
    fn qword(&self, name: &str) -> Option<u64> {
        let n = wide(name);
        let mut v = 0u64;
        let mut len = 8u32;
        // SAFETY: 8-byte buffer and length agree.
        let r = unsafe { RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), std::ptr::null_mut(), (&mut v as *mut u64).cast(), &mut len) };
        (r == 0 && len == 8).then_some(v)
    }

    /// Size in bytes of a value (None = missing).
    fn value_len(&self, name: &str) -> Option<u32> {
        let n = wide(name);
        let mut len = 0u32;
        // SAFETY: size query only.
        let r = unsafe { RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), &mut len) };
        (r == 0).then_some(len)
    }

    /// When the key was last written, unix seconds.
    fn written(&self) -> Option<u64> {
        let mut ft = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        // SAFETY: only the last-write time is asked for.
        let r = unsafe {
            RegQueryInfoKeyW(
                self.0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut ft,
            )
        };
        (r == 0).then(|| unix_from_filetime((u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime))).flatten()
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: key opened by us, closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

/// FILETIME (100 ns since 1601) to unix seconds; None for 0 or before 1970.
pub fn unix_from_filetime(ft: u64) -> Option<u64> {
    const EPOCH: u64 = 116_444_736_000_000_000;
    (ft > EPOCH).then(|| (ft - EPOCH) / 10_000_000)
}

// ------------------------------------------------------------------ mic and camera

const CONSENT: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

/// Every app Windows recorded using `cap` ("microphone", "webcam"): in use first, then the
/// most recent. Apps that never used it are left out.
fn uses(cap: &str) -> Vec<Use> {
    let Some(k) = Key::open(HKEY_CURRENT_USER, &format!(r"{CONSENT}\{cap}")) else { return Vec::new() };
    let mut out = Vec::new();
    let mut add = |id: &str, app: &Key, packaged: bool| {
        let start = app.qword("LastUsedTimeStart").and_then(unix_from_filetime);
        let stop_raw = app.qword("LastUsedTimeStop");
        let Some(start) = start else { return };
        let stop = match stop_raw {
            Some(0) | None => None,
            Some(v) => unix_from_filetime(v),
        };
        out.push(Use { app: app_name(id, packaged), start, stop });
    };
    for id in k.subkeys() {
        if id.eq_ignore_ascii_case("NonPackaged") {
            continue;
        }
        if let Some(app) = k.sub(&id) {
            add(&id, &app, true);
        }
    }
    if let Some(np) = k.sub("NonPackaged") {
        for id in np.subkeys() {
            if let Some(app) = np.sub(&id) {
                add(&id, &app, false);
            }
        }
    }
    sort_uses(&mut out);
    out
}

/// In use first (longest first), then the most recent stop.
pub fn sort_uses(v: &mut [Use]) {
    v.sort_by(|a, b| match (a.stop, b.stop) {
        (None, None) => a.start.cmp(&b.start),
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(x), Some(y)) => y.cmp(&x),
    });
}

/// A readable app name from a ConsentStore key: "C:#Program Files#Zoom#bin#Zoom.exe" ->
/// "Zoom"; "Microsoft.WindowsCamera_8wekyb3d8bbwe" -> "Camera".
pub fn app_name(id: &str, packaged: bool) -> String {
    if !packaged {
        let file = id.rsplit(['#', '\\']).next().unwrap_or(id);
        let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
        return match stem.to_ascii_lowercase().as_str() {
            "msedgewebview2" => "Edge WebView".into(),
            "msedge" => "Edge".into(),
            "chrome" => "Chrome".into(),
            "firefox" => "Firefox".into(),
            "ms-teams" | "teams" => "Teams".into(),
            "obs64" | "obs32" => "OBS Studio".into(),
            "rundll32" => "Windows".into(),
            _ => stem.to_string(),
        };
    }
    let family = id.split('_').next().unwrap_or(id);
    let last = family.rsplit('.').next().unwrap_or(family);
    match last {
        "WindowsCamera" => "Camera".into(),
        "WindowsSoundRecorder" => "Sound Recorder".into(),
        "MSTeams" => "Teams".into(),
        "SkypeApp" => "Skype".into(),
        "549981C3F5F10" => "Cortana".into(),
        "immersivecontrolpanel" => "Settings".into(),
        "CBS" => "Windows".into(),
        _ => split_camel(last),
    }
}

/// "PhoneLink" -> "Phone Link".
fn split_camel(s: &str) -> String {
    let mut o = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if c.is_ascii_uppercase() && prev_lower {
            o.push(' ');
        }
        prev_lower = c.is_ascii_lowercase();
        o.push(c);
    }
    o
}

// ------------------------------------------------------------------ thermal zones

#[derive(Default)]
struct Thermal {
    q: Option<(crate::sensors::pdh::Query, [Option<crate::sensors::pdh::Counter>; 3])>,
    buf: Vec<u64>,
}

impl Thermal {
    fn read(&mut self) -> Vec<Zone> {
        if self.q.is_none() {
            let Some(q) = crate::sensors::pdh::Query::open() else { return Vec::new() };
            let c = [
                q.add(r"\Thermal Zone Information(*)\Temperature"),
                q.add(r"\Thermal Zone Information(*)\% Passive Limit"),
                q.add(r"\Thermal Zone Information(*)\Throttle Reasons"),
            ];
            self.q = Some((q, c));
        }
        let Some((q, c)) = &self.q else { return Vec::new() };
        if !q.collect() {
            return Vec::new();
        }
        let mut zones: Vec<Zone> = Vec::new();
        let mut zone = |name: &[u16]| -> usize {
            let n = zone_name(&String::from_utf16_lossy(name));
            match zones.iter().position(|z| z.name == n) {
                Some(i) => i,
                None => {
                    zones.push(Zone { name: n, ..Default::default() });
                    zones.len() - 1
                }
            }
        };
        let mut temps: Vec<(usize, f32)> = Vec::new();
        let mut lims: Vec<(usize, f32)> = Vec::new();
        let mut why: Vec<(usize, u32)> = Vec::new();
        if let Some(t) = &c[0] {
            t.for_each(&mut self.buf, |n, v| temps.push((zone(n), kelvin_to_c(v))));
        }
        if let Some(t) = &c[1] {
            t.for_each(&mut self.buf, |n, v| lims.push((zone(n), v as f32)));
        }
        if let Some(t) = &c[2] {
            t.for_each(&mut self.buf, |n, v| why.push((zone(n), v as u32)));
        }
        for (i, v) in temps {
            zones[i].celsius = v;
        }
        for (i, v) in lims {
            zones[i].limit_pct = Some(v);
        }
        for (i, v) in why {
            zones[i].reasons = Some(v);
        }
        // Zones without a sane temperature (0 K, or the 27.85 °C some firmware hard-codes as
        // "no sensor") are left out.
        zones.retain(|z| z.celsius > 1.0 && z.celsius < 150.0 && (z.celsius - 27.85).abs() > 0.01);
        zones.sort_by(|a, b| b.celsius.total_cmp(&a.celsius));
        zones
    }
}

/// The counter reports kelvin (whole degrees on most machines).
pub fn kelvin_to_c(k: f64) -> f32 {
    (k - 273.15) as f32
}

/// "\_TZ.TZ00" -> "TZ00".
pub fn zone_name(inst: &str) -> String {
    inst.rsplit(['.', '\\']).next().unwrap_or(inst).trim_start_matches('_').to_string()
}

// ------------------------------------------------------------------ restart needed

fn reboot() -> Reboot {
    let mut r = Reboot::default();
    let marks = [
        (Why::Update, r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired"),
        (Why::Servicing, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending"),
    ];
    for (why, path) in marks {
        if let Some(k) = Key::open(HKEY_LOCAL_MACHINE, path) {
            r.reasons.push((why, k.written()));
        }
    }
    if let Some(k) = Key::open(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager") {
        // An empty multi-string is 2-4 bytes.
        r.file_ops = k.value_len("PendingFileRenameOperations").is_some_and(|n| n > 4);
    }
    // SAFETY: plain call.
    r.uptime = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names_read_like_people_say_them() {
        assert_eq!(app_name(r"C:#Program Files#Zoom#bin#Zoom.exe", false), "Zoom");
        assert_eq!(app_name(r"C:#Program Files (x86)#Microsoft#Edge#Application#msedge.exe", false), "Edge");
        assert_eq!(app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe", true), "Camera");
        assert_eq!(app_name("Microsoft.YourPhone_8wekyb3d8bbwe", true), "Your Phone");
        assert_eq!(app_name("MSTeams_8wekyb3d8bbwe", true), "Teams");
        assert_eq!(app_name("windows.immersivecontrolpanel_cw5n1h2txyewy", true), "Settings");
        assert_eq!(app_name("MicrosoftWindows.Client.CBS_cw5n1h2txyewy", true), "Windows");
    }

    #[test]
    fn in_use_sorts_first() {
        let mut v = vec![
            Use { app: "a".into(), start: 10, stop: Some(20) },
            Use { app: "b".into(), start: 30, stop: None },
            Use { app: "c".into(), start: 40, stop: Some(50) },
        ];
        sort_uses(&mut v);
        assert_eq!(v.iter().map(|u| u.app.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
    }

    #[test]
    fn filetime_to_unix() {
        assert_eq!(unix_from_filetime(0), None);
        assert_eq!(unix_from_filetime(116_444_736_000_000_000 + 10_000_000), Some(1));
    }

    #[test]
    fn zones_and_kelvin() {
        assert_eq!(zone_name(r"\_TZ.TZ00"), "TZ00");
        assert_eq!(zone_name("_TZ.THRM"), "THRM");
        assert!((kelvin_to_c(333.0) - 59.85).abs() < 0.01);
    }

    fn dev(can_ss: bool, runs_ss: bool, can_ssp: bool, runs_ssp: bool, speed: u8) -> UsbDev {
        UsbDev { can_ss, runs_ss, can_ssp, runs_ssp, speed, ..Default::default() }
    }

    #[test]
    fn slow_usb_ports() {
        // USB 3 drive on a USB 2 port.
        let d = dev(true, false, true, false, 2);
        assert!(usb_slow(&d));
        assert_eq!(usb_now_mbps(&d), 480.0);
        assert_eq!(usb_can_mbps(&d), 10_000.0);
        // 10 Gb/s drive on a 5 Gb/s port.
        assert!(usb_slow(&dev(true, true, true, false, 3)));
        // Keyboard at full speed: fine.
        let k = dev(false, false, false, false, 1);
        assert!(!usb_slow(&k));
        assert_eq!(speed_text(usb_now_mbps(&k)), ("12".into(), "Mb/s"));
        assert_eq!(speed_text(10_000.0), ("10".into(), "Gb/s"));
        assert_eq!(speed_text(1.5), ("1.5".into(), "Mb/s"));
    }
}
