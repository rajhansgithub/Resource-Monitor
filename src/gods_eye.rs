//! God's Eye View: a 3D world of the PC (the Flash Protocol "advanced mode").
//!
//! The page is a self-contained WebGL file bundled in the exe (three.js and fonts inlined, works
//! offline). It is written to `%LOCALAPPDATA%\ResourceMonitor\gods-eye\` and opened in an Edge app
//! window (the default browser when Edge is missing). While it is open the app rewrites
//! `gods-eye-data.js` beside it every sample with live readings (network rate, today's bytes, RAM,
//! busiest apps, peak day); the page polls that file. Nothing leaves the PC.
//!
//! The page follows the app's look: `gods-eye-theme.js` carries the look's colours, faces and radii
//! (and the bundled font files it needs sit in `fonts\`). When the look or light / dark changes the
//! file is rewritten and the page reloads itself in the new look.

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
    write_theme(m.dark); // and the look, so the page opens in it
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
        write_theme(m.dark);
    }
}

// ---- the look --------------------------------------------------------------------------------

/// Id of the theme last written; the page reloads when the file's id changes.
static THEME_ID: Mutex<String> = Mutex::new(String::new());

fn css_hex(c: crate::render::Rgba) -> String {
    format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2)
}

fn css_rgba(c: crate::render::Rgba) -> String {
    format!("rgba({},{},{},{:.3})", c.0, c.1, c.2, c.3 as f32 / 255.0)
}

/// A face as a CSS family list, the look's own face first.
fn stack(face: &str, fallback: &str) -> String {
    format!("'{}',{fallback}", face.replace('\'', ""))
}

/// The current look for the page: its colours, faces and corner radii, as one line of JavaScript
/// (`gevTheme({...})`), plus the bundled font files it needs (file name, bytes). Flash Protocol is
/// the page's own design, so it only names itself.
pub fn theme(look: crate::look::Look, dark: bool) -> (String, String, Vec<(String, &'static [u8])>) {
    use crate::look::Look;
    if look == Look::Flash {
        return ("flash".into(), "gevTheme({id:\"flash\",flash:1});\n".into(), Vec::new());
    }
    let id = format!("{}-{}", look.key(), if dark { "dark" } else { "light" });
    let tk = crate::looks::tokens(look, dark);
    let fc = crate::look::faces_for(look);
    // Plastic shells (PSU, cooler shroud, USB cable): a light part on a dark page, a card-white one on a light page.
    let shell = if tk.dark { tk.panel.mix(tk.fg, 0.62) } else { tk.panel.mix(crate::render::Rgba(255, 255, 255, 255), 0.35) };
    let mut files: Vec<(String, &'static [u8])> = Vec::new();
    let mut faces = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for fam in [fc.ui, fc.display, fc.mono, fc.lcd] {
        if seen.contains(&fam) {
            continue;
        }
        seen.push(fam);
        for (w, bytes) in crate::fonts::family_files(fam) {
            let name = format!("{}-{w}.ttf", fam.replace(' ', ""));
            faces.push(format!("{{f:{},w:{w},u:{}}}", js_str(fam), js_str(&format!("fonts/{name}"))));
            files.push((name, bytes));
        }
    }
    let q = |c| js_str(&css_hex(c));
    let js = format!(
        "gevTheme({{id:{id},name:{name},flash:0,dark:{dark},bg:{bg},panel:{panel},ink:{ink},dim:{dim},mute:{mute},line:{line},\
acid:{acid},acidText:{acidt},onAcid:{on},good:{good},crit:{crit},warn:{warn},shell:{shell},\
ui:{ui},mono:{mono},cond:{cond},num:{num},cw:{cw},nw:{nw},r:{r},rc:{rc},caps:{caps},faces:[{faces}]}});\n",
        id = js_str(&id),
        name = js_str(look.name()),
        dark = tk.dark as u8,
        bg = q(tk.bg),
        panel = q(tk.panel),
        ink = q(tk.fg),
        dim = q(tk.dim),
        mute = q(tk.off),
        line = js_str(&css_rgba(tk.border)),
        acid = q(tk.accent_fill),
        acidt = q(tk.accent),
        on = q(tk.on_accent),
        good = q(tk.good),
        crit = q(tk.crit),
        warn = q(tk.warn),
        shell = q(shell),
        ui = js_str(&stack(fc.ui, "'Segoe UI',sans-serif")),
        mono = js_str(&stack(fc.mono, "Consolas,monospace")),
        cond = js_str(&stack(fc.display, "'Segoe UI',sans-serif")),
        num = js_str(&stack(fc.lcd, "'Segoe UI',sans-serif")),
        cw = fc.title_weight,
        nw = fc.num_weight,
        r = tk.r_card,
        rc = tk.r_ctl,
        caps = crate::looks::caps(look) as u8,
        faces = faces.join(","),
    );
    (id, js, files)
}

/// Write `gods-eye-theme.js` (and the fonts it names) when the look or light / dark changed.
fn write_theme(dark: bool) {
    let (id, js, files) = theme(crate::look::current(), dark);
    let Ok(mut last) = THEME_ID.lock() else { return };
    let d = dir();
    if *last == id && d.join("gods-eye-theme.js").is_file() {
        return;
    }
    if !files.is_empty() {
        let fd = d.join("fonts");
        let _ = std::fs::create_dir_all(&fd);
        for (name, bytes) in &files {
            let p = fd.join(name);
            if !std::fs::metadata(&p).is_ok_and(|m| m.len() == bytes.len() as u64) {
                let _ = std::fs::write(&p, bytes);
            }
        }
    }
    let tmp = d.join("gods-eye-theme.tmp");
    if std::fs::write(&tmp, js).is_ok() && std::fs::rename(&tmp, d.join("gods-eye-theme.js")).is_ok() {
        *last = id;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Look;

    #[test]
    fn every_look_has_its_own_theme() {
        let mut ids = Vec::new();
        for look in Look::ALL {
            for dark in [true, false] {
                let (id, js, files) = theme(look, dark);
                assert!(js.starts_with("gevTheme({") && js.ends_with("});\n"), "{look:?}");
                assert!(js.contains(&js_str(&id)), "{look:?} names its id");
                assert!(!js.contains('<'), "no markup in the script");
                if look == Look::Flash {
                    assert_eq!(id, "flash", "Flash is the page's own design");
                    continue;
                }
                for k in ["bg:\"#", "acid:\"#", "good:\"#", "crit:\"#", "warn:\"#", "mono:\"'", "cond:\"'"] {
                    assert!(js.contains(k), "{look:?} {dark}: {k}");
                }
                for (name, bytes) in &files {
                    assert!(name.ends_with(".ttf") && !bytes.is_empty() && js.contains(&format!("fonts/{name}")), "{name}");
                }
                ids.push(id);
            }
        }
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "light and dark of every look differ");
    }
}
