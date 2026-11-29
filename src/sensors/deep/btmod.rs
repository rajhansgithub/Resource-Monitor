//! The Bluetooth helper module (`mod_bluetooth.exe`) from the app's side: find it, get it,
//! run it, read its lines.
//!
//! * Where: `<app>\modules\bluetooth\` (the installer's "Bluetooth extras" component), else
//!   `%LOCALAPPDATA%\ResourceMonitor\modules\bluetooth\` (downloaded from the Bluetooth page).
//! * Trust: CI builds the helper first and bakes its SHA-256 into this exe
//!   (`RESMON_MOD_BT_SHA256`). A file is only run, and a download only kept, when it matches.
//!   A self-update swaps the core exe only, so the old helper then mismatches and the
//!   matching one is fetched from the same release on the next read.
//! * Running: started on the Bluetooth reader thread when an Apple / Beats device is paired;
//!   a kill-on-close job object and its stdin pipe make it end with the app.

use std::collections::HashMap;
use std::io::BufRead;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::bluetooth::{BtDevice, Kind};

const EXE: &str = "mod_bluetooth.exe";
/// SHA-256 of the helper built with this exe (set by CI; absent in local builds).
const PINNED: Option<&str> = option_env!("RESMON_MOD_BT_SHA256");
/// A reading older than this is not shown (the buds went back in the closed case).
const FRESH: Duration = Duration::from_secs(90);
/// Wait between restarts of a helper that quit.
const RESTART: Duration = Duration::from_secs(60);

/// One device's levels from the helper.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub model: String,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub charging: bool,
    pub at: Instant,
}

fn installed_paths() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        v.push(dir.join("modules").join("bluetooth").join(EXE));
    }
    v.push(download_path());
    v
}

/// Where a download goes (`%LOCALAPPDATA%\ResourceMonitor\modules\bluetooth\`).
pub fn download_path() -> PathBuf {
    crate::util::data_dir().join("modules").join("bluetooth").join(EXE)
}

/// The file's SHA-256 matches the pinned one (any file when nothing is pinned: dev builds).
fn trusted(bytes: &[u8]) -> bool {
    match PINNED {
        Some(h) => crate::update::sha256_hex(bytes).eq_ignore_ascii_case(h.trim()),
        None => !bytes.is_empty(),
    }
}

/// A helper this build may run.
pub fn find() -> Option<PathBuf> {
    installed_paths().into_iter().find(|p| std::fs::read(p).is_ok_and(|b| trusted(&b)))
}

/// Some helper file exists (maybe from an older version).
pub fn any_installed() -> bool {
    installed_paths().iter().any(|p| p.exists())
}

/// The SHA-256 pinned in this build (None in local builds).
pub fn pinned() -> Option<&'static str> {
    PINNED.map(str::trim)
}

/// Error text of a build with no pinned hash (local builds).
pub const ERR_NO_PIN: &str = "This build has no pinned module hash (local build).";
/// Error text of a download whose SHA-256 did not match the pinned one.
pub const ERR_HASH: &str = "The download did not match this version's checksum.";

/// What is on disk, for the Modules page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileStatus {
    /// The file found first (the installer's copy wins, as in `find`).
    pub path: Option<PathBuf>,
    /// It matches this build's pinned hash (any file in a local build).
    pub trusted: bool,
    /// It is the installer's copy under `<app>\modules` (a standard user cannot delete it).
    pub installer: bool,
    pub size: u64,
    /// Its SHA-256 (lowercase hex).
    pub sha256: String,
}

/// The helper file's status. A file's hash is only computed again when its size or time
/// changed, so this is cheap to call every second while the Modules page is open.
pub fn file_status() -> FileStatus {
    type Key = (u64, Option<std::time::SystemTime>);
    static CACHE: Mutex<Vec<(PathBuf, Key, bool, String)>> = Mutex::new(Vec::new());
    let dl = download_path();
    let mut stale: Option<FileStatus> = None;
    for p in installed_paths() {
        let Ok(m) = std::fs::metadata(&p) else { continue };
        if !m.is_file() {
            continue;
        }
        let key: Key = (m.len(), m.modified().ok());
        let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let (ok, sha) = match c.iter().find(|x| x.0 == p && x.1 == key) {
            Some(x) => (x.2, x.3.clone()),
            None => {
                let bytes = std::fs::read(&p).unwrap_or_default();
                let v = (trusted(&bytes), crate::update::sha256_hex(&bytes).to_lowercase());
                c.retain(|x| x.0 != p);
                c.push((p.clone(), key, v.0, v.1.clone()));
                v
            }
        };
        let st = FileStatus { installer: p != dl, path: Some(p), trusted: ok, size: m.len(), sha256: sha };
        if st.trusted {
            return st;
        }
        stale.get_or_insert(st);
    }
    stale.unwrap_or_default()
}

/// Download progress 0..=1000 (per mille), and the phase: 0 idle, 1 downloading, 2 checking.
static PROGRESS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PHASE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The running download: (fraction 0..1 when the size is known, checking the hash now).
pub fn progress() -> (Option<f32>, bool) {
    use std::sync::atomic::Ordering::Relaxed;
    let p = PROGRESS.load(Relaxed);
    let frac = (p > 0).then(|| (p.min(1000) as f32) / 1000.0);
    (frac, PHASE.load(Relaxed) == 2)
}

/// Downloads the helper of this exact version from its GitHub release, checks the pinned
/// hash and saves it. Blocking (a few hundred KB): call off the UI thread.
pub fn download() -> Result<PathBuf, String> {
    use std::sync::atomic::Ordering::Relaxed;
    if PINNED.is_none() {
        return Err(ERR_NO_PIN.into());
    }
    let url = format!("https://github.com/{}/releases/download/v{}/{EXE}", crate::update::REPO, env!("CARGO_PKG_VERSION"));
    PROGRESS.store(0, Relaxed);
    PHASE.store(1, Relaxed);
    let got = crate::update::get(&url, "application/octet-stream", &|done, total| {
        if let Some(pm) = (done.min(total) * 1000).checked_div(total) {
            PROGRESS.store(pm.max(1) as u32, Relaxed);
        }
    });
    PHASE.store(2, Relaxed);
    let done = |r| {
        PHASE.store(0, Relaxed);
        PROGRESS.store(0, Relaxed);
        r
    };
    let bytes = match got {
        Ok(b) => b,
        Err(e) => return done(Err(e)),
    };
    if !trusted(&bytes) {
        // Never written to disk, so it never runs.
        return done(Err(ERR_HASH.into()));
    }
    let r = save(&bytes);
    if r.is_ok() {
        HOLD.store(false, Relaxed);
    }
    done(r)
}

fn save(bytes: &[u8]) -> Result<PathBuf, String> {
    let dst = download_path();
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = dst.with_extension("part");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    // A running old helper keeps its file open: move it aside first.
    let _ = std::fs::remove_file(dst.with_extension("old"));
    let _ = std::fs::rename(&dst, dst.with_extension("old"));
    std::fs::rename(&tmp, &dst).map_err(|e| e.to_string())?;
    Ok(dst)
}

/// Why the helper could not be removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveErr {
    /// Only the installer's copy is there (under Program Files: needs admin, and the
    /// installer owns it). Remove "Bluetooth extras" in Settings > Apps instead.
    Installer,
    /// Nothing to remove.
    Missing,
    /// The file system refused.
    Failed,
}

/// Stops the helper and deletes the downloaded copy. The installer's copy is left alone.
/// A running helper keeps its exe open, so the file is moved aside first (Windows allows
/// that) and deleted once the helper has quit.
pub fn remove() -> Result<(), RemoveErr> {
    use std::sync::atomic::Ordering::Relaxed;
    let dst = download_path();
    if !dst.exists() {
        return Err(if any_installed() { RemoveErr::Installer } else { RemoveErr::Missing });
    }
    let app_copy = installed_paths().into_iter().any(|p| p != dst && p.exists());
    // The reader thread stops the helper on its next beat (at most HELPER_POLL); with the
    // installer's copy still there, that one may keep running.
    HOLD.store(!app_copy, Relaxed);
    let old = dst.with_extension("old");
    let _ = std::fs::remove_file(&old);
    if std::fs::remove_file(&dst).is_err() {
        std::fs::rename(&dst, &old).map_err(|_| RemoveErr::Failed)?;
        let _ = std::thread::Builder::new().name("mod-remove".into()).spawn(move || {
            for _ in 0..40 {
                if std::fs::remove_file(&old).is_ok() || !old.exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
    set_available(find().is_some());
    Ok(())
}

/// The user's switch for the helper (`mod_bt_extras`); set from the settings.
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Set by `remove` until the next download: the helper must not start again.
static HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The helper process is running (kept by the reader thread; cheap to read).
static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The user's switch (`mod_bt_extras`).
pub fn enabled() -> bool {
    ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The helper may run: switched on and not just removed.
pub fn allowed() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    ENABLED.load(Relaxed) && !HOLD.load(Relaxed)
}

/// The helper process is running now.
pub fn running() -> bool {
    RUNNING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Download state for the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Get {
    #[default]
    Idle,
    Working,
    Done,
    /// Why, and when (shown for a minute).
    Failed(String, Instant),
}

pub type GetState = Arc<Mutex<Get>>;

/// Start a download on its own thread.
pub fn download_async(st: &GetState) {
    if let Ok(mut g) = st.lock() {
        if *g == Get::Working {
            return;
        }
        *g = Get::Working;
    }
    let st = st.clone();
    let _ = std::thread::Builder::new().name("mod-download".into()).spawn(move || {
        let r = match download() {
            Ok(_) => {
                set_available(true);
                Get::Done
            }
            Err(e) => {
                crate::util::diag(&format!("bluetooth module download: {e}"));
                Get::Failed(e, Instant::now())
            }
        };
        if let Ok(mut g) = st.lock() {
            *g = r;
        }
    });
}

/// An Apple / Beats device (what the helper reads).
pub fn is_apple(d: &BtDevice) -> bool {
    let n = d.name.to_lowercase();
    matches!(d.kind, Kind::Earbuds | Kind::Headphones | Kind::Headset) && (n.contains("airpods") || n.contains("beats"))
}

/// A trusted helper is installed (kept up to date by the reader thread; cheap to read).
pub static AVAILABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn available() -> bool {
    AVAILABLE.load(std::sync::atomic::Ordering::Relaxed)
}

fn set_available(v: bool) {
    AVAILABLE.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// The running helper and what it last said.
#[derive(Default)]
pub struct Helper {
    child: Option<Child>,
    job: Option<Job>,
    readings: Arc<Mutex<HashMap<String, Reading>>>,
    last_start: Option<Instant>,
    /// An old helper was found (after a self-update): fetch the matching one once.
    refetched: bool,
}

impl Helper {
    /// Runs the helper while `wanted` (an Apple device is paired) and allowed (switched
    /// on in Settings > Modules, not just removed), stops it otherwise.
    pub fn tick(&mut self, wanted: bool) {
        if !wanted || !allowed() {
            self.stop();
            return;
        }
        if let Some(c) = &mut self.child {
            if matches!(c.try_wait(), Ok(None)) {
                return;
            }
            self.child = None;
            RUNNING.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        if self.last_start.is_some_and(|t| t.elapsed() < RESTART) {
            return;
        }
        self.last_start = Some(Instant::now());
        let found = find();
        set_available(found.is_some());
        let path = match found {
            Some(p) => p,
            None if any_installed() && !self.refetched && PINNED.is_some() => {
                // Installed before, stale now: get the one that matches this version.
                self.refetched = true;
                match download() {
                    Ok(p) => {
                        set_available(true);
                        p
                    }
                    Err(e) => {
                        crate::util::diag(&format!("bluetooth module update: {e}"));
                        return;
                    }
                }
            }
            None => return,
        };
        self.start(path);
    }

    fn start(&mut self, path: PathBuf) {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let child = Command::new(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                crate::util::diag(&format!("bluetooth module: start failed: {e}"));
                return;
            }
        };
        if self.job.is_none() {
            self.job = Job::new();
        }
        if let Some(j) = &self.job {
            j.assign(&child);
        }
        if let Some(out) = child.stdout.take() {
            let readings = self.readings.clone();
            let _ = std::thread::Builder::new().name("mod-bluetooth".into()).spawn(move || {
                for line in std::io::BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    if let Some(r) = parse_line(&line) {
                        if let Ok(mut m) = readings.lock() {
                            m.insert(r.model.clone(), r);
                        }
                    }
                }
            });
        }
        self.child = Some(child);
        RUNNING.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            drop(c.stdin.take());
            let _ = c.kill();
            let _ = c.wait();
        }
        RUNNING.store(false, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut m) = self.readings.lock() {
            m.clear();
        }
    }

    /// Fresh readings.
    pub fn readings(&self) -> Vec<Reading> {
        self.readings.lock().map(|m| m.values().filter(|r| r.at.elapsed() < FRESH).cloned().collect()).unwrap_or_default()
    }

    pub fn running(&self) -> bool {
        self.child.is_some()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Puts per-bud levels on the paired Apple devices: by model family in the name
/// ("AirPods Pro", "AirPods Max", "Beats Fit Pro", ...), or the only reading to the only device.
pub fn apply(list: &mut [BtDevice], readings: &[Reading]) {
    let apples: Vec<usize> = (0..list.len()).filter(|&i| is_apple(&list[i])).collect();
    for i in &apples {
        let name = list[*i].name.to_lowercase();
        let hit = readings
            .iter()
            .filter(|r| family_match(&name, &r.model.to_lowercase()))
            .max_by_key(|r| r.at)
            .or_else(|| (apples.len() == 1 && readings.len() == 1).then(|| &readings[0]));
        if let Some(r) = hit {
            let d = &mut list[*i];
            d.left = r.left;
            d.right = r.right;
            d.case = r.case;
            d.charging = Some(r.charging);
            if d.battery.is_none() {
                d.battery = match (r.left, r.right) {
                    (Some(l), Some(r)) => Some(l.min(r)),
                    (l, r) => l.or(r),
                };
            }
        }
    }
}

/// The paired name belongs to the advertised model family.
fn family_match(name: &str, model: &str) -> bool {
    let has = |w: &str| name.contains(w);
    match model {
        "airpods pro" => has("airpods pro"),
        "airpods max" => has("airpods max"),
        "airpods" => has("airpods") && !has("pro") && !has("max"),
        m if m.starts_with("beats") || m.starts_with("powerbeats") => {
            // "Beats Fit Pro" matches "Rajhans's Beats Fit Pro".
            let key = m.trim_start_matches("beats ").trim();
            has("beats") && (key.is_empty() || has(key))
        }
        _ => false,
    }
}

/// One helper line: `{"kind":"apple","model":"AirPods Pro","left":95,...}`.
fn parse_line(line: &str) -> Option<Reading> {
    if json_str(line, "kind")? != "apple" {
        return None;
    }
    let num = |k: &str| json_raw(line, k).and_then(|v| v.parse::<u8>().ok()).filter(|&v| v <= 100);
    let yes = |k: &str| json_raw(line, k) == Some("true");
    Some(Reading {
        model: json_str(line, "model")?,
        left: num("left"),
        right: num("right"),
        case: num("case"),
        charging: yes("charging_left") || yes("charging_right"),
        at: Instant::now(),
    })
}

/// The raw value of a flat JSON key (number, bool, null).
fn json_raw<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\":");
    let i = s.find(&k)? + k.len();
    let rest = s[i..].trim_start();
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    Some(rest[..end].trim())
}

fn json_str(s: &str, key: &str) -> Option<String> {
    let v = json_raw(s, key)?;
    Some(v.strip_prefix('"')?.strip_suffix('"')?.to_string())
}

/// Kill-on-close job object: the helper dies when the app does, even on a crash.
struct Job(windows_sys::Win32::Foundation::HANDLE);

// SAFETY: a job handle may be used from any thread.
unsafe impl Send for Job {}

impl Job {
    fn new() -> Option<Self> {
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        // SAFETY: unnamed job, default security.
        let h = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if h.is_null() {
            return None;
        }
        // SAFETY: zeroed plain struct; size passed matches.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` is valid for the call.
        unsafe {
            SetInformationJobObject(h, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of_val(&info) as u32);
        }
        Some(Job(h))
    }

    fn assign(&self, c: &Child) {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: our job and the child's process handle.
        unsafe { windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(self.0, c.as_raw_handle() as _) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: closes the job once; with KILL_ON_JOB_CLOSE this ends the helper.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let r = parse_line(r#"{"v":1,"kind":"apple","model":"AirPods Pro","model_id":"0e20","left":95,"right":null,"case":55,"charging_left":false,"charging_right":true,"charging_case":false,"rssi":-50}"#).unwrap();
        assert_eq!((r.model.as_str(), r.left, r.right, r.case, r.charging), ("AirPods Pro", Some(95), None, Some(55), true));
        assert!(parse_line(r#"{"v":1,"kind":"hello"}"#).is_none());
    }

    #[test]
    fn families() {
        assert!(family_match("rajhans's airpods pro #2", "airpods pro"));
        assert!(!family_match("rajhans's airpods pro #2", "airpods"));
        assert!(family_match("airpods", "airpods"));
        assert!(family_match("beats fit pro", "beats fit pro"));
        assert!(!family_match("beats fit pro", "beats studio buds"));
    }

    #[test]
    fn applies() {
        let mut list = vec![BtDevice { name: "AirPods Pro #2".into(), kind: Kind::Earbuds, ..Default::default() }];
        let r = Reading { model: "AirPods Pro".into(), left: Some(95), right: Some(75), case: Some(55), charging: false, at: Instant::now() };
        apply(&mut list, &[r]);
        assert_eq!((list[0].left, list[0].right, list[0].case, list[0].battery), (Some(95), Some(75), Some(55), Some(75)));
    }
}
