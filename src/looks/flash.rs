//! Flash Protocol (`flash`). Prototype: design-lab/11-flash-protocol (v4).
//!
//! Black CRT glass, ONE flooding hue per page (Overview red, each Monitor tab its own, Insights coral,
//! Awards yellow, Config blue ...), stepped pixel masks, giant cropped echo words in the gutters and
//! empty space, vertical labels, slit rings, segment bars, framed INCOMING incident windows.
//! Unbounded (titles and big numbers), Archivo Condensed / Expanded (labels) and IBM Plex Mono (text).
//!
//! The look commits to one world: light and dark are the same black glass (both modes map to it),
//! so Settings > Light / Dark changes nothing here. The tokens still pass the contrast tests, for
//! every hue.
//!
//! The hue: `enter_view` (called by the main window for each frame of a page, `looks::view_scope`)
//! sets the page's hue; `tokens` reads it, so every accent of the page (bars, rings, buttons, the
//! metric colours) floods in it. Outside that scope (taskbar widget, tray popup, flyout) the hue is
//! the default electric green.
//!
//! Files: `gfx` (stepped-pixel primitives, fonts), `parts` (numeral / meter / ring / spark /
//! controls), `decor` (window, cards, widget, popup), `trans` (the flood-and-slice page transition),
//! `fly` (incident window and unlock toast), `snd` (sounds).

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};
use crate::nav::Page;
use crate::sensors::deep::Dev;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

mod decor;
mod fly;
mod gfx;
mod parts;
mod snd;
mod trans;

// ------------------------------------------------------------------ the hue

/// One flooding hue: the fill, its bright twin (text and outlines on black) and the ink on the fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hue {
    pub h: Rgba,
    pub hi: Rgba,
    /// Ink on `h`: near-black, or the white of the blue.
    pub on: Rgba,
    /// `h` at 42 % over black: outlines and dim marks.
    pub hm: Rgba,
    /// `h` at 14 % over black: wells and washes.
    pub hd: Rgba,
    /// Short name of the hue (the prototype's key).
    pub key: &'static str,
}

const BLACK: u32 = 0x050505;
const WHITE: u32 = 0xF2F2F2;

/// `c` at `k` percent over the black ground.
const fn over_black(c: u32, k: u32) -> u32 {
    const fn m(v: u32, k: u32) -> u32 {
        (5 * (100 - k) + v * k) / 100
    }
    (m((c >> 16) & 255, k) << 16) | (m((c >> 8) & 255, k) << 8) | m(c & 255, k)
}

const fn hue_of(h: u32, hi: u32, on: u32, key: &'static str) -> Hue {
    Hue { h: hx(h), hi: hx(hi), on: hx(on), hm: hx(over_black(h, 42)), hd: hx(over_black(h, 14)), key }
}

/// Index 0 is the default (the prototype's `li`).
pub const HUES: [Hue; 9] = [
    hue_of(0x6EE600, 0x8CFF2A, BLACK, "li"),
    hue_of(0xFF3552, 0xFF6B80, BLACK, "cr"),
    hue_of(0xFF5A4D, 0xFF8077, BLACK, "co"),
    hue_of(0xE5DC00, 0xF5EC2A, BLACK, "ye"),
    hue_of(0xA6FF33, 0xC0FF6A, BLACK, "ac"),
    hue_of(0x3347FF, 0x8794FF, WHITE, "cb"),
    hue_of(0xA870E8, 0xC49CF5, BLACK, "vi"),
    hue_of(0x38FF00, 0x6CFF45, BLACK, "ng"),
    hue_of(0x2EE6D6, 0x6FFFF0, BLACK, "mt"),
];

const LI: u8 = 0;
const CR: u8 = 1;
const CO: u8 = 2;
const YE: u8 = 3;
const AC: u8 = 4;
const CB: u8 = 5;
const VI: u8 = 6;
const NG: u8 = 7;
const MT: u8 = 8;

/// The hue tokens are made in now (default outside a page frame).
static HUE: AtomicU8 = AtomicU8::new(LI);
/// The hue of the page drawn last (the transition floods in it).
static LAST: AtomicU8 = AtomicU8::new(LI);

pub fn hue() -> Hue {
    HUES[(HUE.load(Relaxed) as usize).min(HUES.len() - 1)]
}

/// The hue of the page that was drawn last.
pub fn last_hue() -> Hue {
    HUES[(LAST.load(Relaxed) as usize).min(HUES.len() - 1)]
}

/// The hue of a view: pages, and Monitor's device pages (the prototype's tab hues).
pub fn view_hue(page: Page, dev: Option<Dev>) -> u8 {
    match page {
        Page::Overview => CR,
        Page::Monitor => match dev {
            None | Some(Dev::Cpu) => CR,
            Some(Dev::Mem) => YE,
            Some(Dev::Gpu) => VI,
            Some(Dev::Disk(_)) => CB,
            Some(Dev::Display(_)) => MT,
            Some(Dev::Net) => AC,
            Some(Dev::Battery) | Some(Dev::Bluetooth) | Some(Dev::Addons) => NG,
        },
        Page::DataUse => AC,
        Page::FullSpeed => LI,
        Page::Achievements => YE,
        Page::GodsEye => AC,
        Page::Incidents | Page::Sleep | Page::HeldBack | Page::Baseline | Page::Ghost => CO,
        Page::Appearance | Page::General | Page::Metrics | Page::Colours | Page::Alerts | Page::Data => CB,
        Page::Modules => NG,
        Page::About => LI,
    }
}

/// Short words of a view: the vertical label in the gutter and the echo word behind empty space.
pub fn view_words(page: Page, dev: Option<Dev>) -> (&'static str, &'static str) {
    match page {
        Page::Overview => ("OVERVIEW", "OVR"),
        Page::Monitor => match dev {
            None => ("MONITOR", "MON"),
            Some(Dev::Cpu) => ("CPU", "CPU"),
            Some(Dev::Mem) => ("MEMORY", "MEM"),
            Some(Dev::Gpu) => ("GPU", "GPU"),
            Some(Dev::Disk(_)) => ("DRIVES", "DRV"),
            Some(Dev::Display(_)) => ("DISPLAYS", "DSP"),
            Some(Dev::Net) => ("NETWORK", "NET"),
            Some(Dev::Battery) => ("BATTERY", "BAT"),
            Some(Dev::Bluetooth) => ("BLUETOOTH", "BLT"),
            Some(Dev::Addons) => ("ADD-ONS", "ADD"),
        },
        Page::DataUse => ("DATA", "APP"),
        Page::FullSpeed => ("FULL SPEED", "MAX"),
        Page::Achievements => ("AWARDS", "AWD"),
        Page::GodsEye => ("GOD'S EYE", "EYE"),
        Page::Incidents => ("INCIDENTS", "INC"),
        Page::Sleep => ("SLEEP", "ZZZ"),
        Page::HeldBack => ("HELD BACK", "LOW"),
        Page::Baseline => ("BASELINE", "BSL"),
        Page::Ghost => ("GHOSTS", "GHO"),
        Page::Appearance => ("LOOK", "LOK"),
        Page::General => ("CONFIG", "CFG"),
        Page::Modules => ("MODULES", "MOD"),
        Page::Metrics => ("METRICS", "MTR"),
        Page::Colours => ("COLOURS", "CLR"),
        Page::Alerts => ("ALERTS", "ALT"),
        Page::Data => ("DATA CAP", "CAP"),
        Page::About => ("ABOUT", "ABT"),
    }
}

/// Make `page` (and the device page open on it) the hue of everything drawn until `leave_view`.
pub fn enter_view(page: Page, dev: Option<Dev>) {
    let i = view_hue(page, dev);
    decor::set_dev(dev);
    HUE.store(i, Relaxed);
    LAST.store(i, Relaxed);
}

pub fn leave_view() {
    HUE.store(LI, Relaxed);
}

// ------------------------------------------------------------------ tokens

/// The black glass with the current hue. Light and dark are the same world, so `dark` is always true
/// in the result (the helpers pick ink for a dark world).
pub fn tokens(_dark: bool) -> Tokens {
    let hu = hue();
    let bg = hx(BLACK);
    // The dim ink on the lit hue ("on a hue fill, a dark wash of the hue").
    let alt_dim = if hu.on == hx(BLACK) { hu.hd } else { hu.h.mix(hx(WHITE), 0.96) };
    Tokens {
        look: Look::Flash,
        dark: true,
        bg,
        panel: hx(0x0A0A0A),
        raised: hx(0x161616),
        raised2: hx(0x202020),
        well: hx(0x000000),
        border: bg.mix(hu.h, 0.30),
        border2: bg.mix(hu.h, 0.44),
        fg: hx(WHITE),
        dim: hx(0x9E9E9E),
        off: hx(0x4A4A4A),
        accent: hu.hi,
        accent_fill: hu.h,
        on_accent: hu.on,
        good: hx(0x6EE600),
        warn: hx(0xD8F53A),
        crit: hx(0xFF6A52),
        track: hxa(WHITE, 0x1F),
        lcd: hx(0x000000),
        lcd_ink: hu.hi,
        lcd_ghost: hu.h.with_a(0x18),
        alt: hu.h,
        alt_fg: hu.on,
        alt_dim,
        r_card: 0,
        r_ctl: 0,
        r_widget: 0,
        numerals: Numerals::Flash,
        bars: Bars::Flash,
        caps: true,
    }
}

// ------------------------------------------------------------------ faces

fn faces(base: Faces, bundled: bool) -> Faces {
    if !bundled {
        return base;
    }
    use crate::fonts::{PLEX, UNB};
    // IBM Plex Mono for text and for the small numbers of the taskbar widget and tray popup (plain,
    // tabular, readable at 12 px), Unbounded for titles and the big numbers (`display`, `lcd`).
    // The condensed / expanded Archivo are for the labels the painters make themselves.
    Faces { ui: PLEX, display: UNB, mono: PLEX, num: PLEX, lcd: UNB, title_weight: 700, num_weight: 700 }
}

// ------------------------------------------------------------------ the kit

pub static KIT: Kit = Kit {
    faces,
    caps: true,
    transition: (Transition::Flash, trans::DUR),
    transition_frame: trans::frame,
    numeral: parts::numeral,
    meter: parts::meter,
    ring: parts::ring,
    spark: parts::spark,
    control: parts::control,
    controls: ControlStyle { row_h: 34, button_h: 34, chip_h: 24, press_dy: 1 },
    decor: decor::decor,
    widget: WidgetStyle { radius: Some(0), value_px: 12, label_px: 9, ghosts: false },
    popup: PopupStyle { radius: Some(0), look_rings: true },
    flyout_size: (420, 188),
    item: fly::item,
    flyout: fly::flyout,
    unlock: fly::unlock,
    coin_fx: CoinFx::new(FxKind::Crt, 0.40, 0xE5DC00, 2.4),
    icons: Some(IconPreset { stroke: 1.25, steps: true, corner: 0.0, glow: 0.0, ghost: false, brackets: false, scan: false }),
    sounds: snd::sounds,
    // The selected nav row is flooded with the page's hue: black on it.
    nav_ink: |tk| Some(tk.on(hue().h)),
    // The echo words, labels and gutter masks belong to the window, not to the page content.
    scroll_shift: false,
    ..Kit::family(tokens, (Transition::Flash, trans::DUR))
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{contrast, over, MIN_TEXT};

    /// The hue is process-wide: the tests that move it take turns.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn with_hue<R>(i: u8, f: impl FnOnce(Tokens) -> R) -> R {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let was = HUE.swap(i, Relaxed);
        let r = f(tokens(true));
        HUE.store(was, Relaxed);
        r
    }

    #[test]
    fn every_hue_reads_on_the_glass() {
        for (i, hu) in HUES.iter().enumerate() {
            with_hue(i as u8, |t| {
                let panel = over(t.panel, t.bg);
                assert!(contrast(t.accent, panel) >= MIN_TEXT, "{} accent as text", hu.key);
                assert!(contrast(t.accent_fill, panel) >= 3.0, "{} fill as a mark", hu.key);
                assert!(contrast(t.on_accent, t.accent_fill) >= MIN_TEXT, "{} ink on the fill", hu.key);
                assert!(contrast(t.alt_dim, t.alt) >= MIN_TEXT, "{} dim ink on the fill", hu.key);
                assert!(contrast(t.on(t.accent_fill), t.accent_fill) >= MIN_TEXT, "{} derived ink", hu.key);
                // The echo word never costs the dim text its contrast.
                assert!(contrast(t.dim, decor::echo_col(&t)) >= MIN_TEXT, "{} echo under dim text", hu.key);
            });
        }
    }

    #[test]
    fn both_modes_are_one_world() {
        assert_eq!(format!("{:?}", tokens(true)), format!("{:?}", tokens(false)));
        assert!(tokens(false).dark);
    }

    #[test]
    fn views_have_hues_and_words() {
        for p in Page::ALL {
            assert!((view_hue(p, None) as usize) < HUES.len());
            let (l, e) = view_words(p, None);
            assert!(!l.is_empty() && e.len() == 3, "{p:?}");
        }
    }

    #[test]
    fn the_default_hue_is_restored() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        enter_view(Page::Overview, None);
        assert_eq!(hue().key, "cr");
        leave_view();
        assert_eq!(hue().key, "li");
        assert_eq!(last_hue().key, "cr");
        LAST.store(LI, Relaxed);
    }
}
