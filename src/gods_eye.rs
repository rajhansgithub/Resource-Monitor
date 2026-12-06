//! God's Eye View: a 3D world of the PC (the Flash Protocol "advanced mode").
//!
//! The page is a self-contained WebGL file bundled in the exe (three.js and fonts inlined, works
//! offline). It is written to `%LOCALAPPDATA%\ResourceMonitor\gods-eye\` and opened in an Edge app
//! window (the default browser when Edge is missing). While it is open the app rewrites
//! `gods-eye-data.js` beside it every sample with live readings (network rate, today's bytes, RAM,
//! busiest apps, peak day); the page polls that file. Nothing leaves the PC.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::app::Model;
use crate::util::shell_open;

static HTML: &[u8] = include_bytes!("../res/gods-eye/gods-eye-view.html");
/// Feed live data until this time (re-armed each time the view is opened).
static FEED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
const FEED_FOR: Duration = Duration::from_secs(3 * 3600);

fn dir() -> PathBuf {
    crate::util::data_dir().join("gods-eye")
}

/// True while the page may be open: the sampler also reads the process list for "top talkers".
pub fn feeding() -> bool {
    FEED_UNTIL.lock().ok().and_then(|g| *g).is_some_and(|t| Instant::now() < t)
}

/// Write the page (when missing or changed) and open it.
pub fn open(m: &Model) {
    let d = dir();
    let page = d.join("gods-eye-view.html");
    let ok = std::fs::create_dir_all(&d).is_ok()
        && (std::fs::read(&page).is_ok_and(|b| b == HTML) || std::fs::write(&page, HTML).is_ok());
    if !ok {
        crate::util::diag("God's Eye View: could not write the page");
        return;
    }
    if let Ok(mut g) = FEED_UNTIL.lock() {
        *g = Some(Instant::now() + FEED_FOR);
    }
    write_feed(m); // first readings are there before the page asks
    let url = file_url(&page);
    match edge() {
        Some(e) => shell_open(&e.to_string_lossy(), Some(&format!("--app=\"{url}\" --start-maximized"))),
        None => shell_open(&page.to_string_lossy(), None),
    }
}

/// Called after every sample.
pub fn tick(m: &Model) {
    if feeding() {
        write_feed(m);
    }
}

fn edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .iter()
        .filter_map(|v| std::env::var_os(v))
        .map(|b| PathBuf::from(b).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|p| p.is_file())
}

fn file_url(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:///");
    for c in s.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            '"' => out.push_str("%22"),
            _ => out.push(c),
        }
    }
    out
}

fn js_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '<' => o.push_str("\\u003c"),
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// One line of JavaScript: `gevFeed({...})`. Written to a temp file, then swapped in, so the page
/// never reads half a file.
fn write_feed(m: &Model) {
    let s = &m.snap;
    let today = m.usage.get(crate::usage::today());
    let peak = m.usage.days.iter().max_by_key(|(_, u)| u.total()).map(|(k, u)| {
        let (y, mo, d) = crate::usage::ymd(*k);
        (u.total(), format!("{y:04}-{mo:02}-{d:02}"))
    });
    let src = if !s.top_io.is_empty() { &s.top_io } else { &s.top_cpu };
    let mut seen: Vec<String> = Vec::new();
    for p in src {
        let n = p.name.trim_end_matches(".exe").trim_end_matches(".EXE").to_lowercase();
        if !n.is_empty() && !seen.contains(&n) {
            seen.push(n);
        }
    }
    let apps: Vec<String> = seen.iter().take(6).enumerate().map(|(i, n)| format!("[{},{}]", js_str(n), 6 - i)).collect();
    let mut j = format!(
        "gevFeed({{down:{:.0},up_now:{:.0},today:{},up:{},ram:{:.1}",
        s.net_down, s.net_up, today.recv, today.sent, s.ram_pct
    );
    if !apps.is_empty() {
        j += &format!(",apps:[{}]", apps.join(","));
    }
    if let Some((b, d)) = peak {
        j += &format!(",peak:[{b},{}]", js_str(&d));
    }
    j += "});\n";
    let d = dir();
    let tmp = d.join("gods-eye-data.tmp");
    if std::fs::write(&tmp, j).is_ok() {
        let _ = std::fs::rename(&tmp, d.join("gods-eye-data.js"));
    }
}
