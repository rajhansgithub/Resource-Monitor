//! Program icons for lists of apps, read off the UI thread and kept for the life of the app.
//!
//! `want` names the exe paths a list shows; a short-lived thread reads the ones not known yet and
//! `version` goes up, so the list knows when to paint again. `get` never waits.

use crate::flyout::{load_icon, ProcIcon};
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use windows_sys::Win32::Graphics::Gdi::HFONT;

/// None = asked for, or has no icon of its own.
static KNOWN: Mutex<Option<HashMap<String, Option<Arc<ProcIcon>>>>> = Mutex::new(None);
static VERSION: AtomicU32 = AtomicU32::new(0);

fn known() -> MutexGuard<'static, Option<HashMap<String, Option<Arc<ProcIcon>>>>> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Goes up when icons came in.
pub fn version() -> u32 {
    VERSION.load(Relaxed)
}

pub fn get(path: &str) -> Option<Arc<ProcIcon>> {
    known().as_ref()?.get(path)?.clone()
}

/// Read the icons of `paths` that are not known yet (exe paths; "" is skipped).
pub fn want<'a>(paths: impl Iterator<Item = &'a str>) {
    let mut todo: Vec<String> = Vec::new();
    {
        let mut g = known();
        let m = g.get_or_insert_with(HashMap::new);
        for p in paths {
            if !p.is_empty() && !m.contains_key(p) {
                m.insert(p.to_string(), None);
                todo.push(p.to_string());
            }
        }
    }
    if todo.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new().name("app-icons".into()).spawn(move || {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        // SAFETY: plain COM set-up of this thread, undone below; the shell wants it for some icons.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        for p in todo {
            if let Some(i) = load_icon(&p) {
                known().get_or_insert_with(HashMap::new).insert(p, Some(Arc::new(i)));
            }
        }
        VERSION.fetch_add(1, Relaxed);
        if com {
            unsafe { CoUninitialize() };
        }
    });
}

/// The app's icon in `r`, or its first letter on `ground` (Store apps, Windows itself).
pub fn draw(cv: &mut Canvas, r: Rect, path: &str, name: &str, font: HFONT, rad: f32, ground: Rgba, ink: Rgba) {
    if let Some(i) = get(path) {
        i.paint(cv, r, 1.0);
        return;
    }
    cv.fill_round(r, rad, ground);
    let initial: String = name.chars().next().map_or(String::new(), |c| c.to_uppercase().collect());
    let h = cv.measure(font, &initial).1;
    cv.text_center(font, &initial, (r.l + r.r) / 2, (r.t + r.b - h) / 2, ink);
}
