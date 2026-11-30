//! Screenshot hooks for CI (`.github/workflows/look-shots.yml`). Every one is inert unless the
//! environment has `RESMON_SHOTS` set, and while it is set the app never writes `settings.ini`, so
//! a look or mode forced here cannot reach a real user's file.
//!
//! * `RESMON_LOOK` = look key (`lime_up`, `hud`, ...) and `RESMON_MODE` = `dark` | `light`:
//!   override what `settings.ini` says (on every load and reload).
//! * `RESMON_LABELS` = `text` | `meters` | `both`: the taskbar widget's label style.
//! * `RESMON_PAGE` = page key (`overview`, `monitor`, `appearance`, ...): open the main window there
//!   (with `RESMON_DEV` = device page key, `RESMON_ADDON` = add-on key, the Monitor page's own hooks).
//! * `RESMON_SHOW` = `popup` | `flyout` | `confirm` | `hold` | `unlock`: once the first samples are in,
//!   show the tray details panel, a demo incident flyout, the End task confirmation, the confirmation
//!   with its hold frozen at 60 %, or a demo unlock toast.

use crate::app::App;
use crate::settings::{LabelStyle, Settings, Theme};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

fn var(k: &str) -> Option<String> {
    std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Screenshot mode (`RESMON_SHOTS`).
pub fn on() -> bool {
    var("RESMON_SHOTS").is_some()
}

/// Put the forced look, mode and widget labels on freshly read settings.
pub fn apply(s: &mut Settings) {
    if !on() {
        return;
    }
    s.first_run = false;
    if let Some(l) = var("RESMON_LOOK").and_then(|v| crate::look::Look::parse(&v)) {
        s.look = Some(l);
    }
    match var("RESMON_MODE").map(|v| v.to_ascii_lowercase()).as_deref() {
        Some("dark") => s.theme = Theme::Dark,
        Some("light") => s.theme = Theme::Light,
        _ => {}
    }
    match var("RESMON_LABELS").map(|v| v.to_ascii_lowercase()).as_deref() {
        Some("text") => s.label_style = LabelStyle::Text,
        Some("meters") => s.label_style = LabelStyle::Meters,
        Some("both") => s.label_style = LabelStyle::Both,
        _ => {}
    }
}

/// The page to open the main window on at start.
pub fn start_page() -> Option<crate::nav::Page> {
    if !on() {
        return None;
    }
    var("RESMON_PAGE").and_then(|k| crate::nav::Page::from_key(&k))
}

/// The Add-ons page opens with this add-on's tile open (`RESMON_ADDON=usb`).
pub fn addon() -> Option<crate::sensors::deep::addons::Addon> {
    if !on() {
        return None;
    }
    let k = var("RESMON_ADDON")?;
    crate::sensors::deep::addons::ALL.iter().copied().find(|a| a.key().eq_ignore_ascii_case(&k))
}

/// The End task hold shows frozen at this fraction (the `hold` demo).
pub fn frozen_hold() -> Option<f32> {
    (on() && var("RESMON_SHOW").is_some_and(|v| v.eq_ignore_ascii_case("hold"))).then_some(0.6)
}

static DONE: AtomicBool = AtomicBool::new(false);

/// Called after every sample: shows the demo surface once the app has had a few samples.
pub fn tick(a: &mut App) {
    if a.m.samples < 3 || DONE.load(Relaxed) || !on() {
        return;
    }
    DONE.store(true, Relaxed);
    let Some(what) = var("RESMON_SHOW").map(|v| v.to_ascii_lowercase()) else { return };
    match what.as_str() {
        "popup" => {
            a.refresh(true);
            crate::popup::show(a, true);
        }
        "flyout" => {
            let now = crate::insights::unix_ms();
            let series = (0..180).map(|i| (0.35 + 0.5 * ((i as f32) / 28.0).sin().abs() + if i > 120 { 0.12 } else { 0.0 }).clamp(0.0, 1.0)).collect();
            crate::flyout::show(
                a,
                crate::flyout::Incident {
                    key: "incidents",
                    kind: "CPU".into(),
                    tone: crate::insights::Tone::Bad,
                    headline: "CPU held at 97% for 3 min".into(),
                    detail: "MsMpEng 38%, disk 100%.".into(),
                    culprit: Some("ResourceMonitor".into()),
                    start_ms: now.saturating_sub(190_000),
                    end_ms: None,
                    series,
                    confirm: false,
                },
            );
        }
        "confirm" | "hold" => {
            crate::flyout::confirm_end(a, std::process::id(), "ResourceMonitor");
            if what == "hold" {
                crate::flyout::press_end();
            }
        }
        "unlock" => {
            let m = crate::achievements::Moment { kind: "badge".into(), id: "watch".into(), from: 0, to: 4, xp: 425, at: crate::achievements::observer::unix_ms(), quiet: false };
            a.ach_unlocked(vec![m]);
        }
        _ => {}
    }
}
