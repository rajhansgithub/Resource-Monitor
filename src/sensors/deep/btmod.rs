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

fn download_path() -> PathBuf {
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
fn any_installed() -> bool {
    installed_paths().iter().any(|p| p.exists())
}

/// Downloads the helper of this exact version from its GitHub release, checks the pinned
/// hash and saves it. Blocking (a few hundred KB): call off the UI thread.
pub fn download() -> Result<PathBuf, String> {
    if PINNED.is_none() {
        return Err("This build has no pinned module hash (local build).".into());
    }
    let url = format!("https://github.com/{}/releases/download/v{}/{EXE}", crate::update::REPO, env!("CARGO_PKG_VERSION"));
    let bytes = crate::update::get(&url, "application/octet-stream", &|_, _| {})?;
    if !trusted(&bytes) {
        return Err("The download did not match this version's checksum.".into());
    }
    let dst = download_path();
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = dst.with_extension("part");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    // A running old helper keeps its file open: move it aside first.
    let _ = std::fs::remove_file(dst.with_extension("old"));
    let _ = std::fs::rename(&dst, dst.with_extension("old"));
    std::fs::rename(&tmp, &dst).map_err(|e| e.to_string())?;
    Ok(dst)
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
    /// Runs the helper while `wanted` (an Apple device is paired), stops it otherwise.
    pub fn tick(&mut self, wanted: bool) {
        if !wanted {
            self.stop();
            return;
        }
        if let Some(c) = &mut self.child {
            if matches!(c.try_wait(), Ok(None)) {
                return;
            }
            self.child = None;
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
    }

    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            drop(c.stdin.take());
            let _ = c.kill();
            let _ = c.wait();
        }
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
