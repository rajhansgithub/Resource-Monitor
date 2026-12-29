//! Data used per app, per day: who downloads and uploads the most.
//!
//! Source: Windows' own records (`ConnectionProfile.GetAttributedNetworkUsageAsync`, what
//! Settings > Data usage shows). No admin, no driver, nothing running in between: Windows
//! counts all the time and keeps about 60 days, so the first read already has history and
//! data moved while this app was closed is there too.
//!
//! A read takes 0.2 to 9 s and loads WinRT, so it happens in a short-lived copy of the app
//! (`ResourceMonitor.exe --app-usage`): it brings `app-usage.tsv` up to date and exits. Only
//! that copy writes the file; the app reads it. The file keeps days for good, past Windows' 60.
//!
//! What the numbers are: every byte an app moved over any network, home network included
//! (a NAS, a remote desktop in the next room), so the sum is not the internet provider's
//! number. An app behind a VPN may be counted once for itself and once for the VPN program.
//! Windows names apps by path or package; versions of one program are joined by file name.

use crate::usage::{self, Day};
use crate::util::wide;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Days asked for on the first read; Windows refuses starts more than 60 days back.
const BACK_DAYS: usize = 59;
/// The helper gives up (keeping what it has) after this long.
const HELPER_MAX: Duration = Duration::from_secs(240);
/// Key and name of everything Windows itself moved.
const WINDOWS: (&str, &str) = ("windows", "Windows");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppInfo {
    /// Joins the versions and copies of one program: file name or package name, lower case.
    pub key: String,
    pub name: String,
    /// `C:\...\app.exe`, for its icon ("" = none).
    pub path: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bytes {
    pub down: u64,
    pub up: u64,
}

impl Bytes {
    pub fn total(self) -> u64 {
        self.down.saturating_add(self.up)
    }
    fn add(&mut self, o: Bytes) {
        self.down = self.down.saturating_add(o.down);
        self.up = self.up.saturating_add(o.up);
    }
}

/// One app over a span of days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Index into `Store::apps`.
    pub app: usize,
    pub b: Bytes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Total,
    Down,
    Up,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    pub apps: Vec<AppInfo>,
    pub days: BTreeMap<Day, BTreeMap<usize, Bytes>>,
    /// Unix seconds of the last read (0 = never).
    pub read_at: u64,
    /// Local day of the last read: it and the day before are read again next time.
    read_day: Day,
    /// Oldest day read so far; an interrupted first read goes on from here.
    oldest: Day,
}

impl Store {
    fn parse(txt: &str) -> Store {
        let mut s = Store::default();
        for line in txt.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f[..] {
                ["r", at, day, oldest] => {
                    s.read_at = at.parse().unwrap_or(0);
                    s.read_day = day.parse().unwrap_or(0);
                    s.oldest = oldest.parse().unwrap_or(0);
                }
                ["a", key, name, path] => s.apps.push(AppInfo { key: key.into(), name: name.into(), path: path.into() }),
                ["d", day, app, down, up] => {
                    let (Ok(day), Ok(app), Ok(down), Ok(up)) = (day.parse::<Day>(), app.parse::<usize>(), down.parse(), up.parse()) else { continue };
                    if app < s.apps.len() {
                        s.days.entry(day).or_default().insert(app, Bytes { down, up });
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn write(&self) -> String {
        let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
        let mut o = format!("r\t{}\t{}\t{}\n", self.read_at, self.read_day, self.oldest);
        for a in &self.apps {
            o += &format!("a\t{}\t{}\t{}\n", clean(&a.key), clean(&a.name), clean(&a.path));
        }
        for (d, m) in &self.days {
            for (a, b) in m {
                o += &format!("d\t{d}\t{a}\t{}\t{}\n", b.down, b.up);
            }
        }
        o
    }

    fn app_index(&mut self, a: AppInfo) -> usize {
        match self.apps.iter().position(|x| x.key == a.key) {
            Some(i) => {
                // A program still on disk knows its name and icon better than a removed version did.
                if !a.path.is_empty() {
                    self.apps[i] = a;
                }
                i
            }
            None => {
                self.apps.push(a);
                self.apps.len() - 1
            }
        }
    }

    /// First day the next read asks for again: Windows still books bytes to it (0 = all).
    fn recheck(&self) -> Day {
        if self.read_day == 0 {
            0
        } else {
            usage::prev_day(self.read_day)
        }
    }

    /// Days the next read asks Windows for, newest first.
    fn days_due(&self, today: Day) -> Vec<Day> {
        let recheck = self.recheck();
        let mut out = Vec::new();
        let mut d = today;
        for _ in 0..=BACK_DAYS {
            if d >= recheck || self.oldest == 0 || d < self.oldest {
                out.push(d);
            }
            d = usage::prev_day(d);
        }
        out
    }

    /// Every app that moved data in the last `n` days up to `today`, biggest first.
    pub fn top(&self, today: Day, n: usize, sort: Sort) -> Vec<Row> {
        let from = first_day(today, n);
        let mut m: HashMap<usize, Bytes> = HashMap::new();
        for day in self.days.range(from..=today).map(|x| x.1) {
            for (a, b) in day {
                m.entry(*a).or_default().add(*b);
            }
        }
        let mut v: Vec<Row> = m.into_iter().map(|(app, b)| Row { app, b }).filter(|r| r.b.total() > 0).collect();
        let by = |r: &Row| match sort {
            Sort::Total => r.b.total(),
            Sort::Down => r.b.down,
            Sort::Up => r.b.up,
        };
        v.sort_by(|x, y| by(y).cmp(&by(x)).then(y.b.total().cmp(&x.b.total())).then(x.app.cmp(&y.app)));
        v
    }

    /// The last `n` days up to `today`, oldest first: (day, everything, `app`).
    pub fn series(&self, today: Day, n: usize, app: Option<usize>) -> Vec<(Day, Bytes, Bytes)> {
        let mut v = Vec::with_capacity(n);
        let mut d = today;
        for _ in 0..n {
            let mut all = Bytes::default();
            let mut one = Bytes::default();
            if let Some(m) = self.days.get(&d) {
                m.values().for_each(|b| all.add(*b));
                one = app.and_then(|a| m.get(&a)).copied().unwrap_or_default();
            }
            v.push((d, all, one));
            d = usage::prev_day(d);
        }
        v.reverse();
        v
    }
}

/// First of the last `n` days (`n` = 1: today).
fn first_day(today: Day, n: usize) -> Day {
    (1..n).fold(today, |d, _| usage::prev_day(d))
}

pub fn sum(rows: &[Row]) -> Bytes {
    rows.iter().fold(Bytes::default(), |mut a, r| {
        a.add(r.b);
        a
    })
}

// ---- names -------------------------------------------------------------------------------------

/// What Windows' id for an app says: its key, a name to fall back on, and the path as Windows
/// writes it (`\device\harddiskvolume3\...`; "" for packages and Windows itself).
fn classify(id: &str) -> (String, String, String) {
    let own = |k: &str, n: &str| (k.to_string(), n.to_string(), String::new());
    let low = id.trim().to_lowercase();
    // "Activity attributed to the system is reported with an empty string" (AttributedNetworkUsage docs).
    if low.is_empty() || low == "system" {
        return own(WINDOWS.0, WINDOWS.1);
    }
    if let Some(rest) = low.strip_prefix("system\\") {
        return if rest.starts_with("smb") { own("smb", "File sharing") } else { own(WINDOWS.0, WINDOWS.1) };
    }
    // A service, written as `...\svchost.exe [name]`.
    let (path, service) = match (id.trim().rfind(" ["), low.ends_with(']')) {
        (Some(i), true) => (id.trim()[..i].trim_end(), Some(low[i + 2..low.len() - 1].to_string())),
        _ => (id.trim(), None),
    };
    if let Some(s) = service {
        if low.contains("svchost.exe") {
            return if ["wuauserv", "dosvc", "bits", "usosvc"].contains(&s.as_str()) { own("windows update", "Windows Update") } else { own(WINDOWS.0, WINDOWS.1) };
        }
    }
    if path.contains('\\') {
        let file = path.rsplit('\\').next().unwrap_or(path);
        let stem = crate::sensors::appname::bare(file);
        if stem.eq_ignore_ascii_case("svchost") {
            return own(WINDOWS.0, WINDOWS.1);
        }
        let stem = unversioned(stem);
        // The Claude desktop app and Claude Code are both claude.exe: the desktop app is the one
        // in a package folder or in its installer's own folder.
        if stem.eq_ignore_ascii_case("claude") && !low.contains("\\windowsapps\\") && !low.contains("\\anthropicclaude\\") {
            return ("claude code".into(), "Claude Code".into(), path.to_string());
        }
        // `...\AppData\Local\Discord\Update.exe` is Discord's own updater.
        if stem.eq_ignore_ascii_case("update") {
            let mut up = path.rsplit('\\').skip(1);
            if let (Some(app), true) = (up.next(), up.next().is_some_and(|x| x.eq_ignore_ascii_case("local")) && !low.contains("\\temp\\")) {
                return own(&app.to_lowercase(), app);
            }
        }
        // The AMD driver's service and installer.
        if ["atiesrxx", "atisetup"].contains(&stem.to_lowercase().as_str()) {
            return own("amd driver", "AMD driver");
        }
        return (stem.to_lowercase(), stem.to_string(), path.to_string());
    }
    // A package family name: `Publisher.AppName_hash`.
    let family = path.split('_').next().unwrap_or(path);
    let last = family.rsplit('.').next().unwrap_or(family);
    // Parts of Windows that come as packages.
    match last.to_lowercase().as_str() {
        "cbs" | "oobe" | "cloudexperiencehost" | "contentdeliverymanager" | "lockapp" | "startexperiencesapp" => return own(WINDOWS.0, WINDOWS.1),
        "immersivecontrolpanel" => return own("immersivecontrolpanel", "Windows Settings"),
        "desktopappinstaller" => return own("desktopappinstaller", "App Installer"),
        "gamingapp" => return own("gamingapp", "Xbox"),
        "yourphone" => return own("yourphone", "Phone Link"),
        "windowsstore" => return own("windowsstore", "Microsoft Store"),
        "outlookforwindows" => return own("outlookforwindows", "Outlook"),
        "msteams" => return own("msteams", "Microsoft Teams"),
        "microsoftofficehub" => return own("microsoftofficehub", "Microsoft 365"),
        "zunemusic" => return own("zunemusic", "Media Player"),
        _ => {}
    }
    (last.to_lowercase(), spaced(last), String::new())
}

/// A downloaded file's name without its version: "claude-2.1.312-win32-x64" is "claude".
fn unversioned(stem: &str) -> &str {
    let b = stem.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    for (i, _) in stem.match_indices(['-', '_', ' ']).filter(|x| x.0 > 0) {
        let from = i + 1 + matches!(b.get(i + 1), Some(b'v' | b'V')) as usize;
        let to = (from..b.len()).find(|&k| !digit(k)).unwrap_or(b.len());
        if to > from && b.get(to) == Some(&b'.') && digit(to + 1) {
            return &stem[..i];
        }
    }
    stem
}

/// "CrossDevice" reads "Cross Device"; "YourPhone2" and "OBSStudio" keep their runs.
fn spaced(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut o = String::with_capacity(s.len() + 4);
    for (i, &ch) in c.iter().enumerate() {
        let after_low = i > 0 && c[i - 1].is_lowercase();
        let ends_run = i > 0 && c[i - 1].is_uppercase() && c.get(i + 1).is_some_and(|n| n.is_lowercase());
        if ch.is_uppercase() && (after_low || ends_run) {
            o.push(' ');
        }
        o.push(ch);
    }
    o
}

/// `\device\harddiskvolume3\x` to `C:\x` with this PC's drive table (device in lower case, "C:").
fn dos_path(p: &str, drives: &[(String, String)]) -> Option<String> {
    drives.iter().find_map(|(dev, letter)| {
        let head = p.get(..dev.len())?;
        let rest = p.get(dev.len()..)?;
        // The backslash keeps volume3 from matching volume31.
        (head.eq_ignore_ascii_case(dev) && rest.starts_with('\\')).then(|| format!("{letter}{rest}"))
    })
}

/// Every drive letter with the device behind it.
fn drives() -> Vec<(String, String)> {
    use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;
    (b'A'..=b'Z')
        .filter_map(|l| {
            let letter = format!("{}:", l as char);
            let mut buf = [0u16; 512];
            // SAFETY: NUL-terminated name, buffer with its own length.
            let n = unsafe { QueryDosDeviceW(wide(&letter).as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
            (n > 0).then(|| (crate::util::from_wide(&buf).to_lowercase(), letter))
        })
        .collect()
}

// ---- the helper (its own process) ---------------------------------------------------------------

fn file() -> PathBuf {
    crate::util::data_dir().join("app-usage.tsv")
}

fn load(p: &Path) -> Store {
    std::fs::read_to_string(p).map(|t| Store::parse(&t)).unwrap_or_default()
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Local midnight starting `d`, in 100 ns since 1601 (what WinRT's DateTime counts).
fn midnight(d: Day) -> Option<i64> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let (y, m, day) = usage::ymd(d);
    // SAFETY: plain structs in and out.
    unsafe {
        let mut l: SYSTEMTIME = std::mem::zeroed();
        (l.wYear, l.wMonth, l.wDay) = (y as u16, m as u16, day as u16);
        let mut u: SYSTEMTIME = std::mem::zeroed();
        let mut f: FILETIME = std::mem::zeroed();
        (TzSpecificLocalTimeToSystemTime(std::ptr::null(), &l, &mut u) != 0 && SystemTimeToFileTime(&u, &mut f) != 0)
            .then(|| ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64)
    }
}

fn filetime_now() -> i64 {
    // 11 644 473 600 s from 1601 to 1970.
    let d = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (d.as_nanos() / 100) as i64 + 116_444_736_000_000_000
}

mod winrt {
    use super::Bytes;
    use windows::Foundation::DateTime;
    use windows::Networking::Connectivity::{ConnectionProfile, NetworkInformation, NetworkUsageStates};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    pub struct Source {
        profiles: Vec<ConnectionProfile>,
    }

    impl Source {
        /// The network profiles that hold any data in `from..to`: an old PC keeps dozens of
        /// empty ones, and every one costs a query per day.
        pub fn open(from: i64, to: i64) -> windows::core::Result<Source> {
            // SAFETY: once, on this process's only thread; it exits without uninitialising.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
            let mut s = Source { profiles: NetworkInformation::GetConnectionProfiles()?.into_iter().collect() };
            let mut err = None;
            let total = s.profiles.len();
            s.profiles.retain(|p| match one(p, from, to) {
                Ok(v) => !v.is_empty(),
                Err(e) => {
                    err = Some(e);
                    false
                }
            });
            match err {
                Some(e) if s.profiles.is_empty() && total > 0 => Err(e),
                _ => Ok(s),
            }
        }

        /// (Windows' id, bytes) of every app in `from..to`, one row per profile.
        pub fn read(&self, from: i64, to: i64) -> windows::core::Result<Vec<(String, Bytes)>> {
            let mut v = Vec::new();
            for p in &self.profiles {
                v.extend(one(p, from, to)?);
            }
            Ok(v)
        }
    }

    fn one(p: &ConnectionProfile, from: i64, to: i64) -> windows::core::Result<Vec<(String, Bytes)>> {
        let list = p.GetAttributedNetworkUsageAsync(DateTime { UniversalTime: from }, DateTime { UniversalTime: to }, NetworkUsageStates::default())?.get()?;
        list.into_iter().map(|u| Ok((u.AttributionId()?.to_string_lossy(), Bytes { down: u.BytesReceived()?, up: u.BytesSent()? }))).collect()
    }
}

/// Resolves ids to apps, each id once.
struct Namer {
    drives: Vec<(String, String)>,
    known: HashMap<String, AppInfo>,
}

impl Namer {
    fn app(&mut self, id: &str) -> AppInfo {
        if let Some(a) = self.known.get(id) {
            return a.clone();
        }
        let (key, mut name, dev) = classify(id);
        let mut path = String::new();
        if let Some(p) = dos_path(&dev, &self.drives).filter(|p| Path::new(p).is_file()) {
            if let Some(n) = crate::sensors::appname::describe_file(&p) {
                name = n;
            }
            path = p;
        }
        let a = AppInfo { key, name, path };
        self.known.insert(id.to_string(), a.clone());
        a
    }
}

/// `--app-usage`: bring the file up to date. Exit code 0 = done, 1 = Windows would not say.
/// With `--check` it also compares the last 7 days read day by day with one 7-day read.
pub fn run_helper(check: bool) -> i32 {
    let t0 = Instant::now();
    let today = usage::today();
    let now = filetime_now();
    let mut s = load(&file());
    let recheck = s.recheck();
    let due = s.days_due(today);
    let Some(from) = due.last().and_then(|d| midnight(*d)) else { return 1 };
    let src = match winrt::Source::open(from, now) {
        Ok(x) => x,
        Err(e) => {
            crate::util::diag(&format!("app usage: {e}"));
            return 1;
        }
    };
    let mut names = Namer { drives: drives(), known: HashMap::new() };
    let mut end = now;
    let mut next: Option<Day> = None;
    for (i, &d) in due.iter().enumerate() {
        // Days due can have a gap (recent ones, then the rest of an interrupted first read).
        if next != Some(d) && i > 0 {
            end = midnight(next_day(d)).unwrap_or(end);
        }
        let Some(start) = midnight(d) else { continue };
        match src.read(start, end) {
            Ok(rows) => {
                let mut m: BTreeMap<usize, Bytes> = BTreeMap::new();
                for (id, b) in rows {
                    if b.total() > 0 {
                        let a = names.app(&id);
                        m.entry(s.app_index(a)).or_default().add(b);
                    }
                }
                s.days.insert(d, m);
            }
            Err(e) => {
                crate::util::diag(&format!("app usage {d}: {e}"));
                return 1;
            }
        }
        if s.oldest == 0 || d < s.oldest {
            s.oldest = d;
        }
        end = start;
        next = Some(usage::prev_day(d));
        // Today first, then the week: the page fills while the rest is read.
        let late = t0.elapsed() > HELPER_MAX;
        if i == 0 || i == 6 || i + 1 == due.len() || late {
            // The marker moves once every day since the last read is in; the rest of a first
            // read is found by `oldest`.
            if !due[i + 1..].iter().any(|x| recheck > 0 && *x >= recheck) {
                s.read_at = unix_now();
                s.read_day = today;
            }
            if crate::util::write_atomic(&file(), s.write().as_bytes()).is_err() {
                return 1;
            }
        }
        if late {
            break;
        }
    }
    if check {
        let week = first_day(today, 7);
        let one: Bytes = midnight(week).and_then(|f| src.read(f, now).ok()).unwrap_or_default().iter().fold(Bytes::default(), |mut a, x| {
            a.add(x.1);
            a
        });
        let days = sum(&s.top(today, 7, Sort::Total));
        crate::util::diag(&format!(
            "app usage check: {} days in {} ms; 7 days by day {} / {} MB, at once {} / {} MB",
            due.len(),
            t0.elapsed().as_millis(),
            days.down / 1_000_000,
            days.up / 1_000_000,
            one.down / 1_000_000,
            one.up / 1_000_000
        ));
    }
    0
}

fn next_day(d: Day) -> Day {
    let (y, m, day) = usage::ymd(d);
    // The first of a later month whose previous day is `d`, else simply the next number
    // (`prev_day` takes a December 32 for the day after the 31st, so that one is tried last).
    [usage::day(y + 1, 1, 1), usage::day(y, m + 1, 1)].into_iter().find(|n| usage::prev_day(*n) == d).unwrap_or(usage::day(y, m, day + 1))
}

// ---- in the app ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Reading,
    /// The last read failed (kept until one works).
    Failed,
}

#[derive(Default)]
struct Shared {
    store: Option<Arc<Store>>,
    status: Status,
    /// Goes up whenever `store` or `status` changes.
    version: u32,
    tried: Option<Instant>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { store: None, status: Status::Idle, version: 0, tried: None });

fn shared() -> std::sync::MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Built-in figures for screenshots and tests (`RESMON_INSIGHTS_DEMO`).
pub fn demo() -> Store {
    // (name, MB down a day, MB up a day, how uneven its days are)
    const APPS: [(&str, u64, u64, u64); 12] = [
        ("Remote desktop", 16_000, 210, 30),
        ("Steam", 5_200, 30, 90),
        ("Google Chrome", 2_600, 340, 20),
        ("Windows Update", 900, 50, 80),
        ("OneDrive", 220, 1_500, 50),
        ("Discord", 420, 310, 30),
        ("Claude", 310, 120, 30),
        ("Spotify", 260, 10, 20),
        ("Windows", 200, 90, 40),
        ("OpenVPN Daemon", 180, 40, 60),
        ("File sharing", 90, 160, 70),
        ("Zoom Workplace", 60, 45, 95),
    ];
    let today = usage::today();
    let mut s = Store { read_at: unix_now(), read_day: today, ..Default::default() };
    s.apps = APPS.iter().map(|a| AppInfo { key: a.0.to_lowercase(), name: a.0.into(), path: String::new() }).collect();
    let mut seed = 11u64;
    let mut d = today;
    for _ in 0..=BACK_DAYS {
        let day = s.days.entry(d).or_default();
        for (i, a) in APPS.iter().enumerate() {
            seed = seed * 16_807 % 2_147_483_647;
            let pct = 100 - a.3 + seed % (2 * a.3 + 1);
            day.insert(i, Bytes { down: a.1 * pct * 10_000, up: a.2 * pct * 10_000 });
        }
        s.oldest = d;
        d = usage::prev_day(d);
    }
    s
}

/// The biggest apps today for the tray popup, worked out again only when the data changes.
pub fn top_today(n: usize) -> Vec<(AppInfo, Bytes)> {
    type Kept = Option<(u32, Day, usize, Vec<(AppInfo, Bytes)>)>;
    static KEPT: Mutex<Kept> = Mutex::new(None);
    let (store, _, version) = get();
    let today = usage::today();
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    match &*k {
        Some((v, d, m, rows)) if (*v, *d, *m) == (version, today, n) => rows.clone(),
        _ => {
            let rows: Vec<_> = store.top(today, 1, Sort::Total).into_iter().take(n).map(|r| (store.apps[r.app].clone(), r.b)).collect();
            *k = Some((version, today, n, rows.clone()));
            rows
        }
    }
}

/// What is known now, without waiting for anything: (data, status, version).
pub fn get() -> (Arc<Store>, Status, u32) {
    if crate::insights::view::demo() != crate::insights::view::Demo::Off {
        static DEMO: std::sync::OnceLock<Arc<Store>> = std::sync::OnceLock::new();
        return (DEMO.get_or_init(|| Arc::new(demo())).clone(), Status::Idle, 1);
    }
    let g = shared();
    (g.store.clone().unwrap_or_default(), g.status, g.version)
}

/// Read again when the data is older than `max_age`. Returns at once; the work is on a thread
/// and in the helper process, and `get` changes when it is in.
pub fn refresh(max_age: Duration) {
    if crate::insights::view::demo() != crate::insights::view::Demo::Off {
        return;
    }
    {
        let mut g = shared();
        if g.status == Status::Reading || g.tried.is_some_and(|t| t.elapsed() < max_age) {
            return;
        }
        g.status = Status::Reading;
        g.tried = Some(Instant::now());
        g.version += 1;
    }
    let spawned = std::thread::Builder::new().name("app-usage".into()).spawn(move || {
        let mut seen = None;
        let take = |seen: &mut Option<std::time::SystemTime>| {
            let at = std::fs::metadata(file()).and_then(|m| m.modified()).ok();
            if at.is_some() && at != *seen {
                *seen = at;
                let s = Arc::new(load(&file()));
                let mut g = shared();
                g.store = Some(s);
                g.version += 1;
            }
        };
        take(&mut seen);
        let fresh = shared().store.as_ref().is_some_and(|s| unix_now().saturating_sub(s.read_at) < max_age.as_secs() && s.read_day == usage::today() && s.days_due(s.read_day).len() <= 2);
        let ok = fresh || helper(|| take(&mut seen));
        take(&mut seen);
        let mut g = shared();
        g.status = if ok { Status::Idle } else { Status::Failed };
        g.version += 1;
    });
    if spawned.is_err() {
        shared().status = Status::Failed;
    }
}

/// Runs the helper to its end, calling `beat` twice a second. True when it finished well.
fn helper(mut beat: impl FnMut()) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL: u32 = 0x4000;
    let Ok(exe) = std::env::current_exe() else { return false };
    let Ok(mut c) = std::process::Command::new(exe).arg("--app-usage").creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL).spawn() else { return false };
    let t = Instant::now();
    loop {
        match c.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) if t.elapsed() < HELPER_MAX + Duration::from_secs(30) => std::thread::sleep(Duration::from_millis(500)),
            _ => {
                let _ = c.kill();
                let _ = c.wait();
                return false;
            }
        }
        beat();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: Day = 20261223;

    fn store() -> Store {
        let mut s = Store { read_at: 5, read_day: TODAY, oldest: 20261025, ..Default::default() };
        for (n, p) in [("Google Chrome", "C:\\c\\chrome.exe"), ("Resilio Sync", ""), ("Windows", "")] {
            s.apps.push(AppInfo { key: n.to_lowercase(), name: n.into(), path: p.into() });
        }
        let b = |down, up| Bytes { down, up };
        s.days.insert(TODAY, [(0, b(500, 20)), (1, b(1, 300))].into());
        s.days.insert(20261222, [(2, b(900, 0))].into());
        s.days.insert(20261130, [(1, b(0, 9000))].into());
        s
    }

    #[test]
    fn file_round_trip() {
        let s = store();
        assert_eq!(Store::parse(&s.write()), s);
        assert_eq!(Store::parse("junk\nd\t1\t0\t1\t1\n"), Store::default(), "a row for an app that is not there is dropped");
    }

    #[test]
    fn top_by_range_and_sort() {
        let s = store();
        let names = |v: Vec<Row>| v.iter().map(|r| s.apps[r.app].name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(s.top(TODAY, 1, Sort::Total)), ["Google Chrome", "Resilio Sync"]);
        assert_eq!(names(s.top(TODAY, 1, Sort::Up)), ["Resilio Sync", "Google Chrome"]);
        assert_eq!(names(s.top(TODAY, 7, Sort::Down)), ["Windows", "Google Chrome", "Resilio Sync"]);
        assert_eq!(names(s.top(TODAY, 30, Sort::Total))[0], "Resilio Sync");
        assert_eq!(sum(&s.top(TODAY, 7, Sort::Total)), Bytes { down: 1401, up: 320 });
        let v = s.series(TODAY, 30, Some(1));
        assert_eq!((v.len(), v[29].0, v[29].1.total(), v[29].2.up), (30, TODAY, 821, 300));
        assert_eq!((v[6].0, v[6].2.up), (20261130, 9000));
    }

    /// Ids as Windows wrote them on a real PC (2026-12-23).
    #[test]
    fn ids_become_apps() {
        let k = |id: &str| {
            let (k, n, _) = classify(id);
            (k, n)
        };
        let is = |k: &str, n: &str| (k.to_string(), n.to_string());
        assert_eq!(k(""), is("windows", "Windows"));
        assert_eq!(k("System"), is("windows", "Windows"));
        assert_eq!(k("System\\IPv6 Control Message"), is("windows", "Windows"));
        assert_eq!(k("System\\SMB"), is("smb", "File sharing"));
        assert_eq!(k("Claude_pzs8sxrjxfjjc"), is("claude", "Claude"));
        assert_eq!(k("MicrosoftWindows.CrossDevice_cw5n1h2txyewy"), is("crossdevice", "Cross Device"));
        assert_eq!(k("\\Device\\HarddiskVolume3\\Windows\\explorer.exe"), is("explorer", "explorer"));
        assert_eq!(k("MicrosoftWindows.Client.CBS_cw5n1h2txyewy"), is("windows", "Windows"));
        assert_eq!(k("windows.immersivecontrolpanel_cw5n1h2txyewy").1, "Windows Settings");
        let f = |n: &str| k(&format!("\\device\\harddiskvolume3\\dl\\{n}.exe"));
        assert_eq!(f("claude-2.1.312-win32-x64"), is("claude code", "Claude Code"));
        let c = |p: &str| k(&format!("\\device\\harddiskvolume3\\{p}\\claude.exe")).0;
        assert_eq!(c("users\\x\\.local\\bin"), "claude code");
        assert_eq!(c("program files\\windowsapps\\claude_1.2.3.0_x64__pzs8sxrjxfjjc\\app"), "claude");
        assert_eq!(c("users\\x\\appdata\\local\\anthropicclaude\\app-1.2.3"), "claude");
        let u = |p: &str| k(&format!("\\device\\harddiskvolume3\\users\\x\\appdata\\local\\{p}\\update.exe"));
        assert_eq!(u("Discord"), is("discord", "Discord"));
        assert_eq!(u("temp\\setup").0, "update");
        assert_eq!(u("temp").0, "update");
        assert_eq!(f("cg-artist-file-browser-v1.19.0-portable").0, "cg-artist-file-browser");
        assert_eq!(f("git-remote-https"), is("git-remote-https", "git-remote-https"));
        assert_eq!(f("tool-2024"), is("tool-2024", "tool-2024"));
        // Two versions of Discord are one app.
        let d = |v: &str| k(&format!("\\device\\harddiskvolume3\\users\\x\\appdata\\local\\discord\\app-{v}\\discord.exe"));
        assert_eq!(d("1.0.9270"), d("1.0.9275"));
        assert_eq!(k("\\device\\harddiskvolume3\\windows\\system32\\svchost.exe [DoSvc]"), is("windows update", "Windows Update"));
        assert_eq!(k("\\device\\harddiskvolume3\\windows\\system32\\svchost.exe [Dnscache]"), is("windows", "Windows"));
    }

    #[test]
    fn device_paths_become_drive_paths() {
        let d = vec![("\\device\\harddiskvolume3".to_string(), "C:".to_string()), ("\\device\\harddiskvolume31".to_string(), "E:".to_string())];
        assert_eq!(dos_path("\\Device\\HarddiskVolume3\\Windows\\a.exe", &d).as_deref(), Some("C:\\Windows\\a.exe"));
        assert_eq!(dos_path("\\device\\harddiskvolume31\\b.exe", &d).as_deref(), Some("E:\\b.exe"));
        assert_eq!(dos_path("\\device\\harddiskvolume9\\b.exe", &d), None);
    }

    #[test]
    fn reads_only_what_is_due() {
        let first = Store::default().days_due(TODAY);
        assert_eq!((first.len(), first[0], first[59]), (60, TODAY, 20261025));
        // Up to date: today and yesterday again (Windows books late).
        assert_eq!(store().days_due(TODAY), [TODAY, 20261222]);
        // Three days off: those, the day of the last read and the one before it.
        let s = Store { read_day: 20261220, ..store() };
        assert_eq!(s.days_due(TODAY), [TODAY, 20261222, 20261221, 20261220, 20261219]);
        // A first read that was cut short goes on where it stopped.
        let s = Store { oldest: 20261217, ..store() };
        let v = s.days_due(TODAY);
        assert_eq!((v[0], v[1], v[2], v.len()), (TODAY, 20261222, 20261216, 2 + 53));
        assert_eq!(next_day(20261231), 20270101);
        assert_eq!(next_day(20280228), 20280229);
        assert_eq!(next_day(20261130), 20261201);
    }

    #[test]
    fn midnights_are_a_day_apart() {
        let h = (midnight(20261223).unwrap() - midnight(20261222).unwrap()) / 36_000_000_000;
        assert!((23..=25).contains(&h), "{h} h");
        assert!(midnight(usage::today()).unwrap() <= filetime_now());
    }

    #[test]
    fn package_names_are_spaced() {
        assert_eq!(spaced("CrossDevice"), "Cross Device");
        assert_eq!(spaced("OBSStudio"), "OBS Studio");
        assert_eq!(spaced("Claude"), "Claude");
    }
}
