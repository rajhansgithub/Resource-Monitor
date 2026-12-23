//! Friendly app names for the Monitor page's grouped process list ("Google Chrome"
//! for chrome.exe), read from the executable's version resource like Task Manager.

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn image_path(pid: u32) -> Option<Vec<u16>> {
    // SAFETY: plain handle query; the handle is closed before returning.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        if !ok || n == 0 {
            return None;
        }
        buf.truncate((n as usize).min(1023));
        buf.push(0);
        Some(buf)
    }
}

/// `FileDescription` of the executable running as `pid` (None: no access, no resource,
/// or a blank description).
pub fn describe(pid: u32) -> Option<String> {
    describe_wide(&image_path(pid)?)
}

/// `FileDescription` of the executable at `path`.
pub fn describe_file(path: &str) -> Option<String> {
    describe_wide(&wide(path))
}

/// `path` is NUL-terminated.
fn describe_wide(path: &[u16]) -> Option<String> {
    // SAFETY: `path` is NUL-terminated; the version block outlives every pointer read from it,
    // and each pointer is bounds checked against the block before use.
    unsafe {
        let mut dummy = 0u32;
        let size = GetFileVersionInfoSizeW(path.as_ptr(), &mut dummy);
        if size == 0 || size > 1 << 20 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, block.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let base = block.as_ptr() as usize;
        let end = base + block.len();
        let inside = |p: usize, bytes: usize| p >= base && p + bytes <= end;

        // Languages the file has; fall back to US English / Unicode.
        let mut langs: Vec<(u16, u16)> = Vec::new();
        let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut n = 0u32;
        let tr = wide("\\VarFileInfo\\Translation");
        if VerQueryValueW(block.as_ptr().cast(), tr.as_ptr(), &mut p, &mut n) != 0 && inside(p as usize, n as usize) {
            let pairs = std::slice::from_raw_parts(p as *const u16, (n as usize / 2) & !1);
            langs.extend(pairs.chunks_exact(2).map(|c| (c[0], c[1])));
        }
        langs.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)]);
        for (lang, cp) in langs {
            let key = wide(&format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"));
            let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut n = 0u32;
            if VerQueryValueW(block.as_ptr().cast(), key.as_ptr(), &mut p, &mut n) == 0 || n == 0 {
                continue;
            }
            if !inside(p as usize, n as usize * 2) {
                continue;
            }
            let s = std::slice::from_raw_parts(p as *const u16, n as usize);
            let s = String::from_utf16_lossy(s.split(|&c| c == 0).next().unwrap_or(&[]));
            let s = s.trim();
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
        None
    }
}

/// "chrome.exe" → "chrome" (shown when there is no description).
pub fn bare(name: &str) -> &str {
    let n = name.len();
    if n > 4 && name[n - 4..].eq_ignore_ascii_case(".exe") {
        &name[..n - 4]
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bare_strips_exe() {
        assert_eq!(super::bare("chrome.exe"), "chrome");
        assert_eq!(super::bare("Code.EXE"), "Code");
        assert_eq!(super::bare("System"), "System");
        assert_eq!(super::bare(".exe"), ".exe");
    }
}

// ---- background lookups ------------------------------------------------------------------------

/// Version resources are read from disk (and scanned by antivirus on first touch): tens of
/// milliseconds for a cold file. The Monitor page asks here and picks the answers up on later
/// ticks, so its UI thread never waits on a file.
mod bg {
    use std::sync::{Arc, Condvar, Mutex, OnceLock};

    #[derive(Default)]
    pub struct State {
        pub todo: Vec<(String, u32)>,
        pub done: Vec<(String, Option<String>)>,
    }

    pub fn shared() -> &'static Arc<(Mutex<State>, Condvar)> {
        static S: OnceLock<Arc<(Mutex<State>, Condvar)>> = OnceLock::new();
        S.get_or_init(|| {
            let s: Arc<(Mutex<State>, Condvar)> = Arc::default();
            let t = s.clone();
            let _ = std::thread::Builder::new().name("app-names".into()).spawn(move || {
                let (m, cv) = &*t;
                loop {
                    let (key, pid) = {
                        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if !st.todo.is_empty() {
                                break st.todo.remove(0);
                            }
                            st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let name = super::describe(pid);
                    m.lock().unwrap_or_else(|e| e.into_inner()).done.push((key, name));
                }
            });
            s
        })
    }
}

/// Ask for the friendly name of app `key` (lower-case image name) from process `pid`.
/// Asks for a key already waiting are ignored.
pub fn ask(key: &str, pid: u32) {
    let (m, cv) = &**bg::shared();
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    if st.todo.len() < 256 && !st.todo.iter().any(|t| t.0 == key) {
        st.todo.push((key.to_string(), pid));
        cv.notify_one();
    }
}

/// Answers that arrived since the last call: (key, name or None when it could not be read).
pub fn answers() -> Vec<(String, Option<String>)> {
    std::mem::take(&mut bg::shared().0.lock().unwrap_or_else(|e| e.into_inner()).done)
}
