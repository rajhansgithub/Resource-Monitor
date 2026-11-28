//! Small Win32 helpers shared by the UI modules.

use std::path::PathBuf;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// UTF-16, NUL-terminated.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub fn data_dir() -> PathBuf {
    let d = match portable_dir() {
        Some(p) => p.clone(),
        None => installed_data_dir(),
    };
    let _ = std::fs::create_dir_all(&d);
    d
}

/// `%LOCALAPPDATA%\ResourceMonitor`: the installed app's data (not created here).
fn installed_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir())
        .join("ResourceMonitor")
}

pub fn legacy_dir() -> Option<PathBuf> {
    if is_portable() {
        return None;
    }
    std::env::var_os("LOCALAPPDATA").map(|b| PathBuf::from(b).join("WindowsNetworkMonitor"))
}

/// Portable copy: the exe's name contains "portable" (`ResourceMonitor-Portable.exe`). It keeps its data in
/// `<exe name>-data` beside the exe and never touches the installed app: not its data, autostart entry,
/// shortcuts or updates, and it runs next to it (own single-instance lock).
pub fn portable_dir() -> Option<&'static PathBuf> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        portable_dir_for(&exe)
    })
    .as_ref()
}

fn portable_dir_for(exe: &std::path::Path) -> Option<PathBuf> {
    let stem = exe.file_stem()?.to_string_lossy().into_owned();
    stem.to_ascii_lowercase().contains("portable").then(|| exe.with_file_name(format!("{stem}-data")))
}

pub fn is_portable() -> bool {
    portable_dir().is_some()
}

/// First start of a portable copy: start from a copy of the installed app's settings and history, so it
/// looks like the real thing. The installed files are only read.
pub fn seed_portable() {
    let Some(dir) = portable_dir() else { return };
    let mark = dir.join("seeded.txt");
    if mark.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    let src = installed_data_dir();
    for f in ["settings.ini", "usage.csv", "insights.json", "achievements.json"] {
        let to = dir.join(f);
        if !to.exists() {
            let _ = std::fs::copy(src.join(f), &to);
        }
    }
    // Achievements roam; the local copy may be missing or older.
    if let Some(roam) = std::env::var_os("APPDATA").map(|b| PathBuf::from(b).join("ResourceMonitor").join("achievements.json")) {
        let to = dir.join("achievements.json");
        let newer = |a: &std::path::Path, b: &std::path::Path| {
            let m = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            m(a) > m(b)
        };
        if roam.exists() && (!to.exists() || newer(&roam, &to)) {
            let _ = std::fs::copy(&roam, &to);
        }
    }
    let _ = std::fs::write(&mark, format!("copied from {}\n", src.display()));
}

/// Write file atomically (tmp + rename) so a crash/power loss never corrupts data.
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

pub fn read_dword(root: HKEY, sub: &str, name: &str) -> Option<u32> {
    let sub = wide(sub);
    let name = wide(name);
    let mut val: u32 = 0;
    let mut sz: u32 = 4;
    let r = unsafe {
        RegGetValueW(
            root,
            sub.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut val as *mut u32 as *mut _,
            &mut sz,
        )
    };
    (r == ERROR_SUCCESS).then_some(val)
}

/// Put `text` on the clipboard as Unicode text.
pub fn copy_text(owner: HWND, text: &str) {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;
    let w = wide(text);
    let bytes = w.len() * 2;
    // SAFETY: standard clipboard sequence; the block is handed to the clipboard on success.
    unsafe {
        if OpenClipboard(owner) == 0 {
            return;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !h.is_null() {
            let p = GlobalLock(h).cast::<u16>();
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(h);
                if SetClipboardData(CF_UNICODETEXT, h as _).is_null() {
                    GlobalFree(h);
                }
            } else {
                GlobalFree(h);
            }
        }
        CloseClipboard();
    }
}

pub fn shell_open(target: &str, args: Option<&str>) {
    let t = wide(target);
    let a = args.map(wide);
    let op = wide("open");
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            t.as_ptr(),
            a.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn is_empty(&self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
    }
}

impl From<Rect> for RECT {
    fn from(r: Rect) -> Self {
        RECT { left: r.l, top: r.t, right: r.r, bottom: r.b }
    }
}

pub fn window_rect(h: HWND) -> Option<Rect> {
    if h.is_null() {
        return None;
    }
    let mut r: RECT = unsafe { std::mem::zeroed() };
    (unsafe { GetWindowRect(h, &mut r) } != 0).then(|| r.into())
}

pub fn find_window(class: &str) -> HWND {
    let c = wide(class);
    unsafe { FindWindowW(c.as_ptr(), std::ptr::null()) }
}

pub fn find_child(parent: HWND, class: &str) -> HWND {
    let c = wide(class);
    unsafe { FindWindowExW(parent, std::ptr::null_mut(), c.as_ptr(), std::ptr::null()) }
}

pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn local_time() -> windows_sys::Win32::Foundation::SYSTEMTIME {
    let mut st = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st) };
    st
}

#[inline]
pub fn loword(x: usize) -> u16 {
    (x & 0xffff) as u16
}
#[inline]
pub fn get_x(l: isize) -> i32 {
    (l & 0xffff) as i16 as i32
}
#[inline]
pub fn get_y(l: isize) -> i32 {
    ((l >> 16) & 0xffff) as i16 as i32
}

/// Append a line to %LOCALAPPDATA%\ResourceMonitor\diagnostics.log (kept
/// under ~256 KB). Used only for rare events (visibility changes, crashes).
pub fn diag(msg: &str) {
    use std::io::Write;
    let path = data_dir().join("diagnostics.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        if let Ok(old) = std::fs::read(&path) {
            let _ = std::fs::write(&path, &old[old.len() / 2..]);
        }
    }
    let st = local_time();
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}  {}\n",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, msg
    );
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Background (`false`): below-normal priority and EcoQoS (efficient cores, low
/// clocks), so the monitor never steals CPU from what the user is doing.
/// Interactive (`true`, while the main window is in front): normal priority and
/// full speed, so scrolling and animations render at the display's rate.
pub fn interactive(on: bool) {
    use windows_sys::Win32::System::Threading::*;
    let mut state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if on { 0 } else { PROCESS_POWER_THROTTLING_EXECUTION_SPEED },
    };
    unsafe {
        SetPriorityClass(GetCurrentProcess(), if on { NORMAL_PRIORITY_CLASS } else { BELOW_NORMAL_PRIORITY_CLASS });
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &mut state as *mut _ as *mut _,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::portable_dir_for;
    use std::path::{Path, PathBuf};

    #[test]
    fn portable_by_exe_name() {
        let d = portable_dir_for(Path::new(r"D:\Tools\ResourceMonitor-Portable.exe"));
        assert_eq!(d, Some(PathBuf::from(r"D:\Tools\ResourceMonitor-Portable-data")));
        assert!(portable_dir_for(Path::new(r"C:\x\resmon portable test.exe")).is_some());
        assert_eq!(portable_dir_for(Path::new(r"C:\Users\a\AppData\Local\Programs\Emulsion Labs\Resource Monitor\ResourceMonitor.exe")), None);
        // The test runner itself is never portable.
        assert!(!super::is_portable());
    }
}
